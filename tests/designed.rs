//! The relations the unit's design holds (`relations.toml`, docs/boundary-api.md, 「Who may call」): the file
//! reads, every object the unit gives stands in its own namespace, every subject is of a kind a declaration may carry, no
//! line stands twice, and every object a route is judged on is held by a line.

use std::collections::BTreeSet;

use bmo_telegram::admission::{MESSAGES, PROVIDER, designed};

// The relations the account service takes.
const RELATIONS: [&str; 6] = ["owner", "editor", "viewer", "member", "admin", "act_for"];

// What a namespace, a kind or an id is written in: lowercase letters, digits, `-` and `_`.
fn named(part: &str) -> bool {
  !part.is_empty()
    && part
      .bytes()
      .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

// An object `<namespace>/<kind>:<id>`, where the id may be `*`.
fn object_of(text: &str) -> Option<(&str, &str, &str)> {
  let (name, id) = text.split_once(':')?;
  let (namespace, kind) = name.split_once('/')?;

  (named(namespace) && named(kind) && (id == "*" || named(id))).then_some((namespace, kind, id))
}

#[test]
fn every_line_names_an_object_of_the_unit_s_own_and_a_subject_a_declaration_may_carry() {
  let lines = designed().expect("the file reads");

  assert!(!lines.is_empty());

  let mut seen = BTreeSet::new();

  for line in &lines {
    let (namespace, _, id) =
      object_of(&line.object).unwrap_or_else(|| panic!("{} is no object", line.object));

    // Another unit's object is named only where the unit asks for it under its own name.
    assert!(
      namespace == "telegram" || line.subject == "service:telegram",
      "{} stands in another unit's namespace",
      line.object
    );
    assert!(RELATIONS.contains(&line.relation.as_str()), "{} is no relation", line.relation);
    assert!(!line.why.trim().is_empty(), "{} {} has no why", line.subject, line.object);
    assert!(line.why.is_ascii(), "{}'s why is English: {}", line.subject, line.why);

    if id == "*" {
      assert!(
        ["viewer", "editor", "member", "act_for"].contains(&line.relation.as_str()),
        "{} {} {}: a whole kind takes viewer, editor, member and act_for alone",
        line.subject,
        line.relation,
        line.object
      );
    }

    match line.subject.split_once(':') {
      Some(("service", namespace)) => assert!(named(namespace), "{} is no service", line.subject),
      Some(("public", "anyone" | "")) | Some(("user", "*")) | Some(("system", "root")) => {}
      Some((kind, _)) if kind.contains('/') => {
        assert!(object_of(&line.subject).is_some(), "{}", line.subject)
      }
      _ => panic!("{} is no subject a declaration may carry", line.subject),
    }

    assert!(
      seen.insert((line.subject.clone(), line.relation.clone(), line.object.clone())),
      "{} {} {} stands twice",
      line.subject,
      line.relation,
      line.object
    );
  }

  for object in [PROVIDER, MESSAGES] {
    assert!(lines.iter().any(|line| line.object == object), "no line gives {object}");
  }
}
