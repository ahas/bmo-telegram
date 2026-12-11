//! The Telegram provider as bmo-chat's contract states one (docs/telegram.md, 「The declaration」): what it
//! declares, the room questions and the rooms of an account, its contacts and a conversation started with them, a
//! room's members, a send in the voice it asks for, a message's picture or file fetched again through an account
//! that read the room, and the profile pictures it keeps. The bot account reads and speaks; the people's accounts,
//! each read on its node (docs/people.md), stand beside it.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use bmo_chat::{
  ChatAvatar, ChatAvatarKind, ChatCapability, ChatContact, ChatContactKind, ChatDialect, ChatFailure,
  ChatHealth, ChatMediaRequest, ChatMediaResult, ChatMember, ChatMembersResult, ChatMessengerAccount,
  ChatModeStanding, ChatNumberRanges, ChatNumberSpace, ChatNumbering, ChatPicture, ChatProvider, ChatReach,
  ChatReadMode, ChatReceiver, ChatRefusal, ChatSend, ChatSendRequest, ChatSendResult, ChatStartRequest,
  ChatStartResult, ChatVoice, MessageFile, ProviderRoom,
};
use serde::Serialize;
use telegram_dialect::TelegramHtml;
use tokio::task::{JoinHandle, JoinSet};

use crate::accounts::{Accounts, basic_group};
use crate::kept_avatars::KeptAvatars;
use crate::members::merged;
use crate::owner::OwnerVoice;
use crate::people::{NotDone, node_of};
use crate::policy::POLICY;
use crate::reader::{ReaderClient, ReaderFetch, ReaderMessage, ReaderRead, ReaderRoom, ReaderStart};
use crate::relations::{Tuple, VIEWER, room_object};
use crate::seam::Standing;
use crate::seen::Seen;
use crate::send::{Sending, Speaker, refused};
use crate::telegram::{Telegram, UNANSWERED_FRESH};

/// Why the road to people's nodes stands down where nothing configured it.
pub const NO_PEOPLE: &str = "the road to people's nodes is not configured";

// How many rooms or people Telegram is asked about at once.
const ASKED_AT_ONCE: usize = 8;

// How many of a room's recent lines an account reads for who spoke there when its members are asked.
const RECENT_LINES: usize = 200;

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

/// The provider: the bot account, how it speaks, the people's accounts and where each part stands.
pub struct TelegramProvider {
  telegram: Arc<Telegram>,
  speaker: Speaker,
  // Each supervisor's own bot, by the supervisor's name (docs/telegram.md, 「A bot for each supervisor」).
  bots: std::collections::BTreeMap<String, Speaker>,
  // What the supervisors' bots sent, noted so a person's account reading it back knows it as their sends' echo.
  bot_sends: Arc<crate::echoes::Echoes>,
  // Each supervisor's bot read for its one-to-ones, by the supervisor's name, and the rooms those one-to-ones are
  // given (docs/telegram.md, 「A bot for each supervisor」).
  private_readers: std::collections::BTreeMap<String, Arc<Telegram>>,
  dm_rooms: Arc<crate::dm_rooms::DmRooms>,
  // The people's accounts read on their nodes, and the rooms their one-to-ones are given (docs/people.md).
  accounts: Arc<Accounts>,
  person_rooms: Arc<crate::person_rooms::PersonRooms>,
  private_reading: Mutex<Vec<JoinHandle<()>>>,
  standing: Arc<Standing>,
  reading: Mutex<Option<JoinHandle<()>>>,
  listing: Mutex<Option<JoinHandle<()>>>,
  telling: Mutex<Option<JoinHandle<()>>>,
  // The profile pictures the residents handed over.
  kept: Arc<KeptAvatars>,
  // Each account's chats as its resident last listed them, or why it could not, and when; held while the resident is
  // asked, so one asker asks at a time and the others take its answer.
  listed: tokio::sync::Mutex<BTreeMap<i64, KeptDialogs>>,
}

// An account's chats as its resident listed them, or why it could not, and when.
type KeptDialogs = (Instant, Result<Vec<ReaderRoom>, String>);

/// How long the list of an account's chats stands before its resident is asked again.
const DIALOGS_FRESH: Duration = Duration::from_secs(60);

/// Each of `ids` asked by `ask`, `ASKED_AT_ONCE` at a time, its answer under its id; one whose asking came to no
/// answer stands with none.
pub(crate) async fn asked_each<T, F, Asking>(ids: &[i64], ask: F) -> BTreeMap<i64, T>
where
  T: Send + 'static,
  F: Fn(i64) -> Asking,
  Asking: Future<Output = T> + Send + 'static,
{
  let mut answers = BTreeMap::new();

  for some in ids.chunks(ASKED_AT_ONCE) {
    let mut asking = JoinSet::new();

    for &id in some {
      let answer = ask(id);

      asking.spawn(async move { (id, answer.await) });
    }

    while let Some(answer) = asking.join_next().await {
      if let Ok((id, answered)) = answer {
        answers.insert(id, answered);
      }
    }
  }

  answers
}

/// The name a voice or a verb crosses the wire by.
pub fn wire_name(value: &impl Serialize) -> String {
  serde_json::to_value(value)
    .ok()
    .and_then(|named| named.as_str().map(str::to_owned))
    .unwrap_or_default()
}

/// Whether a send is an act on a message standing, or the typing mark: one that carries no words of its own.
pub fn its_own_act(send: &ChatSend) -> bool {
  matches!(
    send,
    ChatSend::Typing { .. }
      | ChatSend::Reaction { .. }
      | ChatSend::Pin { .. }
      | ChatSend::Edit { .. }
      | ChatSend::Delete { .. }
  )
}

fn typing_for_an_account(request: &ChatSendRequest) -> bool {
  matches!(request.send, ChatSend::Typing { .. })
    && matches!(request.mode, None | Some(ChatVoice::BotAccount))
    && request.account_id.is_some()
}

// What a call for a person's account that did not go comes to: refused with its reason, whatever stopped it, as an
// account that cannot act now where it did not answer (bmo-chat's docs/contract.md, "The account a call is for").
pub(crate) fn refusal_of(not_done: NotDone) -> ChatRefusal {
  match not_done {
    NotDone::Refused(why) => why,
    NotDone::Failed(why) => {
      POLICY.unavailable(format!("the person's Telegram account did not answer: {why}"))
    }
  }
}

// Whether a send puts words or a file out, which in the avatar's voice go behind the prefix: every kind but the
// typing mark and the acts on a message standing.
fn carries_words(send: &ChatSend) -> bool {
  !its_own_act(send)
}

impl TelegramProvider {
  /// The provider over the bot account, speaking as `sending` configures it, with the record of what has been seen,
  /// where the residents' parts stand, the people's accounts and the pictures kept.
  pub fn new(
    telegram: Arc<Telegram>,
    sending: Sending,
    seen: Arc<Seen>,
    standing: Arc<Standing>,
    accounts: Arc<Accounts>,
    kept: Arc<KeptAvatars>,
  ) -> Self {
    Self {
      speaker: Speaker::new(telegram.api().clone(), sending, seen, telegram.lines().clone()),
      bots: Default::default(),
      bot_sends: Arc::default(),
      private_readers: Default::default(),
      dm_rooms: Arc::default(),
      accounts,
      person_rooms: Arc::default(),
      private_reading: Mutex::default(),
      telegram,
      standing,
      reading: Mutex::default(),
      listing: Mutex::default(),
      telling: Mutex::default(),
      kept,
      listed: tokio::sync::Mutex::default(),
    }
  }

  /// The rooms the supervisors' bots' one-to-ones are given.
  pub fn dm_rooms(&self) -> &Arc<crate::dm_rooms::DmRooms> {
    &self.dm_rooms
  }

  /// The people's accounts read (docs/people.md).
  pub fn accounts(&self) -> &Arc<Accounts> {
    &self.accounts
  }

  /// The road to people's own accounts (docs/people.md).
  pub fn people(&self) -> &Arc<crate::people::People> {
    self.accounts.people()
  }

  /// The rooms of people's own one-to-ones (docs/people.md, 「Numbers」).
  pub fn person_rooms(&self) -> &Arc<crate::person_rooms::PersonRooms> {
    &self.person_rooms
  }

  /// The provider whose people's one-to-ones' rooms are kept in `rooms`.
  pub fn with_person_rooms(mut self, rooms: Arc<crate::person_rooms::PersonRooms>) -> Self {
    self.person_rooms = rooms;
    self
  }

  /// The provider whose supervisors named in `tokens` speak through bots of their own, each asking the Bot API at
  /// `api` and keeping its messages in the service's ledger, and each read for its one-to-ones, whose rooms and
  /// file numbers are kept in the data folder `data` (docs/telegram.md, 「A bot for each supervisor」).
  pub fn with_supervisor_bots(
    mut self,
    api: &str,
    tokens: &std::collections::BTreeMap<String, String>,
    data: &std::path::Path,
  ) -> Self {
    self.dm_rooms = Arc::new(crate::dm_rooms::DmRooms::kept_in(data.join("supervisor-dms.jsonl")));
    self.private_readers = tokens
      .iter()
      .map(|(name, token)| {
        let reader = Telegram::new(
          token,
          api,
          None,
          self.speaker.seen().clone(),
          Arc::new(crate::file_ids::FileIds::kept_in(data.join(format!("file-ids.{name}.jsonl")))),
          data.join("spool"),
        )
        .with_own(self.telegram.own().clone());

        (name.clone(), Arc::new(reader))
      })
      .collect();
    self.bots = tokens
      .iter()
      .map(|(name, token)| {
        let bot = Speaker::new(
          crate::bot_api::BotApi::new(api, token),
          self.speaker.sending.clone(),
          self.speaker.seen().clone(),
          self.speaker.lines.clone(),
        )
        .noting_sends(self.bot_sends.clone());

        (name.clone(), bot)
      })
      .collect();
    self
  }

  /// What the supervisors' bots sent, for a person's account's reading of it to be known as their sends' echo.
  pub fn bot_sends(&self) -> Arc<crate::echoes::Echoes> {
    self.bot_sends.clone()
  }

  /// The numbers of the provider's bots, its own and every supervisor's: a chat with one is that bot's to read.
  pub fn bot_numbers(&self) -> BTreeSet<i64> {
    std::iter::once(self.telegram.me())
      .chain(self.bots.values().filter_map(Speaker::identity))
      .filter(|number| *number != 0)
      .collect()
  }

  // The voices a room of the bot's is read by and may be sent in: the declaration's active ones.
  fn active_voices(&self) -> Vec<ChatVoice> {
    self
      .modes()
      .into_iter()
      .filter(|mode| mode.standing == ChatModeStanding::Active)
      .map(|mode| mode.voice)
      .collect()
  }

  /// The chat `account` knows `room` by: its own one-to-one's chat, a group's own number; none for a room of another
  /// account's one-to-one, of the bot's or of a supervisor's bot.
  pub fn chat_of(&self, account: i64, room: i64) -> Option<i64> {
    match self.person_rooms.of_room(room) {
      Some(held) if held.group || held.account == account => Some(held.chat),
      Some(_) => None,
      None if room > 0 || room <= crate::dm_rooms::FIRST_ROOM => None,
      None => Some(room),
    }
  }

  // The account whose own one-to-one `room` is, where it is one.
  fn one_to_one_of(&self, room: i64) -> Option<i64> {
    self.person_rooms.of_room(room).filter(|held| !held.group).map(|held| held.account)
  }

  // A connected account that read `room`, its resident's client, and the chat it knows the room by.
  fn reader_of(&self, room: i64) -> Option<(i64, ReaderClient, i64)> {
    let (account, client) = self.accounts.reader_of(room, self.one_to_one_of(room))?;
    let chat = self.chat_of(account, room)?;

    Some((account, client, chat))
  }

  // Every chat of `account`, as its resident lists them, kept a minute.
  async fn dialogs(&self, account: i64, client: &ReaderClient) -> Result<Vec<ReaderRoom>, String> {
    let mut listed = self.listed.lock().await;
    let kept = listed
      .get(&account)
      .filter(|(at, answer)| at.elapsed() < if answer.is_ok() { DIALOGS_FRESH } else { UNANSWERED_FRESH });

    if let Some((_, answer)) = kept {
      return answer.clone();
    }

    let answer = client.dialogs().await;

    listed.insert(account, (Instant::now(), answer.clone()));

    answer
  }

  // Everyone an account that read the room lists in it, the senders of its recent lines kept first as the room's;
  // none where no connected account read it.
  async fn account_members(&self, room: i64) -> Option<Result<Vec<ChatMember>, String>> {
    let (_, client, chat) = self.reader_of(room)?;

    // Telegram may leave a member out of the account's list, so whoever spoke in the room's recent lines is kept as
    // one of its senders, for the bot account to check.
    if let Ok(ReaderRead::Messages(lines)) = client.messages(chat, RECENT_LINES, None).await {
      self.telegram.spoke(room, lines.iter().filter_map(|line| line.sender_id));
    }

    Some(client.members(chat).await)
  }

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

  // Whether the bot is in each of `chat_ids`, Telegram asked `ASKED_AT_ONCE` rooms at a time; a room whose asking
  // came to no answer counts as one the bot is not in.
  async fn bot_in_each(&self, chat_ids: &[i64]) -> BTreeMap<i64, bool> {
    let telegram = self.telegram.clone();

    asked_each(chat_ids, move |chat_id| {
      let telegram = telegram.clone();

      async move { telegram.bot_in(chat_id).await }
    })
    .await
  }

  /// Whether the receiving side reads a room the bot is not in through an account (docs/telegram.md, 「The rooms」).
  pub fn read_by_receiver(&self, room: i64) -> bool {
    self.accounts.read_through(room).is_some()
  }

  /// A room the bot is not in, under `title`, as the receiving side's reading of it makes it (docs/telegram.md, 「The
  /// rooms」): read through an account, the account's own number as its identity, both voices and no person of a
  /// one-to-one; otherwise read-only, no identity, its own voice alone and the person of a one-to-one, `person`.
  pub fn account_room(&self, room: i64, title: Option<String>, person: Option<i64>) -> ProviderRoom {
    match self.accounts.read_through(room) {
      Some(account) => ProviderRoom {
        id: room,
        owns: true,
        identity: self.accounts.me(account),
        private_to: None,
        title,
        modes: Some(vec![ChatVoice::HumanReader, ChatVoice::HumanAvatar]),
      },
      None => ProviderRoom {
        id: room,
        owns: true,
        identity: None,
        private_to: person,
        title,
        modes: Some(vec![ChatVoice::HumanReader]),
      },
    }
  }

  /// A person's own one-to-one or a group one started, as the protocol answers it.
  pub fn person_room(&self, room: i64) -> Option<ProviderRoom> {
    let held = self.person_rooms.of_room(room)?;

    Some(self.account_room(room, held.title, (!held.group).then_some(held.chat)))
  }

  // A room a conversation came to: the bot's where the bot is in it, the account's where it is not.
  async fn started_room(&self, room: i64, title: Option<String>) -> ProviderRoom {
    if self.person_rooms.of_room(room).is_none_or(|held| held.group) && self.telegram.bot_in(room).await {
      self.telegram.room_of(room, title, self.active_voices())
    } else {
      let held = self.person_rooms.of_room(room).filter(|held| !held.group);

      self.account_room(room, title, held.map(|held| held.chat))
    }
  }

  // The room `account`'s chat is listed under: the account's chat with the provider's bot as the bot's one-to-one
  // with the person, its chat with a supervisor's bot as that supervisor's one-to-one with the person where one is
  // held, a one-to-one as its band room, and any other chat as its own number.
  fn listed_room(&self, account: i64, chat: i64, title: Option<&str>) -> Option<i64> {
    let me = self.accounts.me(account);

    // The account's resident names its chat with the bot by the account's own number (docs/reader.md).
    if chat == self.telegram.me() || Some(chat) == me {
      return me;
    }

    let supervisor = self.bots.iter().find(|(_, bot)| bot.identity() == Some(chat)).map(|(name, _)| name);

    if let Some(supervisor) = supervisor {
      let me = self.accounts.me(account)?;

      return self.dm_rooms.held(supervisor, me);
    }

    Some(if chat > 0 { self.person_rooms.room_of(account, chat, title) } else { chat })
  }

  /// The prefix the avatar's words carry (docs/telegram.md, 「The avatar」): the send's own, none where it is
  /// missing or blank. A prefix the send names is learnt, so the line is read back as the agent's.
  pub fn avatar_prefix<'a>(&self, request: &'a ChatSendRequest) -> Option<&'a str> {
    let prefix = request.prefix.as_deref().filter(|prefix| !prefix.trim().is_empty())?;

    self.telegram.avatar().learn(prefix);
    Some(prefix)
  }

  // A client of the resident of the account a call names through its messenger account, made to answer; or the
  // refusal the call is answered with.
  async fn account_client(
    &self,
    account_id: Option<i64>,
    messenger: &ChatMessengerAccount,
  ) -> Result<(i64, ReaderClient), NotDone> {
    let account = account_id.ok_or_else(|| {
      NotDone::Failed("a call through a person's messenger account names no account".to_owned())
    })?;
    let node = node_of(messenger)?;

    if let Some(down) = self.people().down() {
      return Err(NotDone::Failed(down));
    }

    Ok((account, self.accounts.clone().ready_now(account, node).await?))
  }

  /// A send in a person's account, in `voice`, through that account's resident; never by the bot instead. The
  /// person's own words go as they are, the avatar's behind its prefix. It is going into its room until it is
  /// answered, so its echo waits for it.
  async fn in_account(
    &self,
    request: &ChatSendRequest,
    voice: ChatVoice,
  ) -> Result<ChatSendResult, ChatFailure> {
    let Some(messenger) = &request.messenger_account else {
      let why = "the send names no person's messenger account to speak in";

      return Ok(refused(POLICY.mode_down(&wire_name(&voice), Some(why))));
    };
    let Some(account) = request.account_id else {
      return Ok(refused(POLICY.mode_down(&wire_name(&voice), Some("the send names no account"))));
    };
    let room = request.room_id;
    let Some(chat) = self.chat_of(account, room) else {
      return Ok(refused(POLICY.read_only()));
    };
    let bot_in =
      self.person_rooms.of_room(room).is_none_or(|held| held.group) && self.telegram.bot_in(room).await;

    // A room the bot is not in takes the avatar only where the receiving side reads it through this account.
    if voice == ChatVoice::HumanAvatar && !bot_in && !self.accounts.reads(account, room) {
      return Ok(refused(POLICY.read_only()));
    }

    // Only words carry the prefix: a send in the avatar's voice that puts words out and names none is refused.
    let prefix = match voice {
      ChatVoice::HumanAvatar => self.avatar_prefix(request),
      _ => None,
    };

    if voice == ChatVoice::HumanAvatar && prefix.is_none() && carries_words(&request.send) {
      return Ok(refused(POLICY.avatar_unprefixed()));
    }

    let client = match self.account_client(Some(account), messenger).await {
      Ok((_, client)) => client,
      Err(NotDone::Refused(why)) => return Ok(refused(why)),
      Err(NotDone::Failed(why)) => return Ok(refused(POLICY.mode_down(&wire_name(&voice), Some(&why)))),
    };
    let numbers_own = !basic_group(chat) || self.accounts.reads_basic(room, account);
    let echoes = self.telegram.echoes();
    let _going = echoes.going(room);
    let voice = OwnerVoice {
      speaker: &self.speaker,
      reader: &client,
      chat,
      numbers_own,
      echoes,
      voice,
      prefix,
      tag: request.tag.as_deref(),
    };

    voice.send(request).await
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

    let Some(chat) = self.chat_of(account, room) else {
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

#[async_trait]
impl ChatProvider for TelegramProvider {
  fn key(&self) -> &str {
    crate::VIA
  }

  fn label(&self) -> &str {
    &POLICY.telegram.label
  }

  fn version(&self) -> &str {
    crate::VERSION
  }

  fn configured(&self) -> Option<String> {
    self.telegram.configured()
  }

  async fn start(&self, receiver: Arc<dyn ChatReceiver>) -> Result<(), ChatFailure> {
    let reading = tokio::spawn(self.telegram.clone().read(receiver.clone()));
    let private: Vec<JoinHandle<()>> = self
      .private_readers
      .iter()
      .map(|(name, reader)| {
        tokio::spawn(reader.clone().read_private(receiver.clone(), name.clone(), self.dm_rooms.clone()))
      })
      .collect();
    let listing = self.accounts.clone().read_at_start(receiver.clone());
    let telling = crate::renumbered::keep_told(
      self.person_rooms.clone(),
      self.speaker.seen().clone(),
      self.accounts.clone(),
      self.bot_numbers(),
      receiver.clone(),
    );

    for earlier in
      std::mem::replace(&mut *self.private_reading.lock().unwrap_or_else(PoisonError::into_inner), private)
    {
      earlier.abort();
    }

    if let Some(earlier) = self.reading.lock().unwrap_or_else(PoisonError::into_inner).replace(reading) {
      earlier.abort();
    }

    if let Some(earlier) = self.listing.lock().unwrap_or_else(PoisonError::into_inner).replace(listing) {
      earlier.abort();
    }

    if let Some(earlier) = self.telling.lock().unwrap_or_else(PoisonError::into_inner).replace(telling) {
      earlier.abort();
    }

    Ok(())
  }

  async fn stop(&self) {
    if let Some(reading) = self.reading.lock().unwrap_or_else(PoisonError::into_inner).take() {
      reading.abort();
    }

    if let Some(listing) = self.listing.lock().unwrap_or_else(PoisonError::into_inner).take() {
      listing.abort();
    }

    if let Some(telling) = self.telling.lock().unwrap_or_else(PoisonError::into_inner).take() {
      telling.abort();
    }

    self.accounts.stop_all();

    for reading in std::mem::take(&mut *self.private_reading.lock().unwrap_or_else(PoisonError::into_inner))
    {
      reading.abort();
    }
  }

  fn health(&self) -> ChatHealth {
    match self.configured().or_else(|| self.telegram.standing()) {
      None => ChatHealth::ready(self.version()),
      Some(reason) => ChatHealth::not_ready(self.version(), reason),
    }
  }

  fn modes(&self) -> Vec<ChatReadMode> {
    let (connected, reason) = self.accounts.standing();
    let mode = |voice: ChatVoice, standing: ChatModeStanding, reason: Option<String>| ChatReadMode {
      voice,
      reach: ChatReach::AllMessages,
      standing,
      reason,
      // An answer can be pinned in every voice: an account finds the line by the message's number.
      can_reply_to: true,
    };
    let standing = if connected { ChatModeStanding::Active } else { ChatModeStanding::Inactive };

    // A person's own words and the avatar's both stand on the people's accounts, and so stand or fall together.
    vec![
      mode(ChatVoice::BotAccount, ChatModeStanding::Active, None),
      mode(ChatVoice::HumanReader, standing, reason.clone()),
      mode(ChatVoice::HumanAvatar, standing, reason),
    ]
  }

  fn can(&self) -> BTreeSet<ChatCapability> {
    let reading = self.accounts.standing().0;
    let mut can: BTreeSet<ChatCapability> = POLICY.telegram.can.iter().copied().collect();

    // A person's own account lists its contacts and starts conversations on their node (docs/people.md).
    if !self.people().standing() {
      can.remove(&ChatCapability::ContactList);
      can.remove(&ChatCapability::StartChat);
      can.remove(&ChatCapability::StartGroup);
    }

    if !reading {
      can.remove(&ChatCapability::FetchMedia);
      // The bot account hears nobody's typing, status or reading: only the people's accounts do.
      can.remove(&ChatCapability::PeopleTyping);
      can.remove(&ChatCapability::Presence);
      can.remove(&ChatCapability::ReadCounts);
    }

    if !reading || self.standing.history().is_some() {
      can.remove(&ChatCapability::History);
    }

    if !reading || self.standing.avatars().is_some() {
      can.remove(&ChatCapability::Avatars);
    }

    can
  }

  fn dialect(&self) -> &dyn ChatDialect {
    &TelegramHtml
  }

  fn speakers(&self) -> bool {
    !self.bots.is_empty()
  }

  // A call that hands a person's messenger account runs in their own account, on the node it names
  // (docs/people.md).
  fn attaches_people(&self) -> bool {
    true
  }

  // A person's Telegram account is read through a node of theirs alone.
  fn account_ways(&self) -> Vec<String> {
    vec![wire_name(&bmo_chat::ChatAccountWay::Node)]
  }

  // A person's account signs in once with the code Telegram sends to their app (docs/people.md, 「Signing a person
  // in」).
  fn sign_in(&self) -> Option<bmo_chat::ChatSignIn> {
    Some(bmo_chat::ChatSignIn {
      secret: POLICY.people.sign_in_secret.clone(),
      fields: POLICY.people.sign_in_fields.clone(),
    })
  }

  fn numbering(&self) -> ChatNumbering {
    ChatNumbering {
      rooms: ChatNumberSpace::Native,
      people: ChatNumberSpace::Native,
      messages: ChatNumberSpace::Native,
      ranges: ChatNumberRanges::default(),
    }
  }

  // Each file of a multipart send is written here as it arrives, and each file the gathering fetched past the
  // Bot API's ceiling stands here until the receiving side took it (docs/telegram.md, 「Reading a room」).
  fn spool(&self) -> PathBuf {
    self.telegram.spool()
  }

  async fn room(&self, room_id: i64) -> Result<Option<ProviderRoom>, ChatFailure> {
    // A person's own one-to-one is a room of theirs alone (docs/people.md, 「Numbers」); a group one started is
    // answered as theirs only where nothing else here knows it.
    let person_room = self.person_room(room_id);

    if let Some(room) = person_room.clone().filter(|_| self.one_to_one_of(room_id).is_some()) {
      return Ok(Some(room));
    }

    // A supervisor's one-to-one is a one-to-one with its person whose bot is the supervisor's.
    if let Some(dm) = self.dm_rooms.of_room(room_id) {
      return Ok(Some(ProviderRoom {
        id: room_id,
        owns: true,
        identity: self.bots.get(&dm.supervisor).and_then(Speaker::identity),
        private_to: Some(dm.person),
        title: None,
        modes: Some(vec![ChatVoice::BotAccount]),
      }));
    }

    if self.telegram.bot_in(room_id).await {
      return Ok(Some(self.telegram.bot_room(room_id, self.active_voices()).await));
    }

    // A room the bot is not in is the people's accounts': one an account read, under its title, or one seen.
    if room_id < 0
      && let Some((account, client, chat)) = self.reader_of(room_id)
    {
      let title = self
        .dialogs(account, &client)
        .await
        .unwrap_or_default()
        .into_iter()
        .find(|room| room.chat_id == chat)
        .and_then(|room| room.title);

      return Ok(Some(self.account_room(room_id, title, None)));
    }

    if room_id < 0
      && (self.telegram.has_seen(room_id)
        || self.accounts.read_through(room_id).is_some()
        || !self.accounts.readers_of(room_id).is_empty())
    {
      return Ok(Some(self.account_room(room_id, None, None)));
    }

    Ok(person_room)
  }

  // A person's one-to-one with the bot, which Telegram numbers by the person: one the bot can speak into
  // unprompted only once the person has started it (docs/telegram.md, 「The rooms」). A supervisor's bot or a
  // person's own account is not this provider's account, so neither's one-to-one is answered.
  async fn private_room(&self, person: i64) -> Result<Option<i64>, ChatFailure> {
    if self.telegram.private_room_of(person).is_none() {
      return Ok(None);
    }

    Ok(self.telegram.bot_in(person).await.then_some(person))
  }

  // The bot's own rooms alone, where no account is named: every room seen that the bot is in (docs/telegram.md,
  // 「The rooms」), so no person's chats are shown to another.
  async fn account_rooms(&self) -> Result<Vec<ProviderRoom>, ChatFailure> {
    let rooms: Vec<i64> = self
      .telegram
      .seen_rooms()
      .into_iter()
      .filter(|room| self.person_rooms.of_room(*room).is_none() && self.dm_rooms.of_room(*room).is_none())
      .collect::<BTreeSet<i64>>()
      .into_iter()
      .collect();
    let present = self.bot_in_each(&rooms).await;
    let voices = self.active_voices();
    let mut listed = Vec::new();

    for room in rooms.into_iter().filter(|room| present.get(room).copied().unwrap_or(false)) {
      listed.push(self.telegram.bot_room(room, voices.clone()).await);
    }

    Ok(listed)
  }

  // The rooms of the account a call names through its messenger account, each chat once (docs/telegram.md, 「The
  // rooms」); the bot's own rooms where it names no account at all. One that names an account and no messenger
  // account of it fails: no other account's rooms answer for it.
  async fn account_rooms_through(
    &self,
    account_id: Option<i64>,
    messenger: Option<&ChatMessengerAccount>,
  ) -> Result<Vec<ProviderRoom>, ChatFailure> {
    let Some(messenger) = messenger else {
      if account_id.is_some() {
        return Err(format!("the account's rooms were not read: {}", POLICY.people.account_unnamed).into());
      }
      return self.account_rooms().await;
    };
    let (account, client) = self
      .account_client(account_id, messenger)
      .await
      .map_err(|not_done| format!("the account's rooms were not read: {}", refusal_of(not_done)))?;
    let dialogs = self
      .dialogs(account, &client)
      .await
      .map_err(|why| format!("the account's rooms were not read: {why}"))?;
    let mut titles: BTreeMap<i64, Option<String>> = BTreeMap::new();

    for ReaderRoom { chat_id, title } in dialogs {
      if let Some(room) = self.listed_room(account, chat_id, title.as_deref()) {
        titles.entry(room).or_insert(title);
      }
    }

    let groups: Vec<i64> = titles
      .keys()
      .copied()
      .filter(|room| self.one_to_one_of(*room).is_none() && self.dm_rooms.of_room(*room).is_none())
      .collect();
    let present = self.bot_in_each(&groups).await;
    let voices = self.active_voices();
    let mut rooms = Vec::new();

    for (room, title) in titles {
      let listed = if self.one_to_one_of(room).is_some() {
        self.person_room(room)
      } else if self.dm_rooms.of_room(room).is_some() {
        self.room(room).await.ok().flatten().map(|answered| ProviderRoom { title, ..answered })
      } else if present.get(&room).copied().unwrap_or(false) {
        Some(self.telegram.room_of(room, title, voices.clone()))
      } else {
        Some(self.account_room(room, title, None))
      };

      rooms.extend(listed);
    }

    Ok(rooms)
  }

  // A person's contacts, listed through their account's resident where the call hands their messenger account
  // (docs/people.md); none where it names no account at all, since the bot accounts have none. One that names an
  // account and no messenger account of it fails: no other account's contacts answer for it.
  async fn contacts_through(
    &self,
    account_id: Option<i64>,
    messenger: Option<&ChatMessengerAccount>,
  ) -> Result<Vec<ChatContact>, ChatFailure> {
    let Some(messenger) = messenger else {
      if account_id.is_some() {
        return Err(
          format!("the person's contacts were not read: {}", POLICY.people.account_unnamed).into(),
        );
      }
      return Ok(Vec::new());
    };
    let (account, client) = self
      .account_client(account_id, messenger)
      .await
      .map_err(|not_done| format!("the person's contacts were not read: {}", refusal_of(not_done)))?;
    let contacts = client
      .contacts()
      .await
      .map_err(|why| format!("the person's contacts were not read: {why}"))?;

    Ok(
      contacts
        .into_iter()
        .map(|contact| ChatContact {
          room_id: contact.chat_id.and_then(|chat| self.listed_room(account, chat, Some(&contact.name))),
          id: contact.id,
          name: contact.name,
          kind: if contact.bot { ChatContactKind::Bot } else { ChatContactKind::Person },
        })
        .collect(),
    )
  }

  async fn contacts(&self, _account_id: Option<i64>) -> Result<Vec<ChatContact>, ChatFailure> {
    Ok(Vec::new())
  }

  // The number an attached account stands under: its own, as its resident or its sign-in told it.
  async fn attached_person(
    &self,
    account_id: Option<i64>,
    _messenger: &ChatMessengerAccount,
  ) -> Result<Option<i64>, ChatFailure> {
    Ok(account_id.and_then(|account| self.accounts.me(account)))
  }

  /// The receiving side told us at the moment a person set or removed a messenger account or moved its node that
  /// the accounts changed, so the list is asked of it again at once and the change is applied now (docs/people.md,
  /// 「The accounts read」). This is the trigger: no clock asks the list and no wait for a call to name an account
  /// the last list does not read.
  async fn accounts_changed(&self) -> Result<(), ChatFailure> {
    self.accounts.notify_changed().await;
    Ok(())
  }

  // A room's members (docs/telegram.md, 「The members of a room」): everyone an account that read the room lists,
  // then whoever the bot account can tell is still there. Where none gave any, the room's members are not held,
  // for the reason of each that tried.
  async fn members(&self, room_id: i64) -> Result<ChatMembersResult, ChatFailure> {
    // A supervisor's one-to-one holds its person and the supervisor's bot.
    if let Some(dm) = self.dm_rooms.of_room(room_id) {
      let bot = self.bots.get(&dm.supervisor).and_then(Speaker::identity);
      let members = [Some(dm.person), bot]
        .into_iter()
        .flatten()
        .map(|person| ChatMember {
          person: Some(person),
          name: String::new(),
          status_message: None,
        })
        .collect();

      return Ok(ChatMembersResult::Listed(members));
    }

    let mut lists = Vec::new();
    let mut unread = Vec::new();

    match self.account_members(room_id).await {
      Some(Ok(listed)) => lists.push(listed),
      Some(Err(why)) => unread.push(format!("the account that read it read none: {why}")),
      None => {}
    }

    if self.one_to_one_of(room_id).is_none() && self.telegram.bot_in(room_id).await {
      match self.telegram.bot_members(room_id).await {
        Ok(listed) => lists.push(listed),
        Err(why) => unread.push(format!("the bot account read none: {why}")),
      }
    }

    if lists.is_empty() {
      let reason = if unread.is_empty() {
        format!("neither the bot nor a connected account that read it is in room {room_id}")
      } else {
        unread.join("; ")
      };

      return Ok(ChatMembersResult::Unheld { reason });
    }

    Ok(ChatMembersResult::Listed(merged(lists)))
  }

  // A conversation started by the account the call names, never by the bot, which cannot start a one-to-one
  // (docs/telegram.md, 「Contacts and starting a conversation」).
  async fn start_chat(&self, request: ChatStartRequest) -> Result<ChatStartResult, ChatFailure> {
    let Some(messenger) = request.messenger_account.clone() else {
      if request.account_id.is_none() {
        return Ok(ChatStartResult::Refused(POLICY.account_required(&POLICY.people.start_unnamed)));
      }
      return Ok(ChatStartResult::Refused(POLICY.person(&POLICY.people.account_unnamed, &[])));
    };
    let (account, client) = match self.account_client(request.account_id, &messenger).await {
      Ok(ready) => ready,
      Err(not_done) => return Ok(ChatStartResult::Refused(refusal_of(not_done))),
    };
    let started = client
      .start(&request.start)
      .await
      .map_err(|why| format!("the account did not start the conversation: {why}"))?;

    Ok(match started {
      ReaderStart::Started { chat_id, title } if chat_id > 0 => {
        let room = self.person_rooms.room_of(account, chat_id, title.as_deref());

        ChatStartResult::Started(self.started_room(room, title).await)
      }
      ReaderStart::Started { chat_id, title } => {
        self.person_rooms.keep_group(account, chat_id, title.as_deref());

        ChatStartResult::Started(self.started_room(chat_id, title).await)
      }
      ReaderStart::NoContact(contact_id) => ChatStartResult::NoContact { contact_id },
      ReaderStart::Refused(reason) => ChatStartResult::Refused(POLICY.refused(&reason)),
    })
  }

  async fn send(&self, request: ChatSendRequest) -> Result<ChatSendResult, ChatFailure> {
    // A send in a person's own voice, or the avatar's, goes in the account the send names (docs/people.md).
    if let Some(voice @ (ChatVoice::HumanReader | ChatVoice::HumanAvatar)) = request.mode {
      return self.in_account(&request, voice).await;
    }

    // A person's own one-to-one takes no other send.
    if self.one_to_one_of(request.room_id).is_some() {
      return Ok(refused(POLICY.read_only()));
    }

    // A supervisor's one-to-one is spoken in through that supervisor's bot alone, to the person's private chat,
    // whatever voice or speaker the send names.
    if let Some(dm) = self.dm_rooms.of_room(request.room_id) {
      let Some(bot) = self.bots.get(&dm.supervisor) else {
        return Ok(refused(POLICY.read_only()));
      };

      return bot
        .send(dm.person, request.reply_to_message_id, request.quoted_passage.as_deref(), &request.send)
        .await;
    }

    // A send naming a supervisor goes through its own bot alone; any other speaker is refused, so another account's
    // words go in the service's voice with their name before them. Where that bot cannot send — none, not in the
    // room, or turned down — the refusal is the answer and nothing goes out in another account: the receiver sends
    // the words again in a person's account and keeps the voice they went out in (docs/telegram.md, 「A bot for each
    // supervisor」).
    if let Some(speaker) = &request.speaker {
      let Some(bot) = self.bots.get(speaker).filter(|_| !speaker.contains(':')) else {
        return Ok(refused(ChatRefusal::SpeakerNotAllowed {
          label: self.label().to_owned(),
          speaker: speaker.clone(),
        }));
      };

      let _going = self.bot_sends.going(request.room_id);

      return bot
        .send(
          request.room_id,
          request.reply_to_message_id,
          request.quoted_passage.as_deref(),
          &request.send,
        )
        .await;
    }

    // A person's typing goes only in their own voice: one in the bot's voice for an account is that account's, which
    // the bot cannot show (docs/telegram.md, 「Sends」).
    if typing_for_an_account(&request) {
      return Ok(refused(POLICY.typing_account()));
    }

    // A room the bot is not in takes no words of the bot's (docs/telegram.md, 「The rooms」).
    if !self.telegram.bot_in(request.room_id).await {
      return Ok(refused(POLICY.read_only()));
    }

    match request.mode {
      None | Some(ChatVoice::BotAccount) => {
        self
          .speaker
          .send(
            request.room_id,
            request.reply_to_message_id,
            request.quoted_passage.as_deref(),
            &request.send,
          )
          .await
      }
      Some(other) => Ok(refused(POLICY.mode_down(&wire_name(&other), None))),
    }
  }

  async fn fetch_media(&self, request: ChatMediaRequest) -> Result<ChatMediaResult, ChatFailure> {
    let ChatMediaRequest {
      room_id,
      message_id,
      sent_at,
    } = request;
    // A person's one-to-one with the bot is fetched through that person's own account, which knows the chat by its
    // own number (docs/people.md, 「Which calls take it」).
    // The account finds the line by the second it was sent in, since it numbers that chat's lines apart from the bot.
    let reader = self.reader_of(room_id).or_else(|| {
      let (account, client) =
        self.accounts.own_reader(room_id).filter(|_| room_id > 0 && sent_at.is_some())?;

      Some((account, client, room_id))
    });
    let Some((_, client, chat)) = reader else {
      let why = format!("no connected account read room {room_id}");

      return Ok(ChatMediaResult::Refused(
        POLICY.mode_down(&wire_name(&ChatVoice::HumanReader), Some(&why)),
      ));
    };
    // A message that carries no picture may carry a file, which the account finds only by the second it was sent
    // in; with no second named, the picture's answer stands.
    let fetched = match (client.picture(chat, message_id, sent_at).await, sent_at) {
      (ReaderFetch::Unavailable(_), Some(sent_at)) => client.file(chat, message_id, sent_at).await,
      (other, _) => other,
    };

    Ok(match fetched {
      // A file the bot account handed over is fetched again under the id it crossed with.
      ReaderFetch::Fetched(file) => ChatMediaResult::Fetched(vec![MessageFile {
        id: self.telegram.file_id_of(room_id, message_id).unwrap_or(file.id),
        ..file
      }]),
      ReaderFetch::Unavailable(reason) => ChatMediaResult::Unavailable { reason },
      ReaderFetch::NoReader(reason) => {
        ChatMediaResult::Refused(POLICY.mode_down(&wire_name(&ChatVoice::HumanReader), Some(&reason)))
      }
    })
  }

  async fn avatars(&self) -> Result<Vec<ChatAvatar>, ChatFailure> {
    Ok(self.kept.listed())
  }

  async fn avatar(&self, kind: ChatAvatarKind, id: i64) -> Result<Option<ChatPicture>, ChatFailure> {
    let path = self.kept.path(kind, id);

    match tokio::fs::read(&path).await {
      Ok(bytes) => Ok(Some(ChatPicture {
        mime: "image/jpeg".to_owned(),
        bytes,
      })),
      Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
      Err(error) => Err(format!("the picture {} could not be read: {error}", path.display()).into()),
    }
  }
}
