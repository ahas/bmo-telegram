//! The runs and file transfer of the machines, as the road to people's accounts uses them (docs/people.md), asked
//! of whoever fills `agency/machines` under the unit's own key (bmo-app-sdk's `docs/slots.md`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use async_trait::async_trait;
use bmo_app_attach::{Account, Slots};
use reqwest::{Method, RequestBuilder};
use serde::{Deserialize, Serialize};

use crate::identity;
use crate::relations::AccountService;

/// The slot of the machines and what runs on them.
pub const MACHINES: &str = "agency/machines";

/// How a run on a node ended, as the machines' service answers it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunEnd {
  pub shell: String,
  pub exit_code: Option<i64>,
  #[serde(default)]
  pub stdout: String,
  #[serde(default)]
  pub stdout_cut: bool,
  #[serde(default)]
  pub stderr: String,
}

/// Why a run came to no answer, and whether its command certainly never started.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{why}")]
pub struct RunFailure {
  pub why: String,
  pub unsent: bool,
}

impl RunFailure {
  /// A failure before anything was started.
  pub fn unsent(why: String) -> Self {
    Self { why, unsent: true }
  }

  /// A failure that leaves unknown whether the command ran.
  pub fn unknown(why: String) -> Self {
    Self { why, unsent: false }
  }
}

impl From<RunFailure> for String {
  fn from(failure: RunFailure) -> Self {
    failure.why
  }
}

/// The machines' runs and file transfer, as the road uses them, each for a person's account.
#[async_trait]
pub trait NodeRuns: Send + Sync {
  /// One command run on `node` for `account`, in `shell` where one is named, its environment laid over the node's.
  async fn run(
    &self,
    node: &str,
    account: i64,
    command: &str,
    shell: Option<&str>,
    env: BTreeMap<String, String>,
  ) -> Result<RunEnd, RunFailure>;
  /// A file laid at `path` on `node`, its bytes checked against their SHA-256 there.
  async fn upload(
    &self,
    node: &str,
    account: i64,
    path: &str,
    bytes: Vec<u8>,
    checksum: &str,
  ) -> Result<(), String>;
  /// A file's bytes read back from `path` on `node`.
  async fn download(&self, node: &str, account: i64, path: &str) -> Result<Vec<u8>, String>;
  /// Whether nothing is there to run on: no service fills the slot. A list never read says nothing either way.
  async fn vacant(&self) -> bool;
}

/// The machines over HTTP: the service the account service lists as filling the slot, its address read again as
/// the list is.
pub struct Machines {
  // None where no account service is named: nothing then fills the slot.
  account: Option<AccountService>,
  data_root: Option<PathBuf>,
  slots: OnceLock<Slots>,
  // Whether the slot was empty as last read.
  unfilled: AtomicBool,
}

impl Machines {
  pub fn new(account: Option<AccountService>, data_root: Option<PathBuf>) -> Self {
    Self {
      account,
      data_root,
      slots: OnceLock::new(),
      unfilled: AtomicBool::new(false),
    }
  }

  /// Whether the slot was empty as last read, for what cannot wait for a read.
  pub fn unfilled(&self) -> bool {
    self.unfilled.load(Ordering::Relaxed)
  }

  // The address of the first filler by name with the key it is called under; none where nothing fills the slot.
  async fn filler(&self) -> Result<Option<(String, String)>, String> {
    let filler = self.read_filler().await;

    if let Ok(filler) = &filler {
      self.unfilled.store(filler.is_none(), Ordering::Relaxed);
    }

    filler
  }

  async fn read_filler(&self) -> Result<Option<(String, String)>, String> {
    let Some(account) = &self.account else { return Ok(None) };
    let key = identity::key(self.data_root.as_deref())
      .ok_or_else(|| "the unit has no key of its own to call under".to_owned())?;
    let slots = match self.slots.get() {
      Some(slots) => slots,
      None => {
        let token = account.token()?;

        self.slots.get_or_init(|| Slots::new(Account::new(&account.address, &token, &key)))
      }
    };
    let filler = slots
      .first(MACHINES)
      .await
      .map_err(|why| format!("who fills {MACHINES} could not be read: {why}"))?;

    Ok(filler.map(|filler| (filler.address.trim_end_matches('/').to_owned(), key)))
  }

  // One request to the filler, its road the base transport's (bmo-app-sdk's `docs/transport.md`).
  async fn sent(
    &self,
    method: Method,
    path: &str,
    build: impl FnOnce(RequestBuilder) -> RequestBuilder + Send,
  ) -> Result<reqwest::Response, RunFailure> {
    let (address, key) = self
      .filler()
      .await
      .map_err(RunFailure::unsent)?
      .ok_or_else(|| RunFailure::unsent(format!("nothing fills {MACHINES}")))?;
    let http = bmo_app_transport::apply(reqwest::Client::builder(), &address)
      .build()
      .map_err(|why| RunFailure::unsent(format!("no client for {MACHINES}: {why}")))?;
    let request = build(http.request(method, format!("{address}{path}")).bearer_auth(key));
    // A connection that was never made carried nothing to the filler.
    let answer = request.send().await.map_err(|why| RunFailure {
      unsent: why.is_connect(),
      why: format!("{MACHINES} did not answer: {why}"),
    })?;
    let status = answer.status();

    if status.is_success() {
      return Ok(answer);
    }

    let said = answer.text().await.unwrap_or_default();

    Err(RunFailure::unknown(format!("{MACHINES} answered {status}: {said}")))
  }
}

#[derive(Serialize)]
struct RunAsk<'a> {
  account: String,
  command: &'a str,
  #[serde(skip_serializing_if = "Option::is_none")]
  shell: Option<&'a str>,
  env: BTreeMap<String, String>,
}

#[async_trait]
impl NodeRuns for Machines {
  async fn vacant(&self) -> bool {
    matches!(self.filler().await, Ok(None))
  }

  async fn run(
    &self,
    node: &str,
    account: i64,
    command: &str,
    shell: Option<&str>,
    env: BTreeMap<String, String>,
  ) -> Result<RunEnd, RunFailure> {
    let ask = RunAsk {
      account: account.to_string(),
      command,
      shell,
      env,
    };
    self
      .sent(Method::POST, &format!("/nodes/{node}/runs"), |request| request.json(&ask))
      .await?
      .json()
      .await
      .map_err(|why| RunFailure::unknown(format!("the run's answer does not read: {why}")))
  }

  async fn upload(
    &self,
    node: &str,
    account: i64,
    path: &str,
    bytes: Vec<u8>,
    checksum: &str,
  ) -> Result<(), String> {
    let total = bytes.len().to_string();
    let account = account.to_string();
    let query = [
      ("account", account.as_str()),
      ("path", path),
      ("total", total.as_str()),
      ("checksum", checksum),
    ];

    self
      .sent(Method::POST, &format!("/nodes/{node}/file"), |request| {
        request.query(&query).header("content-type", "application/octet-stream").body(bytes)
      })
      .await?;
    Ok(())
  }

  async fn download(&self, node: &str, account: i64, path: &str) -> Result<Vec<u8>, String> {
    let account = account.to_string();
    let query = [("account", account.as_str()), ("path", path)];
    let bytes = self
      .sent(Method::GET, &format!("/nodes/{node}/file"), |request| request.query(&query))
      .await?
      .bytes()
      .await
      .map_err(|why| format!("the file broke off: {why}"))?;

    Ok(bytes.to_vec())
  }
}
