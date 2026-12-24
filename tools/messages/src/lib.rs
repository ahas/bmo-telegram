//! The hosted tool that reads one chat's recent messages through the running provider (docs/tools.md): for the
//! person whose own words the turn answers, as the receiver tells it for the turn's agent, the provider's token and
//! loopback port and the receiver's road from the env file under the data root, both called under agency's key first. Which rooms that person may read is
//! the provider's to ask of the relation store. Nothing is sent into the chat and no room is made.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use receiver_client::{ActingAccount, calling_room};
use serde_json::{Value, json};

/// The protocol version this side speaks.
pub const PROTOCOL: u64 = 1;

/// The entry this executable answers, by its full name.
pub const ENTRY: &str = "bmo/telegram_messages";

/// The env file under the data root the deployment writes the provider's token and port into.
pub const ENV_FILE: &str = "env/telegram.env";

/// The key of agency, in whose turns the tool runs, under the data root.
pub const AGENCY_KEY: &str = "env/identity/agency.token";

/// The variables the env file names.
pub const TOKEN_VARIABLE: &str = "BMO_TELEGRAM_TOKEN";
pub const PORT_VARIABLE: &str = "BMO_TELEGRAM_PORT";

/// The provider's loopback port where the env file names none, the service's own where its environment names none
/// (docs/boundary-api.md, 「Configuration」).
pub const DEFAULT_PORT: u16 = 3220;

/// How many messages a read answers where it asks for no number, and the most it answers at all.
pub const DEFAULT_MAX: usize = 50;
pub const LARGEST_MAX: usize = 200;

/// Why a call is refused where the turn is not one person's own words.
pub const NOT_PERSONAL: &str = "A chat is read only for the person whose own words the turn answers: this turn's words are not all one person's.";

/// The data root the session record names.
pub const DATA_ROOT_VARIABLE: &str = "BMO_DATA_DIR";

/// The turn variable naming the agent the turn is, whose acting account the receiver answers.
pub const AGENT_VARIABLE: &str = "BMO_RUN_AGENT";

/// The variables of the env file naming the receiver and the token its routes take.
pub const RECEIVER_URL_VARIABLE: &str = "BMO_TELEGRAM_RECEIVER_URL";
pub const RECEIVER_TOKEN_VARIABLE: &str = "BMO_TELEGRAM_RECEIVER_TOKEN";

/// A tool result saying plain text.
pub fn text(said: &str) -> Value {
  json!({ "content": [{ "type": "text", "text": said }], "isError": false })
}

/// A tool result refusing, which the model reads as any other answer.
pub fn refusal(said: &str) -> Value {
  json!({ "content": [{ "type": "text", "text": said }], "isError": true })
}

/// One chat read asked for by the call.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Input {
  /// The chat: its number, or the name the account that read it shows it by.
  pub chat: String,
  /// How many messages at most, newest first.
  #[serde(default)]
  pub max: Option<usize>,
  /// Only messages sent at or after this moment, in epoch milliseconds.
  #[serde(default)]
  pub since: Option<i64>,
}

/// The session record a call is made under: the parts of it the tool reads.
pub struct Session<'a> {
  record: &'a Value,
}

impl<'a> Session<'a> {
  pub fn of(record: &'a Value) -> Self {
    Self { record }
  }

  fn variables(&self) -> Option<&serde_json::Map<String, Value>> {
    self.record.get("variables").and_then(Value::as_object)
  }

  /// The data root the record names, whose env file holds the provider's token and port; none where it names
  /// none.
  pub fn data_root(&self) -> Option<PathBuf> {
    self
      .variables()
      .and_then(|variables| variables.get(DATA_ROOT_VARIABLE))
      .and_then(Value::as_str)
      .filter(|root| !root.trim().is_empty())
      .map(PathBuf::from)
  }

  /// One variable of the turn the call is made in: the run a resident program's place names, none for a
  /// person's turn, standing over the record's own variables.
  pub fn turn_variable(&self, name: &str) -> Option<String> {
    let from_place = self
      .record
      .get("labels")
      .and_then(Value::as_object)
      .and_then(|labels| labels.get("place"))
      .and_then(Value::as_str)
      .and_then(|place| {
        let run: Value =
          serde_json::from_str(&std::fs::read_to_string(Path::new(place).join("run.json")).ok()?).ok()?;

        if run.get("person").and_then(Value::as_bool) == Some(true) {
          return None;
        }

        run.get("env")?.get(name)?.as_str().map(str::to_owned)
      });

    from_place.or_else(|| {
      self
        .variables()
        .and_then(|variables| variables.get(name))
        .and_then(Value::as_str)
        .map(str::to_owned)
    })
  }

  /// The agent the call is made in the turn of: the turn's own variable, else the record's holder.
  pub fn agent(&self) -> Option<String> {
    self
      .turn_variable(AGENT_VARIABLE)
      .or_else(|| self.record.get("holderName").and_then(Value::as_str).map(str::to_owned))
      .map(|agent| agent.trim().to_owned())
      .filter(|agent| !agent.is_empty())
  }

  /// The room the call comes from, none where the record does not tell it.
  pub fn room(&self) -> Option<i64> {
    let variables: BTreeMap<String, String> = self
      .variables()
      .into_iter()
      .flatten()
      .filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_owned())))
      .collect();
    let empty = serde_json::Map::new();
    let labels = self.record.get("labels").and_then(Value::as_object).unwrap_or(&empty);

    calling_room(&variables, labels)
  }
}

/// The account a call is read for, out of the receiver's `GET /acting-account` answer for the turn's agent: the
/// agent's own account, only where every word of the turn it answers is that person's own.
pub fn acting_account(answer: &ActingAccount) -> Result<i64, String> {
  if answer.personal_round != Some(true) {
    return Err(NOT_PERSONAL.to_owned());
  }

  Ok(answer.account)
}

/// The running provider as this process reaches it: its loopback port and the token its routes take, and the
/// receiver it reads whose turn a call is in.
pub struct Service {
  pub port: u16,
  pub token: String,
  pub receiver_url: String,
  pub receiver_token: String,
  /// The key both are called under first; none where the data root holds none.
  pub key: Option<String>,
}

impl Service {
  /// The provider the data root's env file describes, or why it describes none.
  pub fn of(data_root: &Path) -> Result<Self, String> {
    let file = data_root.join(ENV_FILE);
    let values = env_settings(&file)?;
    let named =
      |name: &str| values.get(name).map(|value| value.trim().to_owned()).filter(|value| !value.is_empty());
    let Some(token) = named(TOKEN_VARIABLE) else {
      return Err(format!("the provider's token is not named in {TOKEN_VARIABLE} in {}", file.display()));
    };
    let port = match named(PORT_VARIABLE) {
      None => DEFAULT_PORT,
      Some(port) => port
        .parse()
        .map_err(|_| format!("{PORT_VARIABLE} in {} names no port number", file.display()))?,
    };
    let (Some(receiver_url), Some(receiver_token)) =
      (named(RECEIVER_URL_VARIABLE), named(RECEIVER_TOKEN_VARIABLE))
    else {
      return Err(format!(
        "the receiver is not named in {RECEIVER_URL_VARIABLE} and {RECEIVER_TOKEN_VARIABLE} in {}",
        file.display()
      ));
    };

    let key = std::fs::read_to_string(data_root.join(AGENCY_KEY))
      .ok()
      .map(|key| key.trim().to_owned())
      .filter(|key| !key.is_empty());

    Ok(Self {
      port,
      token,
      receiver_url,
      receiver_token,
      key,
    })
  }
}

// Every variable an env file under the data root names, or why the file does not read.
fn env_settings(file: &Path) -> Result<HashMap<String, String>, String> {
  dotenvy::from_path_iter(file)
    .and_then(Iterator::collect)
    .map_err(|why| format!("the provider's env file {} does not read: {why}", file.display()))
}

/// One call answered: a refusal the model reads, or the lines read.
pub async fn call(session: &Session<'_>, arguments: Value) -> Value {
  let Some(agent) = session.agent() else {
    return refusal("the session names no agent, so the call has no person to read for");
  };

  let input: Input = match serde_json::from_value(arguments) {
    Ok(input) => input,
    Err(why) => return refusal(&format!("the arguments of {ENTRY} do not read: {why}")),
  };

  if input.chat.trim().is_empty() {
    return refusal("chat is required");
  }

  let Some(data_root) = session.data_root() else {
    return refusal(&format!("the session names no data root in {DATA_ROOT_VARIABLE}"));
  };
  let service = match Service::of(&data_root) {
    Ok(service) => service,
    Err(why) => return refusal(&why),
  };

  let account = match acting(&service, &agent, session.room()).await {
    Ok(account) => account,
    Err(why) => return refusal(&why),
  };

  match asked(&service, account, &input).await {
    Ok(said) => text(&said),
    Err(why) => refusal(&why),
  }
}

// A client of this machine's loopback, which takes no proxy.
fn loopback() -> Result<reqwest::Client, String> {
  reqwest::Client::builder()
    .no_proxy()
    .build()
    .map_err(|why| format!("no client could be built: {why}"))
}

// One read of `whom` under the key and, where it refuses the key 401 or 403, once more under its token, which is all
// a release before keys knows; under the token alone where no key is held.
async fn got(
  url: reqwest::Url,
  key: Option<&str>,
  token: &str,
  whom: &str,
) -> Result<reqwest::Response, String> {
  let client = loopback()?;
  let sent = |bearer: &str| client.get(url.clone()).bearer_auth(bearer).send();
  let unanswered = |why: reqwest::Error| format!("{whom} did not answer: {why}");

  if let Some(key) = key {
    let answer = sent(key).await.map_err(unanswered)?;

    if !matches!(answer.status().as_u16(), 401 | 403) {
      return Ok(answer);
    }

    eprintln!("{ENTRY}: {whom} refused agency's key and was asked again under its token");
  }

  sent(token).await.map_err(unanswered)
}

/// The account the turn of `agent` acts for, as the receiver answers its `GET /acting-account`, at the root of
/// the address the env file names; `room` narrows the turn to the one the call comes from.
async fn acting(service: &Service, agent: &str, room: Option<i64>) -> Result<i64, String> {
  let mut url = reqwest::Url::parse(&service.receiver_url)
    .and_then(|base| base.join("/acting-account"))
    .map_err(|why| format!("the receiver's address does not read: {why}"))?;

  url.query_pairs_mut().append_pair("supervisor", agent);

  if let Some(room) = room {
    url.query_pairs_mut().append_pair("room", &room.to_string());
  }

  let answer = got(url, service.key.as_deref(), &service.receiver_token, "the receiver").await?;
  let status = answer.status().as_u16();

  if !(200..300).contains(&status) {
    let body: Value = answer.json().await.unwrap_or(Value::Null);
    let why = body.get("error").and_then(Value::as_str).unwrap_or("no reason given");

    return Err(format!("the receiver did not say whose turn this is ({status}): {why}"));
  }

  let body: ActingAccount = answer
    .json()
    .await
    .map_err(|why| format!("the receiver's answer about the turn does not read: {why}"))?;

  acting_account(&body)
}

/// One read of the provider's `/messages` route for `account`, answered as the lines a person reads.
async fn asked(service: &Service, account: i64, input: &Input) -> Result<String, String> {
  let mut url = reqwest::Url::parse(&format!("http://127.0.0.1:{}/messages", service.port))
    .map_err(|why| format!("the provider's address does not read: {why}"))?;
  let max = input.max.unwrap_or(DEFAULT_MAX).clamp(1, LARGEST_MAX);

  {
    let mut query = url.query_pairs_mut();

    query.append_pair("accountId", &account.to_string());
    query.append_pair("chat", input.chat.trim());
    query.append_pair("max", &max.to_string());

    if let Some(since) = input.since {
      query.append_pair("since", &since.to_string());
    }
  }

  let answer = got(url, service.key.as_deref(), &service.token, "the provider").await?;
  let status = answer.status().as_u16();
  let bytes = answer.bytes().await.map_err(|why| format!("the provider answered unreadably: {why}"))?;
  let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);

  if !(200..300).contains(&status) {
    let why = body.get("error").and_then(Value::as_str).unwrap_or("no reason given");

    return Err(format!("the provider refused the read ({status}): {why}"));
  }

  if body.get("candidates").is_some() {
    return candidates_text(&body);
  }

  messages_text(&body)
}

/// The messages of an answer, newest first, each with its moment, sender and words or placeholder; a count
/// first.
fn messages_text(body: &Value) -> Result<String, String> {
  let messages = body
    .get("messages")
    .and_then(Value::as_array)
    .ok_or_else(|| "the provider answered no messages".to_owned())?;
  let mut lines = vec![format!(
    "{} message{}, newest first:",
    messages.len(),
    if messages.len() == 1 { "" } else { "s" }
  )];

  lines.extend(messages.iter().map(message_line));

  Ok(lines.join("\n"))
}

/// One message as a person reads it: the moment in epoch milliseconds, the sender's name and number, and the
/// words or the placeholder its kind stands under, as they are.
pub fn message_line(message: &Value) -> String {
  let sent_at = message.get("sentAt").and_then(Value::as_i64).unwrap_or_default();
  let name = message.get("senderName").and_then(Value::as_str).unwrap_or("unknown");
  let sender = match message.get("senderId").and_then(Value::as_i64) {
    Some(id) => format!("{name} ({id})"),
    None => name.to_owned(),
  };
  let text = message.get("text").and_then(Value::as_str).unwrap_or_default();

  format!("{sent_at} {sender}: {text}")
}

/// The chats and contacts a name could mean, each by its number and name, so the caller picks.
fn candidates_text(body: &Value) -> Result<String, String> {
  let candidates = body
    .get("candidates")
    .and_then(Value::as_array)
    .ok_or_else(|| "the provider answered no candidates".to_owned())?;

  if candidates.is_empty() {
    return Ok("no chat or contact is named".to_owned());
  }

  let mut lines = vec!["no chat is read from that name alone; pick one by its number:".to_owned()];

  for candidate in candidates {
    let chat_id = candidate.get("chatId").and_then(Value::as_i64).unwrap_or_default();
    let name = candidate.get("name").and_then(Value::as_str).unwrap_or_default();
    let kind = candidate.get("kind").and_then(Value::as_str).unwrap_or_default();

    lines.push(format!("{chat_id} {name} ({kind})"));
  }

  Ok(lines.join("\n"))
}

/// One request answered: a call of this tool's entry, or the protocol's other kinds.
pub async fn answer(handed: &Value) -> Result<Value, String> {
  if handed.get("protocol").and_then(Value::as_u64) != Some(PROTOCOL) {
    return Err(format!("the call does not read: it speaks no protocol {PROTOCOL}"));
  }

  match handed.get("kind").and_then(Value::as_str) {
    Some("call") => {}
    Some("claim") => return Ok(json!({ "arguments": null })),
    Some("resources_list") => return Ok(json!({ "resources": [] })),
    Some("resources_read") => return Ok(json!({ "error": "this executable serves no resources" })),
    _ => return Err("the call does not read: it names no kind this executable answers".to_owned()),
  }

  let entry = handed.get("entry").and_then(Value::as_str).unwrap_or_default();

  if entry != ENTRY {
    return Ok(refusal(&format!("this executable holds no entry {entry}")));
  }

  let arguments = handed.get("arguments").cloned().unwrap_or_else(|| json!({}));
  let record = handed.get("session").cloned().unwrap_or(Value::Null);
  let session = Session::of(&record);

  Ok(call(&session, arguments).await)
}
