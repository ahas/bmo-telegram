//! The road to people's own accounts (docs/people.md): every exchange with a person's account is one run of the
//! person's program on the node the account is read on, through the node service, the program laid there first
//! where the node does not hold the one the release carries. The acts a run does are the seam over runs
//! (docs/boundary-api.md, 「The seam over runs」): a sign-in, the resident ensured, one request relayed to it, the
//! resident's queue pumped, and the resident stopped.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use bmo_chat::{ChatAccountWay, ChatMessengerAccount, ChatRefusal};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::identity::{self, NODE_SERVICE};
use crate::policy::{POLICY, fill};
use crate::wire::Answered;

/// The longest act that crosses in a run's environment; a longer one goes up as a file first.
pub const INLINE_ACT_BYTES: usize = 24 * 1024;

/// How long a pump lets the resident wait for a request to come.
pub const PUMP_WAIT_MS: u64 = 20_000;

/// What the road stands on, as the environment gives it (docs/boundary-api.md, 「Configuration」).
#[derive(Clone, Debug)]
pub struct PeopleConfig {
  /// The node service's base address.
  pub node_url: String,
  /// The file holding the caller token the node service keeps for this provider.
  pub node_token_file: PathBuf,
  /// The folder every person's own secret space stands in.
  pub secrets: PathBuf,
  /// The folder the person's program is kept in, one executable for each system.
  pub programs: PathBuf,
  /// The deployment's application id and hash for MTProto.
  pub api_id: String,
  pub api_hash: String,
  /// The provider's bot's number, the chat that is the bot's; none where `BMO_BOT_TOKEN` names no bot.
  pub bot_id: Option<i64>,
  /// Whether every resident keeps its account online.
  pub online: bool,
  /// Telegram's test data centre as JSON, where one is configured.
  pub test_dc: Option<String>,
}

/// The value a variable gives, trimmed; null where it is unset or empty.
fn given(name: &str) -> Option<String> {
  std::env::var(name)
    .ok()
    .map(|value| value.trim().to_owned())
    .filter(|value| !value.is_empty())
}

/// Whether every resident keeps its account online, as `BMO_TELEGRAM_ACCOUNTS_ONLINE` says: `true` where it is unset;
/// why not where it says neither `true` nor `false`.
pub fn accounts_online(value: Option<&str>) -> Result<bool, String> {
  match value.map(str::trim) {
    None | Some("") | Some("true") => Ok(true),
    Some("false") => Ok(false),
    Some(_) => Err("BMO_TELEGRAM_ACCOUNTS_ONLINE must be true or false".to_owned()),
  }
}

// The bot's number a bot token begins with, the part before its colon; none where it begins with none.
fn bot_number(token: &str) -> Option<i64> {
  token.split_once(':').and_then(|(number, _)| number.parse().ok())
}

impl PeopleConfig {
  /// The road's configuration as the environment gives it, the programs in `release`'s `person/` where no folder is
  /// named; or the variables it lacks, by name.
  pub fn from_environment(release: Option<PathBuf>) -> Result<Self, Vec<String>> {
    let named = [
      "BMO_TELEGRAM_NODE_URL",
      "BMO_TELEGRAM_NODE_TOKEN_FILE",
      "BMO_TELEGRAM_PEOPLE_SECRETS",
      "BMO_TG_API_ID",
      "BMO_TG_API_HASH",
    ];
    let mut missing: Vec<String> = named
      .iter()
      .filter(|name| given(name).is_none())
      .map(|name| (*name).to_owned())
      .collect();
    let programs = given("BMO_TELEGRAM_PERSON_PROGRAMS")
      .map(PathBuf::from)
      .or_else(|| release.map(|release| release.join("person")));
    let online = accounts_online(given("BMO_TELEGRAM_ACCOUNTS_ONLINE").as_deref());

    if programs.is_none() {
      missing.push("BMO_TELEGRAM_PERSON_PROGRAMS".to_owned());
    }

    if let Err(why) = &online {
      missing.push(why.clone());
    }

    match (programs, online) {
      (Some(programs), Ok(online)) if missing.is_empty() => Ok(Self {
        node_url: given(named[0]).unwrap_or_default(),
        node_token_file: PathBuf::from(given(named[1]).unwrap_or_default()),
        secrets: PathBuf::from(given(named[2]).unwrap_or_default()),
        programs,
        api_id: given(named[3]).unwrap_or_default(),
        api_hash: given(named[4]).unwrap_or_default(),
        bot_id: given("BMO_BOT_TOKEN").as_deref().and_then(bot_number),
        online,
        test_dc: given("BMO_TELEGRAM_TEST_DC"),
      }),
      _ => Err(missing),
    }
  }
}

/// How a run on a node ended, as the node service answers it.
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

/// The node service's runs and file transfer, as the road uses them, each for a person's account.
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
  ) -> Result<RunEnd, String>;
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
}

/// The node service over HTTP, called under the unit's key where the data root holds one, and as a caller of its
/// own with the token its file holds, both read for each call.
pub struct NodeService {
  url: String,
  token_file: PathBuf,
  data_root: Option<PathBuf>,
  http: reqwest::Client,
}

impl NodeService {
  /// The node service at `url`, called with the token `token_file` holds. The road is the base
  /// transport's (bmo-app-sdk's `docs/transport.md`): the node service's socket where one answers
  /// beside the port of `url` on this machine, the address itself for a node service elsewhere.
  pub fn new(url: &str, token_file: PathBuf) -> Self {
    Self {
      url: url.trim_end_matches('/').to_owned(),
      token_file,
      data_root: None,
      http: bmo_app_transport::apply(reqwest::Client::builder(), url)
        .build()
        .expect("a client with no TLS always builds"),
    }
  }

  /// The same, calling under the unit's key the data root holds first.
  #[must_use]
  pub fn keyed(mut self, data_root: Option<PathBuf>) -> Self {
    self.data_root = data_root;
    self
  }

  fn token(&self) -> Result<String, String> {
    let token = std::fs::read_to_string(&self.token_file)
      .map_err(|why| format!("the node service's caller token does not read: {why}"))?;

    Ok(token.trim().to_owned())
  }

  // A request sent under the unit's key and, where the node service refuses it, once more under the caller token,
  // whose answer stands; under the caller token alone where no key is held.
  async fn sent(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response, String> {
    let unreached = |why: reqwest::Error| format!("the node service did not answer: {why}");
    let Some(key) = identity::key(self.data_root.as_deref()) else {
      let answer = request.bearer_auth(self.token()?).send().await.map_err(unreached)?;

      return Self::answered(answer).await;
    };
    let again = self.token().ok().zip(request.try_clone());
    let mut answer = request.bearer_auth(key).send().await.map_err(unreached)?;

    if let Some((token, again)) = again
      && identity::refused(answer.status().as_u16())
    {
      NODE_SERVICE.say();
      answer = again.bearer_auth(token).send().await.map_err(unreached)?;
    }

    Self::answered(answer).await
  }

  // The node service's answer read, or its error said with its status.
  async fn answered(response: reqwest::Response) -> Result<reqwest::Response, String> {
    let status = response.status();

    if status.is_success() {
      return Ok(response);
    }

    let said = response.text().await.unwrap_or_default();

    Err(format!("the node service answered {status}: {said}"))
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
impl NodeRuns for NodeService {
  async fn run(
    &self,
    node: &str,
    account: i64,
    command: &str,
    shell: Option<&str>,
    env: BTreeMap<String, String>,
  ) -> Result<RunEnd, String> {
    let ask = RunAsk {
      account: account.to_string(),
      command,
      shell,
      env,
    };
    let request = self.http.post(format!("{}/nodes/{node}/runs", self.url)).json(&ask);

    self
      .sent(request)
      .await?
      .json()
      .await
      .map_err(|why| format!("the node service's run does not read: {why}"))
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
    let request = self
      .http
      .post(format!("{}/nodes/{node}/file", self.url))
      .query(&[
        ("account", account.as_str()),
        ("path", path),
        ("total", total.as_str()),
        ("checksum", checksum),
      ])
      .header("content-type", "application/octet-stream")
      .body(bytes);

    self.sent(request).await.map(|_| ())
  }

  async fn download(&self, node: &str, account: i64, path: &str) -> Result<Vec<u8>, String> {
    let account = account.to_string();
    let request = self
      .http
      .get(format!("{}/nodes/{node}/file", self.url))
      .query(&[("account", account.as_str()), ("path", path)]);
    let bytes = self
      .sent(request)
      .await?
      .bytes()
      .await
      .map_err(|why| format!("the node service's file broke off: {why}"))?;

    Ok(bytes.to_vec())
  }
}

/// One answer handed back to the resident with a pump: the request it answers, and the status and body the
/// service's handler gave it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PumpAnswer {
  pub id: String,
  pub status: u16,
  pub body: Value,
}

/// One request the resident queued for the service.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Request {
  pub id: String,
  pub method: String,
  pub path: String,
  #[serde(default)]
  pub body: Value,
}

/// What a resident says of its account: whether it is connected, why not, and the account's own number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ResidentState {
  #[serde(default)]
  pub connected: bool,
  #[serde(default)]
  pub reason: Option<String>,
  #[serde(default)]
  pub me: Option<i64>,
}

/// What a run of the program is asked to do (docs/boundary-api.md, 「The acts」).
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
  SignIn,
  Ensure,
  Relay {
    method: String,
    path: String,
    body: Value,
  },
  Pump {
    answers: Vec<PumpAnswer>,
    wait_ms: u64,
  },
  Stop,
}

impl Act {
  fn name(&self) -> &'static str {
    match self {
      Self::SignIn => "sign-in",
      Self::Ensure => "ensure",
      Self::Relay { .. } => "relay",
      Self::Pump { .. } => "pump",
      Self::Stop => "stop",
    }
  }

  /// The act as `TG_ACT` carries it, under the run's id.
  pub fn json(&self, id: &str) -> Value {
    let mut act = json!({ "id": id, "act": self.name() });

    match self {
      Self::Relay { method, path, body } => {
        act["method"] = json!(method);
        act["path"] = json!(path);
        act["body"] = body.clone();
      }
      Self::Pump { answers, wait_ms } => {
        act["answers"] = json!(answers);
        act["waitMs"] = json!(wait_ms);
      }
      _ => {}
    }

    act
  }
}

/// Why a call for a person's account did not go: refused with a reason the person can act on, or failed.
#[derive(Clone, Debug, PartialEq)]
pub enum NotDone {
  Refused(ChatRefusal),
  Failed(String),
}

/// What a sign-in came to where it did not refuse: the account's own number once it signed in, or the folder's
/// session held by a resident, which the call then goes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignedIn {
  Me(i64),
  Held,
}

/// What `ensure` came to: the resident running, started, or the folder holding no session to start it on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ensured {
  Running(Option<ResidentState>),
  NoSession,
}

/// What a relay came to: the resident's answer, no resident answering, or none within the run's bound.
#[derive(Clone, Debug, PartialEq)]
pub enum Relayed {
  Answered(Answered),
  Absent,
  TimedOut,
}

/// What a pump came to: the requests taken and the resident's state, or no resident answering.
#[derive(Clone, Debug, PartialEq)]
pub enum Pumped {
  Took {
    requests: Vec<Request>,
    state: ResidentState,
  },
  Absent,
}

/// The last line of a run's output that reads as a JSON object.
fn answer_of(stdout: &str) -> Option<Value> {
  stdout
    .lines()
    .rev()
    .map(str::trim)
    .filter(|line| !line.is_empty())
    .find_map(|line| serde_json::from_str::<Value>(line).ok().filter(Value::is_object))
}

/// The secret a person's account signs in with, as the program takes it: each line's field before its first `=`
/// and its value verbatim after it, from `users/<account>/` under the secret store's folder; nothing where the
/// person keeps none, and why where it stands but does not read.
pub fn sign_in_of(secrets: &std::path::Path, account: i64) -> Result<BTreeMap<String, String>, String> {
  let file = secrets.join("users").join(account.to_string()).join(&POLICY.people.sign_in_secret);
  let text = match std::fs::read_to_string(&file) {
    Ok(text) => text,
    Err(why) if why.kind() == std::io::ErrorKind::NotFound => String::new(),
    Err(why) => return Err(format!("the person's {} does not read: {why}", POLICY.people.sign_in_secret)),
  };

  Ok(
    text
      .lines()
      .filter_map(|line| line.split_once('='))
      .filter(|(field, _)| POLICY.people.sign_in_fields.iter().any(|named| named == field.trim()))
      .map(|(field, value)| (field.trim().to_owned(), value.to_owned()))
      .collect(),
  )
}

/// The node a person's messenger account names, or the call refused: one that names their own sign-in instead, or
/// no node, is refused rather than run anywhere else.
pub fn node_of(messenger: &ChatMessengerAccount) -> Result<&str, NotDone> {
  match (messenger.mode, messenger.node.as_deref()) {
    (ChatAccountWay::Node, Some(node)) if !node.is_empty() => Ok(node),
    (ChatAccountWay::Node, _) => Err(NotDone::Refused(POLICY.person(&POLICY.people.no_node, &[]))),
    _ => Err(NotDone::Refused(POLICY.person(&POLICY.people.own_way, &[]))),
  }
}

// A string quoted for the shell a node's host takes commands in.
fn quoted(shell: &str, value: &str) -> String {
  if shell == "powershell" {
    format!("'{}'", value.replace('\'', "''"))
  } else {
    format!("'{}'", value.replace('\'', r"'\''"))
  }
}

// Where the program stands on a node for an account: its folder, the separator the node's paths take, and its path.
#[derive(Clone, Debug)]
struct Placed {
  shell: String,
  folder: String,
  separator: char,
  program: String,
}

impl Placed {
  // A path under the folder, its parts joined as the node joins them.
  fn under(&self, relative: &str) -> String {
    format!(
      "{}{}{}",
      self.folder,
      self.separator,
      relative.replace(['/', '\\'], &self.separator.to_string())
    )
  }
}

/// The road to people's accounts: the node service, what it stands on, the shell each node takes commands in as
/// first asked, where each account's program stands on its node as last checked, and a lock for each account's
/// sign-in, so a session is never signed in by two runs at once.
pub struct People {
  config: Result<PeopleConfig, String>,
  runs: Arc<dyn NodeRuns>,
  shells: Mutex<HashMap<String, String>>,
  placements: Mutex<HashMap<(i64, String), Placed>>,
  signing: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
  ids: AtomicU64,
}

impl People {
  /// The road over `runs`, standing on `config`, or down for the reason given.
  pub fn new(config: Result<PeopleConfig, String>, runs: Arc<dyn NodeRuns>) -> Self {
    Self {
      config,
      runs,
      shells: Mutex::default(),
      placements: Mutex::default(),
      signing: Mutex::default(),
      ids: AtomicU64::new(0),
    }
  }

  /// The road as the environment configures it, over the node service it names; down where it names too little.
  pub fn from_environment(release: Option<PathBuf>) -> Self {
    match PeopleConfig::from_environment(release) {
      Ok(config) => {
        let runs = NodeService::new(&config.node_url, config.node_token_file.clone());
        let runs = Arc::new(runs.keyed(identity::data_root()));

        Self::new(Ok(config), runs)
      }
      Err(missing) => {
        let why = format!("the road to people's nodes is not configured: {} not set", missing.join(", "));

        Self::new(Err(why), Arc::new(NodeService::new("", PathBuf::new())))
      }
    }
  }

  /// Whether the road stands configured.
  pub fn standing(&self) -> bool {
    self.config.is_ok()
  }

  /// Why the road stands down, where it does.
  pub fn down(&self) -> Option<String> {
    self.config.as_ref().err().cloned()
  }

  fn config(&self) -> Result<&PeopleConfig, String> {
    self.config.as_ref().map_err(Clone::clone)
  }

  // A run id of the service's own: letters, digits and hyphens, never the same twice in one process.
  fn run_id(&self) -> String {
    let millis = std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map_or(0, |since| since.as_millis());

    format!("r{millis}-{}", self.ids.fetch_add(1, Ordering::Relaxed))
  }

  // The shell `node`'s host takes commands in, asked once for the node.
  async fn shell_of(&self, node: &str, account: i64) -> Result<String, String> {
    if let Some(shell) = self.shells.lock().unwrap_or_else(PoisonError::into_inner).get(node) {
      return Ok(shell.clone());
    }

    let ended = self.runs.run(node, account, &POLICY.people.shell_probe, None, BTreeMap::new()).await?;

    self
      .shells
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .insert(node.to_owned(), ended.shell.clone());
    Ok(ended.shell)
  }

  /// Where `account`'s program stands on `node` forgotten, so the next run checks it again: as the service starts
  /// reading the account, and before each start of its resident.
  pub fn check_again(&self, account: i64, node: &str) {
    self
      .placements
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .remove(&(account, node.to_owned()));
  }

  // The program's place on the node, its folder made and the program laid there where the node holds none or
  // another than the one the release carries; a resident running another program is stopped first.
  async fn placed(&self, config: &PeopleConfig, node: &str, account: i64) -> Result<Placed, String> {
    let key = (account, node.to_owned());

    if let Some(placed) = self.placements.lock().unwrap_or_else(PoisonError::into_inner).get(&key) {
      return Ok(placed.clone());
    }

    let shell = self.shell_of(node, account).await?;
    let people = &POLICY.people;
    let windows = shell == "powershell";
    let (place, program, placed_name, separator) = if windows {
      (&people.place_powershell, &people.program_powershell, &people.placed_powershell, '\\')
    } else {
      (&people.place_linux, &people.program_linux, &people.placed_linux, '/')
    };
    let command = fill(place, &[("account", &account.to_string())]);
    let ended = self.runs.run(node, account, &command, Some(&shell), BTreeMap::new()).await?;
    let line = ended.stdout.lines().rev().map(str::trim).find(|line| line.contains('\t'));
    let Some((folder, held)) = line.and_then(|line| line.split_once('\t')) else {
      return Err(format!("the node did not name the program's folder: {}", ended.stderr.trim()));
    };
    let placed = Placed {
      shell: shell.clone(),
      folder: folder.to_owned(),
      separator,
      program: format!("{folder}{separator}{placed_name}"),
    };
    let carried = config.programs.join(program);
    let bytes = tokio::fs::read(&carried)
      .await
      .map_err(|why| format!("the person's program {} does not read: {why}", carried.display()))?;
    let checksum = format!("{:x}", Sha256::digest(&bytes));
    let held = held.trim();

    if held != checksum {
      // A resident of the program the node holds stops before its executable is laid over (docs/people.md, 「The
      // program on the node」); one that is not running answers so, and nothing stops.
      if held != "-"
        && let Err(why) = self.act_with(config, node, account, &placed, &Act::Stop).await
      {
        eprintln!(
          "telegram: account {account}'s resident on {node} did not stop before its program was laid: {why}"
        );
      }

      self.runs.upload(node, account, &placed.program, bytes, &checksum).await?;
    }

    self
      .placements
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .insert(key, placed.clone());

    Ok(placed)
  }

  // The environment a run of `act` is handed beside the act itself.
  fn environment(config: &PeopleConfig, act: &Act, folder: &str) -> BTreeMap<String, String> {
    let mut env = BTreeMap::from([("TG_PERSON_FOLDER".to_owned(), folder.to_owned())]);
    let registration = matches!(act, Act::SignIn | Act::Ensure | Act::Pump { .. });

    if registration {
      env.insert("TG_API_ID".to_owned(), config.api_id.clone());
      env.insert("TG_API_HASH".to_owned(), config.api_hash.clone());

      if let Some(test_dc) = &config.test_dc {
        env.insert("TG_TEST_DC".to_owned(), test_dc.clone());
      }
    }

    if matches!(act, Act::Ensure | Act::Pump { .. }) {
      if let Some(bot_id) = config.bot_id {
        env.insert("TG_BOT_ID".to_owned(), bot_id.to_string());
      }

      env.insert("TG_ONLINE".to_owned(), config.online.to_string());
    }

    env
  }

  async fn act_with(
    &self,
    config: &PeopleConfig,
    node: &str,
    account: i64,
    placed: &Placed,
    act: &Act,
  ) -> Result<Value, String> {
    let id = self.run_id();
    let mut env = Self::environment(config, act, &placed.folder);

    if matches!(act, Act::SignIn) {
      let sign_in = sign_in_of(&config.secrets, account)?;

      env.insert("TG_SIGN_IN".to_owned(), serde_json::to_string(&sign_in).unwrap_or_default());
    }

    let whole = act.json(&id).to_string();

    // An act too long for the environment goes up as a file in the folder's `acts/` first.
    let carried = if whole.len() > INLINE_ACT_BYTES {
      let relative = format!("acts/{id}.json");
      let checksum = format!("{:x}", Sha256::digest(whole.as_bytes()));

      self
        .runs
        .upload(node, account, &placed.under(&relative), whole.into_bytes(), &checksum)
        .await?;
      json!({ "id": id, "file": relative }).to_string()
    } else {
      whole
    };

    env.insert("TG_ACT".to_owned(), carried);

    let run = if placed.shell == "powershell" {
      &POLICY.people.run_powershell
    } else {
      &POLICY.people.run_linux
    };
    let command = fill(run, &[("program", &quoted(&placed.shell, &placed.program))]);
    let ended = self.runs.run(node, account, &command, Some(&placed.shell), env).await?;
    // An answer too long for the output, or one the node service cut short, is read back from its file.
    let answered = answer_of(&ended.stdout).filter(|_| !ended.stdout_cut);
    let file = match &answered {
      Some(answer) => answer.get("file").and_then(Value::as_str).map(str::to_owned),
      None if !ended.stdout_cut => {
        return Err(format!(
          "the person's program ended with {:?} and answered nothing: {}",
          ended.exit_code,
          ended.stderr.trim()
        ));
      }
      None => Some(format!("answers/{id}.json")),
    };
    let Some(file) = file else {
      return answered.ok_or_else(|| "the person's program answered nothing".to_owned());
    };
    let bytes = self.runs.download(node, account, &placed.under(&file)).await?;

    serde_json::from_slice::<Value>(&bytes)
      .ok()
      .filter(Value::is_object)
      .ok_or_else(|| format!("the person's program answered nothing that reads: {}", ended.stderr.trim()))
  }

  /// One act of the program for `account` on `node`: its answer, whatever it says, or why no answer came.
  pub async fn act(&self, account: i64, node: &str, act: &Act) -> Result<Value, String> {
    let config = self.config()?;
    let placed = self.placed(config, node, account).await?;

    self.act_with(config, node, account, &placed, act).await
  }

  fn signing_lock(&self, account: i64) -> Arc<tokio::sync::Mutex<()>> {
    self
      .signing
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .entry(account)
      .or_default()
      .clone()
  }

  /// `account` signed in on `node` (docs/people.md, 「Signing a person in」): its own number once signed in, the
  /// session found held by a resident, or the refusal the person can act on.
  pub async fn sign_in(&self, account: i64, node: &str) -> Result<SignedIn, NotDone> {
    let lock = self.signing_lock(account);
    let _held = lock.lock().await;
    let answer = self.act(account, node, &Act::SignIn).await.map_err(NotDone::Failed)?;

    if ok(&answer) {
      return Ok(SignedIn::Me(answer.get("me").and_then(Value::as_i64).unwrap_or_default()));
    }

    let people = &POLICY.people;
    let text = |name: &str| answer.get(name).and_then(Value::as_str).unwrap_or_default().to_owned();
    let refused =
      |reason: &str, marks: &[(&str, &str)]| Err(NotDone::Refused(POLICY.person(reason, marks)));
    let why = text("why");

    match code(&answer).as_str() {
      "held" => Ok(SignedIn::Held),
      "code-sent" => refused(&people.code_sent, &[]),
      "code-wrong" => refused(&people.code_wrong, &[]),
      "password-needed" => refused(&people.password_needed, &[]),
      "password-wrong" => refused(&people.password_wrong, &[]),
      "sign-in-missing" => refused(&people.sign_in_missing, &[("field", &text("field"))]),
      "signed-out" => refused(&people.signed_out, &[("why", &why)]),
      "flood" => {
        let seconds = answer.get("seconds").and_then(Value::as_i64).unwrap_or_default();

        refused(&people.flood, &[("seconds", &seconds.to_string())])
      }
      code => Err(NotDone::Failed(format!("the person's program failed ({code}): {why}"))),
    }
  }

  /// `account`'s resident ensured on `node`: started where the folder holds a session and none answers.
  pub async fn ensure(&self, account: i64, node: &str) -> Result<Ensured, String> {
    self.check_again(account, node);

    let answer = self.act(account, node, &Act::Ensure).await?;

    if !ok(&answer) {
      return Err(failure_of(&answer));
    }

    let state = answer.get("state").and_then(|state| serde_json::from_value(state.clone()).ok());

    match answer.get("resident").and_then(Value::as_str) {
      Some("no-session") => Ok(Ensured::NoSession),
      Some("running" | "started") => Ok(Ensured::Running(state)),
      other => Err(format!("the person's program answered an ensure with {other:?}")),
    }
  }

  /// One request of the service's relayed to `account`'s resident on `node`.
  pub async fn relay(
    &self,
    account: i64,
    node: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
  ) -> Result<Relayed, String> {
    let act = Act::Relay {
      method: method.to_owned(),
      path: path.to_owned(),
      body: body.cloned().unwrap_or(Value::Null),
    };
    let answer = self.act(account, node, &act).await?;

    if ok(&answer) {
      return Ok(Relayed::Answered(Answered {
        status: answer
          .get("status")
          .and_then(Value::as_u64)
          .and_then(|status| u16::try_from(status).ok())
          .unwrap_or(0),
        body: answer.get("body").cloned().unwrap_or(Value::Null),
      }));
    }

    match code(&answer).as_str() {
      "absent" => Ok(Relayed::Absent),
      "timeout" => Ok(Relayed::TimedOut),
      _ => Err(failure_of(&answer)),
    }
  }

  /// `account`'s resident on `node` pumped: the answers to the requests the last pump took handed back, and the
  /// requests queued since taken.
  pub async fn pump(&self, account: i64, node: &str, answers: Vec<PumpAnswer>) -> Result<Pumped, String> {
    let act = Act::Pump {
      answers,
      wait_ms: PUMP_WAIT_MS,
    };
    let answer = self.act(account, node, &act).await?;

    if ok(&answer) {
      let requests = answer
        .get("requests")
        .cloned()
        .map(serde_json::from_value::<Vec<Request>>)
        .transpose()
        .map_err(|why| format!("the resident's requests do not read: {why}"))?
        .unwrap_or_default();
      let state = answer
        .get("state")
        .cloned()
        .and_then(|state| serde_json::from_value(state).ok())
        .unwrap_or_default();

      return Ok(Pumped::Took { requests, state });
    }

    match code(&answer).as_str() {
      "absent" => Ok(Pumped::Absent),
      _ => Err(failure_of(&answer)),
    }
  }

  /// `account`'s resident on `node` stopped: whether one was running and has ended.
  pub async fn stop(&self, account: i64, node: &str) -> Result<bool, String> {
    let answer = self.act(account, node, &Act::Stop).await?;

    if !ok(&answer) {
      return Err(failure_of(&answer));
    }

    Ok(answer.get("stopped").and_then(Value::as_bool) == Some(true))
  }
}

// Whether a program's answer says it went.
fn ok(answer: &Value) -> bool {
  answer.get("ok").and_then(Value::as_bool) == Some(true)
}

// The code an answer that did not go carries.
fn code(answer: &Value) -> String {
  answer.get("code").and_then(Value::as_str).unwrap_or_default().to_owned()
}

// An answer that did not go, said as a failure.
fn failure_of(answer: &Value) -> String {
  let why = answer.get("why").and_then(Value::as_str).unwrap_or_default();

  format!("the person's program failed ({}): {why}", code(answer))
}
