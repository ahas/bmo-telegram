//! An account's resident as the service reaches it (docs/boundary-api.md, 「The resident's routes」): the chats the
//! account is in, its contacts and a conversation started with them, a chat's recent messages and members, a picture
//! or a file the Bot API will not hand the bot, a send and an act in the account's own voice, and a walk of a room's
//! history by hand. Each request crosses the transport the client stands on: a relay run on the account's node, or
//! any other that answers a route as the resident would.

use std::sync::Arc;

use async_trait::async_trait;
use bmo_chat::{ChatMember, ChatStart, FileItem, MessageFile};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::compose::Part;
use crate::lines::Stamp;
use crate::wire::{Answered, Wire};

/// How a request reaches a resident: a method, a route of the resident's and a JSON body, answered with the status
/// and body the resident gave, or why no answer came.
#[async_trait]
pub trait Transport: Send + Sync {
  async fn call(&self, method: &str, route: &str, body: Option<&Value>) -> Result<Answered, String>;
}

#[async_trait]
impl Transport for Wire {
  async fn call(&self, method: &str, route: &str, body: Option<&Value>) -> Result<Answered, String> {
    match (method, body) {
      ("GET", _) => self.get(route).await,
      (_, Some(body)) => self.post(route, body).await,
      (_, None) => self.post(route, &Value::Null).await,
    }
  }
}

// The members of a chat as the resident lists them.
#[derive(Deserialize)]
struct AccountMembers {
  members: Vec<AccountMember>,
}

// One member as the resident lists them: their Telegram number and the name the account shows for them.
#[derive(Deserialize)]
struct AccountMember {
  id: i64,
  name: String,
}

/// One account's resident, over the transport that reaches it.
#[derive(Clone)]
pub struct ReaderClient {
  wire: Arc<dyn Transport>,
}

impl std::fmt::Debug for ReaderClient {
  fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    formatter.write_str("ReaderClient")
  }
}

/// Whether the person's account is connected, and why not where it is not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderHealth {
  pub connected: bool,
  pub reason: Option<String>,
}

/// One chat the person's account is in: the room's number as the service numbers it, and the account's title
/// for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderRoom {
  pub chat_id: i64,
  pub title: Option<String>,
}

/// One contact of the person's account: its number, the name the account shows, whether it is a bot, and the
/// one-to-one the account has with it, numbered as the service numbers rooms.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReaderContact {
  pub id: i64,
  pub name: String,
  pub bot: bool,
  pub chat_id: Option<i64>,
}

/// What a conversation started on the person's account came to: its room and title, a number that is no contact,
/// or Telegram's refusal in its own words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReaderStart {
  Started { chat_id: i64, title: Option<String> },
  NoContact(i64),
  Refused(String),
}

/// One line of a chat read through the person's account: its number, who said it, when, and what it says. A
/// picture, file, sound or other non-text carries the placeholder its kind stands under in `text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderMessage {
  pub message_id: i64,
  pub sender_id: Option<i64>,
  pub sender_name: String,
  pub sent_at: i64,
  pub text: String,
}

/// What reading one chat came to: its recent messages, newest first, or why the resident refused it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReaderRead {
  Messages(Vec<ReaderMessage>),
  Refused { status: u16, reason: String },
}

/// What a fetch through the person's account came to: the file, a reason it could not be had, or no account
/// connected to ask, each with the resident's English reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReaderFetch {
  Fetched(MessageFile),
  Unavailable(String),
  NoReader(String),
}

/// What a send in the person's account came to: what went, or the name the account refused it by — not
/// connected, a reply its history cannot find, or a message to delete it holds no line under — with the sentence
/// saying why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AsOwner<T> {
  Sent(T),
  Refused { name: String, error: String },
}

/// One message a send in a person's voice went out as: the number the account gave it, where it named one,
/// and the words Telegram holds for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerSent {
  pub message_id: Option<i64>,
  pub words: String,
}

/// The person's own line as an edit in a person's voice left it: the account's own number for it, where it named
/// one, the words Telegram now holds for it, and whether the edit changed them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnerEdited {
  pub message_id: Option<i64>,
  pub words: String,
  pub edited: bool,
}

/// Why the resident did not carry a send at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("the resident did not carry {route}: {why}")]
pub struct NotCarried {
  pub route: String,
  pub why: String,
}

impl ReaderClient {
  /// The resident over the transport given.
  pub fn new(wire: impl Transport + 'static) -> Self {
    Self {
      wire: Arc::new(wire),
    }
  }

  /// The resident over a transport already shared.
  pub fn over(wire: Arc<dyn Transport>) -> Self {
    Self { wire }
  }

  /// Whether the person's account is connected; a resident that does not answer is one with no account to ask.
  pub async fn health(&self) -> ReaderHealth {
    match self.wire.call("GET", "/health", None).await {
      Ok(answer) if answer.ok() => ReaderHealth {
        connected: answer.body.get("connected").and_then(Value::as_bool) == Some(true),
        reason: answer.body.get("reason").and_then(Value::as_str).map(str::to_owned),
      },
      Ok(answer) => ReaderHealth {
        connected: false,
        reason: Some(format!("the resident's health {}", answer.reason())),
      },
      Err(why) => ReaderHealth {
        connected: false,
        reason: Some(why),
      },
    }
  }

  async fn fetch(&self, route: &str, body: &Value) -> ReaderFetch {
    let answer = match self.wire.call("POST", route, Some(body)).await {
      Ok(answer) if answer.ok() => answer.body,
      Ok(answer) => return ReaderFetch::Unavailable(answer.reason()),
      Err(why) => return ReaderFetch::Unavailable(why),
    };
    let reason = || answer.get("reason").and_then(Value::as_str).unwrap_or_default().to_owned();

    match answer.get("outcome").and_then(Value::as_str) {
      Some("fetched") => serde_json::from_value(answer.clone())
        .map_or_else(|why| ReaderFetch::Unavailable(why.to_string()), ReaderFetch::Fetched),
      Some("not-connected") => ReaderFetch::NoReader(reason()),
      _ => ReaderFetch::Unavailable(reason()),
    }
  }

  /// A message's picture fetched through the person's account.
  pub async fn picture(&self, chat_id: i64, message_id: i64, sent_at: Option<i64>) -> ReaderFetch {
    let body = json!({ "chatId": chat_id, "messageId": message_id, "sentAt": sent_at });

    self.fetch("/reader/picture", &body).await
  }

  /// A message's file fetched through the person's account: one past the Bot API's ceiling for a bot.
  pub async fn file(&self, chat_id: i64, message_id: i64, sent_at: i64) -> ReaderFetch {
    let body = json!({ "chatId": chat_id, "messageId": message_id, "sentAt": sent_at });

    self.fetch("/reader/file", &body).await
  }

  /// Every chat the person's account is in; a resident that does not answer, or answers no list, is the reason.
  pub async fn dialogs(&self) -> Result<Vec<ReaderRoom>, String> {
    let answer = self.wire.call("GET", "/reader/dialogs", None).await?;

    if !answer.ok() {
      return Err(answer.reason());
    }

    let rooms = answer
      .body
      .get("rooms")
      .and_then(Value::as_array)
      .ok_or_else(|| "the resident's /reader/dialogs answered no list of rooms".to_owned())?;

    rooms
      .iter()
      .map(|one| {
        let chat_id = one
          .get("chatId")
          .and_then(Value::as_i64)
          .ok_or_else(|| "the resident answered a room with no number".to_owned())?;
        let title = one.get("title").and_then(Value::as_str).map(str::to_owned);

        Ok(ReaderRoom { chat_id, title })
      })
      .collect()
  }

  /// Every contact of the person's account; a resident that does not answer, or answers no list, is the reason.
  pub async fn contacts(&self) -> Result<Vec<ReaderContact>, String> {
    let answer = self.wire.call("GET", "/reader/contacts", None).await?;

    if !answer.ok() {
      return Err(answer.reason());
    }

    let contacts = answer
      .body
      .get("contacts")
      .and_then(Value::as_array)
      .ok_or_else(|| "the resident's /reader/contacts answered no list of contacts".to_owned())?;

    contacts
      .iter()
      .map(|one| {
        let id = one
          .get("id")
          .and_then(Value::as_i64)
          .ok_or_else(|| "the resident answered a contact with no number".to_owned())?;
        let name = one.get("name").and_then(Value::as_str).unwrap_or_default().to_owned();
        let bot = one.get("bot").and_then(Value::as_bool) == Some(true);
        let chat_id = one.get("chatId").and_then(Value::as_i64);

        Ok(ReaderContact {
          id,
          name,
          bot,
          chat_id,
        })
      })
      .collect()
  }

  /// One chat's recent messages, newest first, read through the person's account without a room standing for it;
  /// a chat the account cannot resolve is refused with the resident's reason.
  pub async fn messages(&self, chat_id: i64, max: usize, since: Option<i64>) -> Result<ReaderRead, String> {
    let mut route = format!("/reader/messages?chat={chat_id}&max={max}");

    if let Some(since) = since {
      route.push_str(&format!("&since={since}"));
    }

    let answer = self.wire.call("GET", &route, None).await?;

    if !answer.ok() {
      return Ok(ReaderRead::Refused {
        status: answer.status,
        reason: answer.reason(),
      });
    }

    let messages = answer
      .body
      .get("messages")
      .and_then(Value::as_array)
      .ok_or_else(|| "the resident's /reader/messages answered no list of messages".to_owned())?;

    messages
      .iter()
      .map(|one| {
        let message_id = one
          .get("messageId")
          .and_then(Value::as_i64)
          .ok_or_else(|| "the resident answered a message with no number".to_owned())?;
        let sender_id = one.get("senderId").and_then(Value::as_i64);
        let sender_name = one.get("senderName").and_then(Value::as_str).unwrap_or_default().to_owned();
        let sent_at = one
          .get("sentAt")
          .and_then(Value::as_i64)
          .ok_or_else(|| "the resident answered a message with no moment".to_owned())?;
        let text = one.get("text").and_then(Value::as_str).unwrap_or_default().to_owned();

        Ok(ReaderMessage {
          message_id,
          sender_id,
          sender_name,
          sent_at,
          text,
        })
      })
      .collect::<Result<Vec<_>, String>>()
      .map(ReaderRead::Messages)
  }

  /// Everyone the person's account lists in a chat, under their Telegram numbers (docs/reader.md, 「A room's
  /// members」); a resident that does not answer, or refuses, is the reason.
  pub async fn members(&self, chat_id: i64) -> Result<Vec<ChatMember>, String> {
    let answer = self.wire.call("GET", &format!("/reader/members?chat={chat_id}"), None).await?;

    if !answer.ok() {
      return Err(answer.reason());
    }

    let listed: AccountMembers = serde_json::from_value(answer.body)
      .map_err(|why| format!("the resident's /reader/members answered no list of members: {why}"))?;

    Ok(
      listed
        .members
        .into_iter()
        .map(|member| ChatMember {
          person: Some(member.id),
          name: member.name,
          status_message: None,
        })
        .collect(),
    )
  }

  /// A conversation started on the person's account; a resident that does not answer, or answers no outcome, is
  /// the reason.
  pub async fn start(&self, start: &ChatStart) -> Result<ReaderStart, String> {
    let body = serde_json::to_value(start).map_err(|why| why.to_string())?;
    let answer = self.wire.call("POST", "/reader/start", Some(&body)).await?;

    if !answer.ok() {
      return Err(answer.reason());
    }

    let body = answer.body;

    match body.get("outcome").and_then(Value::as_str) {
      Some("started") => Ok(ReaderStart::Started {
        chat_id: body
          .get("chatId")
          .and_then(Value::as_i64)
          .ok_or_else(|| "the resident started a conversation with no number".to_owned())?,
        title: body.get("title").and_then(Value::as_str).map(str::to_owned),
      }),
      Some("no-contact") => Ok(ReaderStart::NoContact(
        body.get("contactId").and_then(Value::as_i64).unwrap_or_default(),
      )),
      Some("refused") => Ok(ReaderStart::Refused(
        body.get("reason").and_then(Value::as_str).unwrap_or_default().to_owned(),
      )),
      other => Err(format!("the resident's /reader/start answered an unknown outcome: {other:?}")),
    }
  }

  // Each file as the seam takes it, its bytes inline: a file kept on this machine's disk is read whole for the
  // one call that cannot carry a part, and a file named without them is not carried at all.
  async fn carried(&self, route: &str, files: &[FileItem]) -> Result<Vec<FileItem>, NotCarried> {
    let not_carried = |why: String| NotCarried {
      route: route.to_owned(),
      why,
    };
    let mut carried = Vec::with_capacity(files.len());

    for file in files {
      let bytes = file.bytes.read().await.map_err(|why| not_carried(format!("{}: {why}", file.name)))?;

      carried.push(FileItem {
        name: file.name.clone(),
        mime: file.mime.clone(),
        bytes: bytes.into(),
      });
    }

    Ok(carried)
  }

  async fn as_owner(&self, route: &str, body: &Value) -> Result<AsOwner<Value>, NotCarried> {
    let not_carried = |why: String| NotCarried {
      route: route.to_owned(),
      why,
    };
    let answer = self.wire.call("POST", route, Some(body)).await.map_err(not_carried)?;

    if !answer.ok() {
      return Err(not_carried(answer.reason()));
    }

    Ok(match answer.body.get("refused").and_then(Value::as_str) {
      Some(name) => AsOwner::Refused {
        name: name.to_owned(),
        error: answer.body.get("error").and_then(Value::as_str).unwrap_or(name).to_owned(),
      },
      None => AsOwner::Sent(answer.body),
    })
  }

  /// One part of words said in a room in a person's voice, in its markup where it has one, without a
  /// notification where `silent`, answering the message named and quoting the passage of it named: the message
  /// it went out as.
  pub async fn owner_say(
    &self,
    chat_id: i64,
    part: &Part,
    silent: bool,
    reply_to: Option<i64>,
    quote: Option<&str>,
  ) -> Result<AsOwner<OwnerSent>, NotCarried> {
    let body = json!({ "chatId": chat_id, "text": part.plain, "markup": part.markup, "silent": silent,
      "replyToMessageId": reply_to, "quote": quote });
    let sent = self.as_owner("/account/say", &body).await?;

    Ok(map_sent(sent, |answer| OwnerSent {
      message_id: answer.get("messageId").and_then(Value::as_i64),
      words: answer.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
    }))
  }

  /// One album of files sent in a room in a person's voice, with its caption and the message it answers: the
  /// message each file went out as, none where the account could not name it.
  pub async fn owner_album(
    &self,
    chat_id: i64,
    files: &[FileItem],
    caption: &Part,
    reply_to: Option<i64>,
  ) -> Result<AsOwner<Vec<OwnerSent>>, NotCarried> {
    // The seam carries every file inline, as base64, so a file the service holds on its own disk is read whole
    // for this one call (docs/boundary-api.md, 「The resident's routes, called by the service」).
    let carried = self.carried("/account/album", files).await?;
    let body = json!({ "chatId": chat_id, "files": carried, "caption": caption.plain,
      "captionMarkup": caption.markup, "replyToMessageId": reply_to });
    let sent = self.as_owner("/account/album", &body).await?;

    Ok(map_sent(sent, |answer| {
      let texts = answer.get("texts").and_then(Value::as_array).cloned().unwrap_or_default();

      answer
        .get("ids")
        .and_then(Value::as_array)
        .map(|ids| {
          ids
            .iter()
            .enumerate()
            .map(|(at, id)| OwnerSent {
              message_id: id.as_i64(),
              words: texts.get(at).and_then(Value::as_str).unwrap_or_default().to_owned(),
            })
            .collect()
        })
        .unwrap_or_default()
    }))
  }

  /// The typing mark shown in a room as the person's account's, or taken off.
  pub async fn owner_typing(&self, chat_id: i64, on: bool) -> Result<AsOwner<()>, NotCarried> {
    let sent = self.as_owner("/account/typing", &json!({ "chatId": chat_id, "on": on })).await?;

    Ok(map_sent(sent, |_| ()))
  }

  /// The message the person's account holds under the number deleted for everyone in the room.
  pub async fn owner_delete(&self, chat_id: i64, message_id: i64) -> Result<AsOwner<()>, NotCarried> {
    let body = json!({ "chatId": chat_id, "messageId": message_id });
    let sent = self.as_owner("/account/delete", &body).await?;

    Ok(map_sent(sent, |_| ()))
  }

  /// The emoji put on the message the person's account holds under the number as the account's own reaction, an
  /// empty emoji taking it off.
  pub async fn owner_reaction(
    &self,
    chat_id: i64,
    message_id: i64,
    emoji: &str,
  ) -> Result<AsOwner<()>, NotCarried> {
    let body = json!({ "chatId": chat_id, "messageId": message_id, "emoji": emoji });
    let sent = self.as_owner("/account/reaction", &body).await?;

    Ok(map_sent(sent, |_| ()))
  }

  /// The message the person's account holds under the number pinned for everyone in the room, quietly where
  /// `silent`, or unpinned: the number of the service message Telegram wrote for the pin, where it wrote one.
  pub async fn owner_pin(
    &self,
    chat_id: i64,
    message_id: i64,
    on: bool,
    silent: bool,
  ) -> Result<AsOwner<Option<i64>>, NotCarried> {
    let body = json!({ "chatId": chat_id, "messageId": message_id, "on": on, "silent": silent });
    let sent = self.as_owner("/account/pin", &body).await?;

    Ok(map_sent(sent, |answer| answer.get("messageId").and_then(Value::as_i64)))
  }

  /// The person's account's own number for a line of the room holding the stamp a line of the bot account's was
  /// kept with: the one at `place` in number order, where the account holds exactly `of` such lines.
  pub async fn owner_line(
    &self,
    chat_id: i64,
    stamp: &Stamp,
    place: usize,
    of: usize,
  ) -> Result<AsOwner<Option<i64>>, NotCarried> {
    let body = json!({ "chatId": chat_id, "senderId": stamp.sender_id, "sentAt": stamp.sent_at,
      "words": stamp.words, "place": place, "of": of });
    let sent = self.as_owner("/account/line", &body).await?;

    Ok(map_sent(sent, |answer| answer.get("messageId").and_then(Value::as_i64)))
  }

  /// The person's own line the account holds under the number given the part's words, in its markup where it has
  /// one: the line as Telegram now holds it, and whether the edit changed it.
  pub async fn owner_edit(
    &self,
    chat_id: i64,
    message_id: i64,
    part: &Part,
  ) -> Result<AsOwner<OwnerEdited>, NotCarried> {
    let body =
      json!({ "chatId": chat_id, "messageId": message_id, "text": part.plain, "markup": part.markup });
    let sent = self.as_owner("/account/edit", &body).await?;

    Ok(map_sent(sent, |answer| OwnerEdited {
      message_id: answer.get("messageId").and_then(Value::as_i64),
      words: answer.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
      edited: answer.get("edited").and_then(Value::as_bool).unwrap_or(true),
    }))
  }
}

/// What fetches a file past the Bot API's ceiling for the bot account's gathering: a resident, or whichever
/// account read the room.
#[async_trait]
pub trait Fetcher: Send + Sync {
  async fn picture(&self, chat_id: i64, message_id: i64, sent_at: Option<i64>) -> ReaderFetch;
  async fn file(&self, chat_id: i64, message_id: i64, sent_at: i64) -> ReaderFetch;
}

#[async_trait]
impl Fetcher for ReaderClient {
  async fn picture(&self, chat_id: i64, message_id: i64, sent_at: Option<i64>) -> ReaderFetch {
    ReaderClient::picture(self, chat_id, message_id, sent_at).await
  }

  async fn file(&self, chat_id: i64, message_id: i64, sent_at: i64) -> ReaderFetch {
    ReaderClient::file(self, chat_id, message_id, sent_at).await
  }
}

impl ReaderClient {
  /// A walk of one room's history by hand begun on the account, as far as `max` messages where one is named, or with
  /// `days` its recent past filled instead (docs/reader.md, 「The history walk」).
  pub async fn history(
    &self,
    chat_id: i64,
    max: Option<u64>,
    days: Option<f64>,
  ) -> Result<AsOwner<()>, NotCarried> {
    let sent = match days {
      Some(days) => self.as_owner("/history/fill", &json!({ "chatId": chat_id, "days": days })).await?,
      None => self.as_owner("/history/walk", &json!({ "chatId": chat_id, "max": max })).await?,
    };

    Ok(map_sent(sent, |_| ()))
  }
}

fn map_sent<T>(sent: AsOwner<Value>, read: impl FnOnce(Value) -> T) -> AsOwner<T> {
  match sent {
    AsOwner::Sent(answer) => AsOwner::Sent(read(answer)),
    AsOwner::Refused { name, error } => AsOwner::Refused { name, error },
  }
}
