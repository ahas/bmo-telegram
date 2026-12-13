//! The account service stood in for units' keys: each key one unit's, what a unit holds read off the lines given as
//! the service reads them off what was declared, and every check and declaration kept.

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Json;
use axum::routing::{post, put};
use bmo_chain::Designed;
use bmo_telegram::admission::KeyedCallers;
use bmo_telegram::relations::AccountService;
use serde_json::{Value, json};

use super::serve;

pub const RECEIVER_KEY: &str = "receiver-key";
pub const AGENCY_KEY: &str = "agency-key";
/// The key of a unit no line names.
pub const OTHER_KEY: &str = "other-key";

#[derive(Default)]
pub struct AccountStandIn {
  pub lines: Mutex<Vec<Designed>>,
  pub asked: Mutex<Vec<Value>>,
  /// The `Caller-Key` each check named, empty where it named none.
  pub presented: Mutex<Vec<String>>,
  /// The status a check that names a `Caller-Key` is refused with.
  pub refusing: Mutex<Option<u16>>,
  /// Each declaration: the `Caller-Key` it named and its body.
  pub declared: Mutex<Vec<(String, Value)>>,
}

impl AccountStandIn {
  pub fn holding(lines: Vec<Designed>) -> Arc<Self> {
    Arc::new(Self {
      lines: Mutex::new(lines),
      ..Self::default()
    })
  }

  fn verdict(&self, asked: &Value) -> Value {
    let text = |field: &str| asked[field].as_str().unwrap_or_default().to_owned();
    let unit = match text("key").as_str() {
      RECEIVER_KEY => Some("service:receiver"),
      AGENCY_KEY => Some("service:agency"),
      OTHER_KEY => Some("service:other"),
      _ => None,
    };
    let (relation, object) = (text("relation"), text("object"));
    let kind = object.rsplit_once(':').map(|(kind, _)| format!("{kind}:*")).unwrap_or_default();
    let holds = self.lines.lock().unwrap().iter().any(|line| {
      Some(line.subject.as_str()) == unit
        && (line.relation == relation || (line.relation == "editor" && relation == "viewer"))
        && (line.object == object || line.object == kind)
    });

    json!({ "caller": unit, "holds": holds })
  }

  /// The callers judged by this stand-in, served on the loopback.
  pub async fn callers(self: &Arc<Self>) -> Arc<KeyedCallers> {
    callers_at(self.address().await)
  }

  /// The stand-in served on the loopback.
  pub async fn address(self: &Arc<Self>) -> String {
    let checked = self.clone();
    let declared = self.clone();
    let router = Router::new()
      .route(
        "/callers/check",
        post(move |headers: HeaderMap, Json(asked): Json<Value>| async move {
          let own = headers.get("caller-key").and_then(|value| value.to_str().ok()).unwrap_or_default();
          let refusing = *checked.refusing.lock().unwrap();
          let refused = refusing
            .filter(|_| !own.is_empty())
            .and_then(|status| StatusCode::from_u16(status).ok());
          let verdict = checked.verdict(&asked);

          checked.presented.lock().unwrap().push(own.to_owned());
          checked.asked.lock().unwrap().push(asked);

          (refused.unwrap_or(StatusCode::OK), Json(verdict))
        }),
      )
      .route(
        "/relations/designed",
        put(move |headers: HeaderMap, Json(body): Json<Value>| async move {
          let key = headers.get("caller-key").and_then(|value| value.to_str().ok()).unwrap_or_default();

          declared.declared.lock().unwrap().push((key.to_owned(), body));

          Json(json!({}))
        }),
      );

    format!("http://127.0.0.1:{}", serve(router).await)
  }
}

/// The callers judged by the account service at `address`.
pub fn callers_at(address: String) -> Arc<KeyedCallers> {
  Arc::new(KeyedCallers::new(AccountService {
    address,
    token: Some("web-token".to_owned()),
    token_file: None,
  }))
}
