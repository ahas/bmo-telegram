//! The road to people's own accounts (docs/people.md): each call for a person's account is one run of the person's
//! program on the node their messenger account names, through the node service, the program laid there first where
//! the node does not hold the one the release carries.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use bmo_chat::{ChatAccountWay, ChatMessengerAccount, ChatRefusal};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::policy::{POLICY, fill};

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
}

/// The value a variable gives, trimmed; null where it is unset or empty.
fn given(name: &str) -> Option<String> {
  std::env::var(name)
    .ok()
    .map(|value| value.trim().to_owned())
    .filter(|value| !value.is_empty())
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
    let missing: Vec<String> = named
      .iter()
      .filter(|name| given(name).is_none())
      .map(|name| (*name).to_owned())
      .collect();
    let programs = given("BMO_TELEGRAM_PERSON_PROGRAMS")
      .map(PathBuf::from)
      .or_else(|| release.map(|release| release.join("person")));

    match programs {
      Some(programs) if missing.is_empty() => Ok(Self {
        node_url: given(named[0]).unwrap_or_default(),
        node_token_file: PathBuf::from(given(named[1]).unwrap_or_default()),
        secrets: PathBuf::from(given(named[2]).unwrap_or_default()),
        programs,
        api_id: given(named[3]).unwrap_or_default(),
        api_hash: given(named[4]).unwrap_or_default(),
      }),
      Some(_) => Err(missing),
      None => Err([missing, vec!["BMO_TELEGRAM_PERSON_PROGRAMS".to_owned()]].concat()),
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

/// The node service over HTTP, as a caller of its own with the token its file holds, read for each call.
pub struct NodeService {
  url: String,
  token_file: PathBuf,
  http: reqwest::Client,
}

impl NodeService {
  /// The node service at `url`, called with the token `token_file` holds.
  pub fn new(url: &str, token_file: PathBuf) -> Self {
    Self {
      url: url.trim_end_matches('/').to_owned(),
      token_file,
      http: reqwest::Client::new(),
    }
  }

  fn token(&self) -> Result<String, String> {
    let token = std::fs::read_to_string(&self.token_file)
      .map_err(|why| format!("the node service's caller token does not read: {why}"))?;

    Ok(token.trim().to_owned())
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
    let response = self
      .http
      .post(format!("{}/nodes/{node}/runs", self.url))
      .bearer_auth(self.token()?)
      .json(&ask)
      .send()
      .await
      .map_err(|why| format!("the node service did not answer: {why}"))?;

    Self::answered(response)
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
    let response = self
      .http
      .post(format!("{}/nodes/{node}/file", self.url))
      .bearer_auth(self.token()?)
      .query(&[
        ("account", account.as_str()),
        ("path", path),
        ("total", total.as_str()),
        ("checksum", checksum),
      ])
      .header("content-type", "application/octet-stream")
      .body(bytes)
      .send()
      .await
      .map_err(|why| format!("the node service did not answer: {why}"))?;

    Self::answered(response).await.map(|_| ())
  }

  async fn download(&self, node: &str, account: i64, path: &str) -> Result<Vec<u8>, String> {
    let account = account.to_string();
    let response = self
      .http
      .get(format!("{}/nodes/{node}/file", self.url))
      .bearer_auth(self.token()?)
      .query(&[("account", account.as_str()), ("path", path)])
      .send()
      .await
      .map_err(|why| format!("the node service did not answer: {why}"))?;
    let bytes = Self::answered(response)
      .await?
      .bytes()
      .await
      .map_err(|why| format!("the node service's file broke off: {why}"))?;

    Ok(bytes.to_vec())
  }
}

/// What a run is asked to do, as the program reads it.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "act", rename_all = "camelCase")]
pub enum Act {
  Contacts,
  #[serde(rename = "start", rename_all = "camelCase")]
  StartOne {
    contact_id: i64,
  },
  #[serde(rename = "start", rename_all = "camelCase")]
  StartGroup {
    title: String,
    contact_ids: Vec<i64>,
  },
  #[serde(rename_all = "camelCase")]
  Say {
    chat_id: i64,
    text: String,
    markup: Option<String>,
    silent: bool,
    reply_to: Option<i64>,
  },
}

/// One contact as the program answers it.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct PersonContact {
  pub id: i64,
  pub name: String,
  pub bot: bool,
  /// Whether the account already has a chat with the contact.
  pub chat: bool,
}

/// A conversation the program started.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
  pub chat_id: i64,
  pub title: Option<String>,
}

/// A message the program sent.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Went {
  pub id: Option<i64>,
  pub text: String,
}

/// What a run came to, as the road answers it.
#[derive(Clone, Debug, PartialEq)]
pub enum Done {
  Contacts(Vec<PersonContact>),
  Started(Started),
  Sent(Went),
  NoContact(i64),
  /// Telegram refused the start, in its own words.
  Refused(String),
}

/// Why a call for a person's account did not go: refused with a reason the person can act on, or failed.
#[derive(Clone, Debug, PartialEq)]
pub enum NotDone {
  Refused(ChatRefusal),
  Failed(String),
}

// The program's last line, as it ends a run.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
  ok: bool,
  contacts: Option<Vec<PersonContact>>,
  started: Option<Started>,
  sent: Option<Went>,
  code: Option<String>,
  why: Option<String>,
  field: Option<String>,
  seconds: Option<i64>,
  contact_id: Option<i64>,
}

impl Answer {
  fn done(self) -> Result<Done, NotDone> {
    let people = &POLICY.people;
    let refused =
      |reason: &str, marks: &[(&str, &str)]| Err(NotDone::Refused(POLICY.person(reason, marks)));

    if self.ok {
      return match (self.contacts, self.started, self.sent) {
        (Some(contacts), _, _) => Ok(Done::Contacts(contacts)),
        (_, Some(started), _) => Ok(Done::Started(started)),
        (_, _, Some(sent)) => Ok(Done::Sent(sent)),
        _ => Err(NotDone::Failed("the person's program answered nothing it was asked for".to_owned())),
      };
    }

    let why = self.why.unwrap_or_default();

    match self.code.as_deref().unwrap_or_default() {
      "no-contact" => Ok(Done::NoContact(self.contact_id.unwrap_or_default())),
      "refused" => Ok(Done::Refused(why)),
      "code-sent" => refused(&people.code_sent, &[]),
      "code-wrong" => refused(&people.code_wrong, &[]),
      "password-needed" => refused(&people.password_needed, &[]),
      "password-wrong" => refused(&people.password_wrong, &[]),
      "sign-in-missing" => {
        refused(&people.sign_in_missing, &[("field", self.field.as_deref().unwrap_or_default())])
      }
      "signed-out" => refused(&people.signed_out, &[("why", &why)]),
      "unreachable" => refused(&people.unreachable, &[]),
      "flood" => refused(&people.flood, &[("seconds", &self.seconds.unwrap_or_default().to_string())]),
      code => Err(NotDone::Failed(format!("the person's program failed ({code}): {why}"))),
    }
  }
}

/// The last line of a run's output that reads as the program's answer.
fn answer_of(stdout: &str) -> Option<Answer> {
  stdout
    .lines()
    .rev()
    .map(str::trim)
    .filter(|line| !line.is_empty())
    .find_map(|line| serde_json::from_str(line).ok())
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

/// The road to people's accounts: the node service, what it stands on, the shell each node takes commands in as
/// first asked, and one lock for each account, so a session is never used by two runs at once.
pub struct People {
  config: Result<PeopleConfig, String>,
  runs: Arc<dyn NodeRuns>,
  shells: Mutex<HashMap<String, String>>,
  locks: Mutex<HashMap<i64, Arc<tokio::sync::Mutex<()>>>>,
}

impl People {
  /// The road over `runs`, standing on `config`, or down for the reason given.
  pub fn new(config: Result<PeopleConfig, String>, runs: Arc<dyn NodeRuns>) -> Self {
    Self {
      config,
      runs,
      shells: Mutex::default(),
      locks: Mutex::default(),
    }
  }

  /// The road as the environment configures it, over the node service it names; down where it names too little.
  pub fn from_environment(release: Option<PathBuf>) -> Self {
    match PeopleConfig::from_environment(release) {
      Ok(config) => {
        let runs = Arc::new(NodeService::new(&config.node_url, config.node_token_file.clone()));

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

  fn lock_of(&self, account: i64) -> Arc<tokio::sync::Mutex<()>> {
    self
      .locks
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .entry(account)
      .or_default()
      .clone()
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

  // The program's path on the node, laid there where it holds none or another than the one the release carries.
  async fn placed(
    &self,
    config: &PeopleConfig,
    node: &str,
    account: i64,
    shell: &str,
  ) -> Result<String, String> {
    let people = &POLICY.people;
    let windows = shell == "powershell";
    let (place, program, placed, separator) = if windows {
      (&people.place_powershell, &people.program_powershell, &people.placed_powershell, '\\')
    } else {
      (&people.place_linux, &people.program_linux, &people.placed_linux, '/')
    };
    let command = fill(place, &[("account", &account.to_string())]);
    let ended = self.runs.run(node, account, &command, Some(shell), BTreeMap::new()).await?;
    let line = ended.stdout.lines().rev().map(str::trim).find(|line| line.contains('\t'));
    let Some((folder, held)) = line.and_then(|line| line.split_once('\t')) else {
      return Err(format!("the node did not name the program's folder: {}", ended.stderr.trim()));
    };
    let path = format!("{folder}{separator}{placed}");
    let carried = config.programs.join(program);
    let bytes = tokio::fs::read(&carried)
      .await
      .map_err(|why| format!("the person's program {} does not read: {why}", carried.display()))?;
    let checksum = format!("{:x}", Sha256::digest(&bytes));

    if held.trim() != checksum {
      self.runs.upload(node, account, &path, bytes, &checksum).await?;
    }

    Ok(path)
  }

  /// `act` done in `account`'s own Telegram account, on the node `messenger` names.
  pub async fn act(
    &self,
    account: i64,
    messenger: &ChatMessengerAccount,
    act: &Act,
  ) -> Result<Done, NotDone> {
    let node = node_of(messenger)?;
    let config = self.config.as_ref().map_err(|why| NotDone::Failed(why.clone()))?;
    let lock = self.lock_of(account);
    let _held = lock.lock().await;
    let shell = self.shell_of(node, account).await.map_err(NotDone::Failed)?;
    let sign_in = sign_in_of(&config.secrets, account).map_err(NotDone::Failed)?;
    let path = self.placed(config, node, account, &shell).await.map_err(NotDone::Failed)?;
    let folder = path.rsplit_once(['\\', '/']).map_or("", |(folder, _)| folder).to_owned();
    let run = if shell == "powershell" {
      &POLICY.people.run_powershell
    } else {
      &POLICY.people.run_linux
    };
    let command = fill(run, &[("program", &quoted(&shell, &path))]);
    let env = BTreeMap::from([
      ("TG_PERSON_FOLDER".to_owned(), folder.clone()),
      ("TG_API_ID".to_owned(), config.api_id.clone()),
      ("TG_API_HASH".to_owned(), config.api_hash.clone()),
      ("TG_ACT".to_owned(), serde_json::to_string(act).unwrap_or_default()),
      ("TG_SIGN_IN".to_owned(), serde_json::to_string(&sign_in).unwrap_or_default()),
    ]);
    let ended = self
      .runs
      .run(node, account, &command, Some(&shell), env)
      .await
      .map_err(NotDone::Failed)?;
    // An answer the node service cut short is read back from the file the program wrote it to; a run that answered
    // nothing whole ended before its answer, and a file an earlier run left is not read for it.
    let answer = match answer_of(&ended.stdout) {
      Some(answer) if !ended.stdout_cut => answer,
      None if !ended.stdout_cut => {
        return Err(NotDone::Failed(format!(
          "the person's program ended with {:?} and answered nothing: {}",
          ended.exit_code,
          ended.stderr.trim()
        )));
      }
      _ => {
        let separator = if shell == "powershell" { '\\' } else { '/' };
        let file = format!("{folder}{separator}answer.json");
        let bytes = self.runs.download(node, account, &file).await.map_err(NotDone::Failed)?;

        answer_of(&String::from_utf8_lossy(&bytes)).ok_or_else(|| {
          NotDone::Failed(format!(
            "the person's program answered nothing that reads: {}",
            ended.stderr.trim()
          ))
        })?
      }
    };

    answer.done()
  }
}
