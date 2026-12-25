//! A stand-in of the machines for the road to people's accounts (docs/people.md, 「The seam over runs」): a node
//! whose host takes commands in Linux, holding the program the release carries, answering each act of the program
//! as the program would: a sign-in, the resident ensured, a request relayed to a fake resident served on the
//! loopback, the resident's queue pumped from requests a test lays in, and the resident stopped. It keeps every act
//! it was asked, with the environment each run carried.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::Router;
use bmo_chat::{ChatAccountWay, ChatMessengerAccount, ReceiverAccount};
use bmo_telegram::accounts::Accounts;
use bmo_telegram::machines::{NodeRuns, RunEnd, RunFailure};
use bmo_telegram::own_numbers::OwnNumbers;
use bmo_telegram::people::{People, PeopleConfig, ResidentState};
use bmo_telegram::policy::POLICY;
use bmo_telegram::wire::Wire;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::serve;

/// The node every test account is read on.
pub const NODE: &str = "node-a";

/// The bytes of the person's program the release carries in the tests.
pub const PROGRAM: &[u8] = b"the person's program";

/// The node: the fake resident's address, what each act answers where a test sets it, the requests a pump hands
/// out, and every act asked.
#[derive(Default)]
pub struct StandInNode {
  resident: Mutex<Option<Wire>>,
  pub answers: Mutex<BTreeMap<String, VecDeque<Value>>>,
  pub requests: Mutex<VecDeque<Value>>,
  pub pumped_answers: Mutex<Vec<Value>>,
  pub acts: Mutex<Vec<(String, BTreeMap<String, String>)>>,
  // Every act asked, with the node it was asked on, in order.
  on: Mutex<Vec<(String, String)>>,
  pub uploads: Mutex<Vec<String>>,
  // Whether a relay's run finds the connection refused.
  pub unreached: Mutex<bool>,
  // Whether nothing fills the slot of machines.
  pub unfilled: Mutex<bool>,
  queued: tokio::sync::Notify,
}

impl StandInNode {
  /// A node whose resident is the router given, served on the loopback; none where none is given.
  pub async fn with(resident: Option<Router>) -> Arc<Self> {
    let node = Self::default();

    if let Some(resident) = resident {
      let port = serve(resident).await;

      *node.resident.lock().unwrap() = Some(Wire::loopback(port, "resident-token"));
    }

    Arc::new(node)
  }

  /// What the next run of `act` answers, before the stand-in's own answer.
  pub fn answering(&self, act: &str, answer: Value) {
    self.answers.lock().unwrap().entry(act.to_owned()).or_default().push_back(answer);
  }

  /// A request the resident queues for the service, taken by the next pump, or by one waiting now.
  pub fn queue(&self, request: Value) {
    self.requests.lock().unwrap().push_back(request);
    self.queued.notify_one();
  }

  /// The acts asked, each with the node it was asked on, in order.
  pub fn acts_on(&self) -> Vec<(String, String)> {
    self.on.lock().unwrap().clone()
  }

  /// The acts asked, by name, in order.
  pub fn acts(&self) -> Vec<String> {
    self.acts.lock().unwrap().iter().map(|(act, _)| act.clone()).collect()
  }

  async fn act(&self, act: &Value) -> Value {
    let name = act["act"].as_str().unwrap_or_default().to_owned();

    if let Some(answer) = self.answers.lock().unwrap().get_mut(&name).and_then(VecDeque::pop_front) {
      return answer;
    }

    let resident = self.resident.lock().unwrap().clone();

    match (name.as_str(), resident) {
      ("sign-in", _) => json!({ "ok": true, "me": 9_001 }),
      ("ensure", Some(_)) => {
        json!({ "ok": true, "resident": "running", "state": { "connected": true, "reason": null, "me": 9_001 } })
      }
      ("ensure", None) => json!({ "ok": true, "resident": "no-session" }),
      ("relay", Some(resident)) => {
        let path = act["path"].as_str().unwrap_or_default();
        let answered = if act["method"] == "GET" {
          resident.get(path).await
        } else {
          resident.post(path, &act["body"]).await
        };

        match answered {
          Ok(answered) => json!({ "ok": true, "status": answered.status, "body": answered.body }),
          Err(why) => json!({ "ok": false, "code": "failed", "why": why }),
        }
      }
      ("relay" | "pump", None) => json!({ "ok": false, "code": "absent" }),
      ("pump", Some(_)) => {
        self
          .pumped_answers
          .lock()
          .unwrap()
          .extend(act["answers"].as_array().cloned().unwrap_or_default());

        // A resident with nothing queued holds the pump as long as it may, or until a request comes.
        if self.requests.lock().unwrap().is_empty() {
          let wait = std::time::Duration::from_millis(act["waitMs"].as_u64().unwrap_or(0));
          let _ = tokio::time::timeout(wait, self.queued.notified()).await;
        }

        let requests: Vec<Value> = self.requests.lock().unwrap().drain(..).collect();

        json!({ "ok": true, "requests": requests, "state": { "connected": true, "reason": null, "me": 9_001 } })
      }
      ("stop", _) => json!({ "ok": true, "stopped": true }),
      _ => json!({ "ok": false, "code": "failed", "why": "an act the stand-in does not know" }),
    }
  }
}

#[async_trait]
impl NodeRuns for StandInNode {
  async fn vacant(&self) -> bool {
    *self.unfilled.lock().unwrap()
  }

  async fn run(
    &self,
    node: &str,
    account: i64,
    command: &str,
    _shell: Option<&str>,
    env: BTreeMap<String, String>,
  ) -> Result<RunEnd, RunFailure> {
    let said = if command == POLICY.people.shell_probe {
      "telegram".to_owned()
    } else if command.contains("mkdir") {
      format!("/home/someone/.local/share/bmo-telegram/{account}\t{:x}\n", Sha256::digest(PROGRAM))
    } else {
      let act: Value = serde_json::from_str(env.get("TG_ACT").map(String::as_str).unwrap_or("{}")).unwrap();
      let name = act["act"].as_str().unwrap_or_default().to_owned();

      if name == "relay" && *self.unreached.lock().unwrap() {
        return Err(RunFailure::unsent("the connection was refused".to_owned()));
      }

      self.on.lock().unwrap().push((name.clone(), node.to_owned()));
      self.acts.lock().unwrap().push((name, env.clone()));
      self.act(&act).await.to_string()
    };

    Ok(RunEnd {
      shell: "linux".to_owned(),
      exit_code: Some(0),
      stdout: said,
      stdout_cut: false,
      stderr: String::new(),
    })
  }

  async fn upload(
    &self,
    _node: &str,
    _account: i64,
    path: &str,
    _bytes: Vec<u8>,
    _checksum: &str,
  ) -> Result<(), String> {
    self.uploads.lock().unwrap().push(path.to_owned());
    Ok(())
  }

  async fn download(&self, _node: &str, _account: i64, path: &str) -> Result<Vec<u8>, String> {
    Err(format!("the stand-in holds no {path}"))
  }
}

/// The road's configuration, the release's programs in a folder of the test's own, its sign-in secrets under
/// `secrets`.
pub fn config(programs: PathBuf, secrets: PathBuf) -> PeopleConfig {
  std::fs::write(programs.join(&POLICY.people.program_linux), PROGRAM).unwrap();

  PeopleConfig {
    secrets,
    programs,
    api_id: "12345".to_owned(),
    api_hash: "an-app-hash".to_owned(),
    bot_id: Some(7_000_000_001),
    online: true,
    test_dc: None,
  }
}

/// The people's accounts over the stand-in node, the numbers they speak under starting with `own`.
pub fn accounts(node: Arc<StandInNode>, own: &[i64]) -> Arc<Accounts> {
  let folder = Box::leak(Box::new(tempfile::tempdir().unwrap())).path().to_path_buf();
  let people = People::new(Ok(config(folder.clone(), folder)), node);

  Arc::new(Accounts::new(Arc::new(people), Arc::new(OwnNumbers::of(own.iter().copied())), None))
}

/// `account` listed to be read on `node`, beside the accounts listed already.
pub fn listed_on(accounts: &Accounts, account: i64, node: &str) {
  let mut listed: Vec<ReceiverAccount> = accounts
    .listed()
    .unwrap_or_default()
    .into_values()
    .filter(|held| held.account_id != account)
    .collect();

  listed.push(ReceiverAccount {
    account_id: account,
    mode: ChatAccountWay::Node,
    handle: None,
    node: Some(node.to_owned()),
    rooms: Vec::new(),
  });
  accounts.set_listed(listed);
}

/// `account` listed on the node and its resident counted connected there, speaking under `me`.
pub fn connected(accounts: &Accounts, account: i64, me: i64) {
  listed_on(accounts, account, NODE);
  accounts.resident_said(
    account,
    NODE,
    &ResidentState {
      connected: true,
      reason: None,
      me: Some(me),
    },
  );
}

/// A person's messenger account read on the node.
pub fn on_node() -> ChatMessengerAccount {
  ChatMessengerAccount {
    mode: ChatAccountWay::Node,
    handle: None,
    node: Some(NODE.to_owned()),
  }
}
