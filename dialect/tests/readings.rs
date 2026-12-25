//! What Telegram adds to the shared markdown reading: a person's own address, the fold a long message alone
//! gets, and the division at one message's limit.

use bmo_text::js::units;
use telegram_dialect::telegram::TEXT_LIMIT;
use telegram_dialect::{convert_markdown, folded_markup, markdown_parts};

#[test]
fn a_persons_own_address_is_a_link_shown_by_its_words() {
  let converted = convert_markdown("[Ada](tg://user?id=42)");

  assert_eq!(converted.markup, "<a href=\"tg://user?id=42\">Ada</a>");
  assert_eq!(converted.plain, "Ada");
}

#[test]
fn a_short_text_never_folds_however_much_it_could_hide() {
  let paragraphs = "First.\n\nSecond paragraph of a few words that could be hidden behind a quote.\n\n\
Third paragraph, long enough with the second to be worth a fold.\n\nThat is all.";

  assert_eq!(folded_markup(&convert_markdown(paragraphs)), None);
}

#[test]
fn a_message_is_divided_at_telegrams_limit() {
  let parts = markdown_parts(&"word ".repeat(1_000), TEXT_LIMIT);

  assert_eq!(parts.len(), 2);
  assert!(parts.iter().all(|part| units(part) <= 4096));
}
