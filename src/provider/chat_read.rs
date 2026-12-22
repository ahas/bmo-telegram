//! A chat read for an account without a room standing for it, and a room's history walked by hand, each through a
//! person's account that read the room.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use super::TelegramProvider;
use crate::reader::{ReaderMessage, ReaderRead};
use crate::relations::{Tuple, VIEWER, room_object};

/// What a chat read came to: its recent messages, the rooms a name leaves to pick among, or the refusal with the
/// status it answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadAnswer {
  Messages(Vec<ReaderMessage>),
  Candidates(Vec<ReaderCandidate>),
  Refused { status: u16, reason: String },
}

/// One room a name could mean, so the asker picks among them by number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReaderCandidate {
  pub chat_id: i64,
  pub name: String,
  pub kind: String,
}

// The rooms a name could mean: those whose title holds the words asked, and whether any did; each room once. Where
// none did, every one listed stands so the asker picks by number.
fn candidates_for(wanted: &str, rooms: &[(i64, Option<String>)]) -> (bool, Vec<ReaderCandidate>) {
  let wanted = wanted.trim().to_lowercase();
  let candidates: Vec<ReaderCandidate> = rooms
    .iter()
    .map(|(room, title)| ReaderCandidate {
      chat_id: *room,
      name: title
        .clone()
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| format!("chat {room}")),
      kind: "room".to_owned(),
    })
    .collect();
  let matching: Vec<ReaderCandidate> = candidates
    .iter()
    .filter(|candidate| candidate.name.to_lowercase().contains(&wanted))
    .cloned()
    .collect();
  let matched = !matching.is_empty();
  let chosen = if matched { matching } else { candidates };
  let mut seen = BTreeSet::new();

  (matched, chosen.into_iter().filter(|candidate| seen.insert(candidate.chat_id)).collect())
}

impl TelegramProvider {
  /// One chat's recent messages for `account`, read through a connected account that read the room, without a
  /// room standing for it. Only a room the relation store says `account` may view is read or named (docs/people.md,
  /// 「Who reads a room」); a room it may not is answered as one no account resolves. A room named by its title is
  /// read where exactly one such room matches; where several could, the rooms are answered so the caller picks.
  /// Only rooms an account handed lines of are looked among, so no account's other chats are shown. Nothing is sent
  /// into the chat.
  pub async fn read_messages(
    &self,
    account: i64,
    chat: &str,
    max: usize,
    since: Option<i64>,
  ) -> ReadAnswer {
    let chat = chat.trim();

    if let Ok(room) = chat.parse::<i64>() {
      return match self.views(account, room).await {
        Ok(true) => self.read_one(room, max, since).await,
        Ok(false) => ReadAnswer::Refused {
          status: 404,
          reason: format!("room {room} is not one account {account} may read"),
        },
        Err(why) => ReadAnswer::Refused {
          status: 503,
          reason: why,
        },
      };
    }

    let mut rooms: BTreeMap<i64, Option<String>> = BTreeMap::new();

    for account in self.accounts.connected() {
      let Some(node) = self.accounts.state(account).map(|state| state.node) else { continue };
      let client = self.accounts.client(account, &node);
      let Ok(dialogs) = self.dialogs(account, &client).await else { continue };

      for dialog in dialogs {
        let room = if dialog.chat_id > 0 {
          self.person_rooms.held(account, dialog.chat_id)
        } else {
          Some(dialog.chat_id)
        };

        if let Some(room) = room.filter(|room| self.accounts.readers_of(*room).contains(&account)) {
          rooms.entry(room).or_insert(dialog.title);
        }
      }
    }

    if rooms.is_empty() {
      return ReadAnswer::Refused {
        status: 503,
        reason: "no connected account read any room".to_owned(),
      };
    }

    let mut viewed = BTreeMap::new();

    for (room, title) in rooms {
      match self.views(account, room).await {
        Ok(true) => {
          viewed.insert(room, title);
        }
        Ok(false) => {}
        Err(why) => {
          return ReadAnswer::Refused {
            status: 503,
            reason: why,
          };
        }
      }
    }

    if viewed.is_empty() {
      return ReadAnswer::Refused {
        status: 404,
        reason: format!("no room read by a connected account is one account {account} may read"),
      };
    }

    let rooms = viewed;

    let listed: Vec<(i64, Option<String>)> = rooms.into_iter().collect();
    let (matched, candidates) = candidates_for(chat, &listed);

    // A name that means exactly one room reads it; one that could mean several leaves the asker to pick.
    if matched && candidates.len() == 1 {
      return self.read_one(candidates[0].chat_id, max, since).await;
    }

    ReadAnswer::Candidates(candidates)
  }

  // Whether the relation store says `account` may view `room`; why it could not be asked, where it could not.
  async fn views(&self, account: i64, room: i64) -> Result<bool, String> {
    let tuple = Tuple::of(account, VIEWER, &room_object(room));

    self
      .accounts
      .relations()
      .check(&tuple)
      .await
      .map_err(|why| format!("who may read room {room} is unknown: {why}"))
  }

  // One room read through a connected account that read it.
  async fn read_one(&self, room: i64, max: usize, since: Option<i64>) -> ReadAnswer {
    let Some((_, client, chat)) = self.reader_of(room) else {
      return ReadAnswer::Refused {
        status: 503,
        reason: format!("no connected account read room {room}"),
      };
    };

    match client.messages(chat, max, since).await {
      Ok(ReaderRead::Messages(messages)) => ReadAnswer::Messages(messages),
      Ok(ReaderRead::Refused { status, reason }) => ReadAnswer::Refused { status, reason },
      Err(why) => ReadAnswer::Refused {
        status: 503,
        reason: why,
      },
    }
  }

  /// A walk of one room's history by hand through `account`'s resident, as far as `max` messages, or with `days`
  /// its recent past filled (docs/boundary-api.md, 「This repository's own routes」): the status and the reason
  /// where it did not begin.
  pub async fn history(
    &self,
    account: i64,
    room: i64,
    max: Option<u64>,
    days: Option<f64>,
  ) -> Result<(), (u16, String)> {
    if self.accounts.node_of(account).is_none() {
      return Err((404, format!("account {account} is not read")));
    }

    let Some(chat) = self.person_rooms.chat_of(account, room) else {
      return Err((404, format!("room {room} is not account {account}'s")));
    };
    let Some(state) = self.accounts.state(account).filter(|state| state.connected) else {
      return Err((503, format!("account {account}'s resident is not connected")));
    };
    let client = self.accounts.client(account, &state.node);

    match client.history(chat, max, days).await {
      Ok(crate::reader::AsOwner::Sent(())) => Ok(()),
      Ok(crate::reader::AsOwner::Refused { name, error }) if name == "busy" => Err((409, error)),
      Ok(crate::reader::AsOwner::Refused { error, .. }) => Err((404, error)),
      Err(why) => Err((503, why.to_string())),
    }
  }
}
