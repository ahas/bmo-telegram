//! A person's own account reached on their node (docs/people.md): the program laid on the node only where it does
//! not hold the release's, each call one run carrying its act and the person's sign-in, the program's answers
//! taken as the provider's, and the rooms of a person's one-to-ones kept apart from every other account's.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use bmo_chat::{
  ChatAccountWay, ChatMessengerAccount, ChatProvider, ChatRefusal, ChatSend, ChatSendRequest,
  ChatSendResult, ChatStart, ChatStartRequest, ChatStartResult,
};
use bmo_telegram::file_ids::FileIds;
use bmo_telegram::people::{Act, Done, NodeRuns, NotDone, People, PeopleConfig, RunEnd};
use bmo_telegram::person_rooms::{FIRST_ROOM, PersonRooms};
use bmo_telegram::policy::POLICY;
use bmo_telegram::provider::TelegramProvider;
use bmo_telegram::seen::Seen;
use bmo_telegram::send::Sending;
use bmo_telegram::telegram::Telegram;
use sha2::{Digest, Sha256};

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
  ) -> Result<RunEnd, String> {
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
    *self.held.lock().unwrap() = checksum.to_owned();
    Ok(())
  }

  async fn download(&self, _node: &str, _account: i64, path: &str) -> Result<Vec<u8>, String> {
    Err(format!("nothing to read at {path}"))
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
  }
}

fn on(node: &str) -> ChatMessengerAccount {
  ChatMessengerAccount {
    mode: ChatAccountWay::Node,
    handle: None,
    node: Some(node.to_owned()),
  }
}

fn detail(refusal: &ChatRefusal) -> String {
  match refusal {
    ChatRefusal::Platform { detail, .. } => detail.clone(),
    other => panic!("not a platform refusal: {other:?}"),
  }
}

#[tokio::test]
async fn a_call_runs_on_the_node_named_laying_the_program_there_once() {
  let node = Node::answering(&[r#"{"ok":true,"contacts":[]}"#, r#"{"ok":true,"contacts":[]}"#]);
  let people = People::new(Ok(config("phone=+100\ncode=1=2\nstray=x\n")), node.clone());

  for _ in 0..2 {
    assert_eq!(people.act(ACCOUNT, &on("pc"), &Act::Contacts).await, Ok(Done::Contacts(Vec::new())));
  }

  let path = format!("/home/someone/.local/share/bmo-telegram/{ACCOUNT}/{}", POLICY.people.placed_linux);

  assert_eq!(
    node.calls(),
    [
      "shell pc 7".to_owned(),
      "place pc 7 linux".to_owned(),
      format!("upload pc {path}"),
      "program pc 7".to_owned(),
      "place pc 7 linux".to_owned(),
      "program pc 7".to_owned(),
    ]
  );

  let env = node.envs.lock().unwrap()[0].clone();

  assert_eq!(env["TG_PERSON_FOLDER"], format!("/home/someone/.local/share/bmo-telegram/{ACCOUNT}"));
  assert_eq!(env["TG_ACT"], r#"{"act":"contacts"}"#);
  // Each field the secret holds, its value whole after the first `=`, and nothing it does not declare.
  assert_eq!(env["TG_SIGN_IN"], r#"{"code":"1=2","phone":"+100"}"#);
  assert_eq!((env["TG_API_ID"].as_str(), env["TG_API_HASH"].as_str()), ("11", "hash"));
}

#[tokio::test]
async fn a_person_s_own_sign_in_or_no_node_is_refused_and_nothing_runs() {
  let node = Node::answering(&[]);
  let people = People::new(Ok(config("")), node.clone());
  let own = ChatMessengerAccount {
    mode: ChatAccountWay::Own,
    handle: Some("someone".to_owned()),
    node: None,
  };
  let nowhere = ChatMessengerAccount {
    node: None,
    ..on("pc")
  };

  for (messenger, reason) in [(own, &POLICY.people.own_way), (nowhere, &POLICY.people.no_node)] {
    match people.act(ACCOUNT, &messenger, &Act::Contacts).await {
      Err(NotDone::Refused(refusal)) => assert_eq!(&detail(&refusal), reason),
      other => panic!("{other:?}"),
    }
  }

  assert!(node.calls().is_empty());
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
  let node = Node::answering(&answers.iter().map(|(answer, _)| *answer).collect::<Vec<_>>());
  let people = People::new(Ok(config("")), node);

  for (_, reason) in answers {
    match people.act(ACCOUNT, &on("pc"), &Act::Contacts).await {
      Err(NotDone::Refused(refusal)) => assert_eq!(detail(&refusal), reason),
      other => panic!("{other:?}"),
    }
  }
}

#[tokio::test]
async fn a_road_not_configured_fails_the_call_saying_so() {
  let people = People::new(Err("BMO_TELEGRAM_NODE_URL not set".to_owned()), Node::answering(&[]));

  assert!(!people.standing());
  assert_eq!(
    people.act(ACCOUNT, &on("pc"), &Act::Contacts).await,
    Err(NotDone::Failed("BMO_TELEGRAM_NODE_URL not set".to_owned()))
  );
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

// The provider over a bot account no test reaches and the people's road over `node`.
fn provider(node: Arc<Node>) -> TelegramProvider {
  let seen = Arc::new(Seen::in_memory());
  let telegram = Arc::new(Telegram::new(
    "1:token",
    "http://127.0.0.1:9",
    1,
    None,
    seen.clone(),
    Arc::new(FileIds::in_memory()),
    PathBuf::from("spool"),
  ));

  TelegramProvider::new(telegram, Sending::default(), None, seen, Arc::default(), PathBuf::from("avatars"))
    .with_people(Arc::new(People::new(Ok(config("phone=+100\n")), node)), Arc::default())
}

fn words(room: i64, account: i64, messenger: Option<ChatMessengerAccount>) -> ChatSendRequest {
  ChatSendRequest {
    account_id: Some(account),
    messenger_account: messenger,
    ..ChatSendRequest::new(
      room,
      ChatSend::Text {
        text: "hello".to_owned(),
        silent: false,
        fold: false,
      },
    )
  }
}

#[tokio::test]
async fn a_person_s_contact_and_one_to_one_are_a_room_of_theirs_alone() {
  let node = Node::answering(&[
    r#"{"ok":true,"contacts":[{"id":501,"name":"Ann","bot":false,"chat":true},{"id":502,"name":"Bo","bot":true,"chat":false}]}"#,
    r#"{"ok":true,"sent":{"id":40,"text":"hello"}}"#,
    r#"{"ok":true,"started":{"chatId":502,"title":"Bo"}}"#,
  ]);
  let provider = provider(node.clone());
  let contacts = provider.contacts_through(Some(ACCOUNT), Some(&on("pc"))).await.unwrap();
  let room = contacts[0].room_id.expect("a contact with a chat has a room");

  assert_eq!(room, FIRST_ROOM);
  assert_eq!(contacts[1].room_id, None);

  let answered = provider.room(room).await.unwrap().expect("the person's room answers");

  assert_eq!((answered.private_to, answered.title.as_deref()), (Some(501), Some("Ann")));

  // The words go to the contact's chat, under the number the person's account gave them.
  match provider.send(words(room, ACCOUNT, Some(on("pc")))).await.unwrap() {
    ChatSendResult::Sent(sent) => assert_eq!(sent.message_id, Some(40)),
    ChatSendResult::Refused(refusal) => panic!("{refusal:?}"),
  }

  assert!(node.envs.lock().unwrap()[1]["TG_ACT"].contains(r#""chatId":501"#));

  let started = ChatStartRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on("pc")),
    ..ChatStartRequest::new(ChatStart::OneToOne { contact_id: 502 })
  };

  match provider.start_chat(started).await.unwrap() {
    ChatStartResult::Started(room) => assert_eq!((room.id, room.private_to), (FIRST_ROOM - 1, Some(502))),
    other => panic!("{other:?}"),
  }
}

#[tokio::test]
async fn no_other_account_and_no_other_verb_goes_into_a_person_s_room() {
  let node =
    Node::answering(&[r#"{"ok":true,"contacts":[{"id":501,"name":"Ann","bot":false,"chat":true}]}"#]);
  let provider = provider(node.clone());
  let room = provider.contacts_through(Some(ACCOUNT), Some(&on("pc"))).await.unwrap()[0]
    .room_id
    .unwrap();
  let refusal = |result: ChatSendResult| match result {
    ChatSendResult::Refused(refusal) => detail(&refusal),
    ChatSendResult::Sent(sent) => panic!("{sent:?}"),
  };

  assert_eq!(
    refusal(provider.send(words(room, ACCOUNT + 1, Some(on("pc")))).await.unwrap()),
    POLICY.people.not_theirs
  );
  // The owner's one-to-one with someone is no person's own.
  assert_eq!(
    refusal(provider.send(words(501, ACCOUNT, Some(on("pc")))).await.unwrap()),
    POLICY.people.not_theirs
  );
  assert_eq!(
    refusal(provider.send(words(room, ACCOUNT, None)).await.unwrap()),
    POLICY.refusals.read_only
  );

  let typing = ChatSendRequest {
    send: ChatSend::Typing { on: true },
    ..words(room, ACCOUNT, Some(on("pc")))
  };

  assert_eq!(
    refusal(provider.send(typing).await.unwrap()),
    POLICY.people.verb.replace("{verb}", "typing")
  );
  // Only the listing ran on the node.
  assert_eq!(node.envs.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_send_or_start_that_cannot_run_is_refused_while_a_listing_fails() {
  let seen = Arc::new(Seen::in_memory());
  let telegram = Arc::new(Telegram::new(
    "1:token",
    "http://127.0.0.1:9",
    1,
    None,
    seen.clone(),
    Arc::new(FileIds::in_memory()),
    PathBuf::from("spool"),
  ));
  let down = People::new(Err("the road is not configured".to_owned()), Node::answering(&[]));
  let provider = TelegramProvider::new(
    telegram,
    Sending::default(),
    None,
    seen,
    Arc::default(),
    PathBuf::from("avatars"),
  )
  .with_people(Arc::new(down), Arc::default());

  match provider.send(words(-77, ACCOUNT, Some(on("pc")))).await.unwrap() {
    ChatSendResult::Refused(refusal) => assert!(detail(&refusal).contains("the road is not configured")),
    ChatSendResult::Sent(sent) => panic!("{sent:?}"),
  }

  let started = ChatStartRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on("pc")),
    ..ChatStartRequest::new(ChatStart::OneToOne { contact_id: 502 })
  };

  assert!(matches!(provider.start_chat(started).await.unwrap(), ChatStartResult::Refused(_)));
  assert!(provider.contacts_through(Some(ACCOUNT), Some(&on("pc"))).await.is_err());
}

#[tokio::test]
async fn a_group_a_person_started_is_kept_and_answered_as_one_chat_for_everyone() {
  let node = Node::answering(&[
    r#"{"ok":true,"started":{"chatId":-4242,"title":"Team"}}"#,
    r#"{"ok":true,"sent":{"id":3,"text":"hello"}}"#,
  ]);
  let provider = provider(node.clone());
  let started = ChatStartRequest {
    account_id: Some(ACCOUNT),
    messenger_account: Some(on("pc")),
    ..ChatStartRequest::new(ChatStart::Group {
      title: "Team".to_owned(),
      contact_ids: vec![501],
    })
  };

  match provider.start_chat(started).await.unwrap() {
    ChatStartResult::Started(room) => assert_eq!((room.id, room.private_to), (-4242, None)),
    other => panic!("{other:?}"),
  }

  let answered = provider.room(-4242).await.unwrap().expect("the group answers");

  assert_eq!(answered.title.as_deref(), Some("Team"));

  // Another person's account speaks there too, and a basic group answers no number of theirs.
  match provider.send(words(-4242, ACCOUNT + 1, Some(on("pc")))).await.unwrap() {
    ChatSendResult::Sent(sent) => assert_eq!(sent.message_id, None),
    ChatSendResult::Refused(refusal) => panic!("{refusal:?}"),
  }
}
