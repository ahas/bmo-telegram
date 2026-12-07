//! The service's handlers for what a resident asks (docs/boundary-api.md, 「The requests the resident queues」): what
//! a person's account read handed on to the receiver under the account's `accountId`, and what the receiver says of
//! the account's rooms, asked here because the service is the only process that talks to another unit. Each request
//! names chats as the account numbers them; the service turns a one-to-one into its band room (docs/people.md,
//! 「Numbers」) and answers for the account the request came from.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use bmo_chat::{
  AvatarChange, ChatAvatarKind, ChatReceiver, FileBody, GatheredPatch, HandedMessage, MessageOrigin,
  MessageReads, PersonPresence, PresenceChange, ReadChange, RoomQuery, TypingMark,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::VIA;
use crate::accounts::{Accounts, Dispatch, basic_group};
use crate::avatar::AvatarLines;
use crate::echoes::{Echoes, OwnerAct};
use crate::kept_avatars::KeptAvatars;
use crate::people::{PumpAnswer, Request};
use crate::person_rooms::PersonRooms;
use crate::policy::POLICY;
use crate::seen::{Seen, Sighted};

/// One hand-over a resident makes: a message, whatever its origin, or the files a message's gathering promised.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Inbound {
  Message {
    room_id: i64,
    message_id: i64,
    message: Box<HandedMessage>,
  },
  Gathered {
    room_id: i64,
    message_id: i64,
    patch: GatheredPatch,
  },
}

/// Why a part the residents run stands down, where it does: the history walk and the word of changed profile
/// pictures, each null while it stands.
#[derive(Debug, Default)]
pub struct Standing {
  history: Mutex<Option<String>>,
  avatars: Mutex<Option<String>>,
}

impl Standing {
  fn set(part: &Mutex<Option<String>>, reason: Option<String>) {
    *part.lock().unwrap_or_else(PoisonError::into_inner) = reason;
  }

  fn read(part: &Mutex<Option<String>>) -> Option<String> {
    part.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }

  /// Why the history walk stands down, or null.
  pub fn history(&self) -> Option<String> {
    Self::read(&self.history)
  }

  /// The history walk standing down for `reason`, or standing again.
  pub fn history_is(&self, reason: Option<String>) {
    Self::set(&self.history, reason);
  }

  /// Why the word of changed profile pictures stands down, or null.
  pub fn avatars(&self) -> Option<String> {
    Self::read(&self.avatars)
  }
}

/// Whether the bot account is in a room, as the provider knows it (docs/telegram.md, 「The rooms」).
#[async_trait]
pub trait Presence: Send + Sync {
  async fn bot_in(&self, chat_id: i64) -> bool;
}

/// What the handlers stand on.
pub struct Seam {
  pub receiver: Arc<dyn ChatReceiver>,
  pub seen: Arc<Seen>,
  pub standing: Arc<Standing>,
  pub presence: Arc<dyn Presence>,
  /// The avatar's lines, so one read back through an account goes on as the agent's own.
  pub avatar: AvatarLines,
  pub accounts: Arc<Accounts>,
  pub person_rooms: Arc<PersonRooms>,
  /// The provider's bots' numbers, its own and every supervisor's: a chat with one is that bot's to read.
  pub bots: BTreeSet<i64>,
  /// What the supervisors' bots sent, so a person's account's reading of it is known as their sends' echo.
  pub bot_sends: Arc<Echoes>,
  pub kept: Arc<KeptAvatars>,
}

/// Whether the receiving side asked for a room to be read: its `read`. Being listened to is no such request.
pub fn read_asked(held: &bmo_chat::ReceiverRoom) -> bool {
  held.read
}

// A failure answered in the protocol's error shape.
fn failed(status: u16, code: &str, error: impl Into<String>) -> (u16, Value) {
  (status, json!({ "code": code, "error": error.into() }))
}

fn bad(why: impl std::fmt::Display) -> (u16, Value) {
  failed(400, "bad-request", why.to_string())
}

fn not_handed(why: impl std::fmt::Display) -> (u16, Value) {
  failed(502, "failed", why.to_string())
}

fn done() -> (u16, Value) {
  (200, json!({}))
}

fn body_of<T: serde::de::DeserializeOwned>(body: &Value) -> Result<T, (u16, Value)> {
  serde_json::from_value(body.clone()).map_err(bad)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Room {
  chat_id: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum PictureKind {
  Room,
  Person,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Picture {
  kind: PictureKind,
  id: i64,
  taken_at: i64,
  bytes: FileBody,
}

#[derive(Deserialize)]
struct Gone {
  kind: PictureKind,
  id: i64,
}

#[derive(Deserialize)]
struct Pictures {
  #[serde(default)]
  pictures: Vec<Picture>,
  #[serde(default)]
  gone: Vec<Gone>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReactionsSeen {
  room_id: i64,
  #[serde(default)]
  message_id: i64,
  #[serde(default)]
  stamp: Option<bmo_chat::MessageStamp>,
  reactions: Vec<bmo_chat::PersonReactions>,
  #[serde(default)]
  whole: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeletedSeen {
  room_id: i64,
  #[serde(default)]
  message_ids: Vec<i64>,
  #[serde(default)]
  stamps: Vec<bmo_chat::MessageStamp>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TypingHeard {
  room_id: i64,
  person_id: i64,
  on: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadsHeard {
  room_id: i64,
  reads: Vec<MessageReadsHeard>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MessageReadsHeard {
  #[serde(default)]
  message_id: i64,
  #[serde(default)]
  stamp: Option<bmo_chat::MessageStamp>,
  readers: u32,
}

#[derive(Deserialize)]
struct PresenceHeard {
  people: Vec<PersonPresence>,
  #[serde(default)]
  whole: bool,
}

impl Seam {
  // Whether a message an account read is the echo of a send of one of the provider's bots: one from a bot's number
  // that answers what that send went out as, by its number or its words as the echo notes are matched. A message
  // read while such a send into its room is still going waits for that send to end, up to the echoes' bound.
  async fn bot_sends_echo(&self, chat: i64, message_id: i64, message: &HandedMessage) -> bool {
    if !message.sender_id.is_some_and(|sender| self.bots.contains(&sender)) {
      return false;
    }

    let words = message.context.spoken_text.as_deref().unwrap_or_default();

    self.bot_sends.echo(OwnerAct::Said, chat, message_id, words).await.is_some()
  }

  /// The room `account`'s chat stands for: a one-to-one's band room, any other chat's own number; none for the chat
  /// with one of the provider's bots, which is that bot's to read, and for the account's own number, which names that
  /// chat with the provider's bot.
  pub fn room_of(&self, account: i64, chat: i64, title: Option<&str>) -> Option<i64> {
    if self.bots.contains(&chat) || self.accounts.me(account) == Some(chat) {
      return None;
    }

    Some(if chat > 0 { self.person_rooms.room_of(account, chat, title) } else { chat })
  }

  /// The chat `account` knows `room` by: its own one-to-one's chat, a group's own number; none for a room of another
  /// account's one-to-one or of the bot's.
  pub fn chat_of(&self, account: i64, room: i64) -> Option<i64> {
    match self.person_rooms.of_room(room) {
      Some(held) if held.group || held.account == account => Some(held.chat),
      Some(_) => None,
      None if room > 0 || room <= crate::dm_rooms::FIRST_ROOM => None,
      None => Some(room),
    }
  }

  // Whether the bot is in a room; a person's band room never holds it.
  async fn bot_in(&self, room: i64) -> bool {
    self.person_rooms.of_room(room).is_none_or(|held| held.group) && self.presence.bot_in(room).await
  }

  /// One request of `account`'s resident answered: the status and body its handler gives.
  pub async fn answer(&self, account: i64, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let route = path.split('?').next().unwrap_or_default();

    match (method, route) {
      ("POST", "/reader/inbound") => self.inbound(account, body).await,
      ("POST", "/reader/listened") => self.listened(account, body).await,
      ("GET", "/reader/rooms") => self.rooms(account),
      ("GET", "/reader/seen") => self.seen(account),
      ("POST", "/reader/avatars") => self.avatars(account, body).await,
      ("POST", "/reader/reactions") => self.reactions(account, body).await,
      ("POST", "/reader/deleted") => self.deleted(account, body).await,
      ("POST", "/reader/typing") => self.typing(account, body).await,
      ("POST", "/reader/presence") => self.presence(body).await,
      ("POST", "/reader/reads") => self.reads(account, body).await,
      _ => failed(404, "not-found", format!("no route {method} {route}")),
    }
  }

  async fn inbound(&self, account: i64, body: &Value) -> (u16, Value) {
    let inbound: Inbound = match body_of(body) {
      Ok(inbound) => inbound,
      Err(answer) => return answer,
    };

    match inbound {
      Inbound::Message {
        room_id: chat,
        message_id,
        mut message,
      } => {
        let Some(room) = self.room_of(account, chat, message.context.room_title.as_deref()) else {
          return done();
        };

        // A basic group is read through one account alone, the first to hand a line of it over, so two accounts'
        // numbers never meet in it.
        if basic_group(chat) && !self.accounts.claims_basic(room, account) {
          return done();
        }

        // A message a supervisor's bot sent is its send's echo, every message of an album alike: the receiving side
        // holds the send already (docs/telegram.md, 「A bot for each supervisor」).
        if self.bot_sends_echo(chat, message_id, &message).await {
          return done();
        }

        let history = message.origin == MessageOrigin::History;

        // A room the bot is not in carries the facts its own answer gives (docs/telegram.md, 「The rooms」): where
        // the receiving side reads it through this account, the account's own number as its identity and no person
        // of a one-to-one; where it does not, no identity and the person of a one-to-one.
        if !self.bot_in(room).await {
          if self.accounts.reads(account, room) {
            message.room.identity = self.accounts.me(account);
            message.room.private_to = None;
          } else {
            message.room.identity = None;
            message.room.private_to = (chat > 0).then_some(chat);
          }
        }

        // A line the avatar sent goes on as the agent's own (docs/telegram.md, 「The avatar」).
        self.avatar.take_as_agent_s(&mut message);

        // A live line is the room's and its sender's sighting; a line of history only tells who spoke in the room.
        if message.origin == MessageOrigin::Live {
          self.seen.message(room, message.sender_id);
        } else {
          self.seen.spoke(room, message.sender_id);
        }

        self.accounts.handed(room, account);

        match self.receiver.hand_over_through(room, message_id, account, *message).await {
          Ok(held) if history => {
            self.standing.history_is(None);
            (200, json!({ "kept": held.created }))
          }
          Ok(_) => done(),
          Err(why) => not_handed(why),
        }
      }
      Inbound::Gathered {
        room_id: chat,
        message_id,
        patch,
      } => {
        let Some(room) = self.room_of(account, chat, None) else {
          return done();
        };

        // The files of a basic group's line are the reading account's alone, as its lines are.
        if basic_group(chat) && !self.accounts.reads_basic(room, account) {
          return done();
        }

        match self.receiver.gathered(room, message_id, patch).await {
          Ok(_) => done(),
          Err(why) => not_handed(why),
        }
      }
    }
  }

  // Whether the receiver listens to a room, and whether its people's words and their typing and presence are the
  // account's to hand over (docs/boundary-api.md, 「The requests the resident queues」).
  async fn listened(&self, account: i64, body: &Value) -> (u16, Value) {
    let asked: Room = match body_of(body) {
      Ok(room) => room,
      Err(answer) => return answer,
    };
    let chat = asked.chat_id;
    let Some(room) = self.room_of(account, chat, None) else {
      return (200, json!({ "listened": false, "people": false, "tells": false }));
    };
    let one_to_one = chat > 0;
    let entry = self.accounts.entry(account, room);
    let listened = match &entry {
      Some(held) => held.listened,
      None if one_to_one => true,
      None => {
        let query = RoomQuery {
          via: VIA.to_owned(),
        };

        match self.receiver.room(room, query).await {
          Ok(held) => held.is_some_and(|held| held.listened),
          Err(_) => true,
        }
      }
    };
    let read = entry.as_ref().is_some_and(read_asked);
    let bot_in = self.bot_in(room).await;
    let people = !bot_in && (one_to_one || read);
    let tells = listened && (bot_in || people);

    (200, json!({ "listened": listened, "people": people, "tells": tells }))
  }

  // The rooms the receiver lists for the account, as the account numbers them, each with its oldest message.
  fn rooms(&self, account: i64) -> (u16, Value) {
    let Some(listed) = self.accounts.listed() else {
      let why = self
        .accounts
        .list_failure()
        .unwrap_or_else(|| "the accounts have not been listed yet".to_owned());

      self.standing.history_is(Some(format!("the history walk stands down: {why}")));
      return failed(503, "not-ready", why);
    };

    self.standing.history_is(None);

    let rooms: Vec<Value> = listed
      .get(&account)
      .map(|held| held.rooms.as_slice())
      .unwrap_or_default()
      .iter()
      .filter_map(|room| {
        let chat = self.chat_of(account, room.id)?;

        Some(json!({
          "chatId": chat,
          "oldestMessageId": room.oldest_message_id,
          "oldestSentAt": room.oldest_sent_at,
        }))
      })
      .collect();

    (200, json!({ "rooms": rooms }))
  }

  // The rooms and the senders seen whose pictures the account may keep, the rooms as the account numbers them: the
  // bot's one-to-one with the account's person under the account's own number, as the resident numbers its chat
  // with the bot, which wears the bot's picture (docs/reader.md, 「Profile pictures」); no other one-to-one of the
  // bot's, being another person's.
  fn seen(&self, account: i64) -> (u16, Value) {
    let Sighted { rooms, people, .. } = self.seen.sighted();
    let me = self.accounts.me(account);
    let rooms: Vec<i64> = rooms
      .into_iter()
      .filter_map(|room| match room {
        room if room > 0 => (Some(room) == me).then_some(room),
        room => self.chat_of(account, room),
      })
      .collect();

    (200, json!({ "rooms": rooms, "people": people }))
  }

  // The pictures a resident took kept, those gone taken down, and word of them carried to the receiver; where it
  // does not take the word, the pictures are kept current all the same and the word stands down.
  async fn avatars(&self, account: i64, body: &Value) -> (u16, Value) {
    let pictures: Pictures = match body_of(body) {
      Ok(pictures) => pictures,
      Err(answer) => return answer,
    };
    let mut rooms = Vec::new();
    let mut people = Vec::new();
    let mut subject = |kind: &PictureKind, id: i64| -> Option<(ChatAvatarKind, i64)> {
      match kind {
        PictureKind::Room => {
          // The account's own number names the bot's one-to-one with its person, as `seen` handed it.
          let room = if Some(id) == self.accounts.me(account) {
            id
          } else {
            self.room_of(account, id, None)?
          };

          rooms.push(room);
          Some((ChatAvatarKind::Room, room))
        }
        PictureKind::Person => {
          people.push(id);
          Some((ChatAvatarKind::Person, id))
        }
      }
    };

    for picture in pictures.pictures {
      let Some((kind, id)) = subject(&picture.kind, picture.id) else { continue };
      let bytes = match picture.bytes.read().await {
        Ok(bytes) => bytes,
        Err(why) => return bad(why),
      };

      if let Err(why) = self.kept.keep(kind, id, picture.taken_at, &bytes) {
        return failed(500, "failed", format!("the picture was not kept: {why}"));
      }
    }

    for gone in pictures.gone {
      let Some((kind, id)) = subject(&gone.kind, gone.id) else { continue };

      if let Err(why) = self.kept.forget(kind, id) {
        return failed(500, "failed", format!("the picture was not taken down: {why}"));
      }
    }

    if rooms.is_empty() && people.is_empty() {
      return done();
    }

    let change = AvatarChange {
      via: VIA.to_owned(),
      room_ids: rooms,
      person_ids: people,
    };
    let reason = self
      .receiver
      .avatars_changed(change)
      .await
      .err()
      .map(|why| format!("word of changed profile pictures stands down: {why}"));

    Standing::set(&self.standing.avatars, reason);
    done()
  }

  async fn reactions(&self, account: i64, body: &Value) -> (u16, Value) {
    let seen: ReactionsSeen = match body_of(body) {
      Ok(seen) => seen,
      Err(answer) => return answer,
    };
    let Some(room) = self.room_of(account, seen.room_id, None) else {
      return done();
    };
    let change = bmo_chat::ReactionChange {
      via: VIA.to_owned(),
      room_id: room,
      message_id: seen.message_id,
      stamp: seen.stamp,
      reactions: seen.reactions,
      whole: seen.whole,
    };

    match self.receiver.reactions_changed(change).await {
      Ok(()) => done(),
      Err(why) => not_handed(format!("the reactions were not handed over: {why}")),
    }
  }

  async fn deleted(&self, account: i64, body: &Value) -> (u16, Value) {
    let seen: DeletedSeen = match body_of(body) {
      Ok(seen) => seen,
      Err(answer) => return answer,
    };
    let Some(room) = self.room_of(account, seen.room_id, None) else {
      return done();
    };
    let deletion = bmo_chat::Deletion {
      via: VIA.to_owned(),
      room_id: room,
      message_ids: seen.message_ids,
      stamps: seen.stamps,
    };

    match self.receiver.deleted(deletion).await {
      Ok(()) => done(),
      Err(why) => not_handed(format!("the deletion was not handed over: {why}")),
    }
  }

  async fn typing(&self, account: i64, body: &Value) -> (u16, Value) {
    let heard: TypingHeard = match body_of(body) {
      Ok(heard) => heard,
      Err(answer) => return answer,
    };
    let Some(room) = self.room_of(account, heard.room_id, None) else {
      return done();
    };
    let mark = TypingMark {
      via: VIA.to_owned(),
      room_id: room,
      person_id: heard.person_id,
      on: heard.on,
      lasts_ms: Some(POLICY.typing.lasts_ms),
    };

    match self.receiver.typing_marked(mark).await {
      Ok(()) => done(),
      Err(why) => not_handed(format!("the typing mark was not handed over: {why}")),
    }
  }

  async fn presence(&self, body: &Value) -> (u16, Value) {
    let heard: PresenceHeard = match body_of(body) {
      Ok(heard) => heard,
      Err(answer) => return answer,
    };
    let change = PresenceChange {
      via: VIA.to_owned(),
      people: heard.people,
      whole: heard.whole,
    };

    match self.receiver.presence_changed(change).await {
      Ok(()) => done(),
      Err(why) => not_handed(format!("the presence was not handed over: {why}")),
    }
  }

  async fn reads(&self, account: i64, body: &Value) -> (u16, Value) {
    let heard: ReadsHeard = match body_of(body) {
      Ok(heard) => heard,
      Err(answer) => return answer,
    };
    let Some(room) = self.room_of(account, heard.room_id, None) else {
      return done();
    };

    if heard.reads.is_empty() {
      return done();
    }

    let change = ReadChange {
      via: VIA.to_owned(),
      room_id: room,
      reads: heard
        .reads
        .into_iter()
        .map(|one| MessageReads {
          message_id: one.message_id,
          stamp: one.stamp,
          readers: one.readers,
        })
        .collect(),
    };

    match self.receiver.reads_changed(change).await {
      Ok(()) => done(),
      Err(why) => not_handed(format!("the read counts were not handed over: {why}")),
    }
  }
}

#[async_trait]
impl Dispatch for Seam {
  async fn dispatch(&self, account: i64, request: &Request) -> PumpAnswer {
    let (status, body) = self.answer(account, &request.method, &request.path, &request.body).await;

    PumpAnswer {
      id: request.id.clone(),
      status,
      body,
    }
  }
}
