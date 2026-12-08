//! The one-to-ones a person's account gave another number (docs/people.md, 「A one-to-one kept under the other person's
//! number」): told to the receiving side as a room moved, so what it holds under the other person's own Telegram number
//! is the one-to-one's again.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use bmo_chat::{ChatReceiver, NumberSpan, RoomMove};
use tokio::task::JoinHandle;

use crate::accounts::Accounts;
use crate::person_rooms::PersonRooms;
use crate::seen::Seen;

/// How far below an account's own number a line's number stood in a room under the other person's number.
const BELOW: i64 = 1_000_000_000;

/// How often the moves are told again, where the receiving side did not take one.
const ROOM_MOVE_EVERY: Duration = Duration::from_secs(60);

/// The moves to tell: each one-to-one of one account alone with somebody who never wrote to the bot, from the other
/// person's number to the room it has. A person two accounts have a one-to-one with is passed over, since which of them
/// the room under that number was read through is not known; `bots` are the numbers of the provider's bots. A room given
/// an account's chat with itself is let go and told the other way about, to the account's own number, which names its
/// person's chat with the bot; the two number no line alike.
pub fn moves(rooms: &PersonRooms, seen: &Seen, accounts: &Accounts, bots: &BTreeSet<i64>) -> Vec<RoomMove> {
  let mut by_chat: BTreeMap<i64, Vec<i64>> = BTreeMap::new();

  for held in rooms.one_to_ones() {
    if accounts.me(held.account) == Some(held.chat) {
      rooms.let_go(held.account, held.chat);
    } else {
      by_chat.entry(held.chat).or_default().push(held.room);
    }
  }

  let own = rooms.gone().into_iter().map(|held| RoomMove {
    via: crate::VIA.to_owned(),
    from_room_id: held.room,
    to_room_id: held.chat,
    numbers: vec![],
  });

  by_chat
    .into_iter()
    .filter(|(chat, _)| {
      !seen.has_written_privately(*chat) && !accounts.own().holds(*chat) && !bots.contains(chat)
    })
    .filter_map(|(chat, given)| match given[..] {
      [room] => Some(RoomMove {
        via: crate::VIA.to_owned(),
        from_room_id: chat,
        to_room_id: room,
        numbers: vec![NumberSpan {
          first: -BELOW,
          last: -1,
          add: BELOW,
        }],
      }),
      _ => None,
    })
    .chain(own)
    .collect()
}

/// Every move told as the service starts and as one is learnt, and again where the receiving side did not take it.
pub fn keep_told(
  rooms: Arc<PersonRooms>,
  seen: Arc<Seen>,
  accounts: Arc<Accounts>,
  bots: BTreeSet<i64>,
  receiver: Arc<dyn ChatReceiver>,
) -> JoinHandle<()> {
  tokio::spawn(async move {
    let mut told = BTreeSet::new();

    loop {
      for one in moves(&rooms, &seen, &accounts, &bots) {
        let (from, to) = (one.from_room_id, one.to_room_id);

        if told.contains(&(from, to)) {
          continue;
        }

        match receiver.room_moved(one).await {
          Ok(()) => {
            told.insert((from, to));
          }
          Err(why) => {
            eprintln!("telegram: the receiver was not told that the room {from} is {to}: {why}");
            break;
          }
        }
      }

      tokio::time::sleep(ROOM_MOVE_EVERY).await;
    }
  })
}
