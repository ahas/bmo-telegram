//! The service started with nothing filling `agency/machines`: the bot account's conversation goes both ways, a
//! message handed to the receiver and an answer sent back into its room.

use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::Router;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Json, Response};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::support::{TOKEN as BOT_TOKEN, serve};

const ROOM: i64 = -100;
const SERVICE_TOKEN: &str = "service-token";
const PATIENCE: Duration = Duration::from_secs(20);

type Heard = UnboundedSender<(String, Value)>;

// A stand-in that reports each request by `method path` and answers what `answer` makes of it.
async fn stand_in(
  heard: Heard,
  answer: impl Fn(&str, &Value) -> Response + Clone + Send + Sync + 'static,
) -> String {
  let router = Router::new().fallback(move |request: Request| {
    let (heard, answer) = (heard.clone(), answer.clone());

    async move {
      let asked = format!("{} {}", request.method(), request.uri().path());
      let bytes = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap_or_default();
      let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
      let _ = heard.send((asked.clone(), body.clone()));

      answer(&asked, &body)
    }
  });

  format!("http://127.0.0.1:{}", serve(router).await)
}

// The Bot API: one message in the room on the first long poll, and every send taken.
async fn bot_api(heard: Heard) -> String {
  let delivered = Arc::new(AtomicBool::new(false));
  let router = Router::new().fallback(move |request: Request| {
    let (heard, delivered) = (heard.clone(), delivered.clone());

    async move {
      let method = request.uri().path().rsplit('/').next().unwrap_or_default().to_owned();
      let bytes = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap_or_default();
      let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
      let chat = json!({ "id": ROOM, "type": "supergroup", "title": "Board room" });
      let person = json!({ "id": 55, "is_bot": false, "first_name": "Someone" });

      let result = match method.as_str() {
        "getUpdates" if !delivered.swap(true, Ordering::SeqCst) => json!([{ "update_id": 1,
          "message": { "message_id": 5, "date": 1_700_000_000, "chat": chat, "from": person, "text": "ping" } }]),
        "getUpdates" => return std::future::pending::<Response>().await,
        "getMe" => json!({ "id": 7_000_000_001_i64, "is_bot": true, "first_name": "Helper", "username": "helper_bot" }),
        "getChat" => chat,
        "getChatMember" => json!({ "status": "member", "user": person }),
        "getChatAdministrators" => json!([]),
        "sendMessage" => {
          let _ = heard.send((method.clone(), body.clone()));

          json!({ "message_id": 6, "date": 1_700_000_001, "chat": chat, "text": body["text"] })
        }
        _ => json!(true),
      };

      Json(json!({ "ok": true, "result": result })).into_response()
    }
  });

  format!("http://127.0.0.1:{}", serve(router).await)
}

// The first request heard that `wanted` takes.
async fn until(
  heard: &mut UnboundedReceiver<(String, Value)>,
  wanted: impl Fn(&str, &Value) -> bool,
) -> Value {
  tokio::time::timeout(PATIENCE, async {
    loop {
      let (asked, body) = heard.recv().await.expect("the stand-ins serve");

      if wanted(&asked, &body) {
        return body;
      }
    }
  })
  .await
  .expect("the request came")
}

#[tokio::test]
async fn with_no_machines_the_service_starts_and_the_bot_hears_and_answers() {
  let (heard_account, mut asked_of_account) = unbounded_channel();
  let (heard_receiver, mut handed) = unbounded_channel();
  let (heard_bot, mut sent) = unbounded_channel();
  let account = stand_in(heard_account, |asked, _| match asked {
    "GET /attachments" => Json(json!({ "attachments": [] })).into_response(),
    _ => Json(json!({})).into_response(),
  })
  .await;
  let receiver = stand_in(heard_receiver, |asked, body| {
    let room =
      json!({ "id": ROOM, "listened": true, "read": false, "oldestMessageId": null, "oldestSentAt": null });

    match asked.split_once(' ').unwrap_or_default() {
      ("GET", "/accounts") => Json(json!({ "items": [], "more": false })).into_response(),
      ("GET", "/rooms") => Json(json!({ "items": [room], "more": false })).into_response(),
      ("GET", path) if path == format!("/rooms/{ROOM}") => Json(room).into_response(),
      (method, _) if method == Method::PUT.as_str() => {
        (StatusCode::CREATED, Json(body.clone())).into_response()
      }
      _ => Json(json!({})).into_response(),
    }
  })
  .await;
  let api = bot_api(heard_bot).await;

  let home = tempfile::tempdir().unwrap();
  let data_root = home.path().join("data");
  std::fs::create_dir_all(data_root.join("env/identity")).unwrap();
  std::fs::write(data_root.join("env/identity/telegram.token"), "unit-key\n").unwrap();
  let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();

  let mut service = Command::new(env!("CARGO_BIN_EXE_bmo-telegram"))
    .arg("serve")
    .env_clear()
    .env("HOME", home.path())
    .env("BMO_DATA_DIR", &data_root)
    .env("WEB_ADDRESS", &account)
    .env("WEB_TOKEN", "account-token")
    .env("BMO_BOT_TOKEN", BOT_TOKEN)
    .env("BMO_TELEGRAM_API", &api)
    .env("BMO_TELEGRAM_PORT", port.to_string())
    .env("BMO_TELEGRAM_TOKEN", SERVICE_TOKEN)
    .env("BMO_TELEGRAM_RECEIVER_URL", &receiver)
    .env("BMO_TELEGRAM_RECEIVER_TOKEN", "receiver-token")
    .env("BMO_TELEGRAM_DATA", home.path().join("telegram"))
    .stdout(Stdio::piped())
    .kill_on_drop(true)
    .spawn()
    .expect("the service runs");
  let mut lines = BufReader::new(service.stdout.take().expect("piped")).lines();
  let serving = tokio::time::timeout(PATIENCE, async {
    while let Some(line) = lines.next_line().await.expect("a line") {
      if line.contains("serving on") {
        return true;
      }
    }
    false
  });
  assert!(serving.await.expect("the service says it serves"), "the service ended before it served");

  until(&mut asked_of_account, |asked, _| asked == "GET /attachments").await;
  until(&mut handed, |asked, body| {
    asked.starts_with("PUT ") && body.to_string().contains("ping")
  })
  .await;

  let answer = reqwest::Client::new()
    .post(format!("http://127.0.0.1:{port}/sends"))
    .bearer_auth(SERVICE_TOKEN)
    .json(&json!({ "roomId": ROOM, "kind": "text", "fields": { "text": "pong" } }))
    .send()
    .await
    .expect("the service answers");

  assert_eq!(answer.status(), StatusCode::CREATED);
  let out = until(&mut sent, |_, _| true).await;
  assert_eq!((&out["chat_id"], out["text"].as_str()), (&json!(ROOM), Some("pong")), "{out}");
}
