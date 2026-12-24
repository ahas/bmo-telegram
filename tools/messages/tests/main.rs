//! The messages tool: read for the account the receiver names for a turn of one person's own words alone, the
//! provider's token and port and the receiver's road read from the data root's env file, a read answered newest first with a picture's placeholder, an unresolved chat refused, and a name
//! answered as the candidates to pick among.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::Query;
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::response::IntoResponse;
use axum::routing::get;
use messages_tool::{ENTRY, NOT_PERSONAL, PROTOCOL, Service, Session, acting_account, answer};
use receiver_client::ActingAccount;
use serde_json::{Value, json};
use tempfile::tempdir;

const TOKEN: &str = "provider-token";
const RECEIVER_TOKEN: &str = "receiver-token";

async fn serve(router: Router) -> u16 {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a loopback port");
  let port = listener.local_addr().expect("a bound address").port();

  tokio::spawn(async move { axum::serve(listener, router).await.expect("the stand-in serves") });

  port
}

// A provider that keeps what it was asked, answers a resolved chat's lines newest first, a name's candidates,
// and refuses one chat by the reason the reader gives; beside it, the receiver's acting-account route, which
// answers the agent `own` as account 7 on a turn of that person's own words and the agent `mixed` on a turn that
// is not.
fn provider(asked: Arc<std::sync::Mutex<Vec<(String, String, String)>>>) -> Router {
  Router::new()
    .route(
      "/messages",
      get(move |headers: axum::http::HeaderMap, Query(query): Query<HashMap<String, String>>| {
        let asked = asked.clone();

        async move {
          let bearer = headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok()).unwrap_or_default();
          let named = |key: &str| query.get(key).cloned().unwrap_or_default();

          asked.lock().unwrap().push((bearer.to_owned(), named("accountId"), named("chat")));

          match query.get("chat").map(String::as_str) {
            Some("-9") => (
              StatusCode::NOT_FOUND,
              axum::Json(json!({ "code": "not-found", "error": "room -9 is not one account 7 may read" })),
            )
              .into_response(),
            Some("Named") => axum::Json(json!({ "candidates": [
              { "chatId": 55, "name": "Someone", "kind": "room" }
            ] }))
            .into_response(),
            _ => axum::Json(json!({ "messages": [
              { "messageId": 2, "senderId": 55, "senderName": "Someone", "sentAt": 2_000, "text": "newer" },
              { "messageId": 1, "senderId": null, "senderName": "unknown", "sentAt": 1_000, "text": "[Photo]" }
            ] }))
            .into_response(),
          }
        }
      }),
    )
    .route(
      "/acting-account",
      get(|headers: axum::http::HeaderMap, Query(query): Query<HashMap<String, String>>| async move {
        let bearer = headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok()).unwrap_or_default();

        if bearer != format!("Bearer {RECEIVER_TOKEN}") {
          return (StatusCode::UNAUTHORIZED, axum::Json(json!({ "error": "wrong token" }))).into_response();
        }

        let personal = query.get("supervisor").map(String::as_str) == Some("own");

        let acting = ActingAccount {
          supervisor: query.get("supervisor").cloned(),
          account: 7,
          administrator: false,
          personal_round: Some(personal),
          folders: None,
        };

        axum::Json(acting).into_response()
      }),
    )
}

fn data_root(port: u16) -> tempfile::TempDir {
  let root = tempdir().expect("a temporary folder");

  std::fs::create_dir_all(root.path().join("env")).expect("the env folder is made");
  std::fs::write(
    root.path().join("env/telegram.env"),
    format!(
      "BMO_TELEGRAM_TOKEN={TOKEN}\nBMO_TELEGRAM_PORT={port}\n\
       BMO_TELEGRAM_RECEIVER_URL=http://127.0.0.1:{port}/chat\nBMO_TELEGRAM_RECEIVER_TOKEN={RECEIVER_TOKEN}\n"
    ),
  )
  .expect("the env file is written");

  root
}

fn handed(root: &Path, chat: &str, agent: &str) -> Value {
  json!({
    "protocol": PROTOCOL,
    "kind": "call",
    "entry": ENTRY,
    "arguments": { "chat": chat, "max": 5 },
    "session": {
      "variables": { "BMO_DATA_DIR": root.to_string_lossy(), "BMO_RUN_AGENT": agent }
    }
  })
}

fn said(answer: &Value) -> &str {
  answer["content"][0]["text"].as_str().unwrap_or_default()
}

fn acting(account: i64, personal_round: Option<bool>) -> ActingAccount {
  ActingAccount {
    supervisor: Some("own".to_owned()),
    account,
    administrator: false,
    personal_round,
    folders: None,
  }
}

#[test]
fn only_a_turn_of_one_persons_own_words_names_an_account() {
  assert_eq!(acting_account(&acting(7, Some(true))), Ok(7));
  assert_eq!(acting_account(&acting(7, Some(false))), Err(NOT_PERSONAL.to_owned()));
  assert_eq!(acting_account(&acting(7, None)), Err(NOT_PERSONAL.to_owned()));
}

#[test]
fn a_resident_programs_run_names_the_turns_agent() {
  let place = tempdir().expect("a place");

  std::fs::write(
    place.path().join("run.json"),
    json!({ "person": false, "env": { "BMO_RUN_AGENT": "runner" } }).to_string(),
  )
  .expect("the run is written");

  let record = json!({
    "holderName": "holder",
    "variables": { "BMO_RUN_AGENT": "recorded" },
    "labels": { "place": place.path().to_string_lossy() }
  });
  let from_place = Session::of(&record);

  assert_eq!(from_place.agent().as_deref(), Some("runner"));

  std::fs::write(
    place.path().join("run.json"),
    json!({ "person": true, "env": { "BMO_RUN_AGENT": "runner" } }).to_string(),
  )
  .expect("the run is written");

  assert_eq!(
    from_place.agent().as_deref(),
    Some("recorded"),
    "a person's turn reads no run variables"
  );

  let held = json!({ "holderName": "holder", "variables": {} });

  assert_eq!(Session::of(&held).agent().as_deref(), Some("holder"));
}

#[test]
fn the_provider_is_read_from_the_env_file_under_the_data_root() {
  let root = data_root(3_220);
  let service = Service::of(root.path()).expect("the env file names the provider");

  assert_eq!((service.port, service.token.as_str()), (3_220, TOKEN));
  assert_eq!(service.receiver_token, RECEIVER_TOKEN);
}

#[tokio::test]
async fn one_chats_recent_messages_are_read_newest_first_with_a_pictures_placeholder() {
  let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
  let port = serve(provider(asked.clone())).await;
  let root = data_root(port);
  let answer = answer(&handed(root.path(), "55", "own")).await.expect("the call answers");

  assert_eq!(answer["isError"], false);

  let text = said(&answer);

  assert!(text.starts_with("2 messages, newest first:"), "{text}");
  assert!(text.contains("2000 Someone (55): newer"), "{text}");
  assert!(text.contains("1000 unknown: [Photo]"), "{text}");
  assert_eq!(
    asked.lock().unwrap().as_slice(),
    [("Bearer provider-token".to_owned(), "7".to_owned(), "55".to_owned())],
    "the read names the turn's own account"
  );
}

#[tokio::test]
async fn a_chat_the_person_may_not_read_is_refused_with_the_reason() {
  let port = serve(provider(Arc::new(std::sync::Mutex::new(Vec::new())))).await;
  let root = data_root(port);
  let answer = answer(&handed(root.path(), "-9", "own")).await.expect("the call answers");

  assert_eq!(answer["isError"], true);
  assert!(said(&answer).contains("not one account 7 may read"), "{}", said(&answer));
}

#[tokio::test]
async fn a_name_answers_the_candidates_to_pick_among() {
  let port = serve(provider(Arc::new(std::sync::Mutex::new(Vec::new())))).await;
  let root = data_root(port);
  let answer = answer(&handed(root.path(), "Named", "own")).await.expect("the call answers");

  assert_eq!(answer["isError"], false);
  assert!(said(&answer).contains("55 Someone (room)"), "{}", said(&answer));
}

#[tokio::test]
async fn a_turn_that_is_not_one_persons_own_asks_no_provider() {
  let asked = Arc::new(std::sync::Mutex::new(Vec::new()));
  let port = serve(provider(asked.clone())).await;
  let root = data_root(port);
  let answer = answer(&handed(root.path(), "55", "mixed")).await.expect("the call answers");

  assert_eq!(answer["isError"], true);
  assert_eq!(said(&answer), NOT_PERSONAL);
  assert!(asked.lock().unwrap().is_empty(), "the provider was asked nothing");
}

// An answer of the receiver the type cannot read ends in an error, and the provider is asked nothing.
#[tokio::test]
async fn an_acting_answer_the_receiver_type_does_not_read_asks_no_provider() {
  let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
  let kept = asked.clone();
  let router = Router::new()
    .route(
      "/acting-account",
      get(|| async { axum::Json(json!({ "account": 7, "personalTurn": true })).into_response() }),
    )
    .route(
      "/messages",
      get(move || {
        let kept = kept.clone();

        async move {
          kept.lock().unwrap().push("asked".to_owned());
          axum::Json(json!({ "messages": [] }))
        }
      }),
    );
  let port = serve(router).await;
  let root = data_root(port);
  let answer = answer(&handed(root.path(), "55", "own")).await.expect("the call answers");

  assert_eq!(answer["isError"], true);
  assert_ne!(said(&answer), NOT_PERSONAL);
  assert!(said(&answer).contains("does not read"), "{}", said(&answer));
  assert!(asked.lock().unwrap().is_empty(), "the provider was asked nothing");
}

#[tokio::test]
async fn the_receiver_is_asked_of_the_room_the_call_comes_from() {
  let heard = Arc::new(std::sync::Mutex::new(None::<String>));
  let kept = heard.clone();
  let router = Router::new().route(
    "/acting-account",
    get(move |Query(query): Query<HashMap<String, String>>| {
      let kept = kept.clone();

      async move {
        *kept.lock().unwrap() = query.get("room").cloned();
        axum::Json(acting(7, Some(false)))
      }
    }),
  );
  let port = serve(router).await;
  let root = data_root(port);
  let place = tempdir().expect("a place");

  std::fs::write(
    place.path().join("run.json"),
    json!({ "person": false, "env": { "BMO_RUN_AGENT": "own", "BMO_RUN_CHAT": "-910" } }).to_string(),
  )
  .expect("the run is written");

  let mut handed = handed(root.path(), "55", "own");

  handed["session"]["variables"]["BMO_RUN_CHAT"] = json!("-4");
  handed["session"]["labels"] = json!({ "place": place.path().to_string_lossy() });

  answer(&handed).await.expect("the call answers");

  assert_eq!(heard.lock().unwrap().as_deref(), Some("-910"));
}

// The answer of a route that is not the shape the tool reads is a refusal, never a panic.
#[tokio::test]
async fn an_answer_the_tool_does_not_read_is_refused() {
  let router =
    Router::new().route("/messages", get(|| async { (StatusCode::OK, "not json").into_response() }));
  let port = serve(router).await;
  let root = data_root(port);
  let answer = answer(&handed(root.path(), "55", "own")).await.expect("the call answers");

  assert_eq!(answer["isError"], true);
}

/// The receiver and the provider are each asked under agency's key first and, where one refuses it 401 or 403, once
/// more under its own token; another answer stands.
#[tokio::test]
async fn both_are_asked_under_agencys_key_first() {
  let key = "Bearer agency-key".to_owned();
  let token = format!("Bearer {TOKEN}");
  let receiver = format!("Bearer {RECEIVER_TOKEN}");

  for (status, answered, expected) in [
    (StatusCode::OK, true, vec![key.clone(), key.clone()]),
    (
      StatusCode::UNAUTHORIZED,
      true,
      vec![key.clone(), receiver.clone(), key.clone(), token.clone()],
    ),
    (
      StatusCode::FORBIDDEN,
      true,
      vec![key.clone(), receiver.clone(), key.clone(), token.clone()],
    ),
    (StatusCode::SERVICE_UNAVAILABLE, false, vec![key.clone()]),
  ] {
    let heard = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let kept = heard.clone();
    let router = Router::new().fallback(move |headers: axum::http::HeaderMap| {
      let kept = kept.clone();

      async move {
        let bearer = headers.get(AUTHORIZATION).and_then(|value| value.to_str().ok()).unwrap_or_default();
        let answered = if bearer == "Bearer agency-key" { status } else { StatusCode::OK };

        kept.lock().unwrap().push(bearer.to_owned());
        (
          answered,
          axum::Json(
            json!({ "account": 7, "administrator": false, "personalRound": true, "messages": [] }),
          ),
        )
      }
    });
    let port = serve(router).await;
    let root = data_root(port);

    std::fs::create_dir_all(root.path().join("env/identity")).expect("the key folder is made");
    std::fs::write(root.path().join("env/identity/agency.token"), "agency-key\n")
      .expect("the key is written");

    let answer = answer(&handed(root.path(), "55", "own")).await.expect("the call answers");

    assert_eq!(answer["isError"], !answered, "{status} {}", said(&answer));
    assert_eq!(*heard.lock().unwrap(), expected, "{status}");
  }
}
