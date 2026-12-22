//! The form a text or a caption goes out in on Telegram (docs/telegram.md, 「Sends」): the markdown divided into
//! the parts one message holds, each read into its HTML and its plain text by the `telegram-html` dialect, and
//! folded where the send asks for a fold and the text is long enough for one (docs/telegram.md, 「The fold」).
//! Whether a fold may be made is decided upstream; the dialect measures the text and carries the fold out. The
//! avatar's words go out behind its prefix, each part short enough to hold it (docs/telegram.md, 「The avatar」).

use bmo_chat::{ChatMention, ChatSendResult};
use telegram_dialect::format::{escape_html, markup_fault};

use crate::avatar::without_prefix;
use telegram_dialect::js::units;
use telegram_dialect::markdown::{Converted, convert_markdown, folded_markup, markdown_parts};
use telegram_dialect::telegram::TEXT_LIMIT;

/// One message's worth of words: the HTML it is sent as, where it carries marks the plain text does not and
/// they are sound, and the plain text it is sent as otherwise or where Telegram refuses the markup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
  pub markup: Option<String>,
  pub plain: String,
}

// The markup a part goes out as: the fold where one is asked for and the text is long enough for one, the
// conversion where it says more than the plain text, and none where neither is sound.
fn markup_of(converted: &Converted, fold: bool) -> Option<String> {
  let folded = fold.then(|| folded_markup(converted)).flatten();
  let chosen = folded.or_else(|| converted.formatted.then(|| converted.markup.clone()));

  chosen.filter(|chosen| markup_fault(chosen).is_none())
}

/// A text's markdown in the parts it goes out in, folded where `fold` asks for it.
pub fn text_parts(markdown: &str, fold: bool) -> Vec<Part> {
  parts_within(markdown, fold, TEXT_LIMIT)
}

// A text's markdown in parts of at most `limit` units each.
fn parts_within(markdown: &str, fold: bool, limit: usize) -> Vec<Part> {
  markdown_parts(markdown, limit)
    .iter()
    .map(|source| {
      let converted = convert_markdown(source);

      Part {
        markup: markup_of(&converted, fold),
        plain: converted.plain,
      }
    })
    .collect()
}

/// A caption's markdown as it goes under a picture: never folded and never divided.
pub fn caption(markdown: &str) -> Part {
  let converted = convert_markdown(markdown);

  Part {
    markup: markup_of(&converted, false),
    plain: converted.plain,
  }
}

// The characters the markdown reader takes as marks, which a name shown in a link has to carry as themselves.
const MARKS: [char; 7] = ['`', '*', '~', '|', '[', ']', '\\'];

/// A text's markdown with each person it names written as a link to the person's own address, which Telegram
/// shows as a mention under the name the text has there. A span is counted in UTF-16 units; one that is empty,
/// runs past the text, starts inside a character or overlaps the one before it stays as plain words.
pub fn mentioning(markdown: &str, mentions: &[ChatMention]) -> String {
  let mut at_unit = 0usize;
  let mut bounds: Vec<(usize, usize)> = Vec::new();

  for (byte, character) in markdown.char_indices() {
    bounds.push((at_unit, byte));
    at_unit += character.len_utf16();
  }

  bounds.push((at_unit, markdown.len()));

  let byte_at =
    |unit: usize| bounds.binary_search_by_key(&unit, |bound| bound.0).ok().map(|at| bounds[at].1);
  let mut spans: Vec<&ChatMention> = mentions.iter().filter(|mention| mention.length > 0).collect();

  spans.sort_by_key(|mention| mention.offset);

  let mut written = String::new();
  let mut done = 0usize;

  for mention in spans {
    let start = mention.offset as usize;
    let end = start + mention.length as usize;
    let (Some(from), Some(to)) = (byte_at(start), byte_at(end)) else {
      continue;
    };

    if from < done {
      continue;
    }

    written.push_str(&markdown[done..from]);
    written.push('[');

    for character in markdown[from..to].chars() {
      if MARKS.contains(&character) {
        written.push('\\');
      }

      written.push(character);
    }

    written.push_str(&format!("](tg://user?id={})", mention.person));
    done = to;
  }

  written.push_str(&markdown[done..]);
  written
}

/// A text's markdown behind the passage it answers, the passage written as a markdown quote: the form a reply
/// takes where Telegram will not take the passage as a quote of the message, so that the passage is not lost.
pub fn quoting(passage: &str, markdown: &str) -> String {
  let quoted: Vec<String> = passage
    .replace("\r\n", "\n")
    .lines()
    .map(|line| if line.is_empty() { ">".to_owned() } else { format!("> {line}") })
    .collect();

  format!("{}\n\n{markdown}", quoted.join("\n"))
}

/// What the parts of a text came to: the result, or the quote of the first refused before any went out.
pub enum Said {
  Went(ChatSendResult),
  QuoteRefused,
}

/// A text sent by `send`, quoting `passage` where there is one; where the quote is refused, which leaves nothing
/// gone out, the text sent again with the passage written into it as a markdown quote, so the passage stays.
pub async fn quoted_or_written<'a, E, Fut: Future<Output = Result<Said, E>>>(
  markdown: &str,
  passage: Option<&'a str>,
  send: impl Fn(String, Option<&'a str>) -> Fut,
) -> Result<ChatSendResult, E> {
  if let Said::Went(result) = send(markdown.to_owned(), passage).await? {
    return Ok(result);
  }

  match send(quoting(passage.unwrap_or_default(), markdown), None).await? {
    Said::Went(result) => Ok(result),
    Said::QuoteRefused => unreachable!("a send without a quote cannot have its quote refused"),
  }
}

/// A part behind the prefix: before the plain words as it stands, and before the markup escaped.
pub fn behind(prefix: &str, part: Part) -> Part {
  Part {
    markup: part.markup.map(|markup| format!("{}{markup}", escape_html(prefix))),
    plain: format!("{prefix}{}", part.plain),
  }
}

/// The avatar's markdown in the parts it goes out in, each behind the prefix and short enough to hold it; words
/// already behind the prefix are not put behind it twice.
pub fn avatar_text_parts(prefix: &str, markdown: &str, fold: bool) -> Vec<Part> {
  let limit = TEXT_LIMIT.saturating_sub(units(prefix)).max(1);

  parts_within(without_prefix(prefix, markdown), fold, limit)
    .into_iter()
    .map(|part| behind(prefix, part))
    .collect()
}

/// The avatar's caption: the caption's markdown behind the prefix, and the prefix alone where there is none.
pub fn avatar_caption(prefix: &str, markdown: &str) -> Part {
  behind(prefix, caption(without_prefix(prefix, markdown)))
}
