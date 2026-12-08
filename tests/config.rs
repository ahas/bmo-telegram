//! The configuration the deployment's environment file supplies (docs/boundary-api.md, 「Configuration」): the
//! service starts on a configuration whole, and the check names only the required values the environment leaves
//! out — a value that is given is never reported as missing.

use std::path::PathBuf;

use bmo_telegram::config::Config;

/// A configuration with every required value given.
fn whole() -> Config {
  Config {
    bot_token: "a-bot-token".to_owned(),
    api: "https://api.telegram.org".to_owned(),
    port: Ok(3220),
    token: "a-service-token".to_owned(),
    receiver_url: "http://localhost:3210".to_owned(),
    receiver_token: "a-receiver-token".to_owned(),
    accounts_online: Ok(true),
    data: PathBuf::from("/tmp/bmo-telegram-check"),
    picture_root: None,
    sticker_set: Some("a-sticker-set".to_owned()),
  }
}

#[test]
fn a_configuration_whole_is_started_without_complaint() {
  assert!(whole().missing().is_empty());
}

#[test]
fn only_the_required_values_the_environment_leaves_out_are_named() {
  let mut left_out = whole();
  left_out.token = "".to_owned();
  left_out.data = PathBuf::from("");

  assert_eq!(left_out.missing(), ["BMO_TELEGRAM_TOKEN", "BMO_TELEGRAM_DATA"],);
}

#[test]
fn an_online_switch_that_says_neither_true_nor_false_refuses_to_start() {
  let mut unread = whole();
  unread.accounts_online = bmo_telegram::people::accounts_online(Some("yes"));

  assert_eq!(unread.missing(), ["BMO_TELEGRAM_ACCOUNTS_ONLINE must be true or false"]);
  assert_eq!(bmo_telegram::people::accounts_online(None), Ok(true));
  assert_eq!(bmo_telegram::people::accounts_online(Some("false")), Ok(false));
}

#[test]
fn a_port_that_names_no_number_refuses_to_start() {
  let mut unread = whole();
  unread.port = Err("BMO_TELEGRAM_PORT must be a port number".to_owned());

  assert_eq!(unread.missing(), ["BMO_TELEGRAM_PORT must be a port number"]);
}
