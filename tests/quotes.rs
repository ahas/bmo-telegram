//! A text that answers a message and quotes a passage of it, in the bot account's voice (docs/telegram.md,
//! 「Quotes」): the first part carries the passage as the reply's quote, and where Telegram turns the quote down
//! the words go again as a whole reply with the passage written into them.

use crate::support;

use bmo_chat::{ChatSend, ChatSendResult};
use bmo_telegram::send::{Sending, sent};
use serde_json::json;
use support::speaking::{BotSends, ROOM, quote, refusal, send, speaker};

fn text(words: &str) -> ChatSend {
  ChatSend::Text {
    text: words.to_owned(),
    silent: false,
    fold: false,
    mentions: Vec::new(),
  }
}

#[tokio::test]
async fn a_passage_goes_as_the_quote_of_the_reply_to_the_message_it_is_from() {
  let bot = BotSends::new();
  let speaker = speaker(bot.clone(), Sending::default()).await;

  assert_eq!(quote(&speaker, 41, "a passage", text("an answer")).await, Ok(sent(Some(500))));
  assert_eq!(bot.methods(), ["sendMessage"]);
  assert_eq!(
    bot.bodies()[0],
    json!({ "chat_id": ROOM, "text": "an answer", "reply_parameters": { "message_id": 41, "quote": "a passage" } })
  );
}

#[tokio::test]
async fn a_send_that_quotes_no_passage_or_answers_no_message_carries_no_quote() {
  let bot = BotSends::new();
  let speaker = speaker(bot.clone(), Sending::default()).await;

  send(&speaker, Some(41), text("an answer")).await.unwrap();
  assert_eq!(bot.bodies()[0]["reply_parameters"], json!({ "message_id": 41 }));

  speaker.send(ROOM, None, Some("a passage"), &text("an answer")).await.unwrap();
  assert!(bot.bodies()[1].get("reply_parameters").is_none());

  quote(&speaker, 41, "", text("an answer")).await.unwrap();
  assert_eq!(bot.bodies()[2]["reply_parameters"], json!({ "message_id": 41 }));
}

#[tokio::test]
async fn only_the_first_part_of_a_long_text_carries_the_quote() {
  let bot = BotSends::new();
  let speaker = speaker(bot.clone(), Sending::default()).await;
  let words = format!("{}\n\n{}", "a".repeat(3_000), "b".repeat(3_000));

  quote(&speaker, 41, "a passage", text(&words)).await.unwrap();

  let bodies = bot.bodies();

  assert_eq!(bodies.len(), 2);
  assert_eq!(bodies[0]["reply_parameters"], json!({ "message_id": 41, "quote": "a passage" }));
  assert!(bodies[1].get("reply_parameters").is_none());
}

#[tokio::test]
async fn a_quote_telegram_turns_down_goes_again_as_a_whole_reply_with_the_passage_as_a_block_quote() {
  let bot = BotSends::new();
  let speaker = speaker(bot.clone(), Sending::default()).await;

  bot.answering(|asked| {
    asked.body["reply_parameters"]
      .get("quote")
      .map(|_| refusal(400, "Bad Request: quote not found"))
  });

  assert_eq!(quote(&speaker, 41, "one\ntwo", text("an answer")).await, Ok(sent(Some(500))));

  let bodies = bot.bodies();
  let last = bodies.last().unwrap();

  assert!(bodies.iter().rev().skip(1).all(|body| body["reply_parameters"]["quote"].is_string()));
  assert_eq!(last["reply_parameters"], json!({ "message_id": 41 }));
  assert_eq!(last["parse_mode"], "HTML");
  assert_eq!(last["text"], "<blockquote>one\ntwo</blockquote>\n\nan answer");
}

#[tokio::test]
async fn a_second_passage_written_as_a_quote_in_the_words_goes_as_a_block_quote_beside_the_first_as_the_reply_quote()
 {
  let bot = BotSends::new();
  let speaker = speaker(bot.clone(), Sending::default()).await;

  quote(&speaker, 41, "first passage", text("> second passage\n\nan answer"))
    .await
    .unwrap();

  let body = &bot.bodies()[0];

  assert_eq!(body["reply_parameters"], json!({ "message_id": 41, "quote": "first passage" }));
  assert_eq!(body["parse_mode"], "HTML");
  assert_eq!(body["text"], "<blockquote>second passage</blockquote>\n\nan answer");
}

#[tokio::test]
async fn a_refusal_that_is_not_the_quote_s_still_comes_back_refused_and_a_flood_limit_is_no_quote_refused()
{
  let bot = BotSends::new();
  let speaker = speaker(bot.clone(), Sending::default()).await;

  bot.answering(|_| Some(refusal(400, "Bad Request: chat not found")));
  assert!(matches!(
    quote(&speaker, 41, "a passage", text("an answer")).await,
    Ok(ChatSendResult::Refused(_))
  ));

  bot.answering(|_| Some(refusal(429, "Too Many Requests")));
  assert!(quote(&speaker, 41, "a passage", text("an answer")).await.is_err());
  assert!(bot.bodies().iter().all(|body| body["reply_parameters"]["quote"].is_string()));
}
