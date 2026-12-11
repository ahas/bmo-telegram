//! The seam over runs (docs/boundary-api.md, 「The seam over runs」): the service's client of a resident's routes
//! against a fake resident, and the service's handlers of what a resident queues, each answered for the account the
//! request came from, over an in-memory receiver.

use crate::support;

use std::sync::{Arc, Mutex};

use axum::Router;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, post};
use bmo_chat::{
  ChatPresence, ChatPresenceState, FileItem, MessageFile, MessageReads, MessageStamp, ReadChange,
  ReceiverRoom, TypingMark,
};
use bmo_telegram::accounts::{Accounts, OwnNumbers};
use bmo_telegram::avatar::AvatarLines;
use bmo_telegram::compose::Part;
use bmo_telegram::echoes::OwnerAct;
use bmo_telegram::kept_avatars::KeptAvatars;
use bmo_telegram::lines::{Line, Lines};
use bmo_telegram::person_rooms::{FIRST_ROOM, PersonRooms};
use bmo_telegram::reader::{AsOwner, OwnerSent, ReaderClient, ReaderFetch, ReaderRoom};
use bmo_telegram::seam::{Presence, Seam, Standing};
use bmo_telegram::seen::Seen;
use bmo_telegram::wire::Wire;
use serde_json::{Value, json};
use support::{KeptReceiver, OWNER};

const TOKEN: &str = "seam-token";
// The one room of the receiver's the bot is in.
const BOT_ROOM: i64 = -1001;
// The account every request here comes from, the number it speaks under, and another account.
const ACCOUNT: i64 = 31;
const OTHER: i64 = 32;
// The provider's own bot.
const BOT: i64 = 7_000_000_001;
// A supervisor's bot of the provider's.
const SUPERVISOR_BOT: i64 = 7_000_000_002;
// A person the account has a one-to-one with.
const PERSON: i64 = 77;

// The bot account, in `BOT_ROOM` alone.
struct InBotRoom;

#[async_trait::async_trait]
impl Presence for InBotRoom {
  async fn bot_in(&self, chat_id: i64) -> bool {
    chat_id == BOT_ROOM
  }
}

// A router served on the loopback at a port of its own, for as long as the test runs.
async fn serve(router: Router) -> u16 {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a loopback port");
  let port = listener.local_addr().expect("a bound address").port();

  tokio::spawn(async move { axum::serve(listener, router).await.expect("the fake serves") });

  port
}

// A port nothing listens on.
async fn closed_port() -> u16 {
  let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("a loopback port");

  listener.local_addr().expect("a bound address").port()
}

// A reader with its account connected, that answers each route as the reader does and keeps what it is asked.
fn fake_reader(asked: Arc<Mutex<Vec<Value>>>) -> Router {
  let keep = move |body: Value| asked.lock().unwrap().push(body);
  let say = keep.clone();
  let album = keep.clone();

  Router::new()
    .route("/health", get(|| async { Json(json!({ "connected": true, "reason": null })) }))
    .route(
      "/reader/dialogs",
      get(|| async {
        Json(json!({ "rooms": [{ "chatId": -1001, "title": "Board" }, { "chatId": 55, "title": null }] }))
      }),
    )
    .route(
      "/reader/picture",
      post(|Json(body): Json<Value>| async move {
        if body["messageId"] == 6 {
          Json(json!({ "outcome": "fetched", "id": "photo-6", "name": "6.jpg", "mime": "image/jpeg", "bytes": "AQID" }))
        } else {
          Json(json!({ "outcome": "unavailable", "reason": "the message carries no picture" }))
        }
      }),
    )
    .route(
      "/reader/file",
      post(|| async {
        Json(json!({ "outcome": "not-connected", "reason": "the account is not connected" }))
      }),
    )
    .route(
      "/account/say",
      post(move |Json(body): Json<Value>| async move {
        let refused = body["text"] == "unreachable";

        say(body);

        if refused {
          Json(json!({ "refused": "unreachable", "error": "no message to reply to" }))
        } else {
          Json(json!({ "messageId": 900, "text": "words as held" }))
        }
      }),
    )
    .route(
      "/account/album",
      post(move |Json(body): Json<Value>| async move {
        album(body);
        Json(json!({ "ids": [901, null], "texts": ["a caption"] }))
      }),
    )
}

#[tokio::test]
async fn the_reader_is_asked_for_its_health_its_fetches_its_pictures_and_the_owner_s_sends() {
  let asked = Arc::new(Mutex::new(Vec::new()));
  let port = serve(fake_reader(asked.clone())).await;
  let reader = ReaderClient::new(Wire::loopback(port, TOKEN));
  let file = FileItem {
    name: "a.pdf".to_owned(),
    mime: "application/pdf".to_owned(),
    bytes: vec![1, 2].into(),
  };

  assert!(reader.health().await.connected);
  assert_eq!(
    reader.dialogs().await,
    Ok(vec![
      ReaderRoom {
        chat_id: -1001,
        title: Some("Board".to_owned())
      },
      ReaderRoom {
        chat_id: 55,
        title: None
      },
    ])
  );
  assert_eq!(
    reader.picture(5, 6, Some(1)).await,
    ReaderFetch::Fetched(MessageFile {
      id: "photo-6".to_owned(),
      name: "6.jpg".to_owned(),
      mime: "image/jpeg".to_owned(),
      bytes: vec![1, 2, 3].into(),
      kind: None,
    })
  );
  assert_eq!(
    reader.picture(5, 7, None).await,
    ReaderFetch::Unavailable("the message carries no picture".to_owned())
  );
  assert_eq!(
    reader.file(5, 7, 1).await,
    ReaderFetch::NoReader("the account is not connected".to_owned())
  );
  let part = |plain: &str, markup: Option<&str>| Part {
    plain: plain.to_owned(),
    markup: markup.map(str::to_owned),
  };
  let sent = |message_id: Option<i64>, words: &str| OwnerSent {
    message_id,
    words: words.to_owned(),
  };

  assert_eq!(
    reader
      .owner_say(5, &part("words", Some("<b>words</b>")), true, Some(3), Some("a passage"))
      .await,
    Ok(AsOwner::Sent(sent(Some(900), "words as held")))
  );
  assert_eq!(
    reader.owner_say(5, &part("unreachable", None), false, Some(3), None).await,
    Ok(AsOwner::Refused {
      name: "unreachable".to_owned(),
      error: "no message to reply to".to_owned()
    })
  );
  assert_eq!(
    reader.owner_album(5, &[file.clone(), file], &part("a caption", None), None).await,
    Ok(AsOwner::Sent(vec![sent(Some(901), "a caption"), sent(None, "")]))
  );

  let asked = asked.lock().unwrap().clone();

  assert_eq!(
    asked[0],
    json!({ "chatId": 5, "text": "words", "markup": "<b>words</b>", "silent": true, "replyToMessageId": 3,
      "quote": "a passage" })
  );
  assert_eq!(asked[2]["caption"], "a caption");
  assert_eq!(asked[2]["captionMarkup"], Value::Null);
  assert_eq!(
    asked[2]["files"][0],
    json!({ "name": "a.pdf", "mime": "application/pdf", "bytes": "AQI=" })
  );
}

#[tokio::test]
async fn a_reader_that_does_not_answer_has_no_account_to_ask_and_carries_no_send() {
  let reader = ReaderClient::new(Wire::loopback(closed_port().await, TOKEN));

  assert!(!reader.health().await.connected);
  assert!(reader.dialogs().await.is_err());
  assert!(matches!(reader.picture(5, 6, None).await, ReaderFetch::Unavailable(_)));
  let words = Part {
    plain: "words".to_owned(),
    markup: None,
  };

  assert!(reader.owner_say(5, &words, false, None, None).await.is_err());
}

/// A reader whose account is not connected answers its dialogs 503 `not-ready`, and the reason is what the
/// service is told.
#[tokio::test]
async fn a_reader_whose_account_is_not_connected_lists_no_rooms() {
  let down = Router::new().route(
    "/reader/dialogs",
    get(|| async {
      (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "code": "not-ready", "error": "the account's values are not set" })),
      )
    }),
  );
  let reader = ReaderClient::new(Wire::loopback(serve(down).await, TOKEN));

  assert_eq!(reader.dialogs().await, Err("the account's values are not set".to_owned()));
}

// The handlers over an in-memory receiver, the accounts the last list gave, and the stands of the residents' parts.
struct Served {
  seam: Seam,
  receiver: Arc<KeptReceiver>,
  standing: Arc<Standing>,
  accounts: Arc<Accounts>,
  rooms: Arc<PersonRooms>,
  _pictures: tempfile::TempDir,
}

impl Served {
  async fn post(&self, path: &str, body: &Value) -> (u16, Value) {
    self.seam.answer(ACCOUNT, "POST", path, body).await
  }

  async fn post_as(&self, account: i64, path: &str, body: &Value) -> (u16, Value) {
    self.seam.answer(account, "POST", path, body).await
  }

  async fn get(&self, path: &str) -> (u16, Value) {
    self.seam.answer(ACCOUNT, "GET", path, &Value::Null).await
  }
}

// An agent's name tag a send handed the avatar, as the receiver hands every send one.
const NAME_TAG: &str = "\u{1F916} Agent A ";

// One room of an account's as the receiving side lists it.
fn listed(id: i64, read: bool) -> ReceiverRoom {
  ReceiverRoom {
    id,
    listened: true,
    read,
    oldest_message_id: Some(5),
    oldest_sent_at: Some(1_700_000_000_000),
  }
}

// The handlers for the account `ACCOUNT`, read on a node with the rooms given, speaking under the owner's number.
async fn seam_over(receiver: Arc<KeptReceiver>, rooms: Vec<ReceiverRoom>) -> Served {
  let standing = Arc::new(Standing::default());
  let own = Arc::new(OwnNumbers::of([OWNER]));
  let accounts = Arc::new(Accounts::default());
  let account = |id: i64, rooms: Vec<ReceiverRoom>| bmo_chat::ReceiverAccount {
    account_id: id,
    mode: bmo_chat::ChatAccountWay::Node,
    handle: None,
    node: Some("node-a".to_owned()),
    rooms,
  };

  accounts.set_listed(vec![account(ACCOUNT, rooms), account(OTHER, Vec::new())]);
  accounts.told_me(ACCOUNT, OWNER);

  let avatar = AvatarLines::new(own);
  let person_rooms = Arc::new(PersonRooms::default());
  let pictures = tempfile::tempdir().unwrap();

  avatar.learn(NAME_TAG);

  let seam = Seam {
    receiver: receiver.clone(),
    seen: Arc::new(Seen::in_memory()),
    standing: standing.clone(),
    presence: Arc::new(InBotRoom),
    avatar,
    accounts: accounts.clone(),
    person_rooms: person_rooms.clone(),
    bots: [BOT, SUPERVISOR_BOT].into(),
    bot_sends: Arc::default(),
    kept: Arc::new(KeptAvatars::in_folder(pictures.path().to_path_buf())),
  };

  Served {
    seam,
    receiver,
    standing,
    accounts,
    rooms: person_rooms,
    _pictures: pictures,
  }
}

fn message(origin: &str, room_id: i64, message_id: i64, sender: i64) -> Value {
  json!({
    "kind": "message",
    "roomId": room_id,
    "messageId": message_id,
    "message": {
      "origin": origin,
      "senderId": sender, "senderName": "Other bot", "sentAt": 1_700_000_000_000_i64,
      "text": "words", "replyToMessageId": null, "via": "telegram", "album": null,
      "mode": "human-reader",
      "context": { "roomTitle": "Room", "carriesFile": true },
      "room": { "identity": BOT, "privateTo": (room_id > 0).then_some(room_id) },
      "files": [], "gathering": true
    }
  })
}

/// A line of a basic group crosses under the provider's own numbering, below every bot number, which no ledger
/// record is needed to act on (docs/reader.md, 「Numbers」); and the group is read through the first account that
/// handed a line of it over alone, so another account's lines of it are passed over (docs/people.md, 「Numbers」).
#[tokio::test]
async fn a_basic_group_crosses_under_the_provider_s_numbering_through_the_first_account_alone() {
  let (receiver, _heard) = KeptReceiver::new();
  let lines = Lines::in_memory();
  let group = -4_242;
  // The bot account read a line of the room, so the room is one it reads.
  let read = json!({ "message_id": 7, "date": 1_700_000_000, "chat": { "id": group, "type": "group" },
    "from": { "id": 55, "is_bot": false, "first_name": "Someone" }, "text": "hello" });

  lines.bots(&serde_json::from_value(read).unwrap());

  let served = seam_over(receiver, Vec::new()).await;
  // The account's number for its 900th line of the room: offset below every bot number.
  let provider_number = -1_000_000_000_i64 + 900;

  assert_eq!(
    served.post("/reader/inbound", &message("live", group, provider_number, 56)).await.0,
    200
  );
  assert_eq!(
    served
      .post_as(OTHER, "/reader/inbound", &message("live", group, -999_999_000, 57))
      .await,
    (200, json!({}))
  );

  let handed = served.receiver.handed.lock().unwrap().clone();

  assert_eq!(handed.len(), 1, "the other account's line of the group is passed over");
  assert_eq!(
    (handed[0].1["messageId"].clone(), handed[0].1["accountId"].clone()),
    (json!(provider_number), json!(ACCOUNT))
  );
  assert_eq!(lines.line(group, provider_number), Line::Owners);
  assert_eq!(lines.line(group, 900), Line::Unknown);
  assert_eq!(served.accounts.basic_reader(group), Some(ACCOUNT));
}

/// A video a resident gathered crosses whole: a hand-over far past a web server's usual two megabytes, as a
/// twelve-second phone video is, reaches the receiver.
#[tokio::test]
async fn a_gathered_video_of_many_megabytes_crosses_whole() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver, Vec::new()).await;

  assert_eq!(served.post("/reader/inbound", &message("live", BOT_ROOM, 7, 55)).await.0, 200);

  // Twelve million bytes, as base64.
  let bytes = "A".repeat(16_000_000);
  let gathered = json!({
    "kind": "gathered", "roomId": BOT_ROOM, "messageId": 7,
    "patch": { "files": [{ "id": "f1", "name": "IMG_0001.MOV", "mime": "video/quicktime", "bytes": bytes, "kind": "video" }] }
  });

  assert_eq!(served.post("/reader/inbound", &gathered).await.0, 200);
  assert_eq!(
    served
      .receiver
      .handed
      .lock()
      .unwrap()
      .iter()
      .map(|(route, _)| route.clone())
      .collect::<Vec<_>>(),
    ["message", "gathered"]
  );
}

/// What a resident hands over goes on to the receiver under its account, its room and sender seen, and the rooms
/// and pictures it asks of are its account's: the rooms listed for it, as it numbers them, and the pictures it took
/// kept and word of them carried.
#[tokio::test]
async fn what_a_resident_hands_over_goes_on_under_its_account_and_its_rooms_are_its_own() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver, vec![listed(BOT_ROOM, false)]).await;

  assert_eq!(served.post("/reader/inbound", &message("live", BOT_ROOM, 7, 55)).await.0, 200);
  assert_eq!(served.post("/reader/inbound", &message("live", -1002, 7, 56)).await.0, 200);

  let gathered = json!({
    "kind": "gathered", "roomId": BOT_ROOM, "messageId": 7,
    "patch": { "files": [], "gatherFailure": "The file could not be kept." }
  });

  assert_eq!(served.post("/reader/inbound", &gathered).await.0, 200);

  let handed = served.receiver.handed.lock().unwrap().clone();

  assert_eq!(
    handed.iter().map(|(route, _)| route.as_str()).collect::<Vec<_>>(),
    ["message", "message", "gathered"]
  );
  assert_eq!(handed[0].1["accountId"], ACCOUNT);
  // A room the bot is in keeps the bot's number as its identity; one it is not in, unread, carries none.
  assert_eq!(handed[0].1["room"]["identity"], BOT);
  assert_eq!(handed[1].1["room"], json!({}));
  assert_eq!(handed[2].1["gatherFailure"], "The file could not be kept.");
  assert_eq!(
    served.get("/reader/seen").await.1,
    json!({ "rooms": [-1002, BOT_ROOM], "people": [55, 56] })
  );

  assert_eq!(
    served.post("/reader/inbound", &message("history", -1003, 8, 55)).await,
    (200, json!({ "kept": true }))
  );
  assert_eq!(
    served.get("/reader/rooms").await.1,
    json!({ "rooms": [{ "chatId": BOT_ROOM, "oldestMessageId": 5, "oldestSentAt": 1_700_000_000_000_i64 }] })
  );

  let pictures = json!({
    "pictures": [{ "kind": "room", "id": BOT_ROOM, "takenAt": 1_700_000_000_000_i64, "bytes": "AQID" }],
    "gone": [{ "kind": "person", "id": 55 }]
  });

  assert_eq!(served.post("/reader/avatars", &pictures).await, (200, json!({})));
  assert_eq!(served.standing.history(), None);
  assert_eq!(served.standing.avatars(), None);

  let change = served.receiver.avatar_changes.lock().unwrap()[0].clone();

  assert_eq!((change.room_ids, change.person_ids), (vec![BOT_ROOM], vec![55]));
  assert_eq!(
    served.seam.kept.listed(),
    [bmo_chat::ChatAvatar {
      kind: bmo_chat::ChatAvatarKind::Room,
      id: BOT_ROOM,
      taken_at: 1_700_000_000_000
    }]
  );
  assert_eq!(
    std::fs::read(served.seam.kept.path(bmo_chat::ChatAvatarKind::Room, BOT_ROOM)).unwrap(),
    [1, 2, 3]
  );
}

/// A one-to-one of the account's crosses into its band room, every account's own (docs/people.md, 「Numbers」):
/// read-only, naming its person and no identity, until the receiving side reads it through the account, then the
/// account's own number as its identity and no person; the chat with the provider's bot is the bot's alone.
#[tokio::test]
async fn a_one_to_one_crosses_into_its_band_room_and_the_chat_with_the_bot_is_the_bot_s() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver, Vec::new()).await;

  assert_eq!(served.post("/reader/inbound", &message("live", PERSON, 3, PERSON)).await.0, 200);
  assert_eq!(served.post("/reader/inbound", &message("live", BOT, 4, BOT)).await, (200, json!({})));

  let room = served.rooms.held(ACCOUNT, PERSON).expect("the one-to-one is given its band room");

  assert_eq!(room, FIRST_ROOM);
  assert_eq!(
    served.post_as(OTHER, "/reader/inbound", &message("live", PERSON, 3, PERSON)).await.0,
    200
  );
  assert_ne!(
    served.rooms.held(OTHER, PERSON),
    Some(room),
    "another account's one-to-one is a room of its own"
  );

  // The receiving side reads it once it was added through the account.
  served.accounts.set_listed(vec![bmo_chat::ReceiverAccount {
    account_id: ACCOUNT,
    mode: bmo_chat::ChatAccountWay::Node,
    handle: None,
    node: Some("node-a".to_owned()),
    rooms: vec![listed(room, true)],
  }]);
  assert_eq!(served.post("/reader/inbound", &message("live", PERSON, 5, PERSON)).await.0, 200);

  let handed = served.receiver.handed.lock().unwrap().clone();

  assert_eq!(handed.len(), 3);
  assert_eq!(
    (handed[0].1["roomId"].clone(), handed[0].1["room"].clone()),
    (json!(room), json!({ "privateTo": PERSON }))
  );
  assert_eq!(handed[2].1["room"], json!({ "identity": OWNER }));
  assert_eq!(served.get("/reader/rooms").await.1["rooms"][0]["chatId"], PERSON);
  assert_eq!(served.get("/reader/seen").await.1["rooms"], json!([PERSON]));
}

// A line of the account's own a resident hands over, with the words typed.
fn own_line(room_id: i64, message_id: i64, words: &str) -> Value {
  json!({
    "kind": "message",
    "roomId": room_id,
    "messageId": message_id,
    "message": {
      "origin": "history",
      "senderId": OWNER, "senderName": "Owner", "sentAt": 1_700_000_000_000_i64,
      "text": words, "replyToMessageId": null, "via": "telegram", "album": null,
      "mode": "human-reader",
      "context": { "spokenText": words },
      "room": { "identity": BOT, "privateTo": (room_id > 0).then_some(room_id) },
      "files": []
    }
  })
}

/// A line the avatar sent, read back in a room the bot is in or one the receiving side reads through the account,
/// goes on as the agent's own under the room's identity; an unprefixed line is the person's, and so is a prefixed
/// one in a room with no identity, where no avatar send goes (docs/telegram.md, 「The avatar」).
#[tokio::test]
async fn a_line_the_avatar_sent_read_back_through_an_account_goes_on_as_the_agent_s_own() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver, vec![listed(-1004, true)]).await;
  let prefix = NAME_TAG;
  let tagged = format!("{prefix}on my way");
  let typed = format!("{prefix}typed by hand");

  for line in [
    own_line(BOT_ROOM, 1, &tagged),
    own_line(BOT_ROOM, 2, "typed by hand"),
    own_line(-1002, 3, &typed),
    own_line(-1004, 4, &tagged),
  ] {
    assert_eq!(served.post("/reader/inbound", &line).await.0, 200);
  }

  let handed = served.receiver.handed.lock().unwrap().clone();
  let said: Vec<(Value, Value)> = handed
    .iter()
    .map(|(_, body)| (body["senderId"].clone(), body["mode"].clone()))
    .collect();

  assert_eq!(
    said,
    [
      (json!(BOT), json!("human-avatar")),
      (json!(OWNER), json!("human-reader")),
      (json!(OWNER), json!("human-reader")),
      (json!(OWNER), json!("human-avatar")),
    ]
  );
  assert_eq!(
    handed[3].1["text"],
    json!(tagged),
    "the tag stays on for the receiving side to read the agent off"
  );
  assert_eq!(handed[2].1["room"], json!({}));
  assert_eq!(handed[3].1["room"], json!({ "identity": OWNER }));
}

/// A person's words are the account's to hand over in its one-to-ones, and in another room the bot is not in only
/// where the account's rooms list it with `read` true; their typing and presence are told in a listened room the
/// bot is in as well (docs/boundary-api.md, 「The requests the resident queues」).
#[tokio::test]
async fn a_person_s_words_are_handed_over_in_one_to_ones_and_rooms_the_account_is_asked_to_read() {
  let (receiver, _heard) = KeptReceiver::new();
  let served =
    seam_over(receiver, vec![listed(BOT_ROOM, true), listed(-1004, true), listed(-1005, false)]).await;
  let reading = async |chat_id: i64| {
    let (_, answer) = served.post("/reader/listened", &json!({ "chatId": chat_id })).await;
    (answer["listened"].clone(), answer["people"].clone(), answer["tells"].clone())
  };

  assert_eq!(reading(BOT_ROOM).await, (json!(true), json!(false), json!(true)), "the bot's own room");
  assert_eq!(reading(-1004).await, (json!(true), json!(true), json!(true)), "a room asked to be read");
  assert_eq!(
    reading(-1005).await,
    (json!(true), json!(false), json!(false)),
    "listed, not asked to be read"
  );
  assert_eq!(
    reading(PERSON).await,
    (json!(true), json!(true), json!(true)),
    "a one-to-one of the account's"
  );
  assert_eq!(
    reading(BOT).await,
    (json!(false), json!(false), json!(false)),
    "the chat with the provider's bot"
  );
  assert_eq!(
    reading(-1006).await,
    (json!(false), json!(false), json!(false)),
    "a room the receiver holds nothing of"
  );
}

#[tokio::test]
async fn where_the_receiver_does_not_answer_each_need_falls_back_as_the_boundary_states() {
  let (receiver, _heard) = KeptReceiver::new();

  *receiver.room_failure.lock().unwrap() = Some("the receiver failed".to_owned());
  *receiver.avatars_failure.lock().unwrap() = Some("the receiver failed".to_owned());
  *receiver.hand_over_failure.lock().unwrap() = Some("the receiver failed".to_owned());

  let served = seam_over(receiver, Vec::new()).await;

  assert_eq!(
    served.post("/reader/listened", &json!({ "chatId": -9 })).await.1,
    json!({ "listened": true, "people": false, "tells": false })
  );
  assert_eq!(served.post("/reader/inbound", &message("history", BOT_ROOM, 7, 55)).await.0, 502);

  let pictures = json!({ "pictures": [{ "kind": "person", "id": 2, "takenAt": 1, "bytes": "AQID" }] });

  assert_eq!(served.post("/reader/avatars", &pictures).await.0, 200);
  assert!(served.standing.avatars().is_some());

  // Before a whole list of accounts was read, no rooms are named and the history walk stands down.
  let unlisted = Arc::new(Accounts::default());
  let seam = Seam {
    accounts: unlisted,
    ..served.seam
  };
  let (status, body) = seam.answer(ACCOUNT, "GET", "/reader/rooms", &Value::Null).await;

  assert_eq!((status, body["code"].clone()), (503, json!("not-ready")));
  assert!(
    seam
      .standing
      .history()
      .is_some_and(|why| why.starts_with("the history walk stands down"))
  );
}

#[tokio::test]
async fn a_body_or_a_route_the_handlers_cannot_read_is_refused() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver.clone(), Vec::new()).await;

  assert_eq!(served.post("/reader/inbound", &json!({ "kind": "shout" })).await.0, 400);
  assert_eq!(served.post("/reader/typing", &json!({ "roomId": 1 })).await.0, 400);
  assert_eq!(served.get("/reader/nothing").await.0, 404);
  assert!(receiver.handed.lock().unwrap().is_empty());
}

/// What a resident sees happen to a message afterwards goes on as the protocol's reaction change and deletion, a
/// one-to-one's in its band room (docs/boundary-api.md, 「The requests the resident queues」).
#[tokio::test]
async fn a_reaction_and_a_deletion_a_resident_sees_go_on_to_the_receiver() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver.clone(), Vec::new()).await;
  let reacted = json!({
    "roomId": -5_000_000_001_i64,
    "stamp": { "senderId": 55, "sentAt": 1_700_000_000_000_i64 },
    "reactions": [{ "personId": 56, "emojis": ["\u{1F44D}"] }],
    "whole": true
  });

  assert_eq!(served.post("/reader/reactions", &reacted).await.0, 200);
  assert_eq!(
    served
      .post("/reader/deleted", &json!({ "roomId": PERSON, "messageIds": [7, 8] }))
      .await
      .0,
    200
  );

  let change = receiver.reaction_changes.lock().unwrap()[0].clone();

  assert_eq!((change.via.as_str(), change.room_id, change.whole), ("telegram", -5_000_000_001, true));
  assert_eq!(
    change.stamp.map(|stamp| (stamp.sender_id, stamp.sent_at)),
    Some((55, 1_700_000_000_000))
  );
  assert_eq!(change.reactions[0].emojis, ["\u{1F44D}"]);

  let deletion = receiver.deletions.lock().unwrap()[0].clone();

  assert_eq!((deletion.room_id, deletion.message_ids), (FIRST_ROOM, vec![7, 8]));
}

/// How many read the account's own messages, as a resident counts them, goes on as the protocol's read change: a
/// one-to-one's messages by number in its band room, a basic group's by stamp (docs/boundary-api.md, 「The requests
/// the resident queues」).
#[tokio::test]
async fn read_counts_a_resident_hears_go_on_to_the_receiver() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver.clone(), Vec::new()).await;
  let stamp = json!({ "senderId": ACCOUNT, "sentAt": 1_700_000_000_000_i64 });

  assert_eq!(
    served
      .post(
        "/reader/reads",
        &json!({ "roomId": PERSON, "reads": [{ "messageId": 7, "readers": 1 }] })
      )
      .await
      .0,
    200
  );
  assert_eq!(
    served
      .post(
        "/reader/reads",
        &json!({ "roomId": -5_000_000_001_i64, "reads": [{ "stamp": stamp, "readers": 2 }] })
      )
      .await
      .0,
    200
  );
  assert_eq!(
    receiver.read_changes.lock().unwrap().clone(),
    [
      ReadChange {
        via: "telegram".to_owned(),
        room_id: FIRST_ROOM,
        reads: vec![MessageReads {
          message_id: 7,
          stamp: None,
          readers: 1
        }],
      },
      ReadChange {
        via: "telegram".to_owned(),
        room_id: -5_000_000_001,
        reads: vec![MessageReads {
          message_id: 0,
          stamp: Some(MessageStamp {
            sender_id: ACCOUNT,
            sent_at: 1_700_000_000_000
          }),
          readers: 2
        }],
      },
    ]
  );
}

/// Who is writing and who is reachable, as a resident hears them, go on as the protocol's typing mark, under the
/// policy's life, and presence change.
#[tokio::test]
async fn typing_and_presence_a_resident_hears_go_on_to_the_receiver() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver.clone(), Vec::new()).await;
  let presence = json!({
    "people": [
      { "personId": 55, "state": "online", "lastSeenAt": null },
      { "personId": 56, "state": "offline", "lastSeenAt": 1_700_000_000_000_i64 }
    ],
    "whole": true
  });

  assert_eq!(
    served
      .post("/reader/typing", &json!({ "roomId": BOT_ROOM, "personId": 55, "on": true }))
      .await
      .0,
    200
  );
  assert_eq!(served.post("/reader/presence", &presence).await.0, 200);
  assert_eq!(
    receiver.typing_marks.lock().unwrap().clone(),
    [TypingMark {
      via: "telegram".to_owned(),
      room_id: BOT_ROOM,
      person_id: 55,
      on: true,
      lasts_ms: Some(6_000),
    }]
  );

  let change = receiver.presence_changes.lock().unwrap()[0].clone();

  assert_eq!((change.via.as_str(), change.whole), ("telegram", true));
  assert_eq!(
    change.people.iter().map(|one| (one.person_id, one.presence)).collect::<Vec<_>>(),
    [
      (
        55,
        ChatPresence {
          state: ChatPresenceState::Online,
          last_seen_at: None
        }
      ),
      (
        56,
        ChatPresence {
          state: ChatPresenceState::Offline,
          last_seen_at: Some(1_700_000_000_000)
        }
      ),
    ]
  );
}

/// A reaction update of the bot account names the message by the bot's number and the person by theirs, with
/// every emoji they have now and no custom emoji (docs/telegram.md, 「Reading a room」).
#[test]
fn a_reaction_update_is_the_persons_reactions_now() {
  let update = json!({
    "chat": { "id": -1_001_234_567_890_i64 },
    "message_id": 42,
    "user": { "id": 56 },
    "new_reaction": [
      { "type": "emoji", "emoji": "\u{2764}" },
      { "type": "custom_emoji", "custom_emoji_id": "5" }
    ]
  });
  let change = bmo_telegram::telegram::reaction_change(&update).unwrap();

  assert_eq!((change.room_id, change.message_id), (-1_001_234_567_890, 42));
  assert_eq!(change.reactions[0].person_id, Some(56));
  assert_eq!(change.reactions[0].emojis, ["\u{2764}"]);
  assert!(
    bmo_telegram::telegram::reaction_change(&json!({ "chat": { "id": 1 }, "message_id": 1 })).is_none()
  );
}

/// The files of a basic group's line follow its line: a patch from an account the group is not read through is
/// passed over as that account's lines are.
#[tokio::test]
async fn a_gathered_patch_of_a_basic_group_goes_on_from_its_reading_account_alone() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver, Vec::new()).await;
  let group = -4_242;
  let gathered = |message_id: i64| {
    json!({
      "kind": "gathered", "roomId": group, "messageId": message_id,
      "patch": { "files": [], "gatherFailure": "The file could not be kept." }
    })
  };

  assert_eq!(served.post("/reader/inbound", &message("live", group, -999_999_100, 56)).await.0, 200);
  assert_eq!(
    served.post_as(OTHER, "/reader/inbound", &gathered(-999_999_000)).await,
    (200, json!({}))
  );
  assert_eq!(served.post("/reader/inbound", &gathered(-999_999_100)).await.0, 200);

  let handed = served.receiver.handed.lock().unwrap().clone();

  assert_eq!(
    handed.iter().map(|(route, _)| route.as_str()).collect::<Vec<_>>(),
    ["message", "gathered"]
  );
  assert_eq!(
    served.receiver.held.lock().unwrap()[&(group, -999_999_100)].gather_failure.as_deref(),
    Some("The file could not be kept.")
  );
}

/// The bot's one-to-one with the account's person reaches the picture sweep under the account's own number, and the
/// picture taken for it is kept as that room's; another person's one-to-one with the bot does not reach it.
#[tokio::test]
async fn the_bot_s_one_to_one_with_the_account_s_person_wears_the_bot_s_picture() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = seam_over(receiver, Vec::new()).await;

  served.seam.seen.message(OWNER, Some(OWNER));
  served.seam.seen.message(PERSON, Some(PERSON));
  served.seam.seen.message(BOT_ROOM, Some(55));

  assert_eq!(served.get("/reader/seen").await.1["rooms"], json!([BOT_ROOM, OWNER]));

  let pictures = json!({
    "pictures": [{ "kind": "room", "id": OWNER, "takenAt": 1_700_000_000_000_i64, "bytes": "AQID" }],
    "gone": []
  });

  assert_eq!(served.post("/reader/avatars", &pictures).await, (200, json!({})));
  assert_eq!(served.rooms.held(ACCOUNT, OWNER), None, "no band room is made for it");
  assert_eq!(
    served.seam.kept.listed(),
    [bmo_chat::ChatAvatar {
      kind: bmo_chat::ChatAvatarKind::Room,
      id: OWNER,
      taken_at: 1_700_000_000_000
    }]
  );
  assert_eq!(served.receiver.avatar_changes.lock().unwrap()[0].room_ids, [OWNER]);
}

// One picture of an album a bot sent in `BOT_ROOM`, as an account reads it: all of an album's in one second, its
// words the placeholder, naming the album's first message where `album` is given.
fn album_picture(sender: i64, message_id: i64, album: Option<i64>) -> Value {
  json!({
    "kind": "message",
    "roomId": BOT_ROOM,
    "messageId": message_id,
    "message": {
      "origin": "live",
      "senderId": sender, "senderName": "Helper", "sentAt": 1_700_000_000_000_i64,
      "text": "[Photo]", "replyToMessageId": null, "via": "telegram", "album": album,
      "mode": "human-reader",
      "context": { "roomTitle": "Room", "carriesFile": true },
      "room": { "identity": BOT },
      "files": [{ "id": format!("photo-{message_id}"), "name": format!("{message_id}.jpg"), "mime": "image/jpeg",
        "bytes": "AQID", "kind": "photo" }]
    }
  })
}

/// Every picture of an album a supervisor's bot sent, read back through an account, is that send's echo and goes
/// on to nobody, whether the account reads it while the send is still going or once it has answered; every picture
/// of an album another bot sent in one second goes on, each naming the album (docs/telegram.md, 「A bot for each
/// supervisor」).
#[tokio::test]
async fn an_album_a_supervisor_s_bot_sent_comes_back_as_nothing_and_another_bot_s_goes_on_whole() {
  let (receiver, _heard) = KeptReceiver::new();
  let served = Arc::new(seam_over(receiver, Vec::new()).await);
  let sends = served.seam.bot_sends.clone();
  let answered = |first: i64| {
    for id in first..first + 10 {
      sends.noted(OwnerAct::Said, BOT_ROOM, Some(id), "");
    }
  };

  // The first album is read whole before its send answers: each read waits for the send to end.
  let going = sends.going(BOT_ROOM);
  let reads: Vec<_> = (100..110)
    .map(|id| {
      let served = served.clone();

      tokio::spawn(
        async move { served.post("/reader/inbound", &album_picture(SUPERVISOR_BOT, id, None)).await },
      )
    })
    .collect();

  tokio::task::yield_now().await;
  assert!(reads.iter().all(|read| !read.is_finished()), "the reads wait while the send is going");

  answered(100);
  drop(going);

  for read in reads {
    assert_eq!(read.await.unwrap().0, 200);
  }

  // The second is read once its send has answered.
  answered(200);

  for id in 200..210 {
    assert_eq!(served.post("/reader/inbound", &album_picture(SUPERVISOR_BOT, id, None)).await.0, 200);
  }

  // Another bot's album, every picture in the same second.
  for id in 300..310 {
    assert_eq!(served.post("/reader/inbound", &album_picture(9, id, Some(300))).await.0, 200);
  }

  let handed: Vec<(Value, usize)> = served
    .receiver
    .handed
    .lock()
    .unwrap()
    .iter()
    .map(|(_, body)| (body["album"].clone(), body["files"].as_array().map_or(0, Vec::len)))
    .collect();
  let mut held: Vec<(i64, i64)> = served.receiver.held.lock().unwrap().keys().copied().collect();

  held.sort();
  assert_eq!(handed, vec![(json!(300), 1); 10]);
  assert_eq!(held, (300..310).map(|id| (BOT_ROOM, id)).collect::<Vec<_>>());
}
