//! The receiver called under the unit's key and, where it refuses the key, once more under its token
//! (docs/boundary-api.md, 「Calls made on the receiver」).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::response::{IntoResponse, Json};
use bmo_chat::{
  ChatCapability, ChatDialect, ChatFailure, ChatNumbering, ChatProvider, ChatReadMode, ChatReceiver,
  ChatReceiverLink, ChatSendRequest, ChatSendResult, FileBody, HandedMessage, MessageFile, PlainDialect,
  ProviderRoom,
};
use bmo_telegram::receiver_link::ReceiverLinks;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::support::serve;

const KEY: &str = "Bearer unit-key";
const TOKEN: &str = "Bearer receiver-token";

// Each call the receiver was made: its path, its bearer and its body as text.
type Heard = Arc<Mutex<Vec<(String, String, String)>>>;

// A receiver that answers a call under the key with `status` and one under its token with success.
async fn receiver(status: StatusCode) -> (String, Heard) {
  let heard: Heard = Arc::default();
  let kept = heard.clone();
  let router = Router::new().fallback(move |request: Request| {
    let kept = kept.clone();

    async move {
      let path = request.uri().path().to_owned();
      let bearer = request.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok());
      let bearer = bearer.unwrap_or_default().to_owned();
      let body = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap_or_default();

      kept
        .lock()
        .unwrap()
        .push((path, bearer.clone(), String::from_utf8_lossy(&body).into_owned()));

      let status = if bearer == KEY { status } else { StatusCode::OK };

      (status, Json(json!({}))).into_response()
    }
  });

  (format!("http://127.0.0.1:{}", serve(router).await), heard)
}

// A provider declaring typing, presence and read counts, so the link sends each of them.
struct Hearing;

#[async_trait]
impl ChatProvider for Hearing {
  fn key(&self) -> &str {
    "telegram"
  }

  fn label(&self) -> &str {
    "Telegram"
  }

  fn version(&self) -> &str {
    "0.0.0"
  }

  fn configured(&self) -> Option<String> {
    None
  }

  async fn start(&self, _receiver: Arc<dyn ChatReceiver>) -> Result<(), ChatFailure> {
    Ok(())
  }

  async fn stop(&self) {}

  fn modes(&self) -> Vec<ChatReadMode> {
    vec![]
  }

  fn can(&self) -> BTreeSet<ChatCapability> {
    [ChatCapability::PeopleTyping, ChatCapability::Presence, ChatCapability::ReadCounts].into()
  }

  fn dialect(&self) -> &dyn ChatDialect {
    &PlainDialect
  }

  fn numbering(&self) -> ChatNumbering {
    unimplemented!("no call of the link reads it")
  }

  async fn room(&self, _room_id: i64) -> Result<Option<ProviderRoom>, ChatFailure> {
    Ok(None)
  }

  async fn private_room(&self, _person: i64) -> Result<Option<i64>, ChatFailure> {
    Ok(None)
  }

  async fn send(&self, _request: ChatSendRequest) -> Result<ChatSendResult, ChatFailure> {
    Err("nothing is sent".into())
  }
}

fn link(base: &str, token: &str, provider: &Arc<Hearing>) -> ChatReceiverLink {
  ChatReceiverLink::new(base, token).declared_by(provider)
}

fn of<T: DeserializeOwned>(value: Value) -> T {
  serde_json::from_value(value).expect("the body reads")
}

fn message(files: Vec<MessageFile>) -> HandedMessage {
  let mut message: HandedMessage = of(json!({
    "origin": "live", "senderId": 1, "senderName": "Someone", "sentAt": 1, "text": "words",
    "replyToMessageId": null, "via": "telegram", "album": null, "mode": "bot-account"
  }));

  message.files = files;
  message
}

/// Every call the receiver refuses under the key, with 401 as with 403, goes once more under its token, a file the
/// message keeps on disk with it.
#[tokio::test]
async fn every_call_refused_under_the_key_goes_once_more_under_the_token() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("words.txt");

  std::fs::write(&file, "the bytes of the file").unwrap();

  for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
    let (base, heard) = receiver(status).await;
    let provider = Arc::new(Hearing);
    let links = ReceiverLinks::new(
      link(&base, "unit-key", &provider),
      Some(link(&base, "receiver-token", &provider)),
    );
    let held = MessageFile {
      id: "1".to_owned(),
      name: "words.txt".to_owned(),
      mime: "text/plain".to_owned(),
      bytes: FileBody::stored(&file),
      kind: None,
    };
    let room = || of(json!({ "via": "telegram" }));

    // What each call comes to is the receiver's own; the calls made are what is judged.
    let _ = links.hand_over(1, 2, message(vec![held])).await;
    let _ = links.hand_over_through(1, 2, 3, message(vec![])).await;
    let _ = links.gathered(1, 2, of(json!({ "files": [] }))).await;
    let _ = links
      .avatars_changed(of(json!({ "via": "telegram", "roomIds": [1], "personIds": [] })))
      .await;
    let _ = links
      .reactions_changed(of(json!({ "via": "telegram", "roomId": 1, "messageId": 2, "reactions": [] })))
      .await;
    let _ = links.deleted(of(json!({ "via": "telegram", "roomId": 1, "messageIds": [2] }))).await;
    let _ = links.room_moved(of(json!({ "via": "telegram", "fromRoomId": 1, "toRoomId": 2 }))).await;
    let _ = links
      .typing_marked(of(
        json!({ "via": "telegram", "roomId": 1, "personId": 2, "on": true, "lastsMs": null }),
      ))
      .await;
    let _ = links.presence_changed(of(json!({ "via": "telegram", "people": [] }))).await;
    let _ = links.reads_changed(of(json!({ "via": "telegram", "roomId": 1, "reads": [] }))).await;
    let _ = links.room(1, room()).await;
    let _ = links.rooms(of(json!({ "via": "telegram" }))).await;
    let _ = links.accounts(of(json!({ "via": "telegram" }))).await;
    let _ = links.account(3, of(json!({ "via": "telegram" }))).await;
    let _ = links.own_node(3, of(json!({ "via": "telegram" }))).await;

    let heard = heard.lock().unwrap();

    assert_eq!(heard.len(), 30, "{status}: fifteen calls, each made twice");

    for pair in heard.chunks(2) {
      assert_eq!((pair[0].1.as_str(), pair[1].1.as_str()), (KEY, TOKEN), "{status} {}", pair[0].0);
      assert_eq!(pair[0].0, pair[1].0, "{status}: the same call");
    }

    assert!(heard[1].2.contains("the bytes of the file"), "{status}: {}", heard[1].2);
  }
}

#[tokio::test]
async fn a_call_answered_otherwise_is_not_made_again() {
  let room = || of(json!({ "via": "telegram" }));

  for status in [StatusCode::OK, StatusCode::NOT_FOUND, StatusCode::INTERNAL_SERVER_ERROR] {
    let (base, heard) = receiver(status).await;
    let provider = Arc::new(Hearing);
    let links = ReceiverLinks::new(
      link(&base, "unit-key", &provider),
      Some(link(&base, "receiver-token", &provider)),
    );
    let _ = links.room(1, room()).await;

    assert_eq!(heard.lock().unwrap().len(), 1, "{status}");
  }

  let (base, heard) = receiver(StatusCode::FORBIDDEN).await;
  let links = ReceiverLinks::new(link(&base, "unit-key", &Arc::new(Hearing)), None);
  let _ = links.room(1, room()).await;

  assert_eq!(heard.lock().unwrap().len(), 1, "with no second link a refusal stands");
}
