//! The rooms of people's own one-to-ones (docs/people.md, 「Numbers」): Telegram numbers a private chat by the
//! other person, the same number in every account, so each person's one-to-one with someone is given a room of its
//! own here, numbered in a band Telegram numbers no chat in and below the supervisors' bots' one-to-ones, and kept
//! in the provider's data folder, one record a room, so a restart gives every one-to-one the room it had.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use crate::journal;

/// Where the rooms of people's one-to-ones are numbered from, counting down: below every number Telegram gives a
/// chat and below the supervisors' bots' one-to-ones (`crate::dm_rooms::FIRST_ROOM`).
pub const FIRST_ROOM: i64 = -8_200_000_000_000;

/// One person's one-to-one: its room, the account it is theirs in, the chat as that account numbers it, the
/// other person, and the title it was given.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRoom {
  pub room: i64,
  pub account: i64,
  pub chat: i64,
  pub title: Option<String>,
  /// Whether it is a group a person started, kept under Telegram's own number for it.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub group: bool,
  /// Whether it is no room of the account's any longer: the chat turned out to be the account's own number, which
  /// names its person's one-to-one with the bot.
  #[serde(default, skip_serializing_if = "std::ops::Not::not")]
  pub gone: bool,
}

#[derive(Default)]
struct Kept {
  // The lowest number given yet, a room let go among them, so no number is given twice.
  lowest: Option<i64>,
  by_room: HashMap<i64, PersonRoom>,
  by_chat: HashMap<(i64, i64), i64>,
  let_go: BTreeMap<i64, PersonRoom>,
}

impl Kept {
  // A record as it stands now, over any earlier one of its room.
  fn take(&mut self, room: PersonRoom) {
    if !room.group {
      self.lowest = Some(self.lowest.map_or(room.room, |lowest| lowest.min(room.room)));
      self.by_chat.insert((room.account, room.chat), room.room);
    }

    if room.gone {
      self.by_chat.remove(&(room.account, room.chat));
      self.by_room.remove(&room.room);
      self.let_go.insert(room.room, room);
    } else {
      self.by_room.insert(room.room, room);
    }
  }
}

/// The rooms of people's one-to-ones, in memory or kept in a file.
#[derive(Default)]
pub struct PersonRooms {
  kept: Mutex<Kept>,
  file: Option<PathBuf>,
}

impl PersonRooms {
  /// The rooms kept in `file`, read back from it where it stands; a record a stop cut short is left out, and a
  /// later record of a room stands over an earlier one.
  pub fn kept_in(file: PathBuf) -> Self {
    let mut kept = Kept::default();

    for room in journal::read::<PersonRoom>(&file) {
      kept.take(room);
    }

    Self {
      kept: Mutex::new(kept),
      file: Some(file),
    }
  }

  /// The room of `account`'s one-to-one with `chat`, given one the first time it is asked, its title kept where one
  /// is given.
  pub fn room_of(&self, account: i64, chat: i64, title: Option<&str>) -> i64 {
    let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
    let standing = kept.by_chat.get(&(account, chat)).copied();

    if let Some(room) = standing {
      let unchanged = kept
        .by_room
        .get(&room)
        .is_some_and(|held| title.is_none() || held.title.as_deref() == title);

      if unchanged {
        return room;
      }
    }

    let room =
      standing.unwrap_or_else(|| kept.lowest.map_or(FIRST_ROOM, |lowest| lowest.min(FIRST_ROOM + 1) - 1));
    let made = PersonRoom {
      room,
      account,
      chat,
      title: title.map(str::to_owned),
      group: false,
      gone: false,
    };

    self.kept_line(&made);
    kept.take(made);
    room
  }

  /// The room given `account`'s chat with itself let go: its own number names its person's one-to-one with the bot.
  pub fn let_go(&self, account: i64, chat: i64) {
    let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(room) = kept.by_chat.get(&(account, chat)).copied() else { return };
    let Some(held) = kept.by_room.get(&room).cloned() else { return };
    let gone = PersonRoom { gone: true, ..held };

    self.kept_line(&gone);
    kept.take(gone);
  }

  /// Every room let go, each with the account's own number its chat is under.
  pub fn gone(&self) -> Vec<PersonRoom> {
    let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);

    kept.let_go.values().cloned().collect()
  }

  /// Every person's one-to-one given a room.
  pub fn one_to_ones(&self) -> Vec<PersonRoom> {
    let kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
    let mut rooms: Vec<PersonRoom> = kept.by_room.values().filter(|room| !room.group).cloned().collect();

    rooms.sort_by_key(|room| std::cmp::Reverse(room.room));
    rooms
  }

  /// A group `account` started, kept under Telegram's own number for it, so the provider answers it afterwards.
  pub fn keep_group(&self, account: i64, chat: i64, title: Option<&str>) {
    let made = PersonRoom {
      room: chat,
      account,
      chat,
      title: title.map(str::to_owned),
      group: true,
      gone: false,
    };

    self.kept_line(&made);
    self.kept.lock().unwrap_or_else(PoisonError::into_inner).take(made);
  }

  // A record written at the end of the file, where one is kept.
  fn kept_line(&self, made: &PersonRoom) {
    let Some(file) = &self.file else { return };
    if let Err(why) = journal::append(file, made) {
      eprintln!(
        "telegram: the room of account {}'s chat {} was not kept: {why}",
        made.account, made.chat
      );
    }
  }

  /// The room of `account`'s one-to-one with `chat` where one was given, none where it was not.
  pub fn held(&self, account: i64, chat: i64) -> Option<i64> {
    self
      .kept
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .by_chat
      .get(&(account, chat))
      .copied()
  }

  /// The chat `account` knows `room` by: its own one-to-one's chat, a group's own number; none for a room of another
  /// account's one-to-one, of the bot's or of a supervisor's bot.
  pub fn chat_of(&self, account: i64, room: i64) -> Option<i64> {
    match self.of_room(room) {
      Some(held) if held.group || held.account == account => Some(held.chat),
      Some(_) => None,
      None if room > 0 || room <= crate::dm_rooms::FIRST_ROOM => None,
      None => Some(room),
    }
  }

  /// Whether the bot can be in `room`: a person's one-to-one never holds it.
  pub fn may_hold_bot(&self, room: i64) -> bool {
    self.of_room(room).is_none_or(|held| held.group)
  }

  /// The one-to-one a room stands for, none where it is no person's one-to-one.
  pub fn of_room(&self, room: i64) -> Option<PersonRoom> {
    self.kept.lock().unwrap_or_else(PoisonError::into_inner).by_room.get(&room).cloned()
  }
}
