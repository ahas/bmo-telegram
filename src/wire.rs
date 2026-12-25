//! One JSON call to a service at a base address behind its bearer token: the status and body it answered,
//! or why no answer came. The reader's seam and the calls on agency and the account service stand on it.

use bmo_chain::CALLER_KEY;
use reqwest::Method;
use reqwest::header::CONTENT_TYPE;
use serde_json::Value;

use crate::identity::refused;
use bmo_chain::Retried;

/// A service reached over HTTP: its base address and what a call on it carries.
#[derive(Debug, Clone)]
pub struct Wire {
  base: String,
  first: Carried,
  // What a call refused 401 or 403 is sent once more with, and who is said to have refused it.
  again: Option<(Carried, &'static Retried)>,
  client: reqwest::Client,
}

// The bearer of a call, and the unit's key where it is named beside it.
#[derive(Debug, Clone)]
struct Carried {
  bearer: String,
  caller_key: Option<String>,
}

impl Carried {
  fn bearer(bearer: String) -> Self {
    Self {
      bearer,
      caller_key: None,
    }
  }
}

/// What a call came to: the status and the JSON body, `Null` where the body was none or no JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct Answered {
  pub status: u16,
  pub body: Value,
}

impl Answered {
  pub fn ok(&self) -> bool {
    (200..300).contains(&self.status)
  }

  /// The English sentence a failure answered with, or the status where it gave none.
  pub fn reason(&self) -> String {
    self
      .body
      .get("error")
      .and_then(Value::as_str)
      .map_or_else(|| format!("it answered {}", self.status), str::to_owned)
  }
}

impl Wire {
  /// A service at `base`. It reads no environment of its own, so no proxy is taken from it. The road
  /// is the base transport's (bmo-app-sdk's `docs/transport.md`): the unit's socket where one answers
  /// beside the port of `base` on this machine, the address itself everywhere else; the URL the calls
  /// carry does not change.
  pub fn new(base: impl Into<String>, token: impl Into<String>) -> Self {
    let base = base.into();
    let client = bmo_app_transport::apply(Self::own_builder(), &base)
      .build()
      .expect("a client with no TLS and no proxy always builds");

    Self {
      base: base.trim_end_matches('/').to_owned(),
      first: Carried::bearer(token.into()),
      again: None,
      client,
    }
  }

  /// The same calls made under the unit's `key` first: one refused goes once more under the token, and that answer
  /// stands. With no key they go under the token alone.
  #[must_use]
  pub fn under_key(mut self, key: Option<String>, retried: &'static Retried) -> Self {
    if let Some(key) = key {
      let token = std::mem::replace(&mut self.first.bearer, key);

      self.again = Some((Carried::bearer(token), retried));
    }

    self
  }

  /// The same calls under the token, naming the unit's `key` beside it in `Caller-Key`: one refused goes once more
  /// without the key, and that answer stands.
  #[must_use]
  pub fn naming_caller(mut self, key: Option<String>, retried: &'static Retried) -> Self {
    if let Some(key) = key {
      self.again = Some((self.first.clone(), retried));
      self.first.caller_key = Some(key);
    }

    self
  }

  /// The client's builder as this wire holds it: no proxy, and the address carrying the call.
  fn own_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().no_proxy()
  }

  /// A service listening on the loopback at `port`, asked on that address itself: the unit's own
  /// health and history verbs travel the address they document, not the socket beside its port.
  pub fn loopback(port: u16, token: impl Into<String>) -> Self {
    let client = Self::own_builder().build().expect("a client with no TLS and no proxy always builds");

    Self {
      base: format!("http://127.0.0.1:{port}"),
      first: Carried::bearer(token.into()),
      again: None,
      client,
    }
  }

  /// `GET` of a route.
  pub async fn get(&self, route: &str) -> Result<Answered, String> {
    self.call(Method::GET, route, None).await
  }

  /// `POST` of a JSON body to a route.
  pub async fn post(&self, route: &str, body: &Value) -> Result<Answered, String> {
    self.call(Method::POST, route, Some(body)).await
  }

  /// `PUT` of a JSON body to a route.
  pub async fn put(&self, route: &str, body: &Value) -> Result<Answered, String> {
    self.call(Method::PUT, route, Some(body)).await
  }

  async fn call(&self, method: Method, route: &str, body: Option<&Value>) -> Result<Answered, String> {
    let url = format!("{}{route}", self.base);
    let answered = self.sent(&self.first, method.clone(), &url, body).await?;

    match &self.again {
      Some((again, retried)) if refused(answered.status) => {
        retried.say();

        self.sent(again, method, &url, body).await
      }
      _ => Ok(answered),
    }
  }

  async fn sent(
    &self,
    carried: &Carried,
    method: Method,
    url: &str,
    body: Option<&Value>,
  ) -> Result<Answered, String> {
    let mut request = self.client.request(method, url).bearer_auth(&carried.bearer);

    if let Some(key) = &carried.caller_key {
      request = request.header(CALLER_KEY, key);
    }

    if let Some(body) = body {
      let bytes = serde_json::to_vec(body).map_err(|why| why.to_string())?;

      request = request.header(CONTENT_TYPE, "application/json").body(bytes);
    }

    let answer = request.send().await.map_err(|why| format!("{url} did not answer: {why}"))?;
    let status = answer.status().as_u16();
    let bytes = answer.bytes().await.map_err(|why| format!("{url} answered unreadably: {why}"))?;

    Ok(Answered {
      status,
      body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    })
  }
}
