//! The service's configuration, read from the environment the deployment's env file supplies
//! (docs/boundary-api.md, 「Configuration」). The values that name no person and no address have defaults, the
//! credentials do not.

use std::path::PathBuf;

/// The loopback port the service listens on, where the environment names none.
const SERVICE_PORT: u16 = 3220;

/// The Bot API's address, where the environment names no other.
const BOT_API: &str = "https://api.telegram.org";

/// The value a variable gives, trimmed; null where it is unset or empty.
pub fn given(name: &str) -> Option<String> {
  std::env::var(name)
    .ok()
    .map(|value| value.trim().to_owned())
    .filter(|value| !value.is_empty())
}

/// The loopback port a variable names, `unset` where it names none; why not where it names no port.
fn port(name: &str, unset: u16) -> Result<u16, String> {
  given(name).map_or(Ok(unset), |value| value.parse().map_err(|_| format!("{name} must be a port number")))
}

/// What the service stands on.
pub struct Config {
  /// The bot account's token; the provider reports itself unconfigured without it and still runs.
  pub bot_token: String,
  /// The Bot API's base address.
  pub api: String,
  /// The loopback port the service listens on, or why `BMO_TELEGRAM_PORT` does not read.
  pub port: Result<u16, String>,
  /// The bearer every route of the service takes.
  pub token: String,
  /// The receiver's base address.
  pub receiver_url: String,
  /// The token the receiver's routes take.
  pub receiver_token: String,
  /// Why `BMO_TELEGRAM_ACCOUNTS_ONLINE` does not read, where it does not.
  pub accounts_online: Result<bool, String>,
  /// The provider's own data folder: the profile pictures, the record of what has been seen, the accounts read.
  pub data: PathBuf,
  /// The folder a picture named by a file path may be read from.
  pub picture_root: Option<PathBuf>,
  /// The sticker set a `sticker` send picks from.
  pub sticker_set: Option<String>,
}

impl Config {
  /// The whole configuration as the environment gives it.
  pub fn from_environment() -> Self {
    Self {
      bot_token: given("BMO_BOT_TOKEN").unwrap_or_default(),
      api: given("BMO_TELEGRAM_API").unwrap_or_else(|| BOT_API.to_owned()),
      port: port("BMO_TELEGRAM_PORT", SERVICE_PORT),
      token: given("BMO_TELEGRAM_TOKEN").unwrap_or_default(),
      receiver_url: given("BMO_TELEGRAM_RECEIVER_URL").unwrap_or_default(),
      receiver_token: given("BMO_TELEGRAM_RECEIVER_TOKEN").unwrap_or_default(),
      accounts_online: crate::people::accounts_online(given("BMO_TELEGRAM_ACCOUNTS_ONLINE").as_deref()),
      data: given("BMO_TELEGRAM_DATA").map(PathBuf::from).unwrap_or_default(),
      picture_root: given("BMO_TELEGRAM_PICTURE_ROOT").map(PathBuf::from),
      sticker_set: given("BMO_TELEGRAM_STICKER_SET"),
    }
  }

  /// The required values the environment does not give, each named by its variable, and a value that does not
  /// read, said why.
  pub fn missing(&self) -> Vec<String> {
    let required = [
      ("BMO_TELEGRAM_TOKEN", !self.token.is_empty()),
      ("BMO_TELEGRAM_RECEIVER_URL", !self.receiver_url.is_empty()),
      ("BMO_TELEGRAM_RECEIVER_TOKEN", !self.receiver_token.is_empty()),
      ("BMO_TELEGRAM_DATA", !self.data.is_empty()),
    ];
    let mut missing = vec![];

    for (name, given) in required {
      if !given {
        missing.push(name.to_owned());
      }
    }

    for fault in [self.port.as_ref().err(), self.accounts_online.as_ref().err()].into_iter().flatten() {
      missing.push(fault.clone());
    }

    missing
  }
}
