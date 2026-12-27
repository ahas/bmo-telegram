//! A send in the owner's own voice (docs/telegram.md, 「The owner's voice」): the words and files the bot's send
//! would carry, said through a fake reader and never by the bot, a send in no voice still the bot's, the echo
//! of the owner's send as the bot account reads it not handed over again, the refusal while the reader has no
//! account connected, the owner's reaction put on in his account and the avatar's refused, and files gathered
//! into the albums Telegram takes by their kinds, each file's size judged and a caption's line breaks read as a
//! form carries them; a line the avatar sent, read back past its echo, handed over as the agent's own
//! (docs/telegram.md, 「The avatar」).

use crate::support;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::post;
use bmo_chat::{
  ChatMention, ChatModeStanding, ChatProvider, ChatRefusal, ChatSend, ChatSendRequest, ChatSendResult,
  ChatSent, ChatSticker, ChatVoice,
};
use bmo_telegram::compose::{caption, mentioning, text_parts};
use bmo_telegram::echoes::{Echoes, OwnerAct, WAITS_AT_MOST, numbered_for_everyone};
use bmo_telegram::file_ids::FileIds;
use bmo_telegram::kept_avatars::KeptAvatars;
use bmo_telegram::lines::words_hash;
use bmo_telegram::owner::{albums, caption_of, kind_of, megabytes, refusal};
use bmo_telegram::policy::{POLICY, fill};
use bmo_telegram::provider::TelegramProvider;
use bmo_telegram::seen::Seen;
use bmo_telegram::send::Sending;
use bmo_telegram::telegram::Telegram;
use serde_json::{Value, json};
use support::node::{NODE, StandInNode, accounts, connected, listed_on, on_node};
use support::speaking::{BOT, BotSends, SENT_AT, bot_sends};
use support::{KeptReceiver, OWNER, TOKEN};

// A supergroup, which numbers its messages for everyone, and a group, in which each account numbers its own.
const SUPERGROUP: i64 = -1_001_234_567;
const GROUP: i64 = -4_242;

// The person whose account every send here goes in; their account speaks under the owner's number.
const ACCOUNT: i64 = 31;

// What the fake resident was asked, by its route.
type Asked = Arc<Mutex<Vec<(String, Value)>>>;

// A reader that keeps everything it is asked to send, numbering each message
// from 900 and holding each one's plain words as Telegram would.
fn fake_reader(asked: Asked) -> Router {
  let album_asked = asked.clone();
  let typing_asked = asked.clone();
  let delete_asked = asked.clone();
  let reaction_asked = asked.clone();
  let pin_asked = asked.clone();
  let edit_asked = asked.clone();
  let line_asked = asked.clone();

  Router::new()
    .route(
      "/account/say",
      post(move |Json(body): Json<Value>| async move {
        let mut asked = asked.lock().unwrap();

        asked.push(("say".to_owned(), body.clone()));

        // A passage the account cannot quote is refused as a quote.
        if body["quote"] == "not in the message" {
          return (
            StatusCode::OK,
            Json(json!({ "refused": "quote-refused", "error": "the message does not hold the passage" })),
          );
        }

        // Words saying so are cut off with no answer to tell whether they went, or find the account gone.
        let words = body["text"].as_str().unwrap_or_default();

        if words.contains("cut off") {
          return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "the connection broke" })));
        }

        if words.contains("lapses") {
          return (StatusCode::OK, Json(json!({ "refused": "unavailable", "error": "the account is not connected" })));
        }

        (StatusCode::OK, Json(json!({ "messageId": 899 + asked.len() as i64, "text": body["text"] })))
      }),
    )
    .route(
      "/account/album",
      post(move |Json(body): Json<Value>| async move {
        let mut asked = album_asked.lock().unwrap();
        let count = body["files"].as_array().map_or(0, Vec::len);

        asked.push(("album".to_owned(), body.clone()));

        let first = 899 + asked.len() as i64 * 10;
        let ids: Vec<i64> = (0..count as i64).map(|at| first + at).collect();
        let texts: Vec<&str> =
          (0..count).map(|at| if at == 0 { body["caption"].as_str().unwrap_or_default() } else { "" }).collect();

        Json(json!({ "ids": ids, "texts": texts }))
      }),
    )
    .route(
      "/account/typing",
      post(move |Json(body): Json<Value>| async move {
        typing_asked.lock().unwrap().push(("typing".to_owned(), body));
        Json(json!({}))
      }),
    )
    // The account holds a line under 900 alone.
    .route(
      "/account/delete",
      post(move |Json(body): Json<Value>| async move {
        let held = body["messageId"] == 900;

        delete_asked.lock().unwrap().push(("delete".to_owned(), body));

        if held {
          Json(json!({}))
        } else {
          Json(json!({ "refused": "gone", "error": "no line under that number" }))
        }
      }),
    )
    .route(
      "/account/reaction",
      post(move |Json(body): Json<Value>| async move {
        let held = body["messageId"] == 900;

        reaction_asked.lock().unwrap().push(("reaction".to_owned(), body));

        if held {
          Json(json!({}))
        } else {
          Json(json!({ "refused": "gone", "error": "no line under that number" }))
        }
      }),
    )
    // A pin of 900 is answered with the service message 77, an unpin with none.
    .route(
      "/account/pin",
      post(move |Json(body): Json<Value>| async move {
        let held = body["messageId"] == 900;
        let on = body["on"] == true;

        pin_asked.lock().unwrap().push(("pin".to_owned(), body));

        if held {
          Json(json!({ "messageId": on.then_some(77) }))
        } else {
          Json(json!({ "refused": "gone", "error": "no line under that number" }))
        }
      }),
    )
    // 900 is the owner's own line, saying "same" already; 901 is someone else's.
    .route(
      "/account/edit",
      post(move |Json(body): Json<Value>| async move {
        let id = body["messageId"].as_i64();
        let text = body["text"].clone();

        edit_asked.lock().unwrap().push(("edit".to_owned(), body));

        match id {
          Some(900) => Json(json!({ "messageId": 900, "text": text, "edited": text != "same" })),
          Some(901) => Json(json!({ "refused": "not-own", "error": "not the account's own" })),
          _ => Json(json!({ "refused": "gone", "error": "no line under that number" })),
        }
      }),
    )
    // The account holds one line of the bot's at any second, one of a person's saying "hello there" and those
    // saying nothing, all under 900.
    .route(
      "/account/line",
      post(move |Json(body): Json<Value>| async move {
        let found = body["senderId"] == BOT
          || body["words"] == words_hash("hello there")
          || body["words"] == words_hash("");

        line_asked.lock().unwrap().push(("line".to_owned(), body));

        if found {
          Json(json!({ "messageId": 900 }))
        } else {
          Json(json!({ "refused": "gone", "error": "no such line" }))
        }
      }),
    )
}

// The provider over a Bot API stand-in and, where one is asked for, a fake reader: the provider, the bot
// account it speaks and reads as, the stand-in, and what the reader was asked.
struct Standing {
  node: Arc<StandInNode>,
  provider: TelegramProvider,
  telegram: Arc<Telegram>,
  bot: Arc<BotSends>,
  asked: Asked,
}

// A resident whose account is not connected: every send it is asked is refused as Telegram's not reachable.
fn down_reader() -> Router {
  Router::new().fallback(|| async {
    Json(json!({ "refused": "unavailable", "error": "the account is not connected" }))
  })
}

async fn standing(reader: Option<bool>) -> Standing {
  let asked: Asked = Arc::default();
  let bot = BotSends::new();
  let seen = Arc::new(Seen::in_memory());
  let telegram = Telegram::new(
    TOKEN,
    &bot_sends(bot.clone()).await,
    None,
    seen.clone(),
    Arc::new(FileIds::in_memory()),
    std::path::PathBuf::from("spool"),
  );
  let node = match reader {
    Some(true) => StandInNode::with(Some(fake_reader(asked.clone()))).await,
    Some(false) => StandInNode::with(Some(down_reader())).await,
    None => StandInNode::with(None).await,
  };
  let accounts = accounts(node.clone(), &[OWNER]);

  listed_on(&accounts, ACCOUNT, NODE);

  match reader {
    Some(true) => connected(&accounts, ACCOUNT, OWNER),
    Some(false) => node.answering(
      "ensure",
      json!({ "ok": true, "resident": "running", "state": { "connected": false, "reason": "the account is not connected", "me": OWNER } }),
    ),
    // An account not signed in yet: the sign-in run asks Telegram for a code.
    None => node.answering("sign-in", json!({ "ok": false, "code": "code-sent" })),
  }

  let telegram = Arc::new(telegram.with_own(accounts.own().clone()));
  let provider = TelegramProvider::new(
    telegram.clone(),
    Sending::default(),
    seen,
    Arc::default(),
    accounts,
    Arc::new(KeptAvatars::in_folder(std::path::PathBuf::from("avatars"))),
  );

  Standing {
    node,
    provider,
    telegram,
    bot,
    asked,
  }
}

fn text(room: i64, mode: Option<ChatVoice>, words: &str) -> ChatSendRequest {
  ChatSendRequest {
    mode,
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    reply_to_message_id: Some(5),
    ..ChatSendRequest::new(
      room,
      ChatSend::Text {
        text: words.to_owned(),
        silent: false,
        fold: false,
        mentions: Vec::new(),
      },
    )
  }
}

fn as_owner(room: i64, words: &str) -> ChatSendRequest {
  text(room, Some(ChatVoice::HumanReader), words)
}

// An agent's name tag, as the receiver hands every send in the avatar's voice one.
const NAME_TAG: &str = "\u{1F916} Agent A ";

fn as_avatar(room: i64, words: &str) -> ChatSendRequest {
  ChatSendRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    prefix: Some(NAME_TAG.to_owned()),
    ..text(room, Some(ChatVoice::HumanAvatar), words)
  }
}

// A provider's mode by its voice: its standing and its reason.
fn standing_of(provider: &TelegramProvider, voice: ChatVoice) -> (ChatModeStanding, Option<String>) {
  let mode = provider
    .modes()
    .into_iter()
    .find(|mode| mode.voice == voice)
    .expect("the mode is declared");

  (mode.standing, mode.reason)
}

// The refusal of a send that certainly put nothing out.
fn not_ready() -> ChatRefusal {
  ChatRefusal::NotReady {
    label: POLICY.telegram.label.clone(),
  }
}

// A message the bot account reads in a room, from the owner's number.
fn from_owner(room: i64, message_id: i64, words: &str) -> Value {
  json!({ "message_id": message_id, "date": 1_700_000_000, "chat": { "id": room, "type": "group" },
    "from": { "id": OWNER, "is_bot": false, "first_name": "Owner" }, "text": words })
}

// The service message of a pin the bot account reads in a room, from the owner's number.
fn pin_from_owner(room: i64, message_id: i64) -> Value {
  json!({ "message_id": message_id, "date": 1_700_000_000, "chat": { "id": room, "type": "group" },
    "from": { "id": OWNER, "is_bot": false, "first_name": "Owner" },
    "pinned_message": { "message_id": 900, "date": 1_700_000_000, "chat": { "id": room, "type": "group" },
      "text": "pinned words" } })
}

// One act in the account on a message, in `voice`.
fn act(room: i64, voice: ChatVoice, send: ChatSend) -> ChatSendRequest {
  ChatSendRequest {
    mode: Some(voice),
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    ..ChatSendRequest::new(room, send)
  }
}

fn pin(message_id: i64, on: bool) -> ChatSend {
  ChatSend::Pin {
    message_id,
    on,
    silent: true,
  }
}

fn edit(message_id: i64, text: &str) -> ChatSend {
  ChatSend::Edit {
    message_id,
    text: text.to_owned(),
  }
}

fn went(message_id: i64) -> ChatSendResult {
  ChatSendResult::Sent(ChatSent {
    message_id: Some(message_id),
    missed: Vec::new(),
  })
}

fn handed_ids(receiver: &KeptReceiver) -> Vec<i64> {
  receiver
    .handed
    .lock()
    .unwrap()
    .iter()
    .filter_map(|(_, body)| body["messageId"].as_i64())
    .collect()
}

#[tokio::test]
async fn the_owner_s_words_go_through_the_reader_in_the_parts_and_markup_the_bot_s_send_takes_never_by_the_bot()
 {
  let up = standing(Some(true)).await;
  let words = format!("**Bold** words\n\n{}", "a ".repeat(2100));
  let parts = text_parts(&words, false);

  assert!(parts.len() > 1, "the words take several parts");
  assert_eq!(
    up.provider.send(as_owner(SUPERGROUP, &words)).await.unwrap(),
    ChatSendResult::Sent(ChatSent {
      message_id: Some(900),
      missed: Vec::new()
    })
  );
  assert!(up.bot.asked().is_empty(), "the bot sent nothing: {:?}", up.bot.methods());

  let asked = up.asked.lock().unwrap().clone();

  assert_eq!(asked.len(), parts.len());

  for (at, ((route, body), part)) in asked.iter().zip(&parts).enumerate() {
    assert_eq!(route, "say");
    assert_eq!(body["chatId"], SUPERGROUP);
    assert_eq!(body["text"], part.plain);
    assert_eq!(body["markup"], json!(part.markup));
    assert_eq!(body["silent"], false);
    assert_eq!(body["replyToMessageId"], if at == 0 { json!(5) } else { Value::Null });
  }

  assert_eq!(
    asked[0].1["markup"].as_str().map(|markup| markup.starts_with("<b>Bold</b>")),
    Some(true)
  );
}

#[tokio::test]
async fn the_people_the_owner_s_words_name_go_through_the_reader_as_links_to_their_own_address() {
  let up = standing(Some(true)).await;
  let mut request = as_owner(SUPERGROUP, "hi Ada and \u{1F600} Bo");

  request.send = ChatSend::Text {
    text: "hi Ada and \u{1F600} Bo".to_owned(),
    silent: false,
    fold: false,
    mentions: vec![
      ChatMention {
        offset: 3,
        length: 3,
        person: 42,
      },
      ChatMention {
        offset: 14,
        length: 2,
        person: 43,
      },
    ],
  };

  assert!(matches!(up.provider.send(request).await.unwrap(), ChatSendResult::Sent(_)));

  let asked = up.asked.lock().unwrap().clone();

  assert_eq!(asked.len(), 1);
  assert_eq!(
    asked[0].1["markup"],
    "hi <a href=\"tg://user?id=42\">Ada</a> and \u{1F600} <a href=\"tg://user?id=43\">Bo</a>"
  );
  assert_eq!(asked[0].1["text"], "hi Ada and \u{1F600} Bo");
}

fn quoting(passage: &str, words: &str) -> ChatSendRequest {
  ChatSendRequest {
    quoted_passage: Some(passage.to_owned()),
    ..as_owner(SUPERGROUP, words)
  }
}

#[tokio::test]
async fn a_passage_the_owner_quotes_goes_through_the_reader_with_the_first_part_alone() {
  let up = standing(Some(true)).await;
  let words = format!("{}\n\n{}", "a".repeat(3_000), "b".repeat(3_000));

  assert!(matches!(
    up.provider.send(quoting("a passage", &words)).await.unwrap(),
    ChatSendResult::Sent(_)
  ));

  let asked = up.asked.lock().unwrap().clone();

  assert!(asked.len() > 1, "the words go in more than one part");
  assert_eq!(asked[0].1["quote"], "a passage");
  assert_eq!(asked[0].1["replyToMessageId"], 5);

  for (_, body) in &asked[1..] {
    assert_eq!(body["quote"], Value::Null);
  }

  let plain = up.provider.send(as_owner(SUPERGROUP, "hello")).await.unwrap();
  let asked = up.asked.lock().unwrap().clone();

  assert!(matches!(plain, ChatSendResult::Sent(_)));
  assert_eq!(asked.last().unwrap().1["quote"], Value::Null);
}

#[tokio::test]
async fn a_passage_the_account_cannot_quote_goes_again_as_a_whole_reply_with_the_passage_written_into_it() {
  let up = standing(Some(true)).await;
  let mut request = quoting("not in the message", "an answer");

  request.send = ChatSend::Text {
    text: "ask Ada".to_owned(),
    silent: false,
    fold: false,
    mentions: vec![ChatMention {
      offset: 4,
      length: 3,
      person: 42,
    }],
  };

  assert!(matches!(up.provider.send(request).await.unwrap(), ChatSendResult::Sent(_)));

  let asked = up.asked.lock().unwrap().clone();

  assert_eq!(asked.len(), 2);
  assert_eq!(asked[0].1["quote"], "not in the message");
  assert_eq!(asked[1].1["quote"], Value::Null);
  assert_eq!(asked[1].1["replyToMessageId"], 5);
  assert_eq!(
    asked[1].1["markup"],
    "<blockquote>not in the message</blockquote>\n\nask <a href=\"tg://user?id=42\">Ada</a>"
  );
}

#[test]
fn a_name_is_written_as_a_link_with_its_marks_kept_and_a_span_that_does_not_stand_is_left_as_words() {
  let mention = |offset, length, person| ChatMention {
    offset,
    length,
    person,
  };

  assert_eq!(mentioning("x A*B y", &[mention(2, 3, 7)]), "x [A\\*B](tg://user?id=7) y");
  assert_eq!(mentioning("ab", &[mention(0, 0, 1), mention(1, 5, 2)]), "ab");
  assert_eq!(mentioning("\u{1F600}a", &[mention(1, 1, 3)]), "\u{1F600}a", "not inside a character");
  assert_eq!(mentioning("abcd", &[mention(0, 3, 1), mention(2, 2, 2)]), "[abc](tg://user?id=1)d");
}

#[tokio::test]
async fn the_owner_s_files_go_through_the_reader_a_document_kept_whole_whatever_its_name() {
  let up = standing(Some(true)).await;

  // The basic group is read through the account, so the number the send answers is the account's.
  up.provider.accounts().claims_basic(GROUP, ACCOUNT);
  let document = ChatSendRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    mode: Some(ChatVoice::HumanReader),
    ..ChatSendRequest::new(
      GROUP,
      ChatSend::Document {
        bytes: vec![1, 2, 3].into(),
        file_name: "scan.jpg".to_owned(),
      },
    )
  };

  assert_eq!(
    up.provider.send(document).await.unwrap(),
    ChatSendResult::Sent(ChatSent {
      message_id: Some(909),
      missed: Vec::new()
    })
  );
  assert!(up.bot.asked().is_empty());

  let asked = up.asked.lock().unwrap().clone();

  assert_eq!(asked[0].0, "album");
  assert_eq!(
    asked[0].1["files"],
    json!([{ "name": "scan.jpg", "mime": "application/octet-stream", "bytes": "AQID" }])
  );
  assert_eq!(asked[0].1["caption"], "");
  assert_eq!(asked[0].1["captionMarkup"], Value::Null);

  let sticker = ChatSendRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    mode: Some(ChatVoice::HumanReader),
    ..ChatSendRequest::new(
      GROUP,
      ChatSend::Sticker(ChatSticker::Emoji {
        emoji: "x".to_owned(),
      }),
    )
  };

  assert_eq!(
    up.provider.send(sticker).await.unwrap(),
    ChatSendResult::Refused(POLICY.owner_verb("sticker"))
  );
}

#[tokio::test]
async fn the_owner_s_voice_message_goes_through_the_reader_as_one_sound_with_its_words() {
  let up = standing(Some(true)).await;

  up.provider.accounts().claims_basic(GROUP, ACCOUNT);
  let voice = ChatSend::Voice {
    audio: b"OggS sound".to_vec().into(),
    said: "what is said".to_owned(),
    caption: Some("the words".to_owned()),
    transcript: None,
  };

  up.provider.send(act(GROUP, ChatVoice::HumanReader, voice)).await.unwrap();
  assert!(up.bot.asked().is_empty());

  let asked = up.asked.lock().unwrap().clone();

  assert_eq!(asked.len(), 1);
  assert_eq!(asked[0].1["files"][0]["name"], "voice.ogg");
  assert_eq!(asked[0].1["files"][0]["mime"], "audio/ogg");
  assert_eq!(asked[0].1["caption"], "the words");
}

#[tokio::test]
async fn a_send_in_no_voice_or_the_bot_s_goes_by_the_bot_and_never_through_the_reader() {
  let up = standing(Some(true)).await;

  for mode in [None, Some(ChatVoice::BotAccount)] {
    up.bot.answering(|_| None);

    assert_eq!(
      up.provider.send(text(SUPERGROUP, mode, "hello")).await.unwrap(),
      ChatSendResult::Sent(ChatSent {
        message_id: Some(500),
        missed: Vec::new()
      })
    );
    assert_eq!(up.bot.methods(), ["sendMessage"]);
  }

  assert!(up.asked.lock().unwrap().is_empty(), "the reader was asked nothing");
}

/// A send in a person's voice goes in their account alone: refused with the account's own reason while its resident
/// does not have it connected, and, for an account not signed in yet, with the sign-in's own refusal once the
/// sign-in run asked Telegram for a code; never by the bot.
#[tokio::test]
async fn a_person_s_send_is_refused_while_their_account_is_not_connected_and_never_goes_by_the_bot() {
  let down = standing(Some(false)).await;

  assert_eq!(
    down.provider.send(as_owner(SUPERGROUP, "hello")).await.unwrap(),
    ChatSendResult::Refused(not_ready())
  );
  assert!(down.bot.asked().is_empty());
  assert!(down.asked.lock().unwrap().is_empty());

  let none = standing(None).await;

  assert_eq!(
    none.provider.send(as_owner(SUPERGROUP, "hello")).await.unwrap(),
    ChatSendResult::Refused(POLICY.person(&POLICY.people.code_sent, &[]))
  );
  assert!(none.bot.asked().is_empty());

  // A send in a person's voice that names no messenger account goes in no account at all.
  let unnamed = ChatSendRequest {
    messenger_account: None,
    ..as_owner(SUPERGROUP, "hello")
  };

  assert!(matches!(
    standing(Some(true)).await.provider.send(unnamed).await.unwrap(),
    ChatSendResult::Refused(bmo_chat::ChatRefusal::AccountUnavailable { .. })
  ));
}

#[tokio::test]
async fn the_echo_of_the_owner_s_send_is_not_handed_over_again_by_number_or_by_words_where_numbers_differ()
{
  let up = standing(Some(true)).await;
  let (receiver, _heard) = KeptReceiver::new();

  assert!(numbered_for_everyone(SUPERGROUP));
  assert!(!numbered_for_everyone(GROUP));
  assert!(!numbered_for_everyone(OWNER));

  // A supergroup: the bot reads the message under the number the account gave it.
  up.provider.send(as_owner(SUPERGROUP, "hello")).await.unwrap();
  up.telegram
    .message(receiver.clone(), from_owner(SUPERGROUP, 900, "hello"))
    .await
    .unwrap();
  // The same words typed again on the phone are the owner's own, and go.
  up.telegram
    .message(receiver.clone(), from_owner(SUPERGROUP, 950, "hello"))
    .await
    .unwrap();

  // A group: the bot numbers the message its own way, and the words find it.
  up.provider.send(as_owner(GROUP, "see you")).await.unwrap();
  up.telegram
    .message(receiver.clone(), from_owner(GROUP, 7_000, "something else"))
    .await
    .unwrap();
  up.telegram
    .message(receiver.clone(), from_owner(GROUP, 7_001, "see you"))
    .await
    .unwrap();
  up.telegram
    .message(receiver.clone(), from_owner(GROUP, 7_002, "see you"))
    .await
    .unwrap();

  assert_eq!(handed_ids(&receiver), [950, 7_000, 7_002]);
}

/// In a basic group the account's numbers are not the room's, so the send answers none; the bot account's reading of
/// the line tells its number under the send's tag.
#[tokio::test]
async fn a_line_sent_into_a_basic_group_is_told_under_the_number_the_bot_reads_it_by() {
  let up = standing(Some(true)).await;
  let (receiver, _heard) = KeptReceiver::new();
  let mut request = as_owner(GROUP, "see you");

  request.tag = Some("41".to_owned());

  let sent = up.provider.send(request).await.unwrap();

  assert!(
    matches!(
      &sent,
      ChatSendResult::Sent(ChatSent {
        message_id: None,
        ..
      })
    ),
    "{sent:?}"
  );
  up.telegram
    .message(receiver.clone(), from_owner(GROUP, 7_001, "see you"))
    .await
    .unwrap();

  assert_eq!(handed_ids(&receiver), [7_001]);
  assert_eq!(receiver.held.lock().unwrap()[&(GROUP, 7_001)].context.tag.as_deref(), Some("41"));
}

/// The avatar stands on the account alone: active while the reader has it connected, and inactive with
/// the reader's reason, the same as the owner's own voice, where it does not or no reader stands.
#[tokio::test]
async fn the_avatar_is_declared_active_only_while_the_owner_s_account_stands_and_names_the_reader_s_reason_otherwise()
 {
  let up = standing(Some(true)).await;

  assert_eq!(standing_of(&up.provider, ChatVoice::HumanAvatar), (ChatModeStanding::Active, None));

  let down = standing(Some(false)).await;
  let not_connected = (
    ChatModeStanding::Inactive,
    Some(format!("account {ACCOUNT}: the account is not connected")),
  );

  assert_eq!(
    down.provider.send(as_avatar(SUPERGROUP, "hello")).await.unwrap(),
    ChatSendResult::Refused(not_ready())
  );
  assert_eq!(standing_of(&down.provider, ChatVoice::HumanAvatar), not_connected);
  assert_eq!(standing_of(&down.provider, ChatVoice::HumanReader), not_connected);
  assert_eq!(standing_of(&down.provider, ChatVoice::BotAccount), (ChatModeStanding::Active, None));
  assert!(down.bot.asked().is_empty(), "the avatar never goes by the bot");

  let none = standing(None).await;

  assert_eq!(
    standing_of(&none.provider, ChatVoice::HumanAvatar),
    (ChatModeStanding::Inactive, Some("no person's account is listed to be read".to_owned()))
  );
}

/// The avatar's words go through the account, every part behind the send's prefix, plain as it stands and
/// in the markup escaped, with words already behind it not put behind it twice; a file sent bare carries the
/// prefix alone as its caption; words with no prefix are refused; the owner's own words carry none.
#[tokio::test]
async fn the_avatar_s_every_part_carries_the_prefix_and_the_owner_s_own_words_carry_none() {
  let up = standing(Some(true)).await;
  let prefix = NAME_TAG;
  let words = format!("**Bold** <words>\n\n{}", "a ".repeat(2100));

  assert!(matches!(
    up.provider.send(as_avatar(SUPERGROUP, &words)).await.unwrap(),
    ChatSendResult::Sent(_)
  ));
  up.provider.send(as_avatar(SUPERGROUP, &format!("{prefix}once"))).await.unwrap();
  up.provider
    .send(ChatSendRequest {
      account_id: Some(ACCOUNT),
      messenger_account: Some(on_node()),
      prefix: Some("<agent> ".to_owned()),
      ..as_avatar(SUPERGROUP, "**own** prefix")
    })
    .await
    .unwrap();
  up.provider
    .send(ChatSendRequest {
      account_id: Some(ACCOUNT),
      messenger_account: Some(on_node()),
      mode: Some(ChatVoice::HumanAvatar),
      prefix: Some(NAME_TAG.to_owned()),
      ..ChatSendRequest::new(
        GROUP,
        ChatSend::Document {
          bytes: vec![1, 2, 3].into(),
          file_name: "notes.txt".to_owned(),
        },
      )
    })
    .await
    .unwrap();
  up.provider.send(as_owner(SUPERGROUP, &words)).await.unwrap();
  // Words in the avatar's voice behind no prefix would read as the owner's own, so none go out.
  for blank in [None, Some(" ".to_owned())] {
    assert_eq!(
      up.provider
        .send(ChatSendRequest {
          account_id: Some(ACCOUNT),
          messenger_account: Some(on_node()),
          prefix: blank,
          ..as_avatar(SUPERGROUP, "unmarked")
        })
        .await
        .unwrap(),
      ChatSendResult::Refused(POLICY.avatar_unprefixed())
    );
  }
  assert!(up.bot.asked().is_empty(), "the bot sent nothing: {:?}", up.bot.methods());

  let asked = up.asked.lock().unwrap().clone();
  let says: Vec<&Value> = asked.iter().filter(|(route, _)| route == "say").map(|(_, body)| body).collect();
  let parts = text_parts(&words, false).len();
  let avatar_parts = says.len() - 2 - parts;

  assert!(avatar_parts > 1, "the avatar's words take several parts");

  for said in &says[..avatar_parts] {
    let plain = said["text"].as_str().unwrap();
    let markup = said["markup"].as_str().unwrap_or(plain);

    assert!(plain.starts_with(prefix), "{plain:.40}");
    assert!(markup.starts_with(prefix), "{markup:.40}");
    assert!(!plain[prefix.len()..].starts_with(prefix.trim_end()), "never doubled");
  }

  assert_eq!(
    says[0]["markup"].as_str().map(|markup| markup.contains("<b>Bold</b> &lt;words&gt;")),
    Some(true)
  );
  assert_eq!(says[avatar_parts]["text"], format!("{prefix}once"));
  assert_eq!(says[avatar_parts + 1]["text"], "<agent> own prefix");
  assert_eq!(says[avatar_parts + 1]["markup"], "&lt;agent&gt; <b>own</b> prefix");

  for said in &says[avatar_parts + 2..] {
    assert!(
      !said["text"].as_str().unwrap().starts_with(prefix.trim_end()),
      "the owner's words carry no prefix"
    );
  }

  let album = asked.iter().find(|(route, _)| route == "album").map(|(_, body)| body).unwrap();

  assert_eq!(album["caption"], prefix);
}

/// The typing mark and a delete in the account go through the reader, and a delete of a number the
/// account holds no line under is refused as gone.
#[tokio::test]
async fn the_avatar_s_typing_mark_and_delete_go_through_the_owner_s_account() {
  let up = standing(Some(true)).await;
  let act = |send: ChatSend| ChatSendRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    mode: Some(ChatVoice::HumanAvatar),
    ..ChatSendRequest::new(GROUP, send)
  };

  assert_eq!(
    up.provider.send(act(ChatSend::Typing { on: true })).await.unwrap(),
    ChatSendResult::Sent(ChatSent {
      message_id: None,
      missed: Vec::new()
    })
  );
  assert_eq!(
    up.provider.send(act(ChatSend::Delete { message_id: 900 })).await.unwrap(),
    ChatSendResult::Sent(ChatSent {
      message_id: Some(900),
      missed: Vec::new()
    })
  );
  assert_eq!(
    up.provider.send(act(ChatSend::Delete { message_id: 901 })).await.unwrap(),
    ChatSendResult::Refused(POLICY.message_gone("no line under that number"))
  );
  assert!(up.bot.asked().is_empty());
  assert_eq!(
    up.asked.lock().unwrap().clone(),
    [
      ("typing".to_owned(), json!({ "chatId": GROUP, "on": true })),
      ("delete".to_owned(), json!({ "chatId": GROUP, "messageId": 900 })),
      ("delete".to_owned(), json!({ "chatId": GROUP, "messageId": 901 })),
    ]
  );
}

/// The owner's reaction goes on in his own account through the reader, never by the bot, and is taken off the same
/// way; one on a number the account holds no line under is refused as gone, and the avatar's is refused, since
/// nothing on a reaction could mark it as the agent's.
#[tokio::test]
async fn the_owner_s_reaction_goes_on_in_his_account_and_the_avatar_s_is_refused() {
  let up = standing(Some(true)).await;
  let react = |voice: ChatVoice, message_id: i64, emoji: &str| ChatSendRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    mode: Some(voice),
    ..ChatSendRequest::new(
      GROUP,
      ChatSend::Reaction {
        message_id,
        emoji: emoji.to_owned(),
      },
    )
  };
  let went = ChatSendResult::Sent(ChatSent {
    message_id: Some(900),
    missed: Vec::new(),
  });

  assert_eq!(up.provider.send(react(ChatVoice::HumanReader, 900, "👍")).await.unwrap(), went);
  assert_eq!(up.provider.send(react(ChatVoice::HumanReader, 900, "")).await.unwrap(), went);
  assert_eq!(
    up.provider.send(react(ChatVoice::HumanReader, 901, "👍")).await.unwrap(),
    ChatSendResult::Refused(POLICY.message_gone("no line under that number"))
  );
  assert_eq!(
    up.provider.send(react(ChatVoice::HumanAvatar, 900, "👍")).await.unwrap(),
    ChatSendResult::Refused(POLICY.avatar_unmarked("reaction"))
  );
  assert!(up.bot.asked().is_empty());
  assert_eq!(
    up.asked.lock().unwrap().clone(),
    [
      ("reaction".to_owned(), json!({ "chatId": GROUP, "messageId": 900, "emoji": "👍" })),
      ("reaction".to_owned(), json!({ "chatId": GROUP, "messageId": 900, "emoji": "" })),
      ("reaction".to_owned(), json!({ "chatId": GROUP, "messageId": 901, "emoji": "👍" })),
    ]
  );
}

/// The owner's pin goes on in his own account through the reader, never by the bot, quietly where the send asks,
/// and comes off the same way; one of a number the account holds no line under is refused as gone, and the
/// avatar's is refused, since nothing on a pin could mark it as the agent's.
#[tokio::test]
async fn the_owner_s_pin_goes_on_in_his_account_and_the_avatar_s_is_refused() {
  let up = standing(Some(true)).await;

  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanReader, pin(900, true))).await.unwrap(),
    went(900)
  );
  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanReader, pin(900, false))).await.unwrap(),
    went(900)
  );
  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanReader, pin(901, true))).await.unwrap(),
    ChatSendResult::Refused(POLICY.message_gone("no line under that number"))
  );
  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanAvatar, pin(900, true))).await.unwrap(),
    ChatSendResult::Refused(POLICY.avatar_unmarked("pin"))
  );
  assert!(up.bot.asked().is_empty());
  assert_eq!(
    up.asked.lock().unwrap().clone(),
    [
      (
        "pin".to_owned(),
        json!({ "chatId": GROUP, "messageId": 900, "on": true, "silent": true })
      ),
      (
        "pin".to_owned(),
        json!({ "chatId": GROUP, "messageId": 900, "on": false, "silent": true })
      ),
      (
        "pin".to_owned(),
        json!({ "chatId": GROUP, "messageId": 901, "on": true, "silent": true })
      ),
    ]
  );
}

/// The owner's edit of his own line goes through the reader as one message in the dialect's markup, never by the
/// bot; one of a line not his own is refused with the policy's reason, and the avatar's is refused.
#[tokio::test]
async fn the_owner_s_edit_goes_in_his_account_in_the_dialect_s_markup_and_the_avatar_s_is_refused() {
  let up = standing(Some(true)).await;
  let words = "**Bold** again";
  let part = caption(words);

  assert!(part.markup.is_some(), "the words carry marks");
  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanReader, edit(900, words))).await.unwrap(),
    went(900)
  );
  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanReader, edit(901, words))).await.unwrap(),
    ChatSendResult::Refused(POLICY.not_own_line())
  );
  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanAvatar, edit(900, words))).await.unwrap(),
    ChatSendResult::Refused(POLICY.avatar_edit())
  );
  assert!(up.bot.asked().is_empty());
  assert_eq!(
    up.asked.lock().unwrap().clone(),
    [
      (
        "edit".to_owned(),
        json!({ "chatId": GROUP, "messageId": 900, "text": part.plain, "markup": part.markup })
      ),
      (
        "edit".to_owned(),
        json!({ "chatId": GROUP, "messageId": 901, "text": part.plain, "markup": part.markup })
      ),
    ]
  );
}

/// What the owner's edit and pin show the bot account is their echo, not handed over: an edit by its words where
/// the room numbers messages per account, a pin's service message by its number where the room numbers them for
/// everyone. An edit that changed nothing and an unpin are not noted, so the owner's own doing after them goes.
#[tokio::test]
async fn the_echo_of_the_owner_s_edit_and_pin_is_not_handed_over_again() {
  let up = standing(Some(true)).await;
  let (receiver, _heard) = KeptReceiver::new();
  let edited = |id: i64, words: &str| {
    let mut message = from_owner(GROUP, id, words);

    message["edit_date"] = json!(1_700_000_100);
    message
  };

  // A group: the bot knows the edited line by a number of its own, and the words find the note.
  up.provider
    .send(act(GROUP, ChatVoice::HumanReader, edit(900, "fixed words")))
    .await
    .unwrap();
  up.telegram.edited(receiver.clone(), edited(7_100, "fixed words")).await.unwrap();
  // An edit to the words the line already said is noted for nothing: the same words edited again go.
  up.provider.send(act(GROUP, ChatVoice::HumanReader, edit(900, "same"))).await.unwrap();
  up.telegram.edited(receiver.clone(), edited(7_101, "same")).await.unwrap();

  // A supergroup: the pin's service message comes under the number the account gave it.
  up.provider.send(act(SUPERGROUP, ChatVoice::HumanReader, pin(900, true))).await.unwrap();
  up.telegram.message(receiver.clone(), pin_from_owner(SUPERGROUP, 76)).await.unwrap();
  up.telegram.message(receiver.clone(), pin_from_owner(SUPERGROUP, 77)).await.unwrap();
  // An unpin writes no service message, so a pin the owner makes on his phone after it goes.
  up.provider.send(act(GROUP, ChatVoice::HumanReader, pin(900, false))).await.unwrap();
  up.telegram.message(receiver.clone(), pin_from_owner(GROUP, 7_102)).await.unwrap();

  assert_eq!(handed_ids(&receiver), [7_101, 76, 7_102]);
}

// A message the bot account reads in a room, from a person's number.
fn from_person(room: i64, message_id: i64, sender: i64, words: &str) -> Value {
  json!({ "message_id": message_id, "date": 1_700_000_000, "chat": { "id": room, "type": "group" },
    "from": { "id": sender, "is_bot": false, "first_name": "Someone" }, "text": words })
}

/// In a room each account numbers apart, a reply or an act on a line the bot account read or sent reaches the
/// person's account under that account's own number, found by the line's stamp; a number the provider cannot line
/// up with a line there is refused as gone before the account is asked to act, and a reply to it is refused.
#[tokio::test]
async fn a_reply_or_an_act_on_a_line_the_bot_account_numbered_reaches_the_owner_s_account_by_its_stamp() {
  let up = standing(Some(true)).await;
  let (receiver, _heard) = KeptReceiver::new();
  let reply = |reply_to: i64| ChatSendRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    reply_to_message_id: Some(reply_to),
    ..as_owner(GROUP, "agreed")
  };
  let stamp = |sender: i64, sent_at: i64, words: &str| json!({ "chatId": GROUP, "senderId": sender, "sentAt": sent_at * 1000, "words": words_hash(words), "place": 0, "of": 1 });

  up.telegram
    .message(receiver.clone(), from_person(GROUP, 7_200, 55, "hello there"))
    .await
    .unwrap();
  up.telegram
    .message(receiver.clone(), from_person(GROUP, 7_201, 55, "the account never saw"))
    .await
    .unwrap();
  // The bot's own answer, numbered as the bot account sent it.
  let answer = up.provider.send(text(GROUP, Some(ChatVoice::BotAccount), "an answer")).await.unwrap();
  let ChatSendResult::Sent(ChatSent {
    message_id: Some(answered),
    ..
  }) = answer
  else {
    panic!("the bot's answer went: {answer:?}");
  };

  up.asked.lock().unwrap().clear();

  let reaction = ChatSend::Reaction {
    message_id: 7_200,
    emoji: "👍".to_owned(),
  };

  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanReader, reaction)).await.unwrap(),
    went(7_200)
  );
  assert_eq!(
    up.provider.send(act(GROUP, ChatVoice::HumanReader, pin(answered, true))).await.unwrap(),
    went(answered)
  );
  assert!(matches!(up.provider.send(reply(7_200)).await.unwrap(), ChatSendResult::Sent(_)));
  assert_eq!(
    up.provider
      .send(act(GROUP, ChatVoice::HumanReader, ChatSend::Delete { message_id: 7_201 }))
      .await
      .unwrap(),
    ChatSendResult::Refused(POLICY.message_gone("no such line"))
  );
  assert_eq!(
    up.provider
      .send(act(GROUP, ChatVoice::HumanReader, edit(7_999, "never read")))
      .await
      .unwrap(),
    ChatSendResult::Refused(POLICY.message_gone(&POLICY.refusals.line_unknown))
  );
  assert_eq!(
    up.provider.send(reply(7_999)).await.unwrap(),
    ChatSendResult::Refused(POLICY.refused(&POLICY.refusals.line_unknown))
  );

  let asked = up.asked.lock().unwrap().clone();
  let routes: Vec<&str> = asked.iter().map(|(route, _)| route.as_str()).collect();

  assert_eq!(routes, ["line", "reaction", "line", "pin", "line", "say", "line"]);
  assert_eq!(asked[0].1, stamp(55, 1_700_000_000, "hello there"));
  assert_eq!(asked[1].1["messageId"], 900);
  assert_eq!(asked[2].1, stamp(BOT, SENT_AT, "an answer"));
  assert_eq!(asked[3].1["messageId"], 900);
  assert_eq!(asked[5].1["replyToMessageId"], 900);
  assert_eq!(asked[6].1, stamp(55, 1_700_000_000, "the account never saw"));
}

/// Two lines the bot account cannot tell apart by stamp, as two captionless photos of one album are: each act on
/// one names its place among them.
#[tokio::test]
async fn a_reply_or_an_act_on_one_of_lines_alike_asks_for_it_by_its_place_among_them() {
  let up = standing(Some(true)).await;
  let (receiver, _heard) = KeptReceiver::new();

  for id in [7_300, 7_301] {
    up.telegram.message(receiver.clone(), from_person(GROUP, id, 55, "")).await.unwrap();
  }

  up.asked.lock().unwrap().clear();

  for (id, place) in [(7_301, 1), (7_300, 0)] {
    let reply = ChatSendRequest {
      account_id: Some(ACCOUNT),
      messenger_account: Some(on_node()),
      reply_to_message_id: Some(id),
      ..as_owner(GROUP, "agreed")
    };
    let reaction = ChatSend::Reaction {
      message_id: id,
      emoji: "👍".to_owned(),
    };

    up.provider.send(reply).await.unwrap();
    up.provider.send(act(GROUP, ChatVoice::HumanReader, reaction)).await.unwrap();
    up.provider.send(act(GROUP, ChatVoice::HumanReader, pin(id, true))).await.unwrap();

    let asked = std::mem::take(&mut *up.asked.lock().unwrap());
    let lines: Vec<&Value> =
      asked.iter().filter(|(route, _)| route == "line").map(|(_, body)| body).collect();
    let line = json!({ "chatId": GROUP, "senderId": 55, "sentAt": 1_700_000_000_000_i64,
      "words": words_hash(""), "place": place, "of": 2 });

    assert_eq!(lines, [&line, &line, &line]);
  }
}

/// A person's typing goes only in their own voice: the owner's in his account whatever account the send names, and
/// another account's, in the bot's voice, refused rather than shown as the bot writing (docs/telegram.md,
/// 「Sends」).
#[tokio::test]
async fn a_typing_mark_for_another_account_is_refused_and_the_owner_s_goes_in_his_account() {
  let up = standing(Some(true)).await;
  let typing = |mode: Option<ChatVoice>| ChatSendRequest {
    mode,
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    ..ChatSendRequest::new(GROUP, ChatSend::Typing { on: true })
  };

  for mode in [None, Some(ChatVoice::BotAccount)] {
    assert_eq!(
      up.provider.send(typing(mode)).await.unwrap(),
      ChatSendResult::Refused(POLICY.typing_account())
    );
  }

  assert_eq!(
    up.provider.send(typing(Some(ChatVoice::HumanReader))).await.unwrap(),
    ChatSendResult::Sent(ChatSent {
      message_id: None,
      missed: Vec::new()
    })
  );
  assert!(up.bot.asked().is_empty());
  assert_eq!(
    up.asked.lock().unwrap().clone(),
    [("typing".to_owned(), json!({ "chatId": GROUP, "on": true }))]
  );
}

#[tokio::test]
async fn a_line_the_avatar_sent_read_back_past_its_echo_is_the_agent_s_own_and_an_unprefixed_one_the_owner_s()
 {
  let up = standing(Some(true)).await;
  let (receiver, _heard) = KeptReceiver::new();
  let prefix = NAME_TAG;

  up.telegram.avatar().learn(prefix);

  // No echo note answers either line, as after the note has gone or a restart.
  up.telegram
    .message(receiver.clone(), from_owner(SUPERGROUP, 960, &format!("{prefix}on my way")))
    .await
    .unwrap();
  up.telegram
    .message(receiver.clone(), from_owner(SUPERGROUP, 961, "typed by hand"))
    .await
    .unwrap();

  let handed = receiver.handed.lock().unwrap().clone();
  let said = |at: usize| {
    let body = &handed[at].1;

    (
      body["senderId"].clone(),
      body["text"].clone(),
      body["context"]["spokenText"].clone(),
      body["mode"].clone(),
    )
  };

  assert_eq!(
    said(0),
    (
      json!(up.telegram.me()),
      json!(format!("{prefix}on my way")),
      json!(format!("{prefix}on my way")),
      json!("human-avatar")
    )
  );
  assert_eq!(
    said(1),
    (json!(OWNER), json!("typed by hand"), json!("typed by hand"), json!("bot-account"))
  );
}

#[tokio::test(start_paused = true)]
async fn a_message_from_the_owner_waits_for_a_send_in_the_owner_s_voice_still_going_into_its_room() {
  let echoes = Arc::new(Echoes::default());
  let going = echoes.going(GROUP);
  let waiting = {
    let echoes = echoes.clone();

    tokio::spawn(async move { echoes.echo(OwnerAct::Said, GROUP, 7_001, "see you").await.is_some() })
  };

  tokio::time::sleep(Duration::from_millis(50)).await;
  assert!(!waiting.is_finished(), "the echo waits for the send");

  echoes.noted(OwnerAct::Said, GROUP, Some(31), "see you");
  drop(going);

  assert!(waiting.await.unwrap());
  // With no send going, a message from the owner nobody noted is the owner's own at once.
  assert_eq!(echoes.echo(OwnerAct::Said, GROUP, 7_002, "see you").await, None);
}

/// A send that never answers holds a room's reads only up to the bound: past it the message read is no send's and
/// goes on, and an echo the send notes once it ends is still known while its note is kept (docs/telegram.md, 「A bot
/// for each supervisor」).
#[tokio::test(start_paused = true)]
async fn a_send_that_never_answers_frees_its_rooms_reads_at_the_bound() {
  let echoes = Arc::new(Echoes::default());
  let going = echoes.going(GROUP);
  let began = tokio::time::Instant::now();

  assert_eq!(echoes.echo(OwnerAct::Said, GROUP, 7_001, "first").await, None);
  assert_eq!(began.elapsed(), WAITS_AT_MOST, "the read waits out the bound and no longer");

  echoes.noted(OwnerAct::Said, GROUP, Some(31), "second");
  drop(going);

  assert!(echoes.echo(OwnerAct::Said, GROUP, 7_002, "second").await.is_some());
}

#[test]
fn files_go_as_the_albums_telegram_takes_a_gif_alone_each_kind_up_to_the_ceiling_in_the_order_their_first_file_came()
 {
  let largest = POLICY.owner.largest_bytes;
  let files = [
    ("one.jpg", "image/jpeg", 10),
    ("paper.pdf", "application/pdf", 10),
    ("moving.gif", "image/gif", 10),
    ("clip.mp4", "video/mp4", 10),
    ("song.mp3", "", 10),
    ("three.png", "", 10),
    ("sheet.webp", "image/webp", 10),
    ("empty.png", "image/png", 0),
    ("huge.mov", "video/quicktime", largest + 1),
    ("big.zip", "application/zip", 12 * 1024 * 1024),
  ];
  let grouped: Vec<Vec<&str>> = albums(&files, |(name, mime, _)| kind_of(mime, name), 2)
    .into_iter()
    .map(|album| album.into_iter().map(|(name, _, _)| name).collect())
    .collect();
  let ceiling = megabytes(largest);

  assert_eq!(
    grouped,
    [
      vec!["one.jpg", "clip.mp4"],
      vec!["paper.pdf", "sheet.webp"],
      vec!["moving.gif"],
      vec!["song.mp3"],
      vec!["three.png", "empty.png"],
      vec!["huge.mov"],
      vec!["big.zip"]
    ]
  );
  assert_eq!(ceiling, "50 MB");
  assert_eq!(
    files.iter().map(|(name, _, size)| refusal(name, *size)).collect::<Vec<_>>(),
    [
      None,
      None,
      None,
      None,
      None,
      None,
      None,
      Some(fill(&POLICY.owner.empty_file, &[("name", "empty.png")])),
      Some(fill(
        &POLICY.owner.too_large,
        &[("name", "huge.mov"), ("size", &ceiling), ("largest", &ceiling)]
      )),
      None
    ]
  );
  assert_eq!(
    ["Two lines\r\nhere", "  old\rmac  ", ""].map(|caption| caption_of(Some(caption))),
    ["Two lines\nhere", "old\nmac", ""]
  );
}

/// A send that certainly put nothing out is answered `not-ready`: the machines out of reach, and the account gone
/// before the first part. Once a part has gone, or where a part may have, the send fails instead.
#[tokio::test]
async fn a_send_is_not_ready_only_where_nothing_of_it_can_have_gone() {
  let up = standing(Some(true)).await;
  let long = |end: &str| format!("{}{end}", "a ".repeat(3_000));

  *up.node.unreached.lock().unwrap() = true;
  assert_eq!(
    up.provider.send(as_owner(SUPERGROUP, "hello")).await.unwrap(),
    ChatSendResult::Refused(not_ready())
  );
  // The message answered is looked up before anything goes.
  let mut answering = as_owner(SUPERGROUP, "hello");

  answering.reply_to_message_id = Some(5);
  assert_eq!(up.provider.send(answering).await.unwrap(), ChatSendResult::Refused(not_ready()));
  assert!(up.asked.lock().unwrap().is_empty());
  *up.node.unreached.lock().unwrap() = false;

  assert_eq!(
    up.provider.send(as_owner(SUPERGROUP, "it lapses")).await.unwrap(),
    ChatSendResult::Refused(not_ready())
  );

  for end in ["cut off", "lapses"] {
    assert!(up.provider.send(as_owner(SUPERGROUP, &long(end))).await.is_err(), "{end}");
  }

  assert!(up.provider.send(as_owner(SUPERGROUP, "cut off")).await.is_err());
}

/// Words that may have gone are known by their echo, handed over under the send's tag so the line is not a new one.
#[tokio::test]
async fn the_echo_of_words_cut_off_on_their_way_carries_the_send_s_tag() {
  let up = standing(Some(true)).await;
  let (receiver, _heard) = KeptReceiver::new();
  let words = format!("{}cut off", "a ".repeat(3_000));
  let mut request = as_owner(GROUP, &words);

  request.tag = Some("41".to_owned());
  assert!(up.provider.send(request).await.is_err());

  let last = text_parts(&words, false).pop().unwrap().plain;

  up.telegram.message(receiver.clone(), from_owner(GROUP, 7_001, &last)).await.unwrap();

  assert_eq!(handed_ids(&receiver), [7_001]);
  assert_eq!(receiver.held.lock().unwrap()[&(GROUP, 7_001)].context.tag.as_deref(), Some("41"));
  let said = up.asked.lock().unwrap().clone();

  assert_eq!([&said[0].1["key"], &said[1].1["key"]], [&json!("41:0"), &json!("41:1")]);
}
