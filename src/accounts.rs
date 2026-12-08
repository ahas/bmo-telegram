//! The people's accounts the provider reads (docs/people.md, 「The accounts read」, 「The seam over runs」): the list the
//! receiving side gives, read as the service starts and again where a call names an account it does not yet read — the
//! call is the trigger, no clock asks the list again; for each account read on a node, a loop that keeps its resident
//! and pumps its queue; what each resident last said of its account; and the record of which accounts handed each
//! room's lines over, kept in the data folder with each account's own number.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock, PoisonError, RwLock};
use std::time::Duration;

use async_trait::async_trait;
use bmo_chat::{AccountsQuery, ChatAccountWay, ChatReceiver, ReceiverAccount, ReceiverRoom};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use crate::people::{Ensured, People, PumpAnswer, Pumped, Relayed, Request, ResidentState, SignedIn};
use crate::reader::{ReaderClient, Transport};
use crate::relations::{OWNER, Relations, Tuple, Unnamed, room_object};
use crate::wire::Answered;

/// How long a failed pump waits first, and the longest it waits as failures go on.
pub const FIRST_PAUSE: Duration = Duration::from_secs(2);
pub const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// How often the loops of a node's accounts hold off pumping, and for how long, so the hub finds the node with no
/// run going.
pub const QUIET_EVERY: Duration = Duration::from_secs(600);
pub const QUIET_FOR: Duration = Duration::from_secs(20);

/// How long the stop of an account on the node it left is tried again before the account is read on its new node
/// all the same.
pub const STOP_GIVES_UP: Duration = Duration::from_secs(300);

/// The longest a pump may still be going after it started: the wait the resident is given, and the run's own time.
pub const PUMP_LASTS: Duration = Duration::from_millis(crate::people::PUMP_WAIT_MS + 5_000);

// How many accounts a page of the list is asked for.
const PAGE: u32 = 100;

/// The numbers the people's accounts speak under on Telegram, each learnt from its account's resident or sign-in, by
/// which a line the bot account reads is known as an account's own (docs/telegram.md, 「The account's voice」,
/// 「The avatar」).
#[derive(Debug, Default)]
pub struct OwnNumbers(RwLock<BTreeSet<i64>>);

impl OwnNumbers {
  /// The numbers known so far: `numbers`.
  pub fn of(numbers: impl IntoIterator<Item = i64>) -> Self {
    Self(RwLock::new(numbers.into_iter().filter(|number| *number != 0).collect()))
  }

  /// Whether `number` is an account's own.
  pub fn holds(&self, number: i64) -> bool {
    self.0.read().unwrap_or_else(PoisonError::into_inner).contains(&number)
  }

  /// `number` known as an account's own.
  pub fn add(&self, number: i64) {
    if number != 0 {
      self.0.write().unwrap_or_else(PoisonError::into_inner).insert(number);
    }
  }
}

/// The quiet windows of the nodes, one each, which the loops of every account on a node share (docs/people.md, 「The
/// seam over runs」): every `QUIET_EVERY` the node stands `QUIET_FOR` with no pump going.
#[derive(Debug, Default)]
pub struct QuietWindows(Mutex<BTreeMap<String, Instant>>);

impl QuietWindows {
  /// How long a loop on `node` holds off at `now` before its next pump; none where a pump may start. A pump started
  /// now could still be going `PUMP_LASTS` later, so none starts that could reach into the node's next window, and
  /// every loop of the node holds off until that window has ended. A node's first window opens `QUIET_EVERY` after
  /// it is first asked of.
  pub fn hold_off(&self, node: &str, now: Instant) -> Option<Duration> {
    let mut windows = self.0.lock().unwrap_or_else(PoisonError::into_inner);
    let opens = windows.entry(node.to_owned()).or_insert(now + QUIET_EVERY);

    while now >= *opens + QUIET_FOR {
      *opens += QUIET_EVERY;
    }

    (now + PUMP_LASTS > *opens).then(|| *opens + QUIET_FOR - now)
  }
}

/// The requests a resident queued, each answered by the service's handlers for its account.
#[async_trait]
pub trait Dispatch: Send + Sync {
  async fn dispatch(&self, account: i64, request: &Request) -> PumpAnswer;
}

/// What a resident last said of its account, and where it runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccountState {
  pub node: String,
  pub connected: bool,
  pub reason: Option<String>,
}

// What is kept in the data folder: each account's own number, every account that handed each room's lines over in
// the order they first did, and the account each basic group is read through.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Record {
  #[serde(default)]
  me: BTreeMap<i64, i64>,
  #[serde(default)]
  readers: BTreeMap<i64, Vec<i64>>,
  #[serde(default)]
  basic: BTreeMap<i64, i64>,
}

// A stop of a resident on a node it is no longer read on, going on until it answers or is given up on: its task,
// and whether it has ended.
struct PendingStop {
  task: JoinHandle<()>,
  done: watch::Receiver<bool>,
}

impl PendingStop {
  fn ended(&self) -> bool {
    *self.done.borrow() || self.task.is_finished()
  }
}

// One account's loop as it runs: the node it runs on and its task.
struct Running {
  node: String,
  task: JoinHandle<()>,
  signed_in: Arc<Notify>,
}

/// The accounts read, their loops and their record.
pub struct Accounts {
  people: Arc<People>,
  own: Arc<OwnNumbers>,
  file: Option<PathBuf>,
  record: Mutex<Record>,
  list: RwLock<Option<BTreeMap<i64, ReceiverAccount>>>,
  failure: Mutex<Option<String>>,
  states: Mutex<BTreeMap<i64, AccountState>>,
  running: Mutex<BTreeMap<i64, Running>>,
  dispatch: OnceLock<Arc<dyn Dispatch>>,
  quiet: QuietWindows,
  // The stops of residents on nodes their accounts left, by account and node.
  stops: Mutex<BTreeMap<(i64, String), PendingStop>>,
  // The accounts passed over, each with the way and the node it was listed with when it was said on the log.
  passed_over: Mutex<BTreeMap<i64, (ChatAccountWay, Option<String>)>>,
  // The relation store who reads which room is written to and asked of (docs/people.md, 「Who reads a room」).
  relations: RwLock<Arc<dyn Relations>>,
  // Each room and account whose owner relation the store took since the service started.
  owners_written: Mutex<BTreeSet<(i64, i64)>>,
  // The receiving side the list is read from again when a call names an account it does not yet read, held once
  // as the service starts (docs/people.md, 「The accounts read」).
  receiver: OnceLock<Arc<dyn ChatReceiver>>,
}

impl Default for Accounts {
  /// No person's account read: the road to people's nodes not configured, no account's own number known.
  fn default() -> Self {
    let people = People::new(
      Err(crate::provider::NO_PEOPLE.to_owned()),
      Arc::new(crate::people::NodeService::new("", PathBuf::new())),
    );

    Self::new(Arc::new(people), Arc::default(), None)
  }
}

// The node an account is listed on, where it names one.
fn node_named(account: &ReceiverAccount) -> Option<String> {
  account.node.clone().filter(|node| !node.is_empty())
}

/// Whether a room numbers its messages per account: a basic group, below zero but not a supergroup or a channel.
pub fn basic_group(chat: i64) -> bool {
  chat < 0 && !chat.to_string().starts_with("-100")
}

impl Accounts {
  /// The accounts over `people`, the numbers of their own kept in `own`, their record kept in `file` where one is
  /// named and read back from it.
  pub fn new(people: Arc<People>, own: Arc<OwnNumbers>, file: Option<PathBuf>) -> Self {
    let record: Record = file
      .as_ref()
      .and_then(|file| std::fs::read(file).ok())
      .and_then(|bytes| serde_json::from_slice(&bytes).ok())
      .unwrap_or_default();

    for me in record.me.values() {
      own.add(*me);
    }

    Self {
      people,
      own,
      file,
      record: Mutex::new(record),
      list: RwLock::default(),
      failure: Mutex::default(),
      states: Mutex::default(),
      running: Mutex::default(),
      dispatch: OnceLock::new(),
      quiet: QuietWindows::default(),
      stops: Mutex::default(),
      passed_over: Mutex::default(),
      relations: RwLock::new(Arc::new(Unnamed)),
      owners_written: Mutex::default(),
      receiver: OnceLock::new(),
    }
  }

  /// The accounts writing and asking who reads which room of `relations`, rather than of no store at all.
  pub fn relate_through(&self, relations: Arc<dyn Relations>) {
    *self.relations.write().unwrap_or_else(PoisonError::into_inner) = relations;
  }

  /// The relation store who reads which room is asked of.
  pub fn relations(&self) -> Arc<dyn Relations> {
    self.relations.read().unwrap_or_else(PoisonError::into_inner).clone()
  }

  /// Every account that handed a room's lines over written as an owner of the room in the relation store
  /// (docs/people.md, 「Who reads a room」), each once since the service started; one the store did not take is
  /// written again the next time.
  pub async fn write_owners(&self) {
    let pairs: Vec<(i64, i64)> = {
      let record = self.record.lock().unwrap_or_else(PoisonError::into_inner);
      let written = self.owners_written.lock().unwrap_or_else(PoisonError::into_inner);

      record
        .readers
        .iter()
        .flat_map(|(room, readers)| readers.iter().map(move |account| (*room, *account)))
        .filter(|pair| !written.contains(pair))
        .collect()
    };
    let relations = self.relations();

    if !relations.configured() {
      return;
    }

    for (room, account) in pairs {
      match relations.write(&Tuple::of(account, OWNER, &room_object(room))).await {
        Ok(()) => {
          self
            .owners_written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((room, account));
        }
        Err(why) => {
          eprintln!("telegram: account {account} was not written as an owner of room {room}: {why}");
        }
      }
    }
  }

  /// The receiving side the list is read from again when a call names an account it does not yet read; held once,
  /// as the service starts.
  pub fn hold_receiver(&self, receiver: Arc<dyn ChatReceiver>) {
    let _ = self.receiver.set(receiver);
  }

  /// The handlers the requests of every resident are answered by; set once, before any loop runs.
  pub fn dispatch_to(&self, dispatch: Arc<dyn Dispatch>) {
    let _ = self.dispatch.set(dispatch);
  }

  /// The road the accounts are reached by.
  pub fn people(&self) -> &Arc<People> {
    &self.people
  }

  /// The numbers the accounts speak under.
  pub fn own(&self) -> &Arc<OwnNumbers> {
    &self.own
  }

  fn keep(&self, record: &Record) {
    let Some(file) = &self.file else { return };

    if let Err(why) = std::fs::write(file, serde_json::to_vec(record).unwrap_or_default()) {
      eprintln!("telegram: the record of the accounts read was not kept: {why}");
    }
  }

  /// `account`'s own number as its resident or its sign-in told it.
  pub fn me(&self, account: i64) -> Option<i64> {
    self.record.lock().unwrap_or_else(PoisonError::into_inner).me.get(&account).copied()
  }

  /// `account`'s own number kept.
  pub fn told_me(&self, account: i64, me: i64) {
    if me == 0 {
      return;
    }

    self.own.add(me);

    let mut record = self.record.lock().unwrap_or_else(PoisonError::into_inner);

    if record.me.insert(account, me) != Some(me) {
      self.keep(&record);
    }
  }

  /// `account` recorded as having handed a line of `room` over.
  pub fn handed(&self, room: i64, account: i64) {
    let mut record = self.record.lock().unwrap_or_else(PoisonError::into_inner);
    let readers = record.readers.entry(room).or_default();

    if !readers.contains(&account) {
      readers.push(account);
      self.keep(&record);
    }
  }

  /// Whether a basic group is read through `account`, claiming it for `account` where no account is recorded yet:
  /// the first account whose resident handed a line of it over is the one it is read through. Only a hand-over
  /// claims a group; anything else asks `basic_reader`.
  pub fn claims_basic(&self, room: i64, account: i64) -> bool {
    let mut record = self.record.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some(reader) = record.basic.get(&room) {
      return *reader == account;
    }

    record.basic.insert(room, account);
    self.keep(&record);
    true
  }

  /// The account a basic group is read through, where one handed a line of it over.
  pub fn basic_reader(&self, room: i64) -> Option<i64> {
    self.record.lock().unwrap_or_else(PoisonError::into_inner).basic.get(&room).copied()
  }

  /// Whether a basic group is read through `account`, as recorded; nothing is claimed.
  pub fn reads_basic(&self, room: i64, account: i64) -> bool {
    self.basic_reader(room) == Some(account)
  }

  /// The account whose own number is `number`, as its resident or its sign-in told it.
  pub fn speaking_as(&self, number: i64) -> Option<i64> {
    let record = self.record.lock().unwrap_or_else(PoisonError::into_inner);

    record.me.iter().find(|(_, me)| **me == number).map(|(account, _)| *account)
  }

  /// Every account that handed a line of `room` over, in the order they first did.
  pub fn readers_of(&self, room: i64) -> Vec<i64> {
    self
      .record
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .readers
      .get(&room)
      .cloned()
      .unwrap_or_default()
  }

  /// The last whole list, where one has been read.
  pub fn listed(&self) -> Option<BTreeMap<i64, ReceiverAccount>> {
    self.list.read().unwrap_or_else(PoisonError::into_inner).clone()
  }

  /// Why the list of accounts does not stand, where it does not.
  pub fn list_failure(&self) -> Option<String> {
    self.failure.lock().unwrap_or_else(PoisonError::into_inner).clone()
  }

  /// The list as it stands now, for a stand-in receiving side or a test: what a whole list read would set.
  pub fn set_listed(&self, accounts: Vec<ReceiverAccount>) {
    let listed = accounts.into_iter().map(|account| (account.account_id, account)).collect();

    *self.list.write().unwrap_or_else(PoisonError::into_inner) = Some(listed);
  }

  /// The room `room` as the last whole list gives it for `account`.
  pub fn entry(&self, account: i64, room: i64) -> Option<ReceiverRoom> {
    let list = self.list.read().unwrap_or_else(PoisonError::into_inner);

    list.as_ref()?.get(&account)?.rooms.iter().find(|held| held.id == room).cloned()
  }

  /// Whether the receiving side reads `room` through `account`: the account's rooms list it with `read` true.
  pub fn reads(&self, account: i64, room: i64) -> bool {
    self.entry(account, room).is_some_and(|held| held.read)
  }

  /// The first account, in the order of their numbers, the receiving side reads `room` through.
  pub fn read_through(&self, room: i64) -> Option<i64> {
    let list = self.list.read().unwrap_or_else(PoisonError::into_inner);

    list
      .as_ref()?
      .values()
      .find(|account| account.rooms.iter().any(|held| held.id == room && held.read))
      .map(|account| account.account_id)
  }

  /// The node the last whole list reads `account` on.
  pub fn node_of(&self, account: i64) -> Option<String> {
    let list = self.list.read().unwrap_or_else(PoisonError::into_inner);

    list.as_ref()?.get(&account)?.node.clone()
  }

  /// What `account`'s resident last said, where its loop runs or a call reached it.
  pub fn state(&self, account: i64) -> Option<AccountState> {
    self.states.lock().unwrap_or_else(PoisonError::into_inner).get(&account).cloned()
  }

  fn set_state(&self, account: i64, node: &str, connected: bool, reason: Option<String>) {
    self.states.lock().unwrap_or_else(PoisonError::into_inner).insert(
      account,
      AccountState {
        node: node.to_owned(),
        connected,
        reason,
      },
    );
  }

  /// A resident's state taken in: whether it is connected, why not, and its account's own number.
  pub fn resident_said(&self, account: i64, node: &str, state: &ResidentState) {
    if let Some(me) = state.me {
      self.told_me(account, me);
    }

    self.set_state(account, node, state.connected, state.reason.clone());
  }

  /// Whether `account`'s resident is connected on `node`.
  pub fn connected_on(&self, account: i64, node: &str) -> bool {
    self.state(account).is_some_and(|state| state.connected && state.node == node)
  }

  /// Every account whose resident is connected.
  pub fn connected(&self) -> Vec<i64> {
    self
      .states
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .iter()
      .filter(|(_, state)| state.connected)
      .map(|(account, _)| *account)
      .collect()
  }

  /// Whether `account`'s resident is connected, on the node it runs on.
  pub fn is_connected(&self, account: i64) -> bool {
    self.state(account).is_some_and(|state| state.connected)
  }

  /// Whether at least one account's resident is connected, and why not where none is.
  pub fn standing(&self) -> (bool, Option<String>) {
    if !self.connected().is_empty() {
      return (true, None);
    }

    if let Some(down) = self.people.down() {
      return (false, Some(down));
    }

    if let Some(failure) = self.list_failure() {
      return (false, Some(failure));
    }

    let states = self.states.lock().unwrap_or_else(PoisonError::into_inner);
    let reasons: Vec<String> = states
      .iter()
      .map(|(account, state)| {
        format!("account {account}: {}", state.reason.as_deref().unwrap_or("not connected"))
      })
      .collect();

    if reasons.is_empty() {
      (false, Some("no person's account is listed to be read".to_owned()))
    } else {
      (false, Some(reasons.join("; ")))
    }
  }

  /// Whether every account listed is connected, and the reason naming each that is not.
  pub fn every_standing(&self) -> (bool, Option<String>) {
    if let Some(down) = self.people.down() {
      return (false, Some(down));
    }

    let Some(listed) = self.listed() else {
      return (
        false,
        Some(
          self
            .list_failure()
            .unwrap_or_else(|| "the accounts have not been listed yet".to_owned()),
        ),
      );
    };
    let not: Vec<String> = listed
      .keys()
      .filter(|account| !self.is_connected(**account))
      .map(|account| {
        let why = self
          .state(*account)
          .and_then(|state| state.reason)
          .unwrap_or_else(|| "not connected".to_owned());

        format!("account {account}: {why}")
      })
      .collect();

    if not.is_empty() { (true, None) } else { (false, Some(not.join("; "))) }
  }

  /// A client of `account`'s resident on `node`, each request a relay run.
  pub fn client(&self, account: i64, node: &str) -> ReaderClient {
    ReaderClient::new(Relay {
      people: self.people.clone(),
      account,
      node: node.to_owned(),
    })
  }

  /// A client of the first connected account that read `room`, with that account: where the room is a person's
  /// one-to-one, its own account's alone; where it is a basic group, the account it is read through alone, since
  /// the numbers there are that account's; else, the accounts the record holds, in the order they first read it.
  pub fn reader_of(&self, room: i64, owner_of_room: Option<i64>) -> Option<(i64, ReaderClient)> {
    let candidates: Vec<i64> = match owner_of_room {
      Some(owner) => vec![owner],
      None if basic_group(room) => self.basic_reader(room).into_iter().collect(),
      None => self.readers_of(room),
    };

    candidates.into_iter().find_map(|account| self.connected_client(account))
  }

  /// A client of the account whose own number is `number`, with that account, where its resident is connected: the
  /// account whose chat with the provider's bot is the bot's one-to-one numbered `number` (docs/people.md, 「Which
  /// calls take it」).
  pub fn own_reader(&self, number: i64) -> Option<(i64, ReaderClient)> {
    self.speaking_as(number).and_then(|account| self.connected_client(account))
  }

  fn connected_client(&self, account: i64) -> Option<(i64, ReaderClient)> {
    let state = self.state(account).filter(|state| state.connected)?;

    Some((account, self.client(account, &state.node)))
  }

  /// The accounts of a whole list that are passed over, listed with a way other than `node` or with no node, each
  /// answered once and again only where the way or the node it is listed with changes; an account no longer passed
  /// over is forgotten, so it is answered again if it comes back.
  pub fn newly_passed_over(&self, accounts: &[ReceiverAccount]) -> Vec<i64> {
    let mut said = self.passed_over.lock().unwrap_or_else(PoisonError::into_inner);
    let passed: BTreeMap<i64, (ChatAccountWay, Option<String>)> = accounts
      .iter()
      .filter(|account| account.mode != ChatAccountWay::Node || node_named(account).is_none())
      .map(|account| (account.account_id, (account.mode, account.node.clone())))
      .collect();
    let newly = passed
      .iter()
      .filter(|(account, listed)| said.get(account) != Some(listed))
      .map(|(account, _)| *account)
      .collect();

    *said = passed;
    newly
  }

  /// A client of `account`'s resident on `node`, made to answer: the account signed in where its folder holds no
  /// session yet, and its resident started; or the refusal the person can act on, or why it failed.
  /// Only an account the last whole list reads on `node` is made to answer there: a call for an account not listed,
  /// or on another node than the one it is listed on, or while its resident on a node it left is still being stopped,
  /// starts no resident and is refused saying why (docs/people.md, 「Which calls take it」).
  pub async fn ready(&self, account: i64, node: &str) -> Result<ReaderClient, crate::people::NotDone> {
    use crate::people::NotDone;

    match self.node_of(account) {
      Some(listed) if listed == node => {
        let left = self.stopping(account);

        if !left.is_empty() {
          return Err(NotDone::Failed(format!(
            "account {account}'s resident is still being stopped on {}; it is read on {node} once it has",
            left.join(", ")
          )));
        }
      }
      Some(listed) => {
        return Err(NotDone::Failed(format!("account {account} is read on node {listed}, not on {node}")));
      }
      None => {
        return Err(NotDone::Failed(format!(
          "account {account} is not listed to be read yet; the list is asked again when a call names it"
        )));
      }
    }

    if self.connected_on(account, node) {
      return Ok(self.client(account, node));
    }

    match self.people.ensure(account, node).await.map_err(NotDone::Failed)? {
      Ensured::Running(state) => {
        if let Some(state) = state {
          self.resident_said(account, node, &state);
        }
      }
      Ensured::NoSession => {
        match self.people.sign_in(account, node).await? {
          SignedIn::Me(me) => self.told_me(account, me),
          SignedIn::Held => {}
        }

        if let Ensured::Running(Some(state)) =
          self.people.ensure(account, node).await.map_err(NotDone::Failed)?
        {
          self.resident_said(account, node, &state);
        }

        if let Some(running) = self.running.lock().unwrap_or_else(PoisonError::into_inner).get(&account) {
          running.signed_in.notify_one();
        }
      }
    }

    Ok(self.client(account, node))
  }

  /// `ready`, with the trigger before it: where the last whole list does not read `account` on `node` — it is not
  /// listed, or it is listed on another node — the list is asked of the receiving side again at once, so an account
  /// a person just set, or moved to another node, is acted in by the very call that names it, not within a minute
  /// (docs/people.md, 「The accounts read」). The call is the trigger; no clock asks the list again.
  pub async fn ready_now(
    self: Arc<Self>,
    account: i64,
    node: &str,
  ) -> Result<ReaderClient, crate::people::NotDone> {
    if self.node_of(account).as_deref() != Some(node)
      && let Some(receiver) = self.receiver.get()
    {
      self.refresh(receiver.as_ref()).await;
    }

    self.ready(account, node).await
  }

  /// The list asked of the receiving side again at once, because the receiving side told us at the moment a
  /// person set or removed a messenger account or moved its node that the accounts changed. This is the trigger:
  /// no clock asks the list and no wait for a call to name an account the last list does not read. Where the
  /// people's program does not stand yet there is nothing to read, so the word is taken and nothing is asked.
  pub async fn notify_changed(self: &Arc<Self>) {
    if let Some(receiver) = self.receiver.get() {
      self.refresh(receiver.as_ref()).await;
    }
  }

  /// The list asked of the receiving side, every page of it; only a list that answered whole changes anything:
  /// an account newly listed on a node is started there, one no longer listed or now on another node is stopped on
  /// the node it ran on.
  pub async fn refresh(self: &Arc<Self>, receiver: &dyn ChatReceiver) {
    if !self.people.standing() {
      return;
    }

    let mut accounts = Vec::new();
    let mut after = None;

    loop {
      let query = AccountsQuery {
        via: crate::VIA.to_owned(),
        after,
        limit: Some(PAGE),
      };

      match receiver.accounts(query).await {
        Ok(page) => {
          after = page.items.last().map(|account| account.account_id);
          accounts.extend(page.items);

          if !page.more || after.is_none() {
            break;
          }
        }
        Err(why) => {
          let why = format!("the list of accounts to read did not answer: {why}");

          if self.list_failure().as_deref() != Some(why.as_str()) {
            eprintln!("telegram: {why}");
          }

          *self.failure.lock().unwrap_or_else(PoisonError::into_inner) = Some(why);
          return;
        }
      }
    }

    *self.failure.lock().unwrap_or_else(PoisonError::into_inner) = None;

    // The list read whole stands for every account it holds read on a node, and for no other.
    let mut read = BTreeMap::new();
    let mut listed = BTreeMap::new();

    for account in self.newly_passed_over(&accounts) {
      eprintln!(
        "telegram: account {account} is listed to be read another way than on a node, and is passed over"
      );
    }

    for account in accounts {
      if let (ChatAccountWay::Node, Some(node)) = (account.mode, node_named(&account)) {
        read.insert(account.account_id, node);
        listed.insert(account.account_id, account);
      }
    }

    *self.list.write().unwrap_or_else(PoisonError::into_inner) = Some(listed);

    // What a resident said stands only for an account read on that node now.
    self
      .states
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .retain(|account, state| read.get(account) == Some(&state.node));

    let stopping: Vec<(i64, String)> = {
      let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
      let gone: Vec<i64> = running
        .iter()
        .filter(|(account, run)| read.get(account) != Some(&run.node))
        .map(|(account, _)| *account)
        .collect();

      gone
        .into_iter()
        .filter_map(|account| running.remove(&account).map(|run| (account, run)))
        .map(|(account, run)| {
          run.task.abort();
          (account, run.node)
        })
        .collect()
    };

    // Each stop is tried until it answers, and an account moved is read on its new node only once its resident on
    // the old one stopped, or the old node stayed out of reach past the bound.
    for (account, node) in stopping {
      self.states.lock().unwrap_or_else(PoisonError::into_inner).remove(&account);
      self.stopping_on(account, node);
    }

    for (account, node) in read {
      let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);

      if running.contains_key(&account) {
        continue;
      }

      let signed_in = Arc::new(Notify::new());
      let stops = self.starting_on(account, &node);
      let pumped = self.clone().pumped(account, node.clone(), signed_in.clone());
      let task = tokio::spawn(async move {
        for mut stop in stops {
          // A stop given up on, or called off, ends the wait as one that answered does.
          let _ = stop.wait_for(|done| *done).await;
        }

        pumped.await;
      });

      running.insert(
        account,
        Running {
          node,
          task,
          signed_in,
        },
      );
    }
  }

  // A stop of `account`'s resident on `node` begun, tried until it answers or is given up on, standing in place of
  // any stop aimed there before.
  fn stopping_on(&self, account: i64, node: String) {
    let (done, waited) = watch::channel(false);
    let people = self.people.clone();
    let task = tokio::spawn({
      let node = node.clone();

      async move {
        stopped_on(people, account, node).await;
        let _ = done.send(true);
      }
    });
    let mut stops = self.stops.lock().unwrap_or_else(PoisonError::into_inner);

    stops.retain(|_, stop| !stop.ended());

    if let Some(earlier) = stops.insert((account, node), PendingStop { task, done: waited }) {
      earlier.task.abort();
    }
  }

  // `account` about to be read on `node`: a stop still aimed at `node` called off, since the resident it would stop
  // is the one now read; and what is answered, the stops still going on other nodes, for the loop to wait on.
  fn starting_on(&self, account: i64, node: &str) -> Vec<watch::Receiver<bool>> {
    let mut stops = self.stops.lock().unwrap_or_else(PoisonError::into_inner);

    if let Some(stop) = stops.remove(&(account, node.to_owned())) {
      stop.task.abort();
    }

    stops.retain(|_, stop| !stop.ended());
    stops
      .iter()
      .filter(|((held, _), _)| *held == account)
      .map(|(_, stop)| stop.done.clone())
      .collect()
  }

  /// The nodes `account`'s resident is still being stopped on, where it was read before.
  pub fn stopping(&self, account: i64) -> Vec<String> {
    let stops = self.stops.lock().unwrap_or_else(PoisonError::into_inner);

    stops
      .iter()
      .filter(|((held, _), stop)| *held == account && !stop.ended())
      .map(|((_, node), _)| node.clone())
      .collect()
  }

  /// The list read once as the service starts, and the receiving side held for the trigger: from then the list is
  /// read again only when a call names an account it does not yet read, so a setting a person changes is acted in
  /// at the moment it is used, never by asking again on a clock (docs/people.md, 「The accounts read」).
  pub fn read_at_start(self: Arc<Self>, receiver: Arc<dyn ChatReceiver>) -> JoinHandle<()> {
    self.hold_receiver(receiver.clone());
    tokio::spawn(async move {
      self.refresh(receiver.as_ref()).await;
      self.write_owners().await;
    })
  }

  /// Every loop ended, as the service stops.
  pub fn stop_all(&self) {
    for (_, run) in std::mem::take(&mut *self.running.lock().unwrap_or_else(PoisonError::into_inner)) {
      run.task.abort();
    }

    for (_, stop) in std::mem::take(&mut *self.stops.lock().unwrap_or_else(PoisonError::into_inner)) {
      stop.task.abort();
    }
  }

  // One account's loop on its node: its resident ensured where it does not answer, its queue pumped, each request
  // answered and the answers handed back with the next pump.
  async fn pumped(self: Arc<Self>, account: i64, node: String, signed_in: Arc<Notify>) {
    let mut answers: Vec<PumpAnswer> = Vec::new();
    let mut pause = FIRST_PAUSE;
    let mut failing = false;

    self.people.check_again(account, &node);

    loop {
      if let Some(quiet) = self.quiet.hold_off(&node, Instant::now()) {
        tokio::time::sleep(quiet).await;
      }

      let pumped = self.people.pump(account, &node, answers.clone()).await;
      let failure = match pumped {
        Ok(Pumped::Took { requests, state }) => {
          if failing {
            eprintln!("telegram: account {account}'s resident on {node} is pumped again");
          }

          failing = false;
          pause = FIRST_PAUSE;
          self.resident_said(account, &node, &state);
          answers.clear();

          if let Some(dispatch) = self.dispatch.get() {
            for request in &requests {
              answers.push(dispatch.dispatch(account, request).await);
            }
          }

          continue;
        }
        Ok(Pumped::Absent) => {
          answers.clear();

          // An ensure is a run as a pump is, and holds off in the node's quiet window too.
          if let Some(quiet) = self.quiet.hold_off(&node, Instant::now()) {
            tokio::time::sleep(quiet).await;
          }

          match self.people.ensure(account, &node).await {
            Ok(Ensured::Running(state)) => {
              if let Some(state) = state {
                self.resident_said(account, &node, &state);
              }

              // A resident a pump found absent and an ensure found running is pumped again after a pause, so one that
              // keeps answering the one and not the other is not asked back to back.
              tokio::time::sleep(pause).await;
              pause = (pause * 2).min(LONGEST_PAUSE);
              continue;
            }
            Ok(Ensured::NoSession) => {
              self.set_state(
                account,
                &node,
                false,
                Some("the account is not signed in on its node yet".to_owned()),
              );
              // A sign-in a call walks wakes the loop; else the folder is looked at again after a while.
              let _ = tokio::time::timeout(LONGEST_PAUSE, signed_in.notified()).await;
              continue;
            }
            Err(why) => why,
          }
        }
        Err(why) => why,
      };

      self.set_state(account, &node, false, Some(failure.clone()));

      if !failing {
        eprintln!("telegram: account {account}'s resident on {node} was not pumped: {failure}");
      }

      failing = true;
      tokio::time::sleep(pause).await;
      pause = (pause * 2).min(LONGEST_PAUSE);
    }
  }
}

// `account`'s resident on `node` stopped, the stop tried again after a pause that doubles up to a minute until it
// answers, and given up once `STOP_GIVES_UP` has passed.
async fn stopped_on(people: Arc<People>, account: i64, node: String) {
  let began = Instant::now();
  let mut pause = FIRST_PAUSE;

  loop {
    let Err(why) = people.stop(account, &node).await else { return };

    if began.elapsed() >= STOP_GIVES_UP {
      eprintln!("telegram: account {account}'s resident on {node} did not stop, and is given up on: {why}");
      return;
    }

    if pause == FIRST_PAUSE {
      eprintln!("telegram: account {account}'s resident on {node} did not stop, and is asked again: {why}");
    }

    tokio::time::sleep(pause).await;
    pause = (pause * 2).min(LONGEST_PAUSE);
  }
}

/// A resident reached by a relay run on its node.
struct Relay {
  people: Arc<People>,
  account: i64,
  node: String,
}

#[async_trait]
impl Transport for Relay {
  async fn call(&self, method: &str, route: &str, body: Option<&Value>) -> Result<Answered, String> {
    match self.people.relay(self.account, &self.node, method, route, body).await? {
      Relayed::Answered(answered) => Ok(answered),
      Relayed::Absent => Err(format!("no resident of account {} answers on {}", self.account, self.node)),
      Relayed::TimedOut => Err(format!("account {}'s resident did not answer in time", self.account)),
    }
  }
}

impl Accounts {
  // What fetches a file of a room of the bot's that the Bot API will not hand the bot: a person's one-to-one with the
  // bot, numbered by the person, through that person's own account, which knows the chat by its own number as its
  // resident numbers its chat with the bot; any other room through an account that read it.
  fn fetcher_of(&self, chat_id: i64) -> Option<ReaderClient> {
    let reader = if chat_id > 0 { self.own_reader(chat_id) } else { self.reader_of(chat_id, None) };

    reader.map(|(_, client)| client)
  }
}

#[async_trait]
impl crate::reader::Fetcher for Accounts {
  // A picture fetched through the first connected account that read the room, or in a person's one-to-one with the
  // bot through that person's own account.
  async fn picture(
    &self,
    chat_id: i64,
    message_id: i64,
    sent_at: Option<i64>,
  ) -> crate::reader::ReaderFetch {
    match self.fetcher_of(chat_id) {
      Some(client) => client.picture(chat_id, message_id, sent_at).await,
      None => crate::reader::ReaderFetch::NoReader(format!("no connected account read room {chat_id}")),
    }
  }

  // A file past the Bot API's ceiling fetched as a picture is.
  async fn file(&self, chat_id: i64, message_id: i64, sent_at: i64) -> crate::reader::ReaderFetch {
    match self.fetcher_of(chat_id) {
      Some(client) => client.file(chat_id, message_id, sent_at).await,
      None => crate::reader::ReaderFetch::NoReader(format!("no connected account read room {chat_id}")),
    }
  }
}
