//! The one-to-ones kept under the other person's number (docs/people.md, 「Numbers」): which of them are told to the
//! receiving side as a room moved, and the room of an account's own number let go for good.

use std::collections::BTreeSet;
use std::sync::Arc;

use bmo_telegram::person_rooms::{FIRST_ROOM, PersonRooms};
use bmo_telegram::renumbered::moves;
use bmo_telegram::seen::Seen;

use crate::support::node::{StandInNode, accounts};

const ACCOUNT: i64 = 7;
const OTHER: i64 = 8;
const ME: i64 = 42;

#[tokio::test]
async fn only_a_one_to_one_that_is_one_account_s_and_no_chat_with_the_bot_is_told() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("person-rooms.jsonl");
  let rooms = PersonRooms::kept_in(file.clone());
  let accounts = accounts(StandInNode::with(None).await, &[]);
  let seen = Arc::new(Seen::in_memory());
  let (friend, wrote, shared, bot) = (1001, 1002, 1003, 5);
  let told = |rooms: &PersonRooms| moves(rooms, &seen, &accounts, &BTreeSet::from([bot]));

  accounts.told_me(ACCOUNT, ME);
  seen.wrote_privately(wrote);

  for chat in [friend, wrote, shared, bot, ME] {
    rooms.room_of(ACCOUNT, chat, None);
  }

  rooms.room_of(OTHER, shared, None);
  rooms.keep_group(ACCOUNT, -77, None);

  let one = told(&rooms);

  assert_eq!(one.len(), 2);
  assert_eq!((one[0].from_room_id, one[0].to_room_id), (friend, FIRST_ROOM));
  assert_eq!(
    [one[0].renumbered(-998_930_657), one[0].renumbered(-1), one[0].renumbered(9)],
    [1_069_343, 999_999_999, 9]
  );

  // The account's own number names its person's chat with the bot: its room is let go and told as that chat's, and no
  // later one takes it.
  assert_eq!((one[1].from_room_id, one[1].to_room_id, one[1].numbers.len()), (FIRST_ROOM - 4, ME, 0));
  assert_eq!(rooms.held(ACCOUNT, ME), None);

  let kept = PersonRooms::kept_in(file);

  assert_eq!(kept.held(ACCOUNT, ME), None);
  assert_eq!(kept.room_of(ACCOUNT, 1004, None), FIRST_ROOM - 6);
  assert_eq!(told(&kept).len(), 3);
}
