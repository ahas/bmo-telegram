//! The road to agency, which holds each supervisor's own bot among that supervisor's accounts on chat services
//! (docs/telegram.md, 「A bot for each supervisor」; docs/boundary-api.md, 「Calls made on agency」), and the
//! saved secrets those registrations name.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use crate::config::given;
use crate::identity::{self, AGENCY};
use crate::relations::{Relations, SUPERVISOR_OWNER, Tuple, supervisor_object};
use crate::wire::Wire;

/// How long agency is waited on for the one read the service starts with; past it no supervisor has a bot of its
/// own for this start, which the service says rather than go on waiting for a unit that does not answer.
const READ_CEILING: Duration = Duration::from_secs(10);

/// The pauses before the relation store is asked again whether a person owns a supervisor, while it does not
/// answer: the service may start before the account service does. They are spent once across the whole read, so a
/// store that stays silent holds the start back a minute at most, then leaves those supervisors without a bot.
pub const STORE_PAUSES: [Duration; 6] = [
  Duration::from_secs(1),
  Duration::from_secs(2),
  Duration::from_secs(4),
  Duration::from_secs(8),
  Duration::from_secs(16),
  Duration::from_secs(32),
];

/// A bot's number, the part of its token before the colon, which is what a registration holds as its `number`;
/// none where the token names none.
fn number_of(token: &str) -> Option<&str> {
  token
    .split_once(':')
    .map(|(number, _)| number.trim())
    .filter(|number| !number.is_empty())
}

/// A bot token as a saved secret holds it: a number, `:`, then the token's letters, the blank at its ends left
/// out; none where the secret holds anything else.
fn bot_token(held: &str) -> Option<String> {
  let held = held.trim();

  held
    .split_once(':')
    .filter(|(number, letters)| {
      !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()) && !letters.trim().is_empty()
    })
    .map(|_| held.to_owned())
}

// One field as agency answers it, trimmed; none where it is absent, no text, or blank.
fn text<'a>(value: &'a Value, field: &str) -> Option<&'a str> {
  value.get(field).and_then(Value::as_str).map(str::trim).filter(|held| !held.is_empty())
}

// The account a supervisor holds on this provider's service, where it holds one.
fn account_of(supervisor: &Value) -> Option<Value> {
  supervisor
    .get("accounts")?
    .as_array()?
    .iter()
    .find(|account| text(account, "service") == Some(crate::VIA))
    .cloned()
}

// A plain secret name: one that stands for one file of a folder, none that reaches past the folder or names the
// folder itself.
fn plain_name(named: &str) -> Option<&str> {
  (!named.is_empty() && named != "." && named != ".." && !named.contains(['/', '\\'])).then_some(named)
}

/// Where a registration's secret stands within the store, as a path under its folder: a plain name stands in the
/// platform's space, the folder itself, and `users/<account>/<name>` in that person's own space, beside that
/// account. Why not where the secret names any other place. Whether the account may hand its space's secret to
/// the supervisor is the relation store's to say (`SecretSpace::Person`).
pub fn secret_path(secret: &str) -> Result<(PathBuf, SecretSpace), String> {
  let named = secret.trim();

  if let Some(name) = plain_name(named) {
    return Ok((PathBuf::from(name), SecretSpace::Platform));
  }

  let parts: Vec<&str> = named.split('/').collect();
  let ["users", account, name] = parts.as_slice() else {
    return Err(format!("{named} is not the name of a saved secret"));
  };
  let (Some(account), Some(name)) = (
    account
      .parse::<i64>()
      .ok()
      .filter(|_| account.bytes().all(|byte| byte.is_ascii_digit())),
    plain_name(name),
  ) else {
    return Err(format!("{named} is not the name of a saved secret"));
  };

  Ok((["users", &account.to_string(), name].iter().collect(), SecretSpace::Person(account)))
}

/// Whose space a registration's secret stands in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretSpace {
  /// The platform's, which the deployment's own registration reads.
  Platform,
  /// That person's own, read for a supervisor only where the relation store writes the person as its owner.
  Person(i64),
}

// Why a registration naming the service's own bot gives that supervisor nothing: the bot is the default
// answerer's and answers as itself, never as another supervisor's own.
fn holds_own_bot(name: &str) -> String {
  format!("the supervisor {name} holds the service's own bot, which answers as itself.")
}

/// agency's control routes, and the deployment's saved-secret folder their registrations name secrets in.
#[derive(Clone, Debug)]
pub struct Agency {
  /// agency's base address.
  pub url: String,
  /// The file holding the token agency's control routes take.
  pub token_file: PathBuf,
  /// The folder a secret of a name stands in as one file of that name.
  pub secrets: PathBuf,
  /// The pauses before the relation store is asked again while it does not answer, `STORE_PAUSES` from the
  /// environment.
  pub store_pauses: Vec<Duration>,
  /// The data root whose unit key agency is asked under first; none where no key is read.
  pub data_root: Option<PathBuf>,
}

impl Agency {
  /// The road as the environment gives it; none where a variable it stands on is unset, which asks agency nothing
  /// and leaves every supervisor without a bot of its own (docs/boundary-api.md, 「Configuration」).
  pub fn from_environment() -> Option<Self> {
    let named = ["BMO_TELEGRAM_AGENCY_URL", "BMO_TELEGRAM_AGENCY_TOKEN_FILE", "BMO_TELEGRAM_SECRETS"];
    let values: Vec<String> = named.iter().filter_map(|name| given(name)).collect();

    (values.len() == named.len()).then(|| Self {
      url: values[0].clone(),
      token_file: PathBuf::from(&values[1]),
      secrets: PathBuf::from(&values[2]),
      store_pauses: STORE_PAUSES.to_vec(),
      data_root: bmo_chain::data_root(),
    })
  }

  /// Each supervisor's own bot token, by the supervisor's name, as agency registers it, beside the reason each
  /// registration that was read is left out. `own_token` is the service's own bot's token: a registration naming
  /// that bot names the default answerer's account, never a supervisor's bot of its own. `relations` says whose
  /// space a supervisor's secret may be read from.
  pub async fn supervisor_bots(
    &self,
    own_token: &str,
    relations: &dyn Relations,
  ) -> (BTreeMap<String, String>, Vec<String>) {
    let mut left_out = vec![];
    let supervisors = match self.read().await {
      Ok(supervisors) => supervisors,
      Err(why) => {
        left_out.push(format!("the supervisors' bots were not read: {why}"));

        return (Default::default(), left_out);
      }
    };
    let own_number = number_of(own_token);
    let mut bots = BTreeMap::new();
    let mut pauses = self.store_pauses.iter().copied().filter(|_| relations.configured());

    for supervisor in supervisors {
      let Some(name) = text(&supervisor, "name") else { continue };
      let Some(account) = account_of(&supervisor) else { continue };
      let (Some(number), Some(secret)) = (text(&account, "number"), text(&account, "secret")) else {
        left_out.push(format!("the supervisor {name} holds no Telegram account agency words whole."));

        continue;
      };

      // The service's own bot is known by its number before its secret is opened, and again by what the secret
      // holds, where a registration numbers it wrong.
      if Some(number) == own_number {
        left_out.push(holds_own_bot(name));

        continue;
      }

      let token = match self.token_of(name, secret, relations, &mut pauses).await {
        Ok(token) => token,
        Err(why) => {
          left_out.push(format!("the supervisor {name}'s bot token was not read: {why}"));

          continue;
        }
      };

      if token == own_token {
        left_out.push(holds_own_bot(name));

        continue;
      }

      bots.insert(name.to_owned(), token);
    }

    (bots, left_out)
  }

  // Every supervisor, as agency answers them; the reason none came.
  async fn read(&self) -> Result<Vec<Value>, String> {
    let token = std::fs::read_to_string(&self.token_file)
      .map_err(|why| format!("agency's token does not read: {why}"))?;
    let wire =
      Wire::new(&self.url, token.trim()).under_key(identity::key(self.data_root.as_deref()), &AGENCY);

    let answered = tokio::time::timeout(READ_CEILING, wire.get("/supervisors"))
      .await
      .map_err(|_| format!("{} did not answer within {} seconds", self.url, READ_CEILING.as_secs()))?
      .map_err(|why| why.to_string())?;

    if !answered.ok() {
      return Err(format!("{} answered {}: {}", self.url, answered.status, answered.reason()));
    }

    Ok(answered.body.get("items").and_then(Value::as_array).cloned().unwrap_or_default())
  }

  // A supervisor's bot token, read off the saved secret its registration names: in a person's own space only where
  // the relation store says that person owns the supervisor `name`, asked again after each of `pauses` left while
  // it does not answer.
  async fn token_of(
    &self,
    name: &str,
    secret: &str,
    relations: &dyn Relations,
    pauses: &mut impl Iterator<Item = Duration>,
  ) -> Result<String, String> {
    let (path, space) = secret_path(secret)?;

    if let SecretSpace::Person(account) = space {
      let tuple = Tuple::of(account, SUPERVISOR_OWNER, &supervisor_object(name));
      let owns = loop {
        match relations.check(&tuple).await {
          Ok(owns) => break owns,
          Err(why) => match pauses.next() {
            Some(pause) => tokio::time::sleep(pause).await,
            None => return Err(format!("who owns the supervisor is unknown: {why}")),
          },
        }
      };

      if !owns {
        return Err(format!(
          "{} stands in the space of an account that does not own the supervisor",
          secret.trim()
        ));
      }
    }

    let held = std::fs::read_to_string(self.secrets.join(path))
      .map_err(|why| format!("the secret {secret} does not read: {why}"))?;

    bot_token(&held).ok_or_else(|| format!("the secret {secret} holds no bot token"))
  }
}
