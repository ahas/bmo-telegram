//! Every person's own account read on their node (docs/people.md): each exchange one run of the program, laid on the
//! node only where it does not hold the release's, carrying its act and only what that act needs; the program's
//! answers taken as the provider's; the accounts the receiving side lists read on their nodes and on no other; and the
//! calls in a person's account answered through its resident, their one-to-ones each a room of their own.

use crate::support;

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use axum::Router;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::{get, post};
use bmo_chat::{
  ChatAccountWay, ChatMessengerAccount, ChatProvider, ChatReceiver, ChatRefusal, ChatSend, ChatSendRequest,
  ChatSendResult, ChatStart, ChatStartRequest, ChatStartResult, ChatVoice, ReceiverAccount,
};
use bmo_telegram::accounts::{Accounts, Dispatch};
use bmo_telegram::file_ids::FileIds;
use bmo_telegram::kept_avatars::KeptAvatars;
use bmo_telegram::node_service::{NodeRuns, NodeService, RunEnd, RunFailure};
use bmo_telegram::people::{
  Ensured, NotDone, People, PeopleConfig, PumpAnswer, Relayed, Request, SignedIn,
};
use bmo_telegram::person_rooms::{FIRST_ROOM, PersonRooms};
use bmo_telegram::policy::POLICY;
use bmo_telegram::provider::TelegramProvider;
use bmo_telegram::seen::Seen;
use bmo_telegram::send::Sending;
use bmo_telegram::telegram::Telegram;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use support::KeptReceiver;
use support::node::{NODE, StandInNode, accounts, connected, listed_on, on_node};

const ACCOUNT: i64 = 7;
const PROGRAM: &[u8] = b"the person's program";

/// The node service as a node that takes commands in Linux, answering each program run with the next answer
/// queued, and keeping every call made of it.
#[derive(Default)]
struct Node {
  held: Mutex<String>,
  answers: Mutex<VecDeque<String>>,
  calls: Mutex<Vec<String>>,
  envs: Mutex<Vec<BTreeMap<String, String>>>,
  files: Mutex<BTreeMap<String, Vec<u8>>>,
  cut: Mutex<bool>,
}

impl Node {
  fn answering(answers: &[&str]) -> Arc<Self> {
    let node = Self::default();

    *node.held.lock().unwrap() = "-".to_owned();
    node.answers.lock().unwrap().extend(answers.iter().map(|answer| (*answer).to_owned()));
    Arc::new(node)
  }

  fn calls(&self) -> Vec<String> {
    self.calls.lock().unwrap().clone()
  }

  fn acts(&self) -> Vec<Value> {
    self
      .envs
      .lock()
      .unwrap()
      .iter()
      .map(|env| serde_json::from_str(&env["TG_ACT"]).unwrap())
      .collect()
  }
}

#[async_trait]
impl NodeRuns for Node {
  async fn run(
    &self,
    node: &str,
    account: i64,
    command: &str,
    shell: Option<&str>,
    env: BTreeMap<String, String>,
  ) -> Result<RunEnd, RunFailure> {
    let said = if command == POLICY.people.shell_probe {
      self.calls.lock().unwrap().push(format!("shell {node} {account}"));
      "telegram".to_owned()
    } else if command.contains("mkdir") {
      self
        .calls
        .lock()
        .unwrap()
        .push(format!("place {node} {account} {}", shell.unwrap_or_default()));
      format!("/home/someone/.local/share/bmo-telegram/{account}\t{}\n", self.held.lock().unwrap())
    } else {
      self.calls.lock().unwrap().push(format!("program {node} {account}"));
      self.envs.lock().unwrap().push(env);
      self.answers.lock().unwrap().pop_front().unwrap_or_default()
    };

    Ok(RunEnd {
      shell: "linux".to_owned(),
      exit_code: Some(0),
      stdout: said,
      stdout_cut: *self.cut.lock().unwrap(),
      ..RunEnd::default()
    })
  }

  async fn upload(
    &self,
    node: &str,
    _account: i64,
    path: &str,
    bytes: Vec<u8>,
    checksum: &str,
  ) -> Result<(), String> {
    assert_eq!(checksum, format!("{:x}", Sha256::digest(&bytes)));
    self.calls.lock().unwrap().push(format!("upload {node} {path}"));

    if path.ends_with(&POLICY.people.placed_linux) {
      *self.held.lock().unwrap() = checksum.to_owned();
    }

    self.files.lock().unwrap().insert(path.to_owned(), bytes);
    Ok(())
  }

  async fn download(&self, _node: &str, _account: i64, path: &str) -> Result<Vec<u8>, String> {
    self.calls.lock().unwrap().push(format!("download {path}"));
    self
      .files
      .lock()
      .unwrap()
      .get(path)
      .cloned()
      .ok_or_else(|| format!("nothing to read at {path}"))
  }
}

/// The release's programs and the people's secrets, in a folder of their own, the account's sign-in among them.
fn config(sign_in: &str) -> PeopleConfig {
  let folder = Box::leak(Box::new(tempfile::tempdir().unwrap())).path().to_path_buf();
  let programs = folder.join("person");
  let secrets = folder.join("secrets");
  let person = secrets.join("users").join(ACCOUNT.to_string());

  std::fs::create_dir_all(&programs).unwrap();
  std::fs::create_dir_all(&person).unwrap();
  std::fs::write(programs.join(&POLICY.people.program_linux), PROGRAM).unwrap();
  std::fs::write(person.join(&POLICY.people.sign_in_secret), sign_in).unwrap();

  PeopleConfig {
    node_url: "http://node.invalid".to_owned(),
    node_token_file: PathBuf::from("token"),
    secrets,
    programs,
    api_id: "11".to_owned(),
    api_hash: "hash".to_owned(),
    bot_id: Some(5),
    online: true,
    test_dc: None,
  }
}

fn detail(refusal: &ChatRefusal) -> String {
  match refusal {
    ChatRefusal::AccountUnavailable { detail, .. } | ChatRefusal::ReadOnly { detail, .. } => detail.clone(),
    other => panic!("not a refusal of an account or of a room read through one: {other:?}"),
  }
}

const FOLDER: &str = "/home/someone/.local/share/bmo-telegram/7";

/// Each exchange is one run of the program, laid on the node once and checked again only before a resident
/// starts; each act carries what it needs and nothing else, the sign-in the secret's declared fields whole.
#[tokio::test]
async fn each_act_runs_on_the_node_laying_the_program_there_once_and_carrying_only_what_it_needs() {
  let node = Node::answering(&[
    r#"{"ok":true,"me":901}"#,
    r#"{"ok":true,"status":200,"body":{"rooms":[]}}"#,
    r#"{"ok":true,"resident":"running"}"#,
  ]);
  let people = People::new(Ok(config("phone=+100\ncode=1=2\nstray=x\n")), node.clone());

  assert_eq!(people.sign_in(ACCOUNT, "pc").await, Ok(SignedIn::Me(901)));
  assert!(matches!(
    people.relay(ACCOUNT, "pc", "GET", "/reader/dialogs", None).await,
    Ok(Relayed::Answered(_))
  ));
  assert_eq!(people.ensure(ACCOUNT, "pc").await, Ok(Ensured::Running(None)));

  let path = format!("{FOLDER}/{}", POLICY.people.placed_linux);

  assert_eq!(
    node.calls(),
    [
      "shell pc 7".to_owned(),
      "place pc 7 linux".to_owned(),
      format!("upload pc {path}"),
      "program pc 7".to_owned(),
      "program pc 7".to_owned(),
      // Before a resident starts, the program is checked again.
      "place pc 7 linux".to_owned(),
      "program pc 7".to_owned(),
    ]
  );

  let envs = node.envs.lock().unwrap().clone();
  let acts = node.acts();

  assert_eq!(envs[0]["TG_PERSON_FOLDER"], FOLDER);
  assert_eq!(
    acts.iter().map(|act| act["act"].clone()).collect::<Vec<_>>(),
    ["sign-in", "relay", "ensure"]
  );
  // Each field the secret holds, its value whole after the first `=`, and nothing it does not declare.
  assert_eq!(envs[0]["TG_SIGN_IN"], r#"{"code":"1=2","phone":"+100"}"#);
  assert_eq!((envs[0]["TG_API_ID"].as_str(), envs[0]["TG_API_HASH"].as_str()), ("11", "hash"));
  // A relay carries no registration and no secret; an ensure the registration and the bot's number.
  assert!(!envs[1].contains_key("TG_API_HASH") && !envs[1].contains_key("TG_SIGN_IN"));
  assert_eq!(
    (acts[1]["method"].clone(), acts[1]["path"].clone()),
    (json!("GET"), json!("/reader/dialogs"))
  );
  assert_eq!((envs[2]["TG_BOT_ID"].as_str(), envs[2]["TG_ONLINE"].as_str()), ("5", "true"));
  assert!(!envs[2].contains_key("TG_SIGN_IN"));
  // Every run has an id of its own.
  assert_ne!(acts[0]["id"], acts[1]["id"]);
}

/// An act too long for a run's environment goes up as a file first, and an answer too long for its output is read
/// back from the file it names, as is one the node service cut short.
#[tokio::test]
async fn a_long_act_goes_up_as_a_file_and_a_long_answer_is_read_back_from_its_file() {
  let node = Node::answering(&[r#"{"ok":true,"file":"answers/a1.json"}"#, ""]);
  let people = People::new(Ok(config("")), node.clone());

  node.files.lock().unwrap().insert(
    format!("{FOLDER}/answers/a1.json"),
    br#"{"ok":true,"status":200,"body":{"long":true}}"#.to_vec(),
  );

  let body = json!({ "chatId": 1, "files": [{ "name": "a", "mime": "x/y", "bytes": "A".repeat(30_000) }] });
  let relayed = people.relay(ACCOUNT, "pc", "POST", "/account/album", Some(&body)).await.unwrap();

  assert_eq!(
    relayed,
    Relayed::Answered(bmo_telegram::wire::Answered {
      status: 200,
      body: json!({ "long": true })
    })
  );

  let act = &node.acts()[0];
  let file = act["file"].as_str().unwrap().to_owned();

  assert!(file.starts_with("acts/") && act.get("act").is_none());
  assert_eq!(
    serde_json::from_slice::<Value>(&node.files.lock().unwrap()[&format!("{FOLDER}/{file}")]).unwrap()["body"],
    body
  );

  // An output cut short is read back from the run's own answer.
  *node.cut.lock().unwrap() = true;

  let answered = people.stop(ACCOUNT, "pc").await;
  let id = node.acts()[1]["id"].as_str().unwrap().to_owned();

  assert_eq!(answered, Err(format!("nothing to read at {FOLDER}/answers/{id}.json")));
}

#[tokio::test]
async fn what_the_program_says_of_the_sign_in_is_the_person_s_refusal() {
  let answers = [
    (r#"{"ok":false,"code":"code-sent"}"#, POLICY.people.code_sent.clone()),
    (
      r#"{"ok":false,"code":"sign-in-missing","field":"phone"}"#,
      POLICY.people.sign_in_missing.replace("{field}", "phone"),
    ),
    (
      r#"{"ok":false,"code":"flood","seconds":40}"#,
      POLICY.people.flood.replace("{seconds}", "40"),
    ),
  ];
  let mut queued: Vec<&str> = answers.iter().map(|(answer, _)| *answer).collect();

  queued.push(r#"{"ok":false,"code":"held"}"#);

  let people = People::new(Ok(config("")), Node::answering(&queued));

  for (_, reason) in answers {
    match people.sign_in(ACCOUNT, "pc").await {
      Err(NotDone::Refused(refusal)) => assert_eq!(detail(&refusal), reason),
      other => panic!("{other:?}"),
    }
  }

  // A session a resident holds is no refusal: the call goes to the resident.
  assert_eq!(people.sign_in(ACCOUNT, "pc").await, Ok(SignedIn::Held));
}

#[tokio::test]
async fn a_road_not_configured_fails_every_act_saying_so() {
  let people = People::new(Err("BMO_TELEGRAM_NODE_URL not set".to_owned()), Node::answering(&[]));

  assert!(!people.standing());
  assert_eq!(people.ensure(ACCOUNT, "pc").await, Err("BMO_TELEGRAM_NODE_URL not set".to_owned()));
}

/// The node-caller token, as the installer writes its file before the `sk-bmo-` prefix and with it, is presented to
/// the node service whole.
#[tokio::test]
async fn the_node_caller_token_is_presented_bare_or_with_the_sk_bmo_prefix() {
  let presented = Arc::new(Mutex::new(Vec::<String>::new()));
  let heard = presented.clone();
  let port = support::serve(Router::new().route(
    "/nodes/{node}/runs",
    post(move |headers: axum::http::HeaderMap| async move {
      let authorization = headers.get("authorization").and_then(|value| value.to_str().ok());

      heard.lock().unwrap().push(authorization.unwrap_or_default().to_owned());
      Json(json!({ "shell": "sh", "exitCode": 0 }))
    }),
  ))
  .await;
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("telegram-node.token");
  let bare = "ab".repeat(32);

  for token in [bare.clone(), format!("sk-bmo-{bare}")] {
    std::fs::write(&file, format!("{token}\n")).unwrap();
    let node = NodeService::new(&format!("http://127.0.0.1:{port}"), file.clone());

    node.run(NODE, ACCOUNT, "true", None, BTreeMap::new()).await.expect("the run ends");
    assert_eq!(presented.lock().unwrap().last().cloned(), Some(format!("Bearer {token}")));
  }
}

/// A run that never reached the node service is known not to have started; one the node service answered an error is
/// not.
#[tokio::test]
async fn a_run_is_known_unsent_only_where_no_connection_was_made() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("telegram-node.token");

  std::fs::write(&file, "token\n").unwrap();

  let answering =
    support::serve(Router::new().fallback(|| async { StatusCode::INTERNAL_SERVER_ERROR })).await;
  // A port that was bound and let go again, so nothing answers on it.
  let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();

  for (port, unsent) in [(closed, true), (answering, false)] {
    let node = NodeService::new(&format!("http://127.0.0.1:{port}"), file.clone());
    let failed = node.run(NODE, ACCOUNT, "true", None, BTreeMap::new()).await.unwrap_err();

    assert_eq!(failed.unsent, unsent, "{failed}");
  }
}

/// Every call on the node service goes under the unit's key first and, refused 401 or 403, once more under the caller
/// token; another answer stands, and with no key the call is as it was.
#[tokio::test]
async fn the_node_service_is_called_under_the_unit_s_key_first() {
  let presented = Arc::new(Mutex::new(Vec::<String>::new()));
  let answering = Arc::new(Mutex::new(StatusCode::OK));
  let heard = presented.clone();
  let under_key = answering.clone();
  let port = support::serve(Router::new().fallback(move |headers: axum::http::HeaderMap| {
    let (heard, under_key) = (heard.clone(), under_key.clone());

    async move {
      let authorization = headers.get("authorization").and_then(|value| value.to_str().ok());
      let authorization = authorization.unwrap_or_default().to_owned();
      let status = if authorization == "Bearer unit-key" {
        *under_key.lock().unwrap()
      } else {
        StatusCode::OK
      };

      heard.lock().unwrap().push(authorization);
      (status, Json(json!({ "shell": "sh", "exitCode": 0 })))
    }
  }))
  .await;
  let root = tempfile::tempdir().unwrap();
  let file = root.path().join("telegram-node.token");

  std::fs::create_dir_all(root.path().join("env/identity")).unwrap();
  std::fs::write(root.path().join("env/identity/telegram.token"), "unit-key\n").unwrap();
  std::fs::write(&file, "caller-token\n").unwrap();

  let node =
    NodeService::new(&format!("http://127.0.0.1:{port}"), file.clone()).keyed(Some(root.path().to_owned()));
  let calls = || async {
    let run = node.run(NODE, ACCOUNT, "true", None, BTreeMap::new()).await.map(|_| ());
    let up = node.upload(NODE, ACCOUNT, "/file", b"bytes".to_vec(), "sum").await;
    let down = node.download(NODE, ACCOUNT, "/file").await.map(|_| ());

    (run.is_ok(), up.is_ok(), down.is_ok(), std::mem::take(&mut *presented.lock().unwrap()))
  };
  let (key, token) = ("Bearer unit-key".to_owned(), "Bearer caller-token".to_owned());

  for status in [StatusCode::UNAUTHORIZED, StatusCode::FORBIDDEN] {
    *answering.lock().unwrap() = status;

    let twice = [&key, &token, &key, &token, &key, &token].map(String::clone).to_vec();

    assert_eq!(calls().await, (true, true, true, twice), "{status}");
  }

  *answering.lock().unwrap() = StatusCode::OK;
  assert_eq!(calls().await, (true, true, true, vec![key.clone(); 3]));

  *answering.lock().unwrap() = StatusCode::INTERNAL_SERVER_ERROR;
  assert_eq!(calls().await, (false, false, false, vec![key.clone(); 3]));

  std::fs::remove_file(root.path().join("env/identity/telegram.token")).unwrap();
  assert_eq!(calls().await, (true, true, true, vec![token.clone(); 3]));
}

#[test]
fn a_person_s_one_to_one_keeps_its_room_across_a_restart_apart_from_others() {
  let folder = tempfile::tempdir().unwrap();
  let file = folder.path().join("person-rooms.jsonl");
  let rooms = PersonRooms::kept_in(file.clone());
  let first = rooms.room_of(ACCOUNT, 501, Some("Ann"));
  let other = rooms.room_of(ACCOUNT + 1, 501, None);

  assert_eq!(first, FIRST_ROOM);
  assert_eq!(other, FIRST_ROOM - 1);
  assert_eq!(rooms.room_of(ACCOUNT, 501, Some("Ann Lee")), first);

  let again = PersonRooms::kept_in(file);

  assert_eq!(again.held(ACCOUNT, 501), Some(first));
  assert_eq!(again.of_room(first).and_then(|room| room.title).as_deref(), Some("Ann Lee"));
}

fn listed(account: i64, way: ChatAccountWay, node: &str) -> ReceiverAccount {
  ReceiverAccount {
    account_id: account,
    mode: way,
    handle: None,
    node: Some(node.to_owned()),
    rooms: Vec::new(),
  }
}

// The handlers a pump's requests reach, answering each with its path.
struct Echoing;

#[async_trait]
impl Dispatch for Echoing {
  async fn dispatch(&self, _account: i64, request: &Request) -> PumpAnswer {
    PumpAnswer {
      id: request.id.clone(),
      status: 200,
      body: json!({ "path": request.path }),
    }
  }
}

/// The accounts the receiving side lists are each read on their node and on no other: one listed another way is
/// passed over, a list that fails changes nothing, and an account moved or no longer listed is stopped on the node
/// it ran on. Each account's loop pumps its resident's queue and hands the answers back with the next pump.
#[tokio::test(start_paused = true)]
async fn the_accounts_listed_are_each_read_on_their_node_and_stopped_once_moved_or_dropped() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();

  accounts.dispatch_to(Arc::new(Echoing));
  node
    .requests
    .lock()
    .unwrap()
    .push_back(json!({ "id": "q1", "method": "POST", "path": "/reader/typing", "body": {} }));
  *receiver.accounts.lock().unwrap() =
    vec![listed(ACCOUNT, ChatAccountWay::Node, NODE), listed(8, ChatAccountWay::Own, NODE)];

  accounts.refresh(receiver.as_ref()).await;

  // The loop pumps, answers the request taken, and hands the answer back with the next pump.
  tokio::time::sleep(Duration::from_secs(1)).await;

  assert_eq!(accounts.listed().unwrap().keys().copied().collect::<Vec<_>>(), [ACCOUNT]);
  assert!(accounts.connected_on(ACCOUNT, NODE));
  assert_eq!(accounts.me(ACCOUNT), Some(9_001));
  assert_eq!(
    node.pumped_answers.lock().unwrap().clone(),
    [json!({ "id": "q1", "status": 200, "body": { "path": "/reader/typing" } })]
  );

  // A list that does not answer stops nothing.
  *receiver.accounts_failure.lock().unwrap() = Some("down".to_owned());
  accounts.refresh(receiver.as_ref()).await;
  assert!(accounts.list_failure().is_some());
  assert!(!node.acts().contains(&"stop".to_owned()));

  // The account moved to another node is stopped on the one it ran on.
  *receiver.accounts_failure.lock().unwrap() = None;
  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, "node-b")];
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(1)).await;

  assert!(node.acts().contains(&"stop".to_owned()));
  accounts.stop_all();
}

/// A messenger account's node changes only when a person changes it: the list is read once as the service starts and
/// no clock asks it again, so a node nobody moved stays put on its own — it moves only when a call asks the list again
/// (docs/people.md, 「The accounts read」).
#[tokio::test(start_paused = true)]
async fn a_node_stays_put_unless_a_call_asks_the_list_again() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node, &[]);
  let (receiver, _heard) = KeptReceiver::new();
  accounts.dispatch_to(Arc::new(Echoing));

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];

  // The list is read once as the service starts, and the account is read on that node.
  let start: Arc<dyn ChatReceiver> = receiver.clone();
  accounts.clone().read_at_start(start);
  tokio::time::sleep(Duration::from_secs(1)).await;
  assert_eq!(accounts.node_of(ACCOUNT).as_deref(), Some(NODE));

  // A person moves the account to another node in the console. No clock asks the list again, so the node stays put
  // on its own; it changes only when a call asks the list again.
  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, "node-b")];
  tokio::time::sleep(Duration::from_secs(300)).await;
  assert_eq!(accounts.node_of(ACCOUNT).as_deref(), Some(NODE));

  accounts.stop_all();
}

/// An account listed whose folder holds no session asks Telegram nothing: its loop waits, and no sign-in runs.
#[tokio::test(start_paused = true)]
async fn an_account_not_signed_in_is_waited_on_and_never_signed_in_by_its_loop() {
  let node = StandInNode::with(None).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(150)).await;

  assert!(!node.acts().contains(&"sign-in".to_owned()));
  assert!(!accounts.is_connected(ACCOUNT));
  assert!(
    accounts
      .state(ACCOUNT)
      .and_then(|state| state.reason)
      .is_some_and(|why| why.contains("not signed in"))
  );
  accounts.stop_all();
}

// A resident whose account lists a contact with a chat, a contact without one, the chat with the provider's bot,
// starts what it is asked, and sends words under the number 40.
fn resident(asked: Arc<Mutex<Vec<Value>>>) -> Router {
  let said = asked.clone();

  Router::new()
    .route(
      "/reader/contacts",
      get(|| async {
        Json(json!({ "contacts": [
          { "id": 501, "name": "Ann", "bot": false, "chatId": 501 },
          { "id": 502, "name": "Bo", "bot": true, "chatId": null }
        ] }))
      }),
    )
    .route(
      "/reader/dialogs",
      get(|| async {
        Json(json!({ "rooms": [
          { "chatId": 501, "title": "Ann" },
          { "chatId": 7_000_000_001_i64, "title": "Helper" },
          { "chatId": -4_242, "title": "Team" }
        ] }))
      }),
    )
    .route(
      "/reader/start",
      post(|Json(body): Json<Value>| async move {
        match body.get("contactId") {
          Some(id) => Json(json!({ "outcome": "started", "chatId": id, "title": "Bo" })),
          None => Json(json!({ "outcome": "started", "chatId": -4_243, "title": body["title"] })),
        }
      }),
    )
    .route(
      "/account/say",
      post(move |Json(body): Json<Value>| async move {
        said.lock().unwrap().push(body);
        Json(json!({ "messageId": 40, "text": "hello" }))
      }),
    )
}

// The provider over a bot account no test reaches and the people's accounts over `node`, the account connected.
async fn provider(asked: Arc<Mutex<Vec<Value>>>) -> (TelegramProvider, Arc<Accounts>) {
  let seen = Arc::new(Seen::in_memory());
  let node = StandInNode::with(Some(resident(asked))).await;
  let accounts = accounts(node, &[]);
  let telegram = Arc::new(
    Telegram::new(
      "7000000001:token",
      "http://127.0.0.1:9",
      None,
      seen.clone(),
      Arc::new(FileIds::in_memory()),
      PathBuf::from("spool"),
    )
    .with_own(accounts.own().clone()),
  );

  connected(&accounts, ACCOUNT, 9_001);

  let provider = TelegramProvider::new(
    telegram,
    Sending::default(),
    seen,
    Arc::default(),
    accounts.clone(),
    Arc::new(KeptAvatars::in_folder(PathBuf::from("avatars"))),
  )
  .with_person_rooms(Arc::new(PersonRooms::default()));

  (provider, accounts)
}

fn words(room: i64, account: i64, messenger: Option<ChatMessengerAccount>) -> ChatSendRequest {
  ChatSendRequest {
    mode: Some(ChatVoice::HumanReader),
    account_id: Some(account),
    messenger_account: messenger,
    ..ChatSendRequest::new(
      room,
      ChatSend::Text {
        text: "hello".to_owned(),
        silent: false,
        fold: false,
        mentions: Vec::new(),
      },
    )
  }
}

/// A person's contacts, rooms and one-to-ones are theirs alone: a contact's chat is its band room, the chat with the
/// provider's bot is listed as the bot's one-to-one with the person, and words said in a band room go to its chat
/// through the account's resident, answering the number the account gave them.
#[tokio::test]
async fn a_person_s_contacts_rooms_and_one_to_ones_are_theirs_alone() {
  let asked = Arc::new(Mutex::new(Vec::new()));
  let (provider, _accounts) = provider(asked.clone()).await;
  let contacts = provider.contacts_through(Some(ACCOUNT), Some(&on_node())).await.unwrap();
  let room = contacts[0].room_id.expect("a contact with a chat has a room");

  assert_eq!((room, contacts[1].room_id), (FIRST_ROOM, None));

  let answered = provider.room(room).await.unwrap().expect("the person's room answers");

  assert_eq!(
    (answered.private_to, answered.identity, answered.title.as_deref()),
    (Some(501), None, Some("Ann"))
  );

  let rooms = provider.account_rooms_through(Some(ACCOUNT), Some(&on_node())).await.unwrap();
  let ids: Vec<i64> = rooms.iter().map(|room| room.id).collect();

  assert_eq!(
    ids,
    [FIRST_ROOM, -4_242, 9_001],
    "the band room, the group, and the bot's one-to-one with the person"
  );
  // No account named lists no contacts; an account named without a messenger account of it lists nothing in
  // another account's place.
  assert!(provider.contacts_through(None, None).await.unwrap().is_empty());
  assert!(provider.contacts_through(Some(ACCOUNT), None).await.is_err());
  assert!(provider.account_rooms_through(Some(ACCOUNT), None).await.is_err());

  match provider.send(words(room, ACCOUNT, Some(on_node()))).await.unwrap() {
    ChatSendResult::Sent(sent) => assert_eq!(sent.message_id, Some(40)),
    ChatSendResult::Refused(refusal) => panic!("{refusal:?}"),
  }

  assert_eq!(asked.lock().unwrap()[0]["chatId"], 501);
}

#[tokio::test]
async fn no_other_account_goes_into_a_person_s_room_and_no_unnamed_account_speaks() {
  let asked = Arc::new(Mutex::new(Vec::new()));
  let (provider, _accounts) = provider(asked.clone()).await;
  let room = provider.contacts_through(Some(ACCOUNT), Some(&on_node())).await.unwrap()[0]
    .room_id
    .unwrap();
  let refusal = |result: ChatSendResult| match result {
    ChatSendResult::Refused(refusal) => detail(&refusal),
    ChatSendResult::Sent(sent) => panic!("{sent:?}"),
  };

  assert_eq!(
    refusal(provider.send(words(room, ACCOUNT + 1, Some(on_node()))).await.unwrap()),
    POLICY.refusals.read_only
  );
  // The bot's one-to-one with someone is no person's own.
  assert_eq!(
    refusal(provider.send(words(501, ACCOUNT, Some(on_node()))).await.unwrap()),
    POLICY.refusals.read_only
  );
  // A person's voice naming no messenger account speaks in no account.
  assert!(
    refusal(provider.send(words(room, ACCOUNT, None)).await.unwrap())
      .contains("names no person's messenger account")
  );
  // The bot's voice takes no person's room.
  let bot = ChatSendRequest {
    mode: None,
    ..words(room, ACCOUNT, None)
  };

  assert_eq!(refusal(provider.send(bot).await.unwrap()), POLICY.refusals.read_only);
  assert!(asked.lock().unwrap().is_empty());

  let own = ChatMessengerAccount {
    mode: ChatAccountWay::Own,
    handle: Some("someone".to_owned()),
    node: None,
  };

  assert_eq!(
    refusal(provider.send(words(room, ACCOUNT, Some(own))).await.unwrap()),
    POLICY.people.own_way
  );
}

/// A conversation is started in the account the call names: a one-to-one comes to its band room, a group to the
/// group Telegram made, kept so it answers afterwards; a start naming no account is refused.
#[tokio::test]
async fn a_conversation_is_started_in_the_account_named_and_never_in_none() {
  let asked = Arc::new(Mutex::new(Vec::new()));
  let (provider, _accounts) = provider(asked).await;
  let start = |start: ChatStart, messenger: Option<ChatMessengerAccount>| ChatStartRequest {
    account_id: Some(ACCOUNT),
    messenger_account: messenger,
    ..ChatStartRequest::new(start)
  };

  match provider
    .start_chat(start(ChatStart::OneToOne { contact_id: 502 }, Some(on_node())))
    .await
    .unwrap()
  {
    ChatStartResult::Started(room) => assert_eq!((room.id, room.private_to), (FIRST_ROOM, Some(502))),
    other => panic!("{other:?}"),
  }

  let group = ChatStart::Group {
    title: "Team".to_owned(),
    contact_ids: vec![501],
  };

  match provider.start_chat(start(group, Some(on_node()))).await.unwrap() {
    ChatStartResult::Started(room) => assert_eq!((room.id, room.private_to), (-4_243, None)),
    other => panic!("{other:?}"),
  }

  assert_eq!(
    provider.room(-4_243).await.unwrap().and_then(|room| room.title).as_deref(),
    Some("Team")
  );

  match provider.start_chat(start(ChatStart::OneToOne { contact_id: 502 }, None)).await.unwrap() {
    ChatStartResult::Refused(refusal) => assert_eq!(detail(&refusal), POLICY.people.account_unnamed),
    other => panic!("{other:?}"),
  }

  let unnamed = ChatStartRequest::new(ChatStart::OneToOne { contact_id: 502 });

  match provider.start_chat(unnamed).await.unwrap() {
    ChatStartResult::Refused(ChatRefusal::AccountRequired { detail, .. }) => {
      assert_eq!(detail, POLICY.people.start_unnamed)
    }
    other => panic!("{other:?}"),
  }
}

#[tokio::test]
async fn a_call_that_cannot_run_is_refused_while_a_listing_fails() {
  let seen = Arc::new(Seen::in_memory());
  let telegram = Arc::new(Telegram::new(
    "1:token",
    "http://127.0.0.1:9",
    None,
    seen.clone(),
    Arc::new(FileIds::in_memory()),
    PathBuf::from("spool"),
  ));
  let provider = TelegramProvider::new(
    telegram,
    Sending::default(),
    seen,
    Arc::default(),
    Arc::new(Accounts::default()),
    Arc::new(KeptAvatars::in_folder(PathBuf::from("avatars"))),
  );

  match provider.send(words(-77, ACCOUNT, Some(on_node()))).await.unwrap() {
    ChatSendResult::Refused(refusal) => {
      assert!(matches!(refusal, ChatRefusal::NotReady { .. }), "{refusal}")
    }
    ChatSendResult::Sent(sent) => panic!("{sent:?}"),
  }

  let started = ChatStartRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on_node()),
    ..ChatStartRequest::new(ChatStart::OneToOne { contact_id: 502 })
  };

  assert!(matches!(provider.start_chat(started).await.unwrap(), ChatStartResult::Refused(_)));
  assert!(provider.contacts_through(Some(ACCOUNT), Some(&on_node())).await.is_err());
}

/// A send into a basic group claims nothing: the group is read through the first account whose resident handed a
/// line of it over, and an account that only spoke there is not recorded as its reader (docs/people.md, 「Numbers」).
#[tokio::test]
async fn a_send_into_a_basic_group_does_not_claim_it() {
  let asked = Arc::new(Mutex::new(Vec::new()));
  let (provider, accounts) = provider(asked.clone()).await;

  match provider.send(words(-4_242, ACCOUNT, Some(on_node()))).await.unwrap() {
    ChatSendResult::Sent(_) => {}
    ChatSendResult::Refused(refusal) => panic!("{refusal:?}"),
  }

  assert_eq!(asked.lock().unwrap()[0]["chatId"], -4_242);
  assert_eq!(accounts.basic_reader(-4_242), None);
  assert!(accounts.claims_basic(-4_242, ACCOUNT + 1));
  assert!(!accounts.reads_basic(-4_242, ACCOUNT));
}

/// A basic group's numbers are the reading account's alone, so a read of it goes through that account and no other,
/// even where the reading account is not connected and another that handed a line of it over is.
#[tokio::test]
async fn a_basic_group_is_read_through_its_reading_account_alone() {
  let node = StandInNode::with(None).await;
  let accounts = accounts(node, &[]);
  let (group, supergroup) = (-4_242, -1_001_234);

  assert!(accounts.claims_basic(group, ACCOUNT));
  accounts.handed(group, ACCOUNT);
  accounts.handed(group, ACCOUNT + 1);
  accounts.handed(supergroup, ACCOUNT);
  accounts.handed(supergroup, ACCOUNT + 1);
  connected(&accounts, ACCOUNT + 1, 9_002);

  assert!(accounts.reader_of(group, None).is_none(), "the reading account is offline");
  assert_eq!(accounts.reader_of(supergroup, None).map(|(account, _)| account), Some(ACCOUNT + 1));

  connected(&accounts, ACCOUNT, 9_001);

  assert_eq!(accounts.reader_of(group, None).map(|(account, _)| account), Some(ACCOUNT));
}

/// An account listed another way than on a node is said once, and again only where the way or the node it is listed
/// with changes, or once it comes back after it was not passed over.
#[test]
fn an_account_passed_over_is_said_once_until_it_changes() {
  let accounts = Accounts::default();
  let own = listed(8, ChatAccountWay::Own, NODE);
  let read = listed(ACCOUNT, ChatAccountWay::Node, NODE);

  assert_eq!(accounts.newly_passed_over(&[read.clone(), own.clone()]), [8]);
  assert!(accounts.newly_passed_over(&[read.clone(), own.clone()]).is_empty());
  assert_eq!(
    accounts.newly_passed_over(&[read.clone(), listed(8, ChatAccountWay::Own, "node-b")]),
    [8]
  );
  assert!(accounts.newly_passed_over(std::slice::from_ref(&read)).is_empty());
  assert_eq!(accounts.newly_passed_over(&[read, own]), [8]);
}

/// The accounts on one node share one quiet window: every loop of the node holds off until the same moment, and none
/// starts a pump that could still be going when the window opens; another node keeps a window of its own.
#[test]
fn the_accounts_on_one_node_share_one_quiet_window() {
  use bmo_telegram::accounts::{PUMP_LASTS, QUIET_EVERY, QUIET_FOR, QuietWindows};
  use tokio::time::Instant;

  let windows = QuietWindows::default();
  let start = Instant::now();
  let opens = start + QUIET_EVERY;

  assert_eq!(windows.hold_off(NODE, start), None);
  assert_eq!(windows.hold_off(NODE, opens - PUMP_LASTS), None);

  // Two loops of the node, asking a moment apart, both hold off until the window's end.
  let first = opens - PUMP_LASTS + Duration::from_secs(1);
  let second = opens + Duration::from_secs(3);

  assert_eq!(first + windows.hold_off(NODE, first).unwrap(), opens + QUIET_FOR);
  assert_eq!(second + windows.hold_off(NODE, second).unwrap(), opens + QUIET_FOR);
  assert_eq!(windows.hold_off("node-b", second), None, "another node's first window is its own");

  // Once the window has passed, the next opens a period after it did.
  assert_eq!(windows.hold_off(NODE, opens + QUIET_FOR), None);
  assert_eq!(
    windows.hold_off(NODE, opens + QUIET_EVERY).map(|left| opens + QUIET_EVERY + left),
    Some(opens + QUIET_EVERY + QUIET_FOR)
  );
}

/// A file of a person's one-to-one with the bot is fetched through that person's own account, which knows the chat
/// by its own number; the one-to-one of a person whose account is not read is fetched through none.
#[tokio::test]
async fn a_file_of_a_person_s_one_to_one_with_the_bot_is_fetched_through_their_own_account() {
  use bmo_telegram::reader::{Fetcher, ReaderFetch};

  let asked = Arc::new(Mutex::new(Vec::new()));
  let keep = asked.clone();
  let resident = Router::new().route(
    "/reader/file",
    post(move |Json(body): Json<Value>| async move {
      keep.lock().unwrap().push(body);
      Json(json!({ "outcome": "fetched", "id": "document-5", "name": "big.mp4", "mime": "video/mp4", "bytes": "AQID" }))
    }),
  );
  let accounts = accounts(StandInNode::with(Some(resident)).await, &[]);
  let person = 9_001;

  connected(&accounts, ACCOUNT, person);

  assert!(matches!(accounts.file(person, 12, 1_700_000_000_000).await, ReaderFetch::Fetched(_)));
  assert_eq!(
    asked.lock().unwrap().clone(),
    [json!({ "chatId": person, "messageId": 12, "sentAt": 1_700_000_000_000_i64 })]
  );
  assert!(matches!(accounts.file(501, 12, 1_700_000_000_000).await, ReaderFetch::NoReader(_)));
}

/// No account's own number is known before its resident or its sign-in tells it, whoever's account it is: the bot
/// account counts a number as an account's own only once that account said it.
#[test]
fn no_number_is_an_account_s_own_before_its_account_says_so() {
  let accounts = Accounts::default();
  let number = 4_242_000;
  let telegram = Telegram::new(
    "7000000001:token",
    "http://127.0.0.1:9",
    None,
    Arc::new(Seen::in_memory()),
    Arc::new(FileIds::in_memory()),
    PathBuf::from("spool"),
  )
  .with_own(accounts.own().clone());

  assert!(!telegram.own().holds(number));

  accounts.told_me(ACCOUNT, number);

  assert!(telegram.own().holds(number));
}

/// Only an account the list reads on a node is acted in there: a call for an account not listed, or on another node
/// than its own, runs nothing on the node and is refused saying why.
#[tokio::test]
async fn a_call_for_an_account_not_read_on_that_node_starts_no_resident() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node.clone(), &[]);
  let refused = |done: Result<_, NotDone>| match done {
    Err(NotDone::Failed(why)) => why,
    Err(NotDone::Refused(refusal)) => panic!("{refusal:?}"),
    Ok(_) => panic!("the call went to a resident"),
  };

  assert!(refused(accounts.ready(ACCOUNT, NODE).await).contains("not listed"));

  listed_on(&accounts, ACCOUNT, "node-b");

  assert!(refused(accounts.ready(ACCOUNT, NODE).await).contains("node-b"));
  assert!(node.acts().is_empty(), "nothing ran: {:?}", node.acts());

  listed_on(&accounts, ACCOUNT, NODE);

  assert!(accounts.ready(ACCOUNT, NODE).await.is_ok());
  assert!(node.acts().contains(&"ensure".to_owned()));
}

/// A call that names an account the last whole list does not read asks the list again at once — the call is the
/// trigger — and is acted in by that fresh list, never within a minute (docs/people.md, 「The accounts read」).
#[tokio::test(start_paused = true)]
async fn a_call_for_an_account_not_yet_listed_asks_the_list_again_at_once() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();

  // The last whole list does not hold the account.
  assert!(accounts.node_of(ACCOUNT).is_none());

  // The receiving side holds the account, and the service holds the receiving side for the trigger.
  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];
  accounts.hold_receiver(receiver);

  // The call is the trigger: it asks the list again at once and is acted in by the fresh list.
  assert!(accounts.clone().ready_now(ACCOUNT, NODE).await.is_ok());
  assert_eq!(accounts.node_of(ACCOUNT).as_deref(), Some(NODE));

  accounts.stop_all();
}

/// A person moves an account already in the list to another node in the console: the receiving side tells the
/// service at that moment and the service re-reads the list and applies it at once, so the account is read on its
/// new node with no call naming it and no wait for a miss (docs/people.md, 「The accounts read」). The send reads the
/// account's node from the list, so the very next send is acted in by the new node.
#[tokio::test(start_paused = true)]
async fn a_moved_account_is_read_on_its_new_node_at_once_when_the_receiving_side_tells_the_service() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();

  // The service holds the receiving side for the trigger.
  accounts.hold_receiver(receiver.clone());

  // The account is listed on its first node and read there.
  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];
  accounts.refresh(receiver.as_ref()).await;
  assert_eq!(accounts.node_of(ACCOUNT).as_deref(), Some(NODE));

  // The person moves the account to another node in the console; the receiving side tells the service at that moment.
  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, "node-b")];
  accounts.notify_changed().await;

  // The list is re-read at once by the word, with no call naming the account and no wait for a miss: the account is
  // read on its new node, which is the node the next send reads it on.
  assert_eq!(accounts.node_of(ACCOUNT).as_deref(), Some("node-b"));

  accounts.stop_all();
}

/// What a resident said of its account stands only while the account is read on that node.
#[tokio::test(start_paused = true)]
async fn what_a_resident_said_stands_only_while_its_account_is_read_there() {
  let node = StandInNode::with(None).await;
  let accounts = accounts(node, &[]);
  let (receiver, _heard) = KeptReceiver::new();

  connected(&accounts, ACCOUNT, 9_001);
  assert!(accounts.is_connected(ACCOUNT));

  accounts.refresh(receiver.as_ref()).await;

  assert!(!accounts.is_connected(ACCOUNT));
  assert_eq!(accounts.state(ACCOUNT), None);
}

/// A resident a pump finds absent and an ensure finds running is pumped again after a doubling pause, never back to
/// back.
#[tokio::test(start_paused = true)]
async fn a_resident_found_absent_and_running_is_not_pumped_back_to_back() {
  let node = StandInNode::with(None).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();

  for _ in 0..100 {
    node.answering(
      "ensure",
      json!({ "ok": true, "resident": "running", "state": { "connected": true, "reason": null, "me": 9_001 } }),
    );
  }

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(31)).await;

  let pumps = node.acts().iter().filter(|act| *act == "pump").count();

  // Pumps at 0, 2, 6, 14 and 30 seconds.
  assert_eq!(pumps, 5, "{:?}", node.acts());
  accounts.stop_all();
}

/// An account moved to another node is read there only once its resident on the old node stopped: a stop that
/// fails is asked again after a doubling pause until it answers.
#[tokio::test(start_paused = true)]
async fn an_account_moved_is_read_on_its_new_node_once_its_old_resident_stopped() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(1)).await;

  for _ in 0..2 {
    node.answering("stop", json!({ "ok": false, "code": "failed", "why": "the node is out of reach" }));
  }

  let before = node.acts().len();

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, "node-b")];
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(10)).await;

  let after = node.acts()[before..].to_vec();
  let stops: Vec<usize> =
    after.iter().enumerate().filter(|(_, act)| *act == "stop").map(|(at, _)| at).collect();
  let first_pump = after.iter().position(|act| act == "pump").expect("the account is read on its new node");

  assert_eq!(stops.len(), 3, "{after:?}");
  assert!(stops.iter().all(|stop| *stop < first_pump), "{after:?}");
  accounts.stop_all();
}

// A stop the node does not answer, as many times as a test needs.
fn stops_failing(node: &StandInNode, times: usize) {
  for _ in 0..times {
    node.answering("stop", json!({ "ok": false, "code": "failed", "why": "the node is out of reach" }));
  }
}

// The acts asked on `on` from the `from`-th act on, by name.
fn acts_on(node: &StandInNode, from: usize, on: &str) -> Vec<String> {
  node.acts_on()[from..]
    .iter()
    .filter(|(_, at)| at == on)
    .map(|(act, _)| act.clone())
    .collect()
}

/// A call for an account moved to another node starts nothing there while its resident on the old node is still
/// being stopped; the stop of an old node that never answers is given up on after five minutes, and the account is
/// then read on its new node.
#[tokio::test(start_paused = true)]
async fn an_account_moved_is_read_on_its_new_node_five_minutes_after_a_stop_that_never_answers() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(1)).await;
  stops_failing(&node, 1_000);

  let before = node.acts_on().len();

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, "node-b")];
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(1)).await;

  match accounts.ready(ACCOUNT, "node-b").await {
    Err(NotDone::Failed(why)) => assert!(why.contains("still being stopped on node-a"), "{why}"),
    _ => panic!("a call went to node-b while node-a's resident was being stopped"),
  }

  tokio::time::sleep(Duration::from_secs(290)).await;

  assert!(
    acts_on(&node, before, "node-b").is_empty(),
    "nothing ran on node-b: {:?}",
    node.acts_on()
  );

  tokio::time::sleep(Duration::from_secs(120)).await;

  let stops = acts_on(&node, before, NODE).len();

  assert!(acts_on(&node, before, "node-b").contains(&"pump".to_owned()));
  assert!(accounts.stopping(ACCOUNT).is_empty());

  tokio::time::sleep(Duration::from_secs(300)).await;

  assert_eq!(acts_on(&node, before, NODE).len(), stops, "the stop given up on is asked no more");
  accounts.stop_all();
}

/// An account that comes back to a node it is still being stopped on calls that stop off: the resident read there
/// again is never stopped by it.
#[tokio::test(start_paused = true)]
async fn an_account_back_on_a_node_calls_off_the_stop_still_aimed_there() {
  let node = StandInNode::with(Some(Router::new())).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();
  let on = |name: &str| vec![listed(ACCOUNT, ChatAccountWay::Node, name)];

  *receiver.accounts.lock().unwrap() = on(NODE);
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(1)).await;
  stops_failing(&node, 1_000);

  let before = node.acts_on().len();

  *receiver.accounts.lock().unwrap() = on("node-b");
  accounts.refresh(receiver.as_ref()).await;
  tokio::time::sleep(Duration::from_secs(3)).await;
  *receiver.accounts.lock().unwrap() = on(NODE);
  accounts.refresh(receiver.as_ref()).await;

  let stops_before = acts_on(&node, before, NODE).iter().filter(|act| *act == "stop").count();

  tokio::time::sleep(Duration::from_secs(600)).await;

  let on_node = acts_on(&node, before, NODE);

  assert_eq!(on_node.iter().filter(|act| *act == "stop").count(), stops_before, "{on_node:?}");
  assert!(stops_before > 0);
  assert!(on_node.contains(&"pump".to_owned()), "the account is read on its node again");
  accounts.stop_all();
}

/// The pause after a resident found absent goes back to its first length once a pump went through.
#[tokio::test(start_paused = true)]
async fn the_pause_after_an_absent_resident_starts_again_after_a_pump_that_went() {
  let node = StandInNode::with(None).await;
  let accounts = accounts(node.clone(), &[]);
  let (receiver, _heard) = KeptReceiver::new();
  let start = tokio::time::Instant::now();
  let pumps = || node.acts().iter().filter(|act| *act == "pump").count();

  for _ in 0..100 {
    node.answering(
      "ensure",
      json!({ "ok": true, "resident": "running", "state": { "connected": true, "reason": null, "me": 9_001 } }),
    );
  }

  // Absent three times, through once, then absent again, as a resident without one answers.
  for _ in 0..3 {
    node.answering("pump", json!({ "ok": false, "code": "absent" }));
  }

  node.answering(
    "pump",
    json!({ "ok": true, "requests": [], "state": { "connected": true, "reason": null, "me": 9_001 } }),
  );

  *receiver.accounts.lock().unwrap() = vec![listed(ACCOUNT, ChatAccountWay::Node, NODE)];
  accounts.refresh(receiver.as_ref()).await;

  // Pumps at 0, 2, 6 and 14 seconds, the last through, one more at once, then the first pause again: 16 seconds.
  tokio::time::sleep_until(start + Duration::from_secs(15)).await;
  assert_eq!(pumps(), 5, "{:?}", node.acts());

  tokio::time::sleep_until(start + Duration::from_secs(17)).await;
  assert_eq!(pumps(), 6, "{:?}", node.acts());
  accounts.stop_all();
}
