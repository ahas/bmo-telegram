//! The policy file as the provider reads it: an unknown key is refused, placeholders are filled, and each
//! reason becomes its bmo-chat refusal code.

use bmo_telegram::policy::{POLICY, Policy, fill};

#[test]
fn a_key_the_policy_does_not_name_is_refused() {
  let text = include_str!("../policy/telegram.toml").replace("[telegram]", "[telegram]\nalbum = 1");

  assert!(Policy::read(&text).is_err());
}

#[test]
fn a_placeholder_is_filled_and_an_optional_part_leaves_nothing_behind() {
  let kinds = &POLICY.kinds;
  let set = fill(&kinds.sticker_set, &[("set", "Animals")]);

  assert_eq!(
    fill(&kinds.sticker, &[("emoji", " \u{1f600}"), ("set", &set)]),
    "[Sticker \u{1f600} (Animals)]"
  );
  assert_eq!(fill(&kinds.photo, &[("caption", "")]), "[Photo]");
  assert_eq!(fill(&kinds.forwarded, &[("from", "Far")]), "[Forwarded from Far] ");
  assert_eq!(fill("{unknown} stays", &[]), "{unknown} stays");
}

#[test]
fn each_reason_is_a_refusal_by_the_code_that_says_what_is_so() {
  let gone = POLICY.message_gone("message to delete not found");

  assert_eq!(gone.code(), bmo_chat::ErrorCode::Gone);

  let codes = [
    (POLICY.mode_down("human-reader", None), "account-unavailable"),
    (POLICY.person(&POLICY.people.no_node, &[]), "account-unavailable"),
    (POLICY.read_only(), "read-only"),
    (POLICY.not_own_line(), "unchangeable"),
    (POLICY.avatar_edit(), "unchangeable"),
    (POLICY.refused("CHAT_WRITE_FORBIDDEN"), "platform"),
  ];

  for (refusal, code) in codes {
    assert_eq!(serde_json::to_value(refusal.code()).unwrap(), code);
  }
}
