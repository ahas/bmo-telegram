//! A bot for each supervisor (docs/telegram.md, 「A bot for each supervisor」): the declaration says speakers where
//! a supervisor has a bot of its own; a send naming that supervisor goes through its bot alone, one its bot cannot
//! send and one naming a supervisor with no bot are refused and never go through the service's own bot, and a
//! speaker that names no supervisor is refused.

use std::collections::BTreeMap;

use crate::support;
use bmo_chat::{ChatMembersResult, ChatProvider};
use bmo_telegram::echoes::OwnerAct;
use bmo_telegram::provider::TelegramProvider;
use serde_json::json;
use support::TOKEN;
use support::speaking::{
  BOT, BotSends, ROOM, post_send, provider_served, provider_served_with_bots, refusal,
};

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

  assert_eq!(answer["code"], "read-only", "{status} {answer}");
  assert_eq!(senders(&bot), ["bot222:own-bot".to_owned()]);
}

fn photo() -> serde_json::Value {
  json!({ "roomId": ROOM, "kind": "photo", "fields": { "imageUrl": "https://pictures.example/1.jpg" },
    "speaker": "agent-a" })
}

fn album() -> serde_json::Value {
  let mut send = album_of_ten(Some("agent-a"));

  send["fields"]["items"].as_array_mut().unwrap().truncate(2);
  send
}

/// A send the account itself may not make in the room is `read-only`, in Telegram's words, after one call.
#[tokio::test]
async fn a_send_the_account_may_not_make_in_the_room_is_read_only_after_one_call() {
  let bot = BotSends::new();
  let (base, _) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;

  for (code, description) in [
    (403, "Forbidden: bot was kicked from the supergroup chat"),
    (400, "Bad Request: not enough rights to send text messages to the chat"),
    (400, "Bad Request: need administrator rights in the channel chat"),
  ] {
    for send in [words("agent-a"), photo(), album()] {
      bot.answering(move |_| Some(refusal(code, description)));

      let (_, answer) = post_send(&base, send).await;

      assert_eq!(answer["code"], "read-only", "{answer}");
      assert!(answer.to_string().contains(description), "{answer}");
      assert_eq!(bot.methods().len(), 1, "{:?}", bot.methods());
    }
  }
}

#[tokio::test]
async fn a_refusal_of_one_message_or_one_kind_is_not_read_as_the_account_s() {
  let bot = BotSends::new();
  let (base, _) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;
  let typing = json!({ "roomId": ROOM, "kind": "typing", "fields": { "on": true }, "speaker": "agent-a" });

  for (code, description, send, refused_as) in [
    (400, "Bad Request: can't parse entities", words("agent-a"), "platform"),
    (
      400,
      "Bad Request: not enough rights to send photos to the chat",
      photo(),
      "no-picture-sent",
    ),
    (403, "Forbidden: bot was kicked from the supergroup chat", typing, "platform"),
  ] {
    bot.answering(move |_| Some(refusal(code, description)));

    let (_, answer) = post_send(&base, send).await;

    assert_eq!(answer["code"], refused_as, "{description}: {answer}");
  }
}

// The numbers the provider lists as the room's members, or why the listing failed.
async fn listed(provider: &TelegramProvider) -> Result<Vec<i64>, String> {
  match provider.members(ROOM).await.map_err(|why| why.to_string())? {
    ChatMembersResult::Listed(members) => {
      Ok(members.into_iter().filter_map(|member| member.person).collect())
    }
    ChatMembersResult::Unheld { reason } => Err(reason),
    ChatMembersResult::Refused(why) => Err(format!("{why:?}")),
  }
}

/// Each bot's place in a group is its own answer: one that never spoke is listed, one put out is not, even where
/// another list still names it, and a bot's answer missing fails the listing rather than leaving the bot out.
#[tokio::test]
async fn the_members_of_a_group_hold_each_bot_as_telegram_answers_that_bot() {
  let bot = BotSends::new();
  let (_, provider) = provider_served_with_bots(bot.clone(), Default::default(), &bots()).await;
  let out = json!({ "ok": true, "result": { "status": "kicked" } });

  assert_eq!(listed(&provider).await, Ok(vec![222, BOT]));

  bot.answering(|asked| {
    (asked.method == "getChatAdministrators")
      .then(|| json!({ "ok": true, "result": [{ "status": "administrator", "user": { "id": 222 } }] }))
  });
  bot.membership("222:own-bot", out.clone());
  assert_eq!(listed(&provider).await, Ok(vec![BOT]));

  bot.answering(|_| None);
  bot.membership("222:own-bot", refusal(500, "Internal Server Error"));
  assert!(listed(&provider).await.unwrap_err().contains("did not say"));

  bot.membership("222:own-bot", refusal(401, "Unauthorized"));
  assert_eq!(listed(&provider).await, Ok(vec![BOT]));

  bot.membership(TOKEN, refusal(403, "Forbidden: bot was kicked from the supergroup chat"));
  assert!(listed(&provider).await.unwrap_err().contains("neither the bot"));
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
