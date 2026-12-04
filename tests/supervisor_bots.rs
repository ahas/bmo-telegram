//! A bot for each supervisor (docs/telegram.md, 「A bot for each supervisor」): the declaration says speakers where
//! a supervisor has a bot of its own; a send naming that supervisor goes through its bot alone, one its bot cannot
//! send and one naming a supervisor with no bot are refused and never go through the service's own bot, and a
//! speaker that names no supervisor is refused.

use std::collections::BTreeMap;

use crate::support;
use bmo_chat::ChatProvider;
use bmo_telegram::echoes::OwnerAct;
use serde_json::json;
use support::speaking::{BotSends, ROOM, post_send, provider_served, provider_served_with_bots, refusal};

fn bots() -> BTreeMap<String, String> {
  BTreeMap::from([("agent-a".to_owned(), "222:own-bot".to_owned())])
}

fn words(speaker: &str) -> serde_json::Value {
  json!({ "roomId": ROOM, "kind": "text", "fields": { "text": "hello" }, "speaker": speaker })
}

#[tokio::test]
async fn speakers_are_declared_only_where_a_supervisor_has_a_bot_of_its_own() {
  let (_, plain) = provider_served(BotSends::new(), Default::default()).await;
  let (_, with_bots) = provider_served_with_bots(BotSends::new(), Default::default(), &bots()).await;

  assert!(!plain.declaration().speakers);
  assert!(with_bots.declaration().speakers);
}

// The bots a run asked to send a message, in order.
fn senders(bot: &BotSends) -> Vec<String> {
  bot
    .asked()
    .into_iter()
    .filter(|asked| asked.method == "sendMessage")
    .map(|asked| asked.bot)
    .collect()
}

#[tokio::test]
async fn a_send_naming_a_supervisor_goes_through_its_own_bot_and_never_through_the_services() {
  let bot = BotSends::new();
  let (base, _) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;

  let (status, _) = post_send(&base, words("agent-a")).await;
  assert_eq!(status, 201);

  // A supervisor with no bot of its own here is refused, for the receiver to send in the account.
  let (status, answer) = post_send(&base, words("agent-b")).await;
  assert_eq!((status, answer["code"].clone()), (403, json!("speaker-not-allowed")), "{answer}");

  assert_eq!(senders(&bot), ["bot222:own-bot".to_owned()]);
}

#[tokio::test]
async fn a_supervisors_bot_turned_down_is_the_answer_and_never_the_services_bot() {
  let bot = BotSends::new();
  bot.answering(|asked| {
    (asked.bot == "bot222:own-bot")
      .then(|| refusal(403, "Forbidden: bot is not a member of the group chat"))
  });
  let (base, _) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;

  let (status, answer) = post_send(&base, words("agent-a")).await;

  assert_ne!(status, 201, "{answer}");
  assert_eq!(senders(&bot), ["bot222:own-bot".to_owned()]);
}

// "An act in the supervisor's own name ... is that bot's alone: its refusal is the answer"
#[tokio::test]
async fn a_supervisors_typing_or_edit_its_bot_turns_down_is_not_done_by_the_services_bot() {
  let bot = BotSends::new();
  bot.answering(|asked| {
    (asked.bot == "bot222:own-bot").then(|| refusal(400, "Bad Request: message can't be edited"))
  });
  let (base, _) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;

  post_send(
    &base,
    json!({ "roomId": ROOM, "kind": "typing", "fields": { "on": true }, "speaker": "agent-a" }),
  )
  .await;
  post_send(
    &base,
    json!({ "roomId": ROOM, "kind": "edit", "fields": { "messageId": 7, "text": "new" }, "speaker": "agent-a" }),
  )
  .await;

  let by_service: Vec<String> = bot
    .asked()
    .into_iter()
    .filter(|asked| asked.bot != "bot222:own-bot")
    .map(|asked| asked.method)
    .filter(|method| method == "sendChatAction" || method == "editMessageText")
    .collect();
  let by_own: Vec<String> = bot
    .asked()
    .into_iter()
    .filter(|asked| asked.bot == "bot222:own-bot")
    .map(|asked| asked.method)
    .collect();

  assert_eq!(by_own, ["sendChatAction", "editMessageText"]);
  assert!(by_service.is_empty(), "{by_service:?}");
}

#[tokio::test]
async fn a_speaker_naming_no_supervisor_is_refused() {
  let bot = BotSends::new();
  let (base, _) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;

  let (status, answer) = post_send(&base, words("account:21")).await;

  assert_eq!(status, 403, "{answer}");
  assert_eq!(answer["code"], "speaker-not-allowed");
  assert!(!bot.methods().contains(&"sendMessage".to_owned()));
}

// An album of ten pictures by address, sent as `speaker` where one is named.
fn album_of_ten(speaker: Option<&str>) -> serde_json::Value {
  let items: Vec<_> = (0..10)
    .map(|at| json!({ "address": format!("https://pictures.example/{at}.jpg") }))
    .collect();
  let mut send = json!({ "roomId": ROOM, "kind": "album", "fields": { "items": items } });

  if let Some(speaker) = speaker {
    send["speaker"] = json!(speaker);
  }

  send
}

/// Every message an album a supervisor's bot sent went out as is noted as that send's, not its first alone, so a
/// person's account reading any of them back knows it as the send's echo; the service's own bot's sends are not
/// noted, since no account hands them over.
#[tokio::test]
async fn every_message_of_an_album_a_supervisors_bot_sent_is_noted_as_its_send_s() {
  let bot = BotSends::new();
  let (base, provider) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;

  assert_eq!(post_send(&base, album_of_ten(Some("agent-a"))).await.0, 201);
  assert_eq!(post_send(&base, album_of_ten(None)).await.0, 201);

  let sends = provider.bot_sends();
  let mut echoed = Vec::new();

  for id in 500..520 {
    echoed.push(sends.echo(OwnerAct::Said, ROOM, id, "").await.is_some());
  }

  assert_eq!(echoed, [vec![true; 10], vec![false; 10]].concat());
}
