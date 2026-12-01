//! The provider's calls in a person's own account (docs/people.md): a send of words, their contacts listed and a
//! conversation started, each run on the node their messenger account names through the road to people's nodes,
//! and the rooms of their one-to-ones answered.

use bmo_chat::{
  ChatContact, ChatContactKind, ChatFailure, ChatMessengerAccount, ChatSend, ChatSendRequest,
  ChatSendResult, ChatSent, ChatStart, ChatStartRequest, ChatStartResult, ChatVoice, ProviderRoom,
  RoomKind,
};

use crate::compose::{avatar_text_parts, text_parts};
use crate::people::{Act, Done, NotDone};
use crate::policy::POLICY;
use crate::provider::{TelegramProvider, wire_name};
use crate::send::refused;

/// Whether a room numbers its messages once for everyone in it: a supergroup or a channel.
pub fn numbers_for_everyone(chat_id: i64) -> bool {
  chat_id.to_string().starts_with("-100")
}

// What a send or a start that did not go comes to: refused `platform` with its reason, whatever stopped it
// (bmo-chat's docs/contract.md, "The account a call is for").
fn refusal_of(not_done: NotDone) -> bmo_chat::ChatRefusal {
  match not_done {
    NotDone::Refused(why) => why,
    NotDone::Failed(why) => POLICY.refused(&format!("the person's Telegram account did not answer: {why}")),
  }
}

// The account a call for a person's account is for: it names one wherever it hands their messenger account.
fn account_of(account_id: Option<i64>) -> Result<i64, ChatFailure> {
  account_id.ok_or_else(|| "a call through a person's messenger account names no account".into())
}

/// Where a person's send goes: the chat as their account numbers it, and whether the numbers it answers are the
/// account's own there.
#[derive(Debug, PartialEq, Eq)]
pub enum Target {
  Chat { chat: i64, numbered: bool },
  NotTheirs,
}

impl TelegramProvider {
  /// Where `account`'s send into `room` goes: their own one-to-one's chat, or a group's own number; a room of any
  /// other account's one-to-one is not theirs.
  pub fn person_target(&self, account: i64, room: i64) -> Target {
    if let Some(held) = self.person_rooms().of_room(room) {
      // A group is one chat for everyone in it; a one-to-one is its account's alone.
      return if held.group || held.account == account {
        Target::Chat {
          chat: held.chat,
          numbered: !held.group || numbers_for_everyone(held.chat),
        }
      } else {
        Target::NotTheirs
      };
    }

    // A one-to-one of the bot's or the owner's account, and a supervisor's bot's one-to-one, are others' rooms.
    if room > 0 || self.dm_rooms().of_room(room).is_some() {
      return Target::NotTheirs;
    }

    Target::Chat {
      chat: room,
      numbered: numbers_for_everyone(room),
    }
  }

  /// A person's own one-to-one or group as the protocol answers it: read-only, a one-to-one's contact its person.
  pub fn person_room(&self, room: i64) -> Option<ProviderRoom> {
    let held = self.person_rooms().of_room(room)?;

    Some(ProviderRoom {
      id: room,
      owns: true,
      identity: None,
      kind: RoomKind::Group,
      private_to: (!held.group).then_some(held.chat),
      title: held.title,
      modes: Some(vec![ChatVoice::HumanReader]),
    })
  }

  /// A person's contacts, listed on their node, each with their one-to-one's room where their account has a chat
  /// with it.
  pub async fn person_contacts(
    &self,
    account_id: Option<i64>,
    messenger: &ChatMessengerAccount,
  ) -> Result<Vec<ChatContact>, ChatFailure> {
    let account = account_of(account_id)?;
    let listed = match self.people().act(account, messenger, &Act::Contacts).await {
      Ok(Done::Contacts(listed)) => listed,
      Ok(other) => return Err(format!("the person's program answered a listing with {other:?}").into()),
      Err(NotDone::Refused(why)) => return Err(why.to_string().into()),
      Err(NotDone::Failed(why)) => {
        return Err(format!("the person's contacts were not read: {why}").into());
      }
    };
    let rooms = self.person_rooms();

    Ok(
      listed
        .into_iter()
        .map(|contact| ChatContact {
          room_id: if contact.chat {
            Some(rooms.room_of(account, contact.id, Some(&contact.name)))
          } else {
            rooms.held(account, contact.id)
          },
          id: contact.id,
          name: contact.name,
          kind: if contact.bot { ChatContactKind::Bot } else { ChatContactKind::Person },
        })
        .collect(),
    )
  }

  /// A conversation started in a person's account on their node: a one-to-one comes to their own room of it, a
  /// group to the group Telegram made.
  pub async fn person_start(
    &self,
    request: ChatStartRequest,
    messenger: &ChatMessengerAccount,
  ) -> Result<ChatStartResult, ChatFailure> {
    let account = account_of(request.account_id)?;
    let one = matches!(request.start, ChatStart::OneToOne { .. });
    let act = match request.start {
      ChatStart::OneToOne { contact_id } => Act::StartOne { contact_id },
      ChatStart::Group { title, contact_ids } => Act::StartGroup { title, contact_ids },
    };

    match self.people().act(account, messenger, &act).await {
      Ok(Done::Started(started)) if one => {
        let room = self.person_rooms().room_of(account, started.chat_id, started.title.as_deref());

        Ok(ChatStartResult::Started(
          self.person_room(room).ok_or("the person's room was not kept")?,
        ))
      }
      Ok(Done::Started(started)) => {
        self.person_rooms().keep_group(account, started.chat_id, started.title.as_deref());

        Ok(ChatStartResult::Started(
          self.person_room(started.chat_id).ok_or("the person's group was not kept")?,
        ))
      }
      Ok(Done::NoContact(contact_id)) => Ok(ChatStartResult::NoContact { contact_id }),
      Ok(Done::Refused(why)) => Ok(ChatStartResult::Refused(POLICY.refused(&why))),
      Ok(other) => Err(format!("the person's program answered a start with {other:?}").into()),
      Err(not_done) => Ok(ChatStartResult::Refused(refusal_of(not_done))),
    }
  }

  /// A send in a person's own account on their node: words alone, in their own voice or the avatar's behind its
  /// prefix, in the parts the dialect divides them into, the first answering the message named. The message the
  /// first part went out as, where the room numbers messages for that account alone.
  pub async fn person_send(
    &self,
    request: &ChatSendRequest,
    messenger: &ChatMessengerAccount,
  ) -> Result<ChatSendResult, ChatFailure> {
    let account = account_of(request.account_id)?;
    let ChatSend::Text { text, silent, fold } = &request.send else {
      return Ok(refused(
        POLICY.person(&POLICY.people.verb, &[("verb", &wire_name(&request.send.kind()))]),
      ));
    };
    let Target::Chat { chat, numbered } = self.person_target(account, request.room_id) else {
      return Ok(refused(POLICY.person(&POLICY.people.not_theirs, &[])));
    };

    if request.reply_to_message_id.is_some() && !numbered {
      return Ok(refused(POLICY.person(&POLICY.people.unreachable, &[])));
    }

    let parts = match request.mode {
      Some(ChatVoice::HumanAvatar) => match self.avatar_prefix(request) {
        Some(prefix) => avatar_text_parts(prefix, text, *fold),
        None => return Ok(refused(POLICY.avatar_unprefixed())),
      },
      _ => text_parts(text, *fold),
    };
    let mut first = None;

    for part in parts {
      let act = Act::Say {
        chat_id: chat,
        text: part.plain,
        markup: part.markup,
        silent: *silent,
        reply_to: if first.is_none() { request.reply_to_message_id } else { None },
      };

      match self.people().act(account, messenger, &act).await {
        Ok(Done::Sent(went)) => {
          first.get_or_insert(went.id);
        }
        Ok(other) => return Err(format!("the person's program answered a send with {other:?}").into()),
        Err(not_done) => return Ok(refused(refusal_of(not_done))),
      }
    }

    Ok(ChatSendResult::Sent(ChatSent {
      message_id: first.flatten().filter(|_| numbered),
      missed: Vec::new(),
    }))
  }
}
