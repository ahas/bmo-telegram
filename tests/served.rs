//! The service as one router (docs/boundary-api.md): bmo-chat's provider routes and the repository's own, served
//! together and asked over HTTP as the receiving side asks them, a person's account read on a stand-in node.

use crate::support;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post};
use bmo_chat::{ChatAvatarKind, ChatProvider, ChatReceiver, ChatReceiverLink};
use bmo_telegram::accounts::Accounts;
use bmo_telegram::admission::{Denial, KeyedCallers, PROVIDER, designed};
use bmo_telegram::file_ids::FileIds;
use bmo_telegram::kept_avatars::KeptAvatars;
use bmo_telegram::person_rooms::{FIRST_ROOM, PersonRooms};
use bmo_telegram::policy::POLICY;
use bmo_telegram::provider::TelegramProvider;
use bmo_telegram::relations::{AccountService, OWNER as OWNER_RELATION, Tuple, VIEWER, room_object};
use bmo_telegram::routes::service;
use bmo_telegram::seam::{Seam, Standing};
use bmo_telegram::seen::Seen;
use bmo_telegram::send::Sending;
use bmo_telegram::telegram::Telegram;
use bmo_telegram::wire::Wire;
use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};

use telegram_dialect::WRITING;

use support::TOKEN as BOT_TOKEN;
use support::account::{AGENCY_KEY, AccountStandIn, OTHER_KEY, RECEIVER_KEY, callers_at};
use support::node::{NODE, StandInNode, accounts, connected};
use support::relations::{KeptRelations, Silent};
use support::serve;

const TOKEN: &str = "served-token";
const RECEIVER_TOKEN: &str = "receiver-token";
const ROOM: i64 = -100;
const PERSON: i64 = 55;
// A contact of the account the account has no chat with yet, and the bot neither.
const CONTACT: i64 = 66;
// The group a start makes.
const MADE_GROUP: i64 = -4_000_001;
const OTHER_ROOM: i64 = -200;
// The person whose account is read, a group of theirs the bot is not in, added, so the receiver reads it through the
// account, and a one-to-one of theirs, added too, and the band rooms their one-to-ones stand in.
const ACCOUNT: i64 = 31;
const ADDED_ROOM: i64 = -250;
const ADDED_PERSON: i64 = 77;
const ADDED_BAND: i64 = FIRST_ROOM;
const PERSON_BAND: i64 = FIRST_ROOM - 1;
// A room nobody lists and the bot is not in.
const UNKNOWN_ROOM: i64 = -300;
// A chat number the stand-in reader's account cannot resolve.
const UNREADABLE_CHAT: i64 = 999;
// A room the bot is in that the account does not list, seen by the provider.
const BOT_ROOM: i64 = -400;
// A room the provider has seen that the bot is no longer in and the account does not list.
const LEFT_ROOM: i64 = -500;
const OWNER: i64 = 42;
// A person who spoke in `ROOM` and is still in it, whom the account does not list.
const LATE: i64 = 88;
// People the account has a one-to-one with and the bot has no chat with, more than one page of rooms
// and more than one round of asking Telegram.
const STRANGERS: std::ops::Range<i64> = 1_000..1_020;
const BOT: i64 = 7_000_000_001_i64;
const SENT_AT: i64 = 1_700_000_000_000;

// The Bot API: who the bot is, the rooms it is in and what it calls them, and no updates at all. The bot is a
// member of `ROOM` and `BOT_ROOM` and of no other room, and Telegram answers `getChat` for every person, as it
// does for anyone the bot has met in a group, whether or not they ever wrote to the bot.
async fn bot_api() -> String {
  let router = Router::new().fallback(move |request: Request| {
    async move {
      let path = request.uri().path().to_owned();
      let method = path.rsplit('/').next().unwrap_or_default().to_owned();
      let asked = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap_or_default();
      let asked: Value = serde_json::from_slice(&asked).unwrap_or(Value::Null);
      let chat = asked["chat_id"].as_i64();
      let not_found = json!({ "ok": false, "error_code": 400, "description": "Bad Request: chat not found" });

      if method == "getUpdates" {
        return std::future::pending::<Response>().await;
      }

      let answer = match method.as_str() {
        "getMe" => json!({ "ok": true, "result": { "id": BOT, "is_bot": true, "first_name": "Helper", "username": "helper_bot" } }),
        "getChat" if chat.is_some_and(|chat| chat > 0 && chat != OWNER) => {
          json!({ "ok": true, "result": { "id": chat, "type": "private", "first_name": "Person" } })
        }
        "getChat" => json!({ "ok": true, "result": { "title": "Board room" } }),
        "getChatMember" if asked["user_id"] == json!(BOT) && matches!(chat, Some(ROOM | BOT_ROOM)) => {
          json!({ "ok": true, "result": { "status": "member", "user": { "id": BOT } } })
        }
        "getChatAdministrators" if chat == Some(ROOM) => {
          json!({ "ok": true, "result": [{ "status": "creator", "user": { "id": OWNER, "first_name": "Owner" } }] })
        }
        "getChatAdministrators" if chat == Some(BOT_ROOM) => json!({ "ok": true, "result": [] }),
        "getChatMember" if asked["user_id"] == json!(PERSON) && matches!(chat, Some(ROOM | BOT_ROOM)) => {
          json!({ "ok": true, "result": { "status": "member", "user": { "id": PERSON, "first_name": "Someone" } } })
        }
        "getChatMember" if asked["user_id"] == json!(LATE) && chat == Some(ROOM) => {
          json!({ "ok": true, "result": { "status": "member", "user": { "id": LATE, "first_name": "Late" } } })
        }
        "getChatMember" if asked["user_id"] == json!(CONTACT) && chat == Some(ROOM) => {
          json!({ "ok": true, "result": { "status": "left", "user": { "id": CONTACT, "first_name": "Gone" } } })
        }
        "getChatMember" if chat == Some(LEFT_ROOM) => {
          json!({ "ok": true, "result": { "status": "left", "user": { "id": BOT } } })
        }
        "getChatMember" => not_found,
        _ => json!({ "ok": true, "result": true }),
      };

      Json(answer).into_response()
    }
  });

  format!("http://127.0.0.1:{}", serve(router).await)
}

// The person's account as the receiving side lists it: read on the node, its added rooms read through it.
fn listed_account() -> bmo_chat::ReceiverAccount {
  let room = |id: i64, read: bool| bmo_chat::ReceiverRoom {
    id,
    listened: true,
    read,
    oldest_message_id: None,
    oldest_sent_at: None,
  };

  bmo_chat::ReceiverAccount {
    account_id: ACCOUNT,
    mode: bmo_chat::ChatAccountWay::Node,
    handle: None,
    node: Some(NODE.to_owned()),
    rooms: vec![room(ADDED_ROOM, true), room(ADDED_BAND, true), room(ROOM, false)],
  }
}

// The receiving side: every hand-over and every call kept; a hand-over answered as held.
#[derive(Default)]
struct Kept {
  handed: Mutex<Vec<(String, Value)>>,
  // Told each time a call is kept, so a test waits on it rather than on the clock.
  came: tokio::sync::Notify,
}

async fn receiver_served(kept: Arc<Kept>) -> String {
  let router = Router::new().fallback(move |request: Request| {
    let kept = kept.clone();

    async move {
      let method = request.method().clone();
      let path = request.uri().path().to_owned();
      let bytes = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap_or_default();
      let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

      kept.handed.lock().unwrap().push((path.clone(), body.clone()));
      kept.came.notify_one();

      if method == axum::http::Method::GET && path == "/accounts" {
        return Json(json!({ "items": [listed_account()], "more": false })).into_response();
      }

      let added = [ADDED_ROOM, ADDED_BAND].iter().find(|room| path == format!("/rooms/{room}"));

      if let (true, Some(room)) = (method == axum::http::Method::GET, added) {
        return Json(json!({ "id": room, "listened": true, "read": true, "oldestMessageId": null,
          "oldestSentAt": null }))
        .into_response();
      }

      if method == axum::http::Method::PUT {
        (StatusCode::CREATED, Json(body)).into_response()
      } else {
        Json(json!({})).into_response()
      }
    }
  });

  format!("http://127.0.0.1:{}", serve(router).await)
}

// A resident with its account connected, that answers each route as a resident does and keeps the sends.
fn fake_reader(asked: Arc<Mutex<Vec<Value>>>) -> Router {
  let keep = move |body: Value| asked.lock().unwrap().push(body);
  let say = keep.clone();
  let history = keep.clone();

  Router::new()
    .route(
      "/reader/dialogs",
      get(|| async {
        let strangers = STRANGERS.map(|chat_id| json!({ "chatId": chat_id, "title": format!("Person {chat_id}") }));
        let rooms = [
          json!({ "chatId": PERSON, "title": "Someone" }),
          json!({ "chatId": ROOM, "title": "Board" }),
          json!({ "chatId": BOT, "title": "Helper" }),
          json!({ "chatId": OTHER_ROOM, "title": null }),
        ];

        Json(json!({ "rooms": rooms.into_iter().chain(strangers).collect::<Vec<_>>() }))
      }),
    )
    .route(
      "/reader/contacts",
      get(|| async {
        Json(json!({ "contacts": [
          { "id": PERSON, "name": "Someone", "bot": false, "chatId": PERSON },
          { "id": CONTACT, "name": "A contact", "bot": false, "chatId": null },
          { "id": BOT, "name": "Helper", "bot": true, "chatId": BOT }
        ] }))
      }),
    )
    .route(
      "/reader/messages",
      get(
        |axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>| async move {
          match query.get("chat").and_then(|chat| chat.parse::<i64>().ok()) {
            Some(chat) if chat == UNREADABLE_CHAT => (
              StatusCode::NOT_FOUND,
              Json(json!({ "code": "not-found", "error": format!("the account cannot resolve chat {chat}") })),
            )
              .into_response(),
            Some(ROOM) => Json(json!({ "messages": [
              { "messageId": 5, "senderId": LATE, "senderName": "Late", "sentAt": SENT_AT, "text": "hello" }
            ] }))
            .into_response(),
            Some(_) => Json(json!({ "messages": [
              { "messageId": 3, "senderId": PERSON, "senderName": "Someone", "sentAt": SENT_AT + 2_000, "text": "the newest" },
              { "messageId": 2, "senderId": PERSON, "senderName": "Someone", "sentAt": SENT_AT + 1_000, "text": "[Photo]" },
              { "messageId": 1, "senderId": Value::Null, "senderName": "unknown", "sentAt": SENT_AT, "text": "the oldest" }
            ] }))
            .into_response(),
            None => (
              StatusCode::BAD_REQUEST,
              Json(json!({ "code": "bad-request", "error": "chat (a whole number) is required" })),
            )
              .into_response(),
          }
        },
      ),
    )
    .route(
      "/reader/members",
      get(
        |axum::extract::Query(query): axum::extract::Query<std::collections::HashMap<String, String>>| async move {
          let members = match query.get("chat").and_then(|chat| chat.parse::<i64>().ok()) {
            Some(ROOM) => json!([{ "id": OWNER, "name": "Owner" }, { "id": PERSON, "name": "Someone" }]),
            _ => {
              return (StatusCode::NOT_FOUND, Json(json!({ "code": "not-found", "error": "no such chat" })))
                .into_response();
            }
          };

          Json(json!({ "members": members })).into_response()
        },
      ),
    )
    .route(
      "/reader/start",
      post(|Json(body): Json<Value>| async move {
        Json(match (body["contactId"].as_i64(), body["title"].as_str()) {
          (Some(PERSON), _) => json!({ "outcome": "started", "chatId": PERSON, "title": "Someone" }),
          (Some(CONTACT), _) => json!({ "outcome": "started", "chatId": CONTACT, "title": "A contact" }),
          (Some(other), _) => json!({ "outcome": "no-contact", "contactId": other }),
          (None, Some("Refused")) => json!({ "outcome": "refused", "reason": "USER_PRIVACY_RESTRICTED" }),
          (None, title) => json!({ "outcome": "started", "chatId": MADE_GROUP, "title": title }),
        })
      }),
    )
    .route(
      "/reader/picture",
      post(|| async {
        Json(json!({ "outcome": "fetched", "id": "photo-9", "name": "picture.jpg", "mime": "image/jpeg", "bytes": "AQID" }))
      }),
    )
    .route(
      "/account/say",
      post(move |Json(body): Json<Value>| async move {
        say(body);

        Json(json!({ "messageId": 900 }))
      }),
    )
    .route("/account/album", post(|| async { Json(json!({ "ids": [901] })) }))
    .route(
      "/history/walk",
      post(move |Json(body): Json<Value>| async move {
        history(body);
        Json(json!({ "started": true }))
      }),
    )
    .route(
      "/history/fill",
      post(|| async { Json(json!({ "refused": "busy", "error": "a walk by hand already goes on the account" })) }),
    )
}

/// One route of the served service asked as the receiving side asks it: the status and the JSON answer.
async fn asked(base: &str, route: &str, body: Value) -> (u16, Value) {
  let answer = Wire::new(base, TOKEN).post(route, &body).await.expect("the service answers");

  (answer.status, answer.body)
}

async fn asked_get(base: &str, route: &str) -> (u16, Value) {
  let answer = Wire::new(base, TOKEN).get(route).await.expect("the service answers");

  (answer.status, answer.body)
}

/// The service stood up whole: its routes served on the loopback, with the person's account connected or not, and
/// the folders it reads kept for as long as the test runs.
struct Served {
  base: String,
  seen: Arc<Seen>,
  file_ids: Arc<FileIds>,
  accounts: Arc<Accounts>,
  node: Arc<StandInNode>,
  kept: Arc<Kept>,
  asked: Arc<Mutex<Vec<Value>>>,
  relations: Arc<KeptRelations>,
  _pictures: TempDir,
}

/// The whole service served: the provider reading the stand-in's rooms, handing over to the stand-in receiver,
/// the person's account read on its node and connected where `connected` says so.
async fn stood(connected_account: bool) -> Served {
  stood_under(connected_account, TOKEN).await
}

/// The whole service served as `stood` serves it, its routes under `token`.
async fn stood_under(connected_account: bool, token: &str) -> Served {
  stood_admitting(connected_account, token, None).await
}

/// The whole service served under `token`, admitting besides the units `callers` answers for.
async fn stood_admitting(
  connected_account: bool,
  token: &str,
  callers: Option<Arc<KeyedCallers>>,
) -> Served {
  let bot = bot_api().await;
  let handed = Arc::new(Kept::default());
  let receiver_base = receiver_served(handed.clone()).await;
  let asked = Arc::new(Mutex::new(vec![]));
  let node = if connected_account {
    StandInNode::with(Some(fake_reader(asked.clone()))).await
  } else {
    let node = StandInNode::with(None).await;

    node.answering("sign-in", json!({ "ok": false, "code": "code-sent" }));
    node
  };
  let accounts = accounts(node.clone(), &[OWNER]);
  // The relation store, in which the person's account may view the rooms it read and no other.
  let relations = Arc::new(KeptRelations::holding(
    [ROOM, OTHER_ROOM, PERSON_BAND].map(|room| Tuple::of(ACCOUNT, VIEWER, &room_object(room))),
  ));

  accounts.relate_through(relations.clone());

  let seen = Arc::new(Seen::in_memory());
  let standing = Arc::new(Standing::default());
  let file_ids = Arc::new(FileIds::in_memory());
  let pictures = tempdir().expect("a temporary folder");
  let person_rooms = Arc::new(PersonRooms::default());

  // The person's one-to-ones, given their band rooms as the account's resident first handed them over.
  assert_eq!(person_rooms.room_of(ACCOUNT, ADDED_PERSON, Some("Added")), ADDED_BAND);
  assert_eq!(person_rooms.room_of(ACCOUNT, PERSON, Some("Someone")), PERSON_BAND);

  let telegram = Arc::new(
    Telegram::new(
      BOT_TOKEN,
      &bot,
      Some(accounts.clone()),
      seen.clone(),
      file_ids.clone(),
      pictures.path().join("spool"),
    )
    .with_own(accounts.own().clone()),
  );
  let avatars = pictures.path().join("avatars");
  let kept_avatars = Arc::new(KeptAvatars::in_folder(avatars));

  kept_avatars
    .keep(ChatAvatarKind::Person, PERSON, SENT_AT, &[0xff, 0xd8])
    .expect("a picture is kept");

  let provider = Arc::new(
    TelegramProvider::new(
      telegram.clone(),
      Sending::default(),
      seen.clone(),
      standing.clone(),
      accounts.clone(),
      kept_avatars.clone(),
    )
    .with_person_rooms(person_rooms.clone()),
  );
  // The link told of its provider, as the service's binary tells it.
  let link = ChatReceiverLink::new(receiver_base.as_str(), RECEIVER_TOKEN).declared_by(&provider);
  let receiver: Arc<dyn ChatReceiver> = Arc::new(link);
  let seam = Arc::new(Seam {
    receiver: receiver.clone(),
    seen: seen.clone(),
    standing: standing.clone(),
    presence: telegram.clone(),
    avatar: telegram.avatar().clone(),
    accounts: accounts.clone(),
    person_rooms,
    bots: provider.bot_numbers(),
    bot_sends: provider.bot_sends(),
    kept: kept_avatars,
  });

  accounts.dispatch_to(seam);
  accounts.set_listed(vec![listed_account()]);

  if connected_account {
    connected(&accounts, ACCOUNT, OWNER);

    // The rooms the account's resident handed lines of over.
    for room in [ROOM, OTHER_ROOM, PERSON_BAND] {
      accounts.handed(room, ACCOUNT);
    }
  }

  provider.start(receiver.clone()).await.expect("the provider starts");

  // The bot account is ready once Telegram has said who it is, which the stand-in answers at once.
  for _ in 0..500 {
    if provider.health().ready {
      break;
    }

    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
  }

  assert!(provider.health().ready, "the provider is ready");

  let app = service(provider.clone(), standing, token, callers);

  Served {
    base: format!("http://127.0.0.1:{}", serve(app).await),
    seen,
    file_ids,
    accounts,
    node,
    kept: handed,
    asked,
    relations,
    _pictures: pictures,
  }
}

// The query a listing through the person's account names it by.
fn through() -> String {
  format!("accountId={ACCOUNT}&messengerMode=node&messengerNode={NODE}")
}

// A send in a voice, through the person's account.
fn send_through(room: i64, kind: &str, fields: Value, mode: Value) -> Value {
  json!({ "roomId": room, "kind": kind, "fields": fields, "mode": mode, "accountId": ACCOUNT,
    "messengerAccount": { "mode": "node", "node": NODE } })
}

/// The declaration as the served service answers it: the provider's key and label, its modes with their
/// standing, its capabilities, its dialect and its numbering.
#[tokio::test]
async fn the_declaration_names_the_provider_its_modes_and_its_dialect() {
  let served = stood(true).await;
  let (status, answer) = asked_get(&served.base, "/declaration").await;

  assert_eq!(status, 200);
  assert_eq!(answer["key"], "telegram");
  assert_eq!(answer["label"], "Telegram");
  assert_eq!(answer["configured"], Value::Null);
  assert_eq!(answer["shows"], Value::Null);
  assert_eq!(answer["speakers"], false);
  assert_eq!(
    answer["numbering"],
    json!({
      "rooms": "native", "people": "native", "messages": "native",
      "ranges": { "rooms": null, "people": null }
    })
  );
  assert_eq!(
    answer["dialect"],
    json!({
      "name": "telegram-html",
      "limits": { "text": 4096, "caption": 1024, "albumPhotos": 10, "fileBytes": 50000000 },
      "writing": WRITING,
      "foldable": true,
    })
  );
  assert_eq!(
    answer["modes"]
      .as_array()
      .unwrap()
      .iter()
      .map(|mode| (mode["voice"].clone(), mode["standing"].clone()))
      .collect::<Vec<_>>(),
    [
      (json!("bot-account"), json!("active")),
      (json!("human-reader"), json!("active")),
      (json!("human-avatar"), json!("active")),
    ]
  );
  assert_eq!(
    answer["can"],
    json!([
      "text",
      "photo",
      "album",
      "document",
      "audio",
      "voice",
      "sticker",
      "reaction",
      "pin",
      "typing",
      "edit",
      "delete",
      "replyTo",
      "quote",
      "fetchMedia",
      "avatars",
      "history",
      "roomList",
      "contactList",
      "memberList",
      "startChat",
      "startGroup",
      "peopleTyping",
      "presence",
      "readCounts",
    ])
  );
}

/// The service answers ready whether a person's account is connected or not: the people's accounts stand in the
/// declaration's modes and capabilities, never in the health. With none connected, what only an account hears is
/// not declared, while a person's own listing and start, which walk their sign-in, still are.
#[tokio::test]
async fn the_service_is_ready_with_and_without_an_account_connected() {
  let with = stood(true).await;
  let without = stood(false).await;

  for served in [&with, &without] {
    let (status, answer) = asked_get(&served.base, "/health").await;

    assert_eq!(
      (status, answer["ready"].clone(), answer["reason"].clone()),
      (200, json!(true), Value::Null)
    );
  }

  let (_status, without_declaration) = asked_get(&without.base, "/declaration").await;

  assert_eq!(without_declaration["modes"][1]["standing"], "inactive");
  assert!(without_declaration["modes"][1]["reason"].as_str().is_some());
  assert_eq!(
    without_declaration["can"],
    json!([
      "text",
      "photo",
      "album",
      "document",
      "audio",
      "voice",
      "sticker",
      "reaction",
      "pin",
      "typing",
      "edit",
      "delete",
      "replyTo",
      "quote",
      "roomList",
      "contactList",
      "memberList",
      "startChat",
      "startGroup",
    ])
  );
}

/// Every room question the protocol asks, answered through the served routes: a person's one-to-one with the bot,
/// once they have written to it, and a room the bot is in are the provider's own under the bot's number; a person's one-to-one is its band room,
/// read-only and naming its person until the receiving side reads it through the account, then the account's own
/// number its identity; a room nobody lists and the bot is not in is not found.
#[tokio::test]
async fn every_room_route_answers_for_a_room_the_provider_reads() {
  let served = stood(true).await;

  served.seen.wrote_privately(OWNER);

  assert_eq!(
    asked_get(&served.base, &format!("/rooms/{OWNER}")).await,
    (
      200,
      json!({ "id": OWNER, "owns": true, "identity": BOT, "privateTo": OWNER,
      "title": "Board room", "modes": ["bot-account", "human-reader", "human-avatar"] })
    )
  );
  assert_eq!(
    asked_get(&served.base, &format!("/rooms/{ROOM}")).await,
    (
      200,
      json!({ "id": ROOM, "owns": true, "identity": BOT, "privateTo": null,
      "title": "Board room", "modes": ["bot-account", "human-reader", "human-avatar"] })
    )
  );
  assert_eq!(
    asked_get(&served.base, &format!("/rooms/{PERSON_BAND}")).await,
    (
      200,
      json!({ "id": PERSON_BAND, "owns": true, "identity": null, "privateTo": PERSON,
      "title": "Someone", "modes": ["human-reader"] })
    )
  );
  assert_eq!(
    asked_get(&served.base, &format!("/rooms/{ADDED_BAND}")).await,
    (
      200,
      json!({ "id": ADDED_BAND, "owns": true, "identity": OWNER, "privateTo": null,
      "title": "Added", "modes": ["human-reader", "human-avatar"] })
    )
  );

  let (status, unknown) = asked_get(&served.base, &format!("/rooms/{UNKNOWN_ROOM}")).await;

  assert_eq!((status, unknown["code"].clone()), (404, json!("not-found")));
}

/// A person's private room is their one-to-one with the bot, numbered by the person, once they have written to the
/// bot privately, and none for a person who has not, whoever the person is; a one-to-one with
/// any person names that person as `privateTo`.
#[tokio::test]
async fn a_person_s_private_room_is_their_one_to_one_with_the_bot_once_the_bot_is_in_it() {
  let served = stood(true).await;
  let writer = 91;
  let private_room = |person: i64| format!("/people/{person}/private-room");

  assert_eq!(asked_get(&served.base, &private_room(writer)).await, (200, json!({ "roomId": null })));
  assert_eq!(asked_get(&served.base, &private_room(OWNER)).await, (200, json!({ "roomId": null })));

  served.seen.wrote_privately(writer);
  served.seen.wrote_privately(OWNER);

  assert_eq!(asked_get(&served.base, &private_room(OWNER)).await, (200, json!({ "roomId": OWNER })));
  assert_eq!(asked_get(&served.base, &private_room(writer)).await, (200, json!({ "roomId": writer })));
  assert_eq!(asked_get(&served.base, &private_room(ROOM)).await, (200, json!({ "roomId": null })));

  let (status, room) = asked_get(&served.base, &format!("/rooms/{writer}")).await;

  assert_eq!((status, &room["identity"], &room["privateTo"]), (200, &json!(BOT), &json!(writer)));
}

/// The rooms listed: with no account named, the bot's own rooms alone, so no person's chats are shown to another;
/// through a person's account, every chat of theirs, a one-to-one under its band room, the chat with the provider's
/// bot, once the person has written to it, as the bot's one-to-one with the person, and a chat the bot is also in as the bot's.
#[tokio::test]
async fn the_bot_s_rooms_alone_are_listed_unless_an_account_is_named() {
  let served = stood(true).await;

  served.seen.room(BOT_ROOM);
  served.seen.room(LEFT_ROOM);
  served.seen.room(ROOM);

  let (status, own) = asked_get(&served.base, "/rooms").await;
  let ids: Vec<i64> =
    own["items"].as_array().unwrap().iter().filter_map(|room| room["id"].as_i64()).collect();

  assert_eq!((status, ids), (200, vec![BOT_ROOM, ROOM]));

  served.seen.wrote_privately(OWNER);

  let (status, theirs) = asked_get(&served.base, &format!("/rooms?{}", through())).await;
  let rooms: Vec<(i64, Value, Value)> = theirs["items"]
    .as_array()
    .unwrap()
    .iter()
    .map(|room| (room["id"].as_i64().unwrap(), room["identity"].clone(), room["title"].clone()))
    .collect();

  assert_eq!(status, 200);
  assert!(rooms.contains(&(PERSON_BAND, Value::Null, json!("Someone"))));
  assert!(rooms.contains(&(ROOM, json!(BOT), json!("Board"))));
  assert!(rooms.contains(&(OWNER, json!(BOT), json!("Helper"))));
  assert!(
    !rooms.iter().any(|(id, ..)| *id == PERSON),
    "no one-to-one under the person's own number"
  );
}

/// A room's members: everyone a connected account that read the room lists, then whoever the bot account tells
/// that it did not, a sender of the room's recent lines among them; a room neither is in is not held.
#[tokio::test]
async fn a_room_s_members_are_both_accounts_lists_made_one() {
  let served = stood(true).await;
  let member = |person: i64, name: &str| json!({ "person": person, "name": name, "statusMessage": null });

  for sender in [PERSON, CONTACT] {
    served.seen.message(ROOM, Some(sender));
    served.seen.message(BOT_ROOM, Some(sender));
  }

  let (status, room) = asked_get(&served.base, &format!("/rooms/{ROOM}/members")).await;

  assert_eq!(status, 200);
  assert_eq!(
    room["members"],
    json!([
      member(OWNER, "Owner"),
      member(PERSON, "Someone"),
      member(LATE, "Late"),
      member(BOT, &BOT.to_string())
    ])
  );
  assert!(served.seen.senders_of(ROOM).contains(&LATE));

  let (status, bot_room) = asked_get(&served.base, &format!("/rooms/{BOT_ROOM}/members")).await;

  assert_eq!(
    (status, bot_room["members"].clone()),
    (200, json!([member(PERSON, "Someone"), member(BOT, &BOT.to_string())]))
  );

  let (status, unheld) = asked_get(&served.base, &format!("/rooms/{LEFT_ROOM}/members")).await;

  assert_eq!((status, unheld["code"].clone()), (404, json!("not-found")));
}

/// A person's contacts, listed through their account and paged by bmo-chat's provider server, each with the
/// one-to-one the account has with it under its band room; a listing naming no account lists none.
#[tokio::test]
async fn a_person_s_contacts_are_listed_with_their_one_to_one() {
  let served = stood(true).await;
  let (status, listed) = asked_get(&served.base, &format!("/contacts?{}", through())).await;

  assert_eq!(status, 200);
  assert_eq!(
    listed["items"],
    json!([
      { "id": PERSON, "name": "Someone", "kind": "person", "roomId": PERSON_BAND },
      { "id": CONTACT, "name": "A contact", "kind": "person", "roomId": null },
      { "id": BOT, "name": "Helper", "kind": "bot", "roomId": OWNER }
    ])
  );
  assert_eq!(asked_get(&served.base, "/contacts").await.1["items"], json!([]));
  assert_ne!(
    asked_get(&served.base, &format!("/contacts?accountId={ACCOUNT}")).await.0,
    200,
    "an account with no messenger account of it lists no one else's contacts"
  );
}

/// A conversation started through a person's account: a one-to-one with a contact is its band room, read-only, and
/// is known as a room afterwards; a group made is answered by its new number; a number that is no contact is not
/// found, and what Telegram refuses is refused `platform`; a start naming no account is refused.
#[tokio::test]
async fn a_conversation_is_started_through_the_account_named() {
  let served = stood(true).await;
  let start = |fields: Value| {
    let mut asked = fields;

    asked["accountId"] = json!(ACCOUNT);
    asked["messengerAccount"] = json!({ "mode": "node", "node": NODE });
    asked
  };
  let (status, room) = asked(&served.base, "/rooms", start(json!({ "contactId": CONTACT }))).await;
  let band = room["id"].as_i64().unwrap();

  assert_eq!(status, 201);
  assert_eq!(
    room,
    json!({ "id": band, "owns": true, "identity": null, "privateTo": CONTACT, "title": "A contact",
      "modes": ["human-reader"] })
  );
  assert!(band <= FIRST_ROOM);
  assert_eq!(asked_get(&served.base, &format!("/rooms/{band}")).await.0, 200);

  let (status, room) = asked(
    &served.base,
    "/rooms",
    start(json!({ "title": "Plans", "contactIds": [CONTACT, PERSON] })),
  )
  .await;

  assert_eq!(
    (status, room["id"].clone(), room["title"].clone()),
    (201, json!(MADE_GROUP), json!("Plans"))
  );

  let (status, missing) = asked(&served.base, "/rooms", start(json!({ "contactId": 79 }))).await;

  assert_eq!((status, &missing["code"]), (404, &json!("not-found")));

  let (status, refused) =
    asked(&served.base, "/rooms", start(json!({ "title": "Refused", "contactIds": [CONTACT] }))).await;

  assert_eq!(
    (status, refused),
    (422, json!({ "code": "platform", "error": "Telegram: USER_PRIVACY_RESTRICTED" }))
  );

  let (status, unnamed) = asked(&served.base, "/rooms", json!({ "contactId": CONTACT })).await;

  assert_eq!(
    (status, unnamed),
    (
      422,
      json!({ "code": "account-required", "error": format!("Telegram: {}", POLICY.people.start_unnamed) })
    )
  );

  let (status, unset) =
    asked(&served.base, "/rooms", json!({ "contactId": CONTACT, "accountId": ACCOUNT })).await;

  assert_eq!(
    (status, unset["code"].clone(), unset["error"].clone()),
    (
      422,
      json!("account-unavailable"),
      json!(format!("Telegram: {}", POLICY.people.account_unnamed))
    )
  );
}

/// A message's picture fetched again through a connected account that read the room, under the id it crossed with;
/// where no account read it, the fetch is refused.
#[tokio::test]
async fn a_picture_is_fetched_again_through_an_account_that_read_the_room() {
  let served = stood(true).await;
  let route = format!("/rooms/{ROOM}/messages/6/files?sentAt={SENT_AT}");

  assert_eq!(
    asked_get(&served.base, &route).await,
    (
      200,
      json!({ "items": [{ "id": "photo-9", "name": "picture.jpg", "mime": "image/jpeg", "bytes": "AQID" }],
      "more": false })
    )
  );

  served.file_ids.keep(ROOM, 6, "photo-unique");
  assert_eq!(asked_get(&served.base, &route).await.1["items"][0]["id"], "photo-unique");

  let down = stood(false).await;

  assert_eq!(asked_get(&down.base, &route).await.0, 422);
}

/// A send in a person's voice goes through their account's resident; a room the bot is not in takes only that, and
/// the avatar only where the receiving side reads it through the account; a room the bot is in still takes the
/// bot's sends.
#[tokio::test]
async fn a_room_the_bot_is_not_in_takes_a_person_s_words_and_the_avatar_only_where_read() {
  let served = stood(true).await;
  let words = "words in the person's own voice";
  let (status, answer) = asked(
    &served.base,
    "/sends",
    send_through(ROOM, "text", json!({ "text": words }), json!("human-reader")),
  )
  .await;

  assert_eq!((status, answer), (201, json!({ "messageId": 900, "missed": [] })));
  assert_eq!(
    served.asked.lock().unwrap().last().unwrap().clone(),
    json!({ "chatId": ROOM, "text": words, "markup": null, "silent": false, "replyToMessageId": null,
      "quote": null, "key": null })
  );

  for mode in [Value::Null, json!("bot-account"), json!("human-avatar")] {
    for room in [OTHER_ROOM, PERSON_BAND] {
      let mut send = send_through(room, "text", json!({ "text": "an answer" }), mode.clone());

      send["prefix"] = json!("\u{1F916} Agent A ");

      let (status, refused) = asked(&served.base, "/sends", send).await;

      assert_eq!(
        (status, refused["error"].clone()),
        (422, json!(format!("Telegram: {}", POLICY.refusals.read_only))),
        "{mode} {room}"
      );
    }
  }

  let mut avatar = send_through(ADDED_BAND, "text", json!({ "text": "on my way" }), json!("human-avatar"));

  avatar["prefix"] = json!("\u{1F916} Agent A ");

  assert_eq!(asked(&served.base, "/sends", avatar).await.0, 201);

  let said = served.asked.lock().unwrap().last().unwrap().clone();

  assert_eq!(
    (said["chatId"].clone(), said["text"].clone()),
    (json!(ADDED_PERSON), json!("\u{1F916} Agent A on my way"))
  );
  assert_eq!(
    asked(
      &served.base,
      "/sends",
      json!({ "roomId": ROOM, "kind": "typing", "fields": { "on": true } })
    )
    .await
    .0,
    201
  );
}

/// The repository's own routes beside the protocol's: what stands of each part, the profile pictures the residents
/// handed over, a walk of a room's history by hand through an account, and the token every route takes.
#[tokio::test]
async fn the_service_s_own_routes_report_the_parts_serve_the_pictures_and_walk_a_room() {
  let served = stood(true).await;
  let (status, answer) = asked_get(&served.base, "/status").await;

  assert_eq!(status, 200);

  for part in ["bot", "accounts", "history", "avatars"] {
    assert_eq!(
      (answer[part]["standing"].clone(), answer[part]["reason"].clone()),
      (json!("active"), Value::Null),
      "{part}"
    );
  }

  let base = served.base.as_str();
  let picture = reqwest::Client::new()
    .get(format!("{base}/people/{PERSON}/avatar"))
    .bearer_auth(TOKEN)
    .send()
    .await
    .expect("the service answers");
  let kind = picture
    .headers()
    .get(CONTENT_TYPE)
    .and_then(|value| value.to_str().ok())
    .map(str::to_owned);

  assert_eq!((picture.status().as_u16(), kind.as_deref()), (200, Some("image/jpeg")));
  assert_eq!(picture.bytes().await.expect("the picture's bytes"), vec![0xff, 0xd8]);
  assert_eq!(
    asked_get(&served.base, "/avatars").await.1["items"],
    json!([{ "kind": "person", "id": PERSON, "takenAt": SENT_AT }])
  );
  assert_eq!(asked_get(&served.base, "/rooms/9/avatar").await.0, 404);

  assert_eq!(
    asked(
      &served.base,
      "/history",
      json!({ "accountId": ACCOUNT, "roomId": PERSON_BAND, "max": 10 })
    )
    .await,
    (200, json!({ "started": true }))
  );
  assert_eq!(
    served.asked.lock().unwrap().last().unwrap().clone(),
    json!({ "chatId": PERSON, "max": 10 })
  );
  assert_eq!(
    asked(&served.base, "/history", json!({ "accountId": ACCOUNT, "roomId": ROOM, "days": 2 }))
      .await
      .0,
    409
  );
  assert_eq!(asked(&served.base, "/history", json!({ "accountId": 99, "roomId": ROOM })).await.0, 404);
  assert_eq!(
    asked(&served.base, "/history", json!({ "accountId": ACCOUNT, "roomId": ROOM, "days": 0 }))
      .await
      .0,
    400
  );

  let stranger = Wire::new(served.base.as_str(), "other");

  assert_eq!(stranger.get("/status").await.expect("the service answers").status, 401);

  let down = stood(false).await;
  let (_, answer) = asked_get(&down.base, "/status").await;

  assert_eq!(answer["accounts"]["standing"], "inactive");
}

/// The installer's route token is taken bare, as written before the `sk-bmo-` prefix, and with it, by bmo-chat's
/// provider routes and the repository's own alike.
#[tokio::test]
async fn the_route_token_is_taken_bare_or_with_the_sk_bmo_prefix() {
  let bare = "ab".repeat(32);

  for token in [bare.clone(), format!("sk-bmo-{bare}")] {
    let served = stood_under(false, &token).await;
    let caller = Wire::new(served.base.as_str(), token.as_str());

    for route in ["/declaration", "/status"] {
      assert_eq!(caller.get(route).await.expect("the service answers").status, 200, "{route} {token}");
    }
  }
}

/// The accounts the receiving side lists are read on their node as the service starts: what the account's resident
/// queues is pumped and handed on to the receiver under the account's number, a one-to-one into its band room.
#[tokio::test]
async fn what_an_account_s_resident_queues_reaches_the_receiver_under_its_account() {
  let served = stood(true).await;
  let handover = json!({
    "kind": "message",
    "roomId": PERSON,
    "messageId": 7,
    "message": {
      "origin": "live",
      "senderId": PERSON, "senderName": "Someone", "sentAt": SENT_AT,
      "text": "words", "replyToMessageId": null, "via": "telegram", "album": null,
      "mode": "human-reader",
      "context": { "roomTitle": "Someone" },
      "room": { "identity": BOT, "privateTo": PERSON },
      "files": [], "gathering": false
    }
  });

  served
    .node
    .queue(json!({ "id": "q1", "method": "POST", "path": "/reader/inbound", "body": handover }));

  // The loop takes the request with the pump waiting now; waited on no longer than a hang would take to show.
  let handed_on = format!("/rooms/{PERSON_BAND}/messages/7");
  let came = tokio::time::timeout(std::time::Duration::from_secs(20), async {
    while !served.kept.handed.lock().unwrap().iter().any(|(path, _)| path == &handed_on) {
      served.kept.came.notified().await;
    }
  })
  .await;

  assert!(came.is_ok(), "the hand-over reached the receiver");
  assert!(served.accounts.listed().is_some_and(|listed| listed.contains_key(&ACCOUNT)));
}

/// One chat's recent messages are read for the account the call names, through a connected account that read it,
/// without a room: a room the relation store says the account may not view is refused as no account's to read, a
/// name means only rooms an account read that the caller may view, and a room no connected account read is not
/// ready.
#[tokio::test]
async fn one_chat_s_recent_messages_are_read_through_an_account_that_read_it() {
  let served = stood(true).await;
  let (status, answer) =
    asked_get(&served.base, &format!("/messages?accountId={ACCOUNT}&chat={PERSON_BAND}&max=3")).await;

  assert_eq!(status, 200);
  assert_eq!(answer["messages"][0]["text"], "the newest");
  assert_eq!(served.asked.lock().unwrap().len(), 0, "a read sends nothing");

  let (status, answer) =
    asked_get(&served.base, &format!("/messages?accountId={ACCOUNT}&chat=Someone")).await;

  assert_eq!((status, answer["messages"][0]["messageId"].clone()), (200, json!(3)));

  let (status, answer) =
    asked_get(&served.base, &format!("/messages?accountId={ACCOUNT}&chat=Nobody")).await;
  let candidates: Vec<i64> = answer["candidates"]
    .as_array()
    .unwrap()
    .iter()
    .filter_map(|candidate| candidate["chatId"].as_i64())
    .collect();

  assert_eq!(status, 200);
  assert_eq!(candidates, [PERSON_BAND, OTHER_ROOM, ROOM], "only rooms an account read are named");

  // The store takes the room from the caller: neither its number nor any name reads it.
  served
    .relations
    .held
    .lock()
    .unwrap()
    .remove(&Tuple::of(ACCOUNT, VIEWER, &room_object(OTHER_ROOM)));

  let (status, answer) =
    asked_get(&served.base, &format!("/messages?accountId={ACCOUNT}&chat=Nobody")).await;
  let candidates: Vec<i64> = answer["candidates"]
    .as_array()
    .unwrap()
    .iter()
    .filter_map(|candidate| candidate["chatId"].as_i64())
    .collect();

  assert_eq!(status, 200);
  assert_eq!(candidates, [PERSON_BAND, ROOM], "a room the caller may not view is not named");

  let (status, refused) =
    asked_get(&served.base, &format!("/messages?accountId={ACCOUNT}&chat={OTHER_ROOM}")).await;

  assert_eq!((status, refused["code"].clone()), (404, json!("not-found")));

  // Another account, however it stands on the platform, reads only what the store says it may view.
  let (status, refused) = asked_get(&served.base, &format!("/messages?accountId={LATE}&chat={ROOM}")).await;

  assert_eq!((status, refused["code"].clone()), (404, json!("not-found")));

  let (status, refused) =
    asked_get(&served.base, &format!("/messages?accountId={LATE}&chat=Someone")).await;

  assert_eq!((status, refused["code"].clone()), (404, json!("not-found")));

  let (status, refused) = asked_get(&served.base, &format!("/messages?chat={ROOM}")).await;

  assert_eq!(
    (status, refused["code"].clone()),
    (400, json!("bad-request")),
    "a read names its account"
  );

  let down = stood(false).await;
  let (status, refused) =
    asked_get(&down.base, &format!("/messages?accountId={ACCOUNT}&chat={ROOM}")).await;

  assert_eq!((status, refused["code"].clone()), (503, json!("not-ready")));
}

/// A store that does not answer reads no room: whether the caller may view it cannot be told.
#[tokio::test]
async fn a_store_that_does_not_answer_reads_no_room() {
  let served = stood(true).await;

  served.accounts.relate_through(Arc::new(Silent));

  let (status, refused) =
    asked_get(&served.base, &format!("/messages?accountId={ACCOUNT}&chat={ROOM}")).await;

  assert_eq!((status, refused["code"].clone()), (503, json!("not-ready")));
  assert!(refused["error"].as_str().unwrap_or_default().contains("unknown"), "{refused}");
}

/// Every account that handed a room's lines over is written as an owner of the room, once while the service runs.
#[tokio::test]
async fn each_account_that_read_a_room_is_written_as_its_owner() {
  let served = stood(true).await;

  served.accounts.write_owners().await;
  served.accounts.write_owners().await;

  let written = served.relations.written.lock().unwrap().clone();
  let mut expected: Vec<Tuple> = [ROOM, OTHER_ROOM, PERSON_BAND]
    .map(|room| Tuple::of(ACCOUNT, OWNER_RELATION, &room_object(room)))
    .into();

  expected.sort();

  let mut written_sorted = written.clone();

  written_sorted.sort();

  assert_eq!(written_sorted, expected, "each pair once");
}

// One route asked under `bearer`, naming `acting` in `Acting-Account` where given: the status answered.
async fn called(
  base: &str,
  method: reqwest::Method,
  route: &str,
  bearer: &str,
  acting: Option<&str>,
  body: Option<Value>,
) -> u16 {
  let mut request = reqwest::Client::new().request(method, format!("{base}{route}")).bearer_auth(bearer);

  if let Some(acting) = acting {
    request = request.header("Acting-Account", acting);
  }

  if let Some(body) = body {
    request = request.header(CONTENT_TYPE, "application/json").body(body.to_string());
  }

  request.send().await.expect("the service answers").status().as_u16()
}

async fn read_as(base: &str, route: &str, bearer: &str) -> u16 {
  called(base, reqwest::Method::GET, route, bearer, None, None).await
}

fn chat_read() -> String {
  format!("/messages?accountId={ACCOUNT}&chat={PERSON_BAND}")
}

/// Each declared line's key passes the routes it is for, a viewer's line no more than a read, and the route token
/// still passes beside them.
#[tokio::test]
async fn a_unit_calls_the_routes_its_declared_lines_give_it() {
  let account = AccountStandIn::holding(designed().unwrap());
  let served = stood_admitting(true, TOKEN, Some(account.callers().await)).await;
  let base = served.base.as_str();
  let checking = json!({ "markup": "words" });
  let acting = ACCOUNT.to_string();

  for route in ["/declaration", "/health", "/status", &format!("/rooms/{ROOM}")] {
    assert_eq!(read_as(base, route, RECEIVER_KEY).await, 200, "{route}");
    assert_eq!(read_as(base, route, TOKEN).await, 200, "{route}");
  }

  for person in [None, Some(acting.as_str())] {
    let status = called(
      base,
      reqwest::Method::POST,
      "/dialect/checks",
      RECEIVER_KEY,
      person,
      Some(checking.clone()),
    )
    .await;

    assert_eq!(status, 200, "{person:?}");
  }

  assert_eq!(read_as(base, &chat_read(), AGENCY_KEY).await, 200);
  assert_eq!(read_as(base, &chat_read(), TOKEN).await, 200);
  assert!(
    account.asked.lock().unwrap().iter().all(|asked| asked.get("for").is_none()),
    "the unit's relation is asked, never the person's own"
  );
}

#[tokio::test]
async fn a_unit_acts_for_a_person_only_by_its_act_for_line() {
  let mut lines = designed().unwrap();

  lines.retain(|line| line.relation != "act_for");

  let served = stood_admitting(true, TOKEN, Some(AccountStandIn::holding(lines).callers().await)).await;
  let base = served.base.as_str();
  let declaring = |acting| called(base, reqwest::Method::GET, "/declaration", RECEIVER_KEY, acting, None);

  assert_eq!(declaring(None).await, 200);
  assert_eq!(declaring(Some("31")).await, 403);
  assert_eq!(declaring(Some("nobody")).await, 403);
  assert_eq!(read_as(base, &chat_read(), AGENCY_KEY).await, 403);
}

#[tokio::test]
async fn a_key_with_no_relation_for_a_route_is_refused() {
  let account = AccountStandIn::holding(designed().unwrap());
  let served = stood_admitting(true, TOKEN, Some(account.callers().await)).await;
  let base = served.base.as_str();
  let chat = chat_read();

  for (key, route) in [
    ("unknown-key", "/declaration"),
    ("unknown-key", "/status"),
    ("unknown-key", chat.as_str()),
    (OTHER_KEY, "/declaration"),
    (OTHER_KEY, "/status"),
    (OTHER_KEY, chat.as_str()),
    (AGENCY_KEY, "/declaration"),
    (AGENCY_KEY, "/status"),
    (RECEIVER_KEY, chat.as_str()),
  ] {
    assert_eq!(read_as(base, route, key).await, 403, "{key} {route}");
  }

  for key in [RECEIVER_KEY, AGENCY_KEY] {
    let walk = json!({ "accountId": ACCOUNT, "roomId": ROOM });
    let status = called(base, reqwest::Method::POST, "/history", key, None, Some(walk)).await;

    assert_eq!(status, 403, "{key}");
  }
}

#[tokio::test]
async fn a_silent_account_service_admits_no_key_and_the_token_still() {
  let callers = callers_at("http://127.0.0.1:1".to_owned());
  let served = stood_admitting(true, TOKEN, Some(callers)).await;
  let base = served.base.as_str();

  assert_eq!(read_as(base, "/status", RECEIVER_KEY).await, 503);
  assert_eq!(read_as(base, &chat_read(), AGENCY_KEY).await, 503);
  // bmo-chat's admission knows one refusal of a key.
  assert_eq!(read_as(base, "/declaration", RECEIVER_KEY).await, 403);
  assert_eq!(read_as(base, "/declaration", TOKEN).await, 200);
  assert_eq!(read_as(base, "/status", TOKEN).await, 200);
}

#[tokio::test]
async fn the_relations_are_declared_under_the_unit_s_key() {
  let account = AccountStandIn::holding(vec![]);
  let root = tempdir().expect("a temporary folder");

  std::fs::create_dir_all(root.path().join("env/identity")).unwrap();
  std::fs::write(root.path().join("env/identity/telegram.token"), "unit-key\n").unwrap();

  let lines = designed().unwrap();

  assert_eq!(account.callers().await.declare(root.path()).await, Ok(lines.len()));

  let declared = account.declared.lock().unwrap();
  let (key, body) = &declared[0];

  assert_eq!(key, "unit-key");
  assert_eq!(body["relations"].as_array().map(Vec::len), Some(lines.len()));
}

#[tokio::test]
async fn a_caller_is_checked_under_the_unit_s_key_and_once_more_without_it_where_that_is_refused() {
  let account = AccountStandIn::holding(designed().unwrap());
  let root = tempdir().expect("a temporary folder");

  std::fs::create_dir_all(root.path().join("env/identity")).unwrap();
  std::fs::write(root.path().join("env/identity/telegram.token"), "unit-key\n").unwrap();

  let service = AccountService {
    address: account.address().await,
    token: Some("web-token".to_owned()),
    token_file: None,
  };
  let callers = KeyedCallers::new(service).keyed(Some(root.path().to_owned()));

  for (refusing, presented) in [
    (None, vec!["unit-key"]),
    (Some(401), vec!["unit-key", ""]),
    (Some(403), vec!["unit-key", ""]),
  ] {
    *account.refusing.lock().unwrap() = refusing;
    account.presented.lock().unwrap().clear();

    assert_eq!(callers.holds(RECEIVER_KEY, "editor", PROVIDER).await, Ok(()), "{refusing:?}");
    assert_eq!(*account.presented.lock().unwrap(), presented, "{refusing:?}");
  }

  *account.refusing.lock().unwrap() = Some(500);
  account.presented.lock().unwrap().clear();

  assert_eq!(callers.holds(RECEIVER_KEY, "editor", PROVIDER).await, Err(Denial::Unchecked));
  assert_eq!(*account.presented.lock().unwrap(), ["unit-key"]);
}
