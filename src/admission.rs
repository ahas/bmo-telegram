//! Who may call this service beside its own token (docs/boundary-api.md, 「Who may call」): a unit under a key of
//! its own, whose relation the account service answers, and the relations of `relations.toml` declared to it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::Method;
use bmo_app_attach::Account;
use bmo_chain::{Chain, Designed, Verdict, identity_key, read_designed};
use bmo_chat::{Call, Callers};

use crate::attach;
use crate::identity::{self, NAMESPACE};
use crate::relations::AccountService;

/// The unit's own relations, built into the binary.
pub const RELATIONS: &str = include_str!("../relations.toml");

/// The object the provider's routes and `/status` are.
pub const PROVIDER: &str = "telegram/chat:provider";

/// The object `/messages` and `/history` are.
pub const MESSAGES: &str = "telegram/message:all";

// How long one ask of the account service waits, and how long a declaration waits before it asks again.
const ASK_WAIT: Duration = Duration::from_secs(10);
const DECLARE_PAUSE: Duration = Duration::from_secs(5);

/// The relations of the unit's `relations.toml`.
pub fn designed() -> Result<Vec<Designed>, String> {
  read_designed(RELATIONS)
}

/// The relation a call needs: `viewer` for a read, `editor` for anything else.
pub fn relation_of(method: &Method) -> &'static str {
  if matches!(*method, Method::GET | Method::HEAD) { "viewer" } else { "editor" }
}

/// Why a unit's key is not admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denial {
  /// A key the account service does not know, or one that does not hold the relation.
  Forbidden,
  /// The account service did not answer, so nothing is allowed.
  Unchecked,
}

/// The units that call under a key of their own, as the account service answers for them.
pub struct KeyedCallers {
  service: AccountService,
  data_root: Option<PathBuf>,
}

impl KeyedCallers {
  pub fn new(service: AccountService) -> Self {
    Self {
      service,
      data_root: None,
    }
  }

  /// The same asks naming the unit's key under `data_root` beside the token.
  pub fn keyed(mut self, data_root: Option<PathBuf>) -> Self {
    self.data_root = data_root;
    self
  }

  // The account service asked with its token as it stands at this call.
  fn chain(&self) -> Result<Chain, String> {
    Ok(
      Chain::new(&self.service.address, &self.service.token()?, NAMESPACE, ASK_WAIT)
        .with_road(bmo_app_transport::apply),
    )
  }

  /// The provider's attachment stated at the address it serves on `port`, under the unit's key, as soon as the
  /// account service answers. A refusal is not asked again.
  pub async fn attach(&self, data_root: &Path, port: u16) -> Result<(), String> {
    let key = identity_key(data_root, NAMESPACE)?;

    Account::new(&self.service.address, &self.service.token()?, &key)
      .announce_when_answered(&format!("http://127.0.0.1:{port}"), &attach::offer()?, DECLARE_PAUSE)
      .await
      .map_err(|why| why.to_string())
  }

  /// The relations declared under the key the data root holds, as soon as the account service answers; how many,
  /// or why they were not. A refusal is not asked again.
  pub async fn declare(&self, data_root: &Path) -> Result<usize, String> {
    let lines = designed()?;
    let key = identity_key(data_root, NAMESPACE)?;

    self
      .chain()?
      .declare_when_answered(&key, &lines, DECLARE_PAUSE)
      .await
      .map_err(|why| why.to_string())?;

    Ok(lines.len())
  }

  // `POST /callers/check` under the unit's key and, where the account service refuses that, without it.
  async fn verdict(&self, key: &str, relation: &str, object: &str) -> Result<Verdict, String> {
    let own = identity::key(self.data_root.as_deref());
    let keyed = own.is_some();
    let verdict = self.chain()?.keyed(own).check_caller(key, relation, object, None).await;
    // The chain client says a refusal's status in these words and no other way.
    let refused = |why: &String| {
      [401, 403]
        .iter()
        .any(|status| *why == format!("the account service answered {status} to the caller check"))
    };

    match verdict {
      Err(why) if keyed && refused(&why) => {
        identity::ACCOUNT_SERVICE.say();

        self.chain()?.check_caller(key, relation, object, None).await
      }
      other => other,
    }
  }

  /// Whether the unit behind `key` holds `relation` on `object`.
  pub async fn holds(&self, key: &str, relation: &str, object: &str) -> Result<(), Denial> {
    match self.verdict(key, relation, object).await {
      Ok(verdict) if verdict.holds => Ok(()),
      Ok(_) => Err(Denial::Forbidden),
      Err(why) => {
        eprintln!("telegram: a caller's key was not checked: {why}");

        Err(Denial::Unchecked)
      }
    }
  }

  /// Whether the unit behind `key` acts for the person. It is the unit's relation that is asked, never the
  /// person's own on the object of the call.
  pub async fn acts_for(&self, key: &str, person: i64) -> Result<(), Denial> {
    self.holds(key, "act_for", &format!("{NAMESPACE}/user:{person}")).await
  }
}

#[async_trait]
impl Callers for KeyedCallers {
  /// A provider route asks its relation on the provider and, where `Acting-Account` names a person, that the unit
  /// acts for them; a person named by no number is refused.
  async fn admits(&self, key: &str, call: &Call<'_>) -> bool {
    let person = match call.acting.map(|acting| acting.trim().parse::<i64>()) {
      Some(Ok(person)) => Some(person),
      Some(Err(_)) => return false,
      None => None,
    };

    if self.holds(key, relation_of(call.method), PROVIDER).await.is_err() {
      return false;
    }

    match person {
      Some(person) => self.acts_for(key, person).await.is_ok(),
      None => true,
    }
  }
}
