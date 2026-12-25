//! The `telegram-html` dialect (docs/telegram.md, 「The dialect」): `bmo-text`'s reading of the agent's markdown
//! with what Telegram adds to it, a person's own address as a link, a fold only for a long message and the
//! division at one message's limit. Every length here is counted as Telegram counts it, in UTF-16 units.

pub mod telegram;

use bmo_chat::{ChatDialect, ChatDialectLimits, ChatMarkup};
use bmo_text::markdown::{
  Converted, Reading, convert_markdown_with, long_enough_to_fold, markdown_parts_with,
};
use bmo_text::{format, markdown};

// Telegram names a person by their own address, `tg://user?id=` and their number.
const READING: Reading = Reading {
  person_addresses: true,
};

/// Markdown read for Telegram, a person's own address a link.
pub fn convert_markdown(source: &str) -> Converted {
  convert_markdown_with(source, READING)
}

/// The message folded, or none where it is too short for a fold, or there is too little to hide for one.
pub fn folded_markup(converted: &Converted) -> Option<String> {
  long_enough_to_fold(converted).then(|| markdown::folded_markup(converted)).flatten()
}

/// A longer text divided into consecutive messages under `limit` UTF-16 units.
pub fn markdown_parts(text: &str, limit: usize) -> Vec<String> {
  markdown_parts_with(text, limit, READING)
}

/// The most pictures Telegram puts in one album.
pub const ALBUM_LIMIT: usize = 10;

/// The largest file the Bot API takes from a bot to send, in bytes.
pub const SEND_FILE_LIMIT: u64 = 50_000_000;

/// The sentence a writer in a room of this dialect is told.
pub const WRITING: &str = "This room shows formatting. Write markdown as the answer-shape rulebook describes: \
the send path turns it into this platform's own markup and escapes what has to be escaped, so never write a tag \
yourself. An answer folds into an expandable quote only where its send asks for a fold and it is long.";

/// Telegram's HTML parse mode, as bmo-chat's contract states a dialect.
#[derive(Debug, Clone, Copy, Default)]
pub struct TelegramHtml;

impl ChatDialect for TelegramHtml {
  fn name(&self) -> &str {
    "telegram-html"
  }

  fn limits(&self) -> ChatDialectLimits {
    ChatDialectLimits {
      text: Some(telegram::TEXT_LIMIT as u64),
      caption: Some(telegram::CAPTION_LIMIT as u64),
      album_photos: Some(ALBUM_LIMIT as u64),
      file_bytes: Some(SEND_FILE_LIMIT),
    }
  }

  fn writing(&self) -> &str {
    WRITING
  }

  fn foldable(&self) -> bool {
    true
  }

  fn convert(&self, markdown: &str) -> ChatMarkup {
    let converted = convert_markdown(markdown);

    ChatMarkup {
      markup: converted.markup,
      plain: converted.plain,
      formatted: converted.formatted,
    }
  }

  fn parts(&self, markdown: &str) -> Vec<String> {
    markdown_parts(markdown, telegram::TEXT_LIMIT)
  }

  fn fault(&self, markup: &str) -> Option<String> {
    format::markup_fault(markup).map(|fault| format::fault_reason(&fault))
  }

  fn fold(&self, markdown: &str) -> Option<String> {
    folded_markup(&convert_markdown(markdown))
  }

  fn visible(&self, markup: &str) -> String {
    format::visible_text(markup)
  }
}
