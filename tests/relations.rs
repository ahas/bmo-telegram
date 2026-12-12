//! The account service called for a relation under its token, naming the unit's key beside it where one is held
//! (docs/boundary-api.md, 「Calls made on the account service」).

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Json};
use bmo_telegram::relations::{AccountService, Relations, ServiceRelations, Tuple, VIEWER};
use serde_json::json;

use crate::support::serve;

// Each call's bearer and `Caller-Key`.
type Heard = Arc<Mutex<Vec<(String, Option<String>)>>>;

// An account service that answers a call naming a caller's key with `status` and one naming none with success.
async fn account_service(status: StatusCode) -> (AccountService, Heard) {
  let heard: Heard = Arc::default();
  let kept = heard.clone();
  let router = Router::new().fallback(move |headers: HeaderMap| {
    let kept = kept.clone();

    async move {
      let read = |name: &str| headers.get(name).and_then(|value| value.to_str().ok()).map(str::to_owned);
      let key = read("caller-key");
      let status = if key.is_some() { status } else { StatusCode::OK };

      kept.lock().unwrap().push((read("authorization").unwrap_or_default(), key));

      (status, Json(json!({ "allowed": true }))).into_response()
    }
  });
  let service = AccountService {
    address: format!("http://127.0.0.1:{}", serve(router).await),
    token: Some("web-token".to_owned()),
    token_file: None,
  };

  (service, heard)
}

fn data_root() -> tempfile::TempDir {
  let root = tempfile::tempdir().unwrap();

  std::fs::create_dir_all(root.path().join("env/identity")).unwrap();
  std::fs::write(root.path().join("env/identity/telegram.token"), "unit-key\n").unwrap();
  root
}

#[tokio::test]
async fn a_relation_is_asked_naming_the_key_and_once_more_without_it_where_refused() {
  let root = data_root();
  let tuple = Tuple::of(31, VIEWER, "telegram/room:-100");
  let token = "Bearer web-token".to_owned();
  let keyed = (token.clone(), Some("unit-key".to_owned()));
  let bare = (token, None);

  for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
    let (service, heard) = account_service(status).await;
    let relations = ServiceRelations::new(service).keyed(Some(root.path().to_owned()));

    assert_eq!(relations.check(&tuple).await, Ok(true), "{status}");
    assert_eq!(relations.write(&tuple).await, Ok(()), "{status}");
    assert_eq!(
      *heard.lock().unwrap(),
      [keyed.clone(), bare.clone(), keyed.clone(), bare.clone()],
      "{status}"
    );
  }

  for status in [StatusCode::OK, StatusCode::INTERNAL_SERVER_ERROR] {
    let (service, heard) = account_service(status).await;
    let relations = ServiceRelations::new(service).keyed(Some(root.path().to_owned()));
    let answered = relations.check(&tuple).await;

    assert_eq!(answered.is_ok(), status == StatusCode::OK, "{answered:?}");
    assert_eq!(*heard.lock().unwrap(), std::slice::from_ref(&keyed), "{status}");
  }

  let (service, heard) = account_service(StatusCode::FORBIDDEN).await;
  let empty = tempfile::tempdir().unwrap();

  ServiceRelations::new(service)
    .keyed(Some(empty.path().to_owned()))
    .check(&tuple)
    .await
    .unwrap();
  assert_eq!(*heard.lock().unwrap(), [bare], "with no key the call is as it was");
}
