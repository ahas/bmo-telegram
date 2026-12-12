//! A bot for each supervisor, read from agency's registration of its accounts on chat services
//! (docs/telegram.md, 「A bot for each supervisor」; docs/boundary-api.md, 「Calls made on agency」): the account
//! a supervisor holds on this service gives its bot, an account naming the service's own bot or standing in no
//! secret that holds a token gives none and says why, and an agency that does not answer gives no supervisor a bot.

use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::Json;
use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde_json::{Value, json};

use bmo_telegram::agency::Agency;
use bmo_telegram::relations::{SUPERVISOR_OWNER, Tuple, Unnamed, supervisor_object};

use crate::support::relations::{KeptRelations, Silent, Waking};
use crate::support::serve;

/// The service's own bot: its token, and the number a registration holds for it.
const OWN_TOKEN: &str = "111:the-own-bot";
const OWN_NUMBER: &str = "111";

/// The token agency's routes take here, held in the file the road names.
const AGENCY_TOKEN: &str = "agency-fixture-token";

/// The folder the secret store and agency's token file stand in, empty but for what a test lays.
fn store() -> tempfile::TempDir {
  let dir = tempfile::tempdir().expect("a folder for the store");

  std::fs::create_dir_all(dir.path().join("env")).expect("the secret store is made");
  std::fs::write(dir.path().join("agency.token"), format!("{AGENCY_TOKEN}\n")).expect("the token is laid");

  dir
}

// A saved secret laid in the store, with what it holds.
fn secret(store: &Path, name: &str, held: &str) {
  std::fs::write(store.join("env").join(name), held).expect("the secret is laid");
}

/// agency stood in: it answers `GET /supervisors` with these supervisors, under the token the road's file holds.
async fn agency_at(store: &Path, supervisors: Vec<Value>) -> Agency {
  let answers = json!({ "items": supervisors });

  let router = Router::new().route(
    "/supervisors",
    axum::routing::get(move |headers: HeaderMap| {
      let answers = answers.clone();

      async move {
        let given = headers
          .get(axum::http::header::AUTHORIZATION)
          .and_then(|value| value.to_str().ok())
          .unwrap_or_default();

        if given != format!("Bearer {AGENCY_TOKEN}") {
          return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "the token is not ours" })))
            .into_response();
        }

        Json(answers).into_response()
      }
    }),
  );

  Agency {
    url: format!("http://127.0.0.1:{}", serve(router).await),
    token_file: store.join("agency.token"),
    secrets: store.join("env"),
    store_pauses: vec![],
    data_root: None,
  }
}

/// Agency is asked under the unit's key first and, where it refuses the key, once more under its token.
#[tokio::test]
async fn agency_is_asked_under_the_unit_s_key_first() {
  let store = store();
  let root = store.path().join("data");

  std::fs::create_dir_all(root.join("env/identity")).unwrap();
  std::fs::write(root.join("env/identity/telegram.token"), "unit-key\n").unwrap();

  let key = "Bearer unit-key".to_owned();
  let token = format!("Bearer {AGENCY_TOKEN}");

  for (status, expected) in [
    (StatusCode::OK, vec![key.clone()]),
    (StatusCode::UNAUTHORIZED, vec![key.clone(), token.clone()]),
    (StatusCode::FORBIDDEN, vec![key.clone(), token.clone()]),
    (StatusCode::INTERNAL_SERVER_ERROR, vec![key.clone()]),
  ] {
    let heard = Arc::new(Mutex::new(Vec::<String>::new()));
    let kept = heard.clone();
    let router = Router::new().route(
      "/supervisors",
      axum::routing::get(move |headers: HeaderMap| {
        let kept = kept.clone();

        async move {
          let given = headers
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_owned();
          let answered = if given == "Bearer unit-key" { status } else { StatusCode::OK };

          kept.lock().unwrap().push(given);
          (answered, Json(json!({ "items": [] })))
        }
      }),
    );
    let agency = Agency {
      url: format!("http://127.0.0.1:{}", serve(router).await),
      token_file: store.path().join("agency.token"),
      secrets: store.path().join("env"),
      store_pauses: vec![],
      data_root: Some(root.clone()),
    };

    agency.supervisor_bots(OWN_TOKEN, &Unnamed).await;

    assert_eq!(*heard.lock().unwrap(), expected, "{status}");
  }
}

/// A road to an agency that is not there at all.
fn agency_nowhere(store: &Path) -> Agency {
  Agency {
    url: "http://127.0.0.1:1".to_owned(),
    token_file: store.join("agency.token"),
    secrets: store.join("env"),
    store_pauses: vec![],
    data_root: None,
  }
}

// A supervisor's row, with the accounts it holds.
fn supervisor(name: &str, accounts: Vec<Value>) -> Value {
  json!({ "name": name, "accounts": accounts })
}

// A supervisor's row that an account owns, with the accounts it holds.
fn owned_supervisor(name: &str, owner: i64, accounts: Vec<Value>) -> Value {
  json!({ "name": name, "ownerAccount": owner, "accounts": accounts })
}

// A saved secret laid in a person's own space of the store, with what it holds.
fn own_secret(store: &Path, account: i64, name: &str, held: &str) {
  let space = store.join("env").join("users").join(account.to_string());

  std::fs::create_dir_all(&space).expect("the person's space is made");
  std::fs::write(space.join(name), held).expect("the secret is laid");
}

// The account a supervisor holds on a service, numbered and named by its secret.
fn account(service: &str, number: &str, secret: &str) -> Value {
  json!({ "service": service, "number": number, "secret": secret })
}

#[tokio::test]
async fn a_supervisors_account_on_this_service_gives_it_a_bot_of_its_own() {
  let store = store();
  secret(store.path(), "agent-a-bot", "222:agent-a\n");

  let agency = agency_at(
    store.path(),
    vec![
      supervisor(
        "agent-a",
        vec![account("telegram", "222", "agent-a-bot"), account("discord", "9", "other")],
      ),
      supervisor("agent-b", vec![account("discord", "9", "other")]),
      supervisor("agent-c", vec![]),
    ],
  )
  .await;
  let (bots, left_out) = agency.supervisor_bots(OWN_TOKEN, &Unnamed).await;

  assert_eq!(bots.len(), 1, "only the account on this service gives a bot: {bots:?}");
  assert_eq!(
    bots["agent-a"], "222:agent-a",
    "the token is the secret's, the blank at its ends left out"
  );
  assert!(left_out.is_empty(), "{left_out:?}");
}

#[tokio::test]
async fn an_account_naming_the_services_own_bot_gives_it_nothing_to_read() {
  let store = store();
  secret(store.path(), "own", &format!("{OWN_TOKEN}\n"));

  let agency = agency_at(
    store.path(),
    vec![
      supervisor("the-default", vec![account("telegram", OWN_NUMBER, "own")]),
      supervisor("the-same-again", vec![account("telegram", "999", "own")]),
    ],
  )
  .await;
  let (bots, left_out) = agency.supervisor_bots(OWN_TOKEN, &Unnamed).await;

  assert!(bots.is_empty(), "{bots:?}");
  assert_eq!(left_out.len(), 2, "{left_out:?}");
  assert!(left_out.iter().all(|why| why.contains("the service's own bot")), "{left_out:?}");
}

#[tokio::test]
async fn a_registration_no_secret_holds_a_token_for_is_left_out_saying_why() {
  let store = store();
  secret(store.path(), "junk", "not a token\n");
  secret(store.path(), "outside", "444:past-the-store\n");

  let agency = agency_at(
    store.path(),
    vec![
      supervisor("agent-gone", vec![account("telegram", "333", "no-such-secret")]),
      supervisor("agent-junk", vec![account("telegram", "444", "junk")]),
      supervisor("agent-past", vec![account("telegram", "444", "../outside")]),
      supervisor("agent-blank", vec![account("telegram", "", "junk")]),
    ],
  )
  .await;
  let (bots, left_out) = agency.supervisor_bots(OWN_TOKEN, &Unnamed).await;

  assert!(bots.is_empty(), "{bots:?}");
  assert_eq!(left_out.len(), 4, "one reason each: {left_out:?}");
}

#[tokio::test]
async fn an_agency_that_gives_no_answer_leaves_every_supervisor_without_a_bot() {
  let store = store();

  let (bots, left_out) = agency_nowhere(store.path()).supervisor_bots(OWN_TOKEN, &Unnamed).await;

  assert!(bots.is_empty());
  assert_eq!(left_out.len(), 1, "{left_out:?}");
  assert!(left_out[0].starts_with("the supervisors' bots were not read"), "{left_out:?}");
}

#[tokio::test]
async fn a_call_agency_refuses_is_said_with_what_it_answered() {
  let store = store();
  secret(store.path(), "junk", "555:a-bot\n");
  // The road names another token than agency's stand-in was laid with, so the call is refused.
  std::fs::write(store.path().join("other.token"), "not-the-deployments-token\n")
    .expect("the token is laid");
  let refused = Agency {
    token_file: store.path().join("other.token"),
    ..agency_at(store.path(), vec![supervisor("agent-a", vec![account("telegram", "222", "junk")])]).await
  };

  let (bots, left_out) = refused.supervisor_bots(OWN_TOKEN, &Unnamed).await;

  assert!(bots.is_empty(), "{bots:?}");
  assert!(left_out[0].contains("401"), "{left_out:?}");
  assert!(left_out[0].contains("the token is not ours"), "{left_out:?}");

  // A token file that does not read is said before agency is asked anything.
  let unread = Agency {
    token_file: store.path().join("nowhere.token"),
    ..agency_nowhere(store.path())
  };
  let (_, left_out) = unread.supervisor_bots(OWN_TOKEN, &Unnamed).await;

  assert!(left_out[0].contains("agency's token does not read"), "{left_out:?}");
}

/// A member's bot token is kept in the member's own space, which the registration names as
/// `users/<account>/<name>`: it is read there for a supervisor the relation store writes that account as the owner
/// of, and never for one it does not, whatever agency's registration says; a store that does not answer reads
/// none.
#[tokio::test]
async fn a_members_bot_is_read_from_the_members_own_space() {
  let store = store();
  own_secret(store.path(), 7, "bot.agent-m.telegram", "333:agent-m\n");
  own_secret(store.path(), 8, "bot.agent-x.telegram", "334:agent-x\n");

  let agency = agency_at(
    store.path(),
    vec![
      owned_supervisor("agent-m", 7, vec![account("telegram", "333", "users/7/bot.agent-m.telegram")]),
      owned_supervisor("agent-thief", 7, vec![account("telegram", "334", "users/8/bot.agent-x.telegram")]),
      supervisor("agent-ownerless", vec![account("telegram", "334", "users/8/bot.agent-x.telegram")]),
    ],
  )
  .await;
  let relations = KeptRelations::holding([
    Tuple::of(7, SUPERVISOR_OWNER, &supervisor_object("agent-m")),
    Tuple::of(7, SUPERVISOR_OWNER, &supervisor_object("agent-thief")),
  ]);
  let (bots, left_out) = agency.supervisor_bots(OWN_TOKEN, &relations).await;

  assert_eq!(bots.len(), 1, "{bots:?}");
  assert_eq!(bots["agent-m"], "333:agent-m");
  assert_eq!(left_out.len(), 2, "{left_out:?}");
  assert!(left_out.iter().all(|why| why.contains("does not own the supervisor")), "{left_out:?}");

  let (bots, left_out) = agency.supervisor_bots(OWN_TOKEN, &Silent).await;

  assert!(bots.is_empty(), "{bots:?}");
  assert!(
    left_out.iter().all(|why| why.contains("who owns the supervisor is unknown")),
    "{left_out:?}"
  );
}

/// The service may start before the relation store answers: a supervisor's owner is asked again after each pause,
/// and the pauses are spent once across the whole read, so a store that stays silent leaves the rest out at once;
/// a store the deployment does not name is not waited for at all.
#[tokio::test]
async fn a_store_that_answers_late_is_asked_again_within_the_pauses() {
  use std::sync::atomic::Ordering;
  use std::time::Duration;

  let store = store();
  own_secret(store.path(), 7, "bot.agent-m.telegram", "333:agent-m\n");
  own_secret(store.path(), 7, "bot.agent-n.telegram", "335:agent-n\n");

  let rows = vec![
    supervisor("agent-m", vec![account("telegram", "333", "users/7/bot.agent-m.telegram")]),
    supervisor("agent-n", vec![account("telegram", "335", "users/7/bot.agent-n.telegram")]),
  ];
  let owned = [
    Tuple::of(7, SUPERVISOR_OWNER, &supervisor_object("agent-m")),
    Tuple::of(7, SUPERVISOR_OWNER, &supervisor_object("agent-n")),
  ];
  let agency = Agency {
    store_pauses: vec![Duration::ZERO; 2],
    ..agency_at(store.path(), rows).await
  };

  let late = Waking::after(2, owned.clone());
  let (bots, left_out) = agency.supervisor_bots(OWN_TOKEN, &late).await;

  assert_eq!(bots.len(), 2, "{left_out:?}");
  assert_eq!(late.asked.load(Ordering::SeqCst), 4);

  let gone = Waking::after(usize::MAX, owned);
  let (bots, left_out) = agency.supervisor_bots(OWN_TOKEN, &gone).await;

  assert!(bots.is_empty(), "{bots:?}");
  assert_eq!(left_out.len(), 2, "{left_out:?}");
  assert_eq!(
    gone.asked.load(Ordering::SeqCst),
    4,
    "two pauses spent once, then each supervisor asked once"
  );

  let unnamed = Waking::unnamed();
  let (bots, _) = agency.supervisor_bots(OWN_TOKEN, &unnamed).await;

  assert!(bots.is_empty(), "{bots:?}");
  assert_eq!(unnamed.asked.load(Ordering::SeqCst), 2, "a store nobody named is not waited for");
}

/// Only a plain name and `users/<account>/<plain name>` name a place in the store; every other shape is refused
/// before anything is read.
#[test]
fn a_secret_address_names_the_platforms_space_or_its_owners_alone() {
  use bmo_telegram::agency::secret_path;
  use std::path::PathBuf;

  use bmo_telegram::agency::SecretSpace;

  assert_eq!(secret_path(" plain "), Ok((PathBuf::from("plain"), SecretSpace::Platform)));
  assert_eq!(
    secret_path("users/7/bot.a.telegram"),
    Ok((PathBuf::from("users/7/bot.a.telegram"), SecretSpace::Person(7)))
  );

  for refused in [
    "",
    "..",
    "../outside",
    "users/7/..",
    "users/7/a/b",
    "users/x7/a",
    "users/-7/a",
    "users//a",
    "units/3/a",
    "/users/7/a",
    "users\\7\\a",
  ] {
    assert!(secret_path(refused).is_err(), "{refused:?} is refused");
  }
}
