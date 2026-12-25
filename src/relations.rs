//! Who reaches what, as the account service's relation store answers it (docs/boundary-api.md, 「Calls made on
//! the account service」). The provider keeps no permission rule of its own and treats no account apart: it writes
//! each account that read a room as an owner of the room, and asks whether a person holds a relation on an object;
//! how an organisation's units and the platform reach an object is the store's rule alone. A store that is not named
//! or does not answer refuses whatever asked it.

use std::path::PathBuf;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::config::given;
use crate::identity::{self, ACCOUNT_SERVICE};
use crate::wire::Wire;

/// The relation an account that read a room is written with on the room.
pub const OWNER: &str = "owner";

/// The relation asked of a room before its words are read for a person.
pub const VIEWER: &str = "viewer";

/// The relation asked of a supervisor before a secret of a person's own space is read for its bot.
pub const SUPERVISOR_OWNER: &str = "owner";

/// The object a room this provider numbers stands as: its number.
pub fn room_object(room: i64) -> String {
  format!("telegram/room:{room}")
}

/// The object a supervisor agency registers stands as, whose owners agency writes.
pub fn supervisor_object(name: &str) -> String {
  format!("agency/supervisor:{name}")
}

/// A person as a relation's subject.
pub fn user_subject(account: i64) -> String {
  format!("user:{account}")
}

/// One relation: a subject holding a relation on an object.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tuple {
  pub subject: String,
  pub relation: String,
  pub object: String,
}

impl Tuple {
  /// `account` holding `relation` on `object`.
  pub fn of(account: i64, relation: &str, object: &str) -> Self {
    Self {
      subject: user_subject(account),
      relation: relation.to_owned(),
      object: object.to_owned(),
    }
  }

  /// The relation as the account service's routes take it.
  pub fn body(&self) -> Value {
    json!({ "subject": self.subject, "relation": self.relation, "object": self.object })
  }
}

/// The relation store as the provider asks it. Every answer it cannot give is an error naming why, which the
/// caller takes as a refusal.
#[async_trait]
pub trait Relations: Send + Sync {
  /// Whether the relation holds.
  async fn check(&self, tuple: &Tuple) -> Result<bool, String>;
  /// The relation written; one already standing changes nothing.
  async fn write(&self, tuple: &Tuple) -> Result<(), String>;
  /// Whether a store is named at all: one that is not never answers, so nothing waits on it or writes to it.
  fn configured(&self) -> bool {
    true
  }
}

/// Why a relation is not answered where no account service is named.
pub const UNNAMED: &str =
  "the account service is not configured (WEB_ADDRESS, and WEB_TOKEN or WEB_TOKEN_FILE)";

/// A deployment naming no account service: nothing can be asked, so every act that needs an answer is refused.
pub struct Unnamed;

#[async_trait]
impl Relations for Unnamed {
  async fn check(&self, _tuple: &Tuple) -> Result<bool, String> {
    Err(UNNAMED.to_owned())
  }

  async fn write(&self, _tuple: &Tuple) -> Result<(), String> {
    Err(UNNAMED.to_owned())
  }

  fn configured(&self) -> bool {
    false
  }
}

/// The account service as the environment names it: its address, and its token given whole or in a file read
/// at each call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountService {
  pub address: String,
  pub token: Option<String>,
  pub token_file: Option<PathBuf>,
}

impl AccountService {
  /// The account service `WEB_ADDRESS` names with `WEB_TOKEN` or `WEB_TOKEN_FILE`; none where either is missing.
  pub fn from_environment() -> Option<Self> {
    let token = given("WEB_TOKEN");
    let token_file = given("WEB_TOKEN_FILE").map(PathBuf::from);

    if token.is_none() && token_file.is_none() {
      return None;
    }

    Some(Self {
      address: given("WEB_ADDRESS")?.trim_end_matches('/').to_owned(),
      token,
      token_file,
    })
  }

  /// The bearer: the one given whole, else the file's content.
  pub fn token(&self) -> Result<String, String> {
    if let Some(token) = &self.token {
      return Ok(token.clone());
    }

    let file = self.token_file.as_ref().ok_or_else(|| UNNAMED.to_owned())?;

    std::fs::read_to_string(file)
      .map(|held| held.trim().to_owned())
      .map_err(|why| format!("the account service's token does not read: {why}"))
  }
}

/// The relations the environment names: the account service's where it names one, else none answered.
pub fn from_environment() -> std::sync::Arc<dyn Relations> {
  match AccountService::from_environment() {
    Some(service) => std::sync::Arc::new(ServiceRelations::new(service).keyed(bmo_chain::data_root())),
    None => std::sync::Arc::new(Unnamed),
  }
}

/// The account service's relation routes, under its token, naming the unit's key beside it where one is held.
pub struct ServiceRelations {
  service: AccountService,
  data_root: Option<PathBuf>,
}

impl ServiceRelations {
  pub fn new(service: AccountService) -> Self {
    Self {
      service,
      data_root: None,
    }
  }

  /// The same, naming the unit's key the data root holds.
  #[must_use]
  pub fn keyed(mut self, data_root: Option<PathBuf>) -> Self {
    self.data_root = data_root;
    self
  }

  fn wire(&self) -> Result<Wire, String> {
    let wire = Wire::new(self.service.address.clone(), self.service.token()?);

    Ok(wire.naming_caller(identity::key(self.data_root.as_deref()), &ACCOUNT_SERVICE))
  }
}

#[async_trait]
impl Relations for ServiceRelations {
  async fn check(&self, tuple: &Tuple) -> Result<bool, String> {
    let answered = self.wire()?.post("/relations/check", &tuple.body()).await?;

    if !answered.ok() {
      return Err(format!("the account service's relation check failed: {}", answered.reason()));
    }

    answered
      .body
      .get("allowed")
      .and_then(Value::as_bool)
      .ok_or_else(|| "the account service's relation check answered no `allowed`".to_owned())
  }

  async fn write(&self, tuple: &Tuple) -> Result<(), String> {
    let answered = self.wire()?.put("/relations", &tuple.body()).await?;

    if answered.ok() {
      Ok(())
    } else {
      Err(format!("the account service did not write the relation: {}", answered.reason()))
    }
  }
}
