//! The node service's runs and file transfer, as the road to people's accounts uses them (docs/people.md).

use std::collections::BTreeMap;
use std::path::PathBuf;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::identity::{self, NODE_SERVICE};

/// How a run on a node ended, as the node service answers it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEnd {
  pub shell: String,
  pub exit_code: Option<i64>,
  #[serde(default)]
  pub stdout: String,
  #[serde(default)]
  pub stdout_cut: bool,
  #[serde(default)]
  pub stderr: String,
}

/// Why a run came to no answer, and whether its command certainly never started.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{why}")]
pub struct RunFailure {
  pub why: String,
  pub unsent: bool,
}

impl RunFailure {
  /// A failure before anything was started.
  pub fn unsent(why: String) -> Self {
    Self { why, unsent: true }
  }

  /// A failure that leaves unknown whether the command ran.
  pub fn unknown(why: String) -> Self {
    Self { why, unsent: false }
  }
}

impl From<RunFailure> for String {
  fn from(failure: RunFailure) -> Self {
    failure.why
  }
}

/// The node service's runs and file transfer, as the road uses them, each for a person's account.
#[async_trait]
pub trait NodeRuns: Send + Sync {
  /// One command run on `node` for `account`, in `shell` where one is named, its environment laid over the node's.
  async fn run(
    &self,
    node: &str,
    account: i64,
    command: &str,
    shell: Option<&str>,
    env: BTreeMap<String, String>,
  ) -> Result<RunEnd, RunFailure>;
  /// A file laid at `path` on `node`, its bytes checked against their SHA-256 there.
  async fn upload(
    &self,
    node: &str,
    account: i64,
    path: &str,
    bytes: Vec<u8>,
    checksum: &str,
  ) -> Result<(), String>;
  /// A file's bytes read back from `path` on `node`.
  async fn download(&self, node: &str, account: i64, path: &str) -> Result<Vec<u8>, String>;
}

/// The node service over HTTP, called under the unit's key where the data root holds one, and as a caller of its
/// own with the token its file holds, both read for each call.
pub struct NodeService {
  url: String,
  token_file: PathBuf,
  data_root: Option<PathBuf>,
  http: reqwest::Client,
}

impl NodeService {
  /// The node service at `url`, called with the token `token_file` holds. The road is the base
  /// transport's (bmo-app-sdk's `docs/transport.md`): the node service's socket where one answers
  /// beside the port of `url` on this machine, the address itself for a node service elsewhere.
  pub fn new(url: &str, token_file: PathBuf) -> Self {
    Self {
      url: url.trim_end_matches('/').to_owned(),
      token_file,
      data_root: None,
      http: bmo_app_transport::apply(reqwest::Client::builder(), url)
        .build()
        .expect("a client with no TLS always builds"),
    }
  }

  /// The same, calling under the unit's key the data root holds first.
  #[must_use]
  pub fn keyed(mut self, data_root: Option<PathBuf>) -> Self {
    self.data_root = data_root;
    self
  }

  fn token(&self) -> Result<String, String> {
    let token = std::fs::read_to_string(&self.token_file)
      .map_err(|why| format!("the node service's caller token does not read: {why}"))?;

    Ok(token.trim().to_owned())
  }

  // A request sent under the unit's key and, where the node service refuses it, once more under the caller token,
  // whose answer stands; under the caller token alone where no key is held.
  async fn sent(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response, RunFailure> {
    // A connection that was never made carried nothing to the node service.
    let unreached = |why: reqwest::Error| RunFailure {
      unsent: why.is_connect(),
      why: format!("the node service did not answer: {why}"),
    };
    let Some(key) = identity::key(self.data_root.as_deref()) else {
      let token = self.token().map_err(RunFailure::unsent)?;
      let answer = request.bearer_auth(token).send().await.map_err(unreached)?;

      return Self::answered(answer).await.map_err(RunFailure::unknown);
    };
    let again = self.token().ok().zip(request.try_clone());
    let mut answer = request.bearer_auth(key).send().await.map_err(unreached)?;

    if let Some((token, again)) = again
      && identity::refused(answer.status().as_u16())
    {
      NODE_SERVICE.say();
      answer = again.bearer_auth(token).send().await.map_err(unreached)?;
    }

    Self::answered(answer).await.map_err(RunFailure::unknown)
  }

  // The node service's answer read, or its error said with its status.
  async fn answered(response: reqwest::Response) -> Result<reqwest::Response, String> {
    let status = response.status();

    if status.is_success() {
      return Ok(response);
    }

    let said = response.text().await.unwrap_or_default();

    Err(format!("the node service answered {status}: {said}"))
  }
}

#[derive(Serialize)]
struct RunAsk<'a> {
  account: String,
  command: &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  shell: Option<&'a str>,
  env: BTreeMap<String, String>,
}

#[async_trait]
impl NodeRuns for NodeService {
  async fn run(
    &self,
    node: &str,
    account: i64,
    command: &str,
    shell: Option<&str>,
    env: BTreeMap<String, String>,
  ) -> Result<RunEnd, RunFailure> {
    let ask = RunAsk {
      account: account.to_string(),
      command,
      shell,
      env,
    };
    let request = self.http.post(format!("{}/nodes/{node}/runs", self.url)).json(&ask);

    self
      .sent(request)
      .await?
      .json()
      .await
      .map_err(|why| RunFailure::unknown(format!("the node service's run does not read: {why}")))
  }

  async fn upload(
    &self,
    node: &str,
    account: i64,
    path: &str,
    bytes: Vec<u8>,
    checksum: &str,
  ) -> Result<(), String> {
    let total = bytes.len().to_string();
    let account = account.to_string();
    let request = self
      .http
      .post(format!("{}/nodes/{node}/file", self.url))
      .query(&[
        ("account", account.as_str()),
        ("path", path),
        ("total", total.as_str()),
        ("checksum", checksum),
      ])
      .header("content-type", "application/octet-stream")
      .body(bytes);

    self.sent(request).await?;
    Ok(())
  }

  async fn download(&self, node: &str, account: i64, path: &str) -> Result<Vec<u8>, String> {
    let account = account.to_string();
    let request = self
      .http
      .get(format!("{}/nodes/{node}/file", self.url))
      .query(&[("account", account.as_str()), ("path", path)]);
    let bytes = self
      .sent(request)
      .await?
      .bytes()
      .await
      .map_err(|why| format!("the node service's file broke off: {why}"))?;

    Ok(bytes.to_vec())
  }
}
