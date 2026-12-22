//! The web addresses a text names, found the way a chat app finds them.

use telegram_dialect::js::chars;
use telegram_dialect::web_address::{address_as_written, markdown_link_at};

#[test]
fn an_address_ends_where_the_sentence_takes_over() {
  assert_eq!(address_as_written("https://example.com/a)."), "https://example.com/a");
  assert_eq!(
    address_as_written("https://en.wikipedia.org/wiki/A_(b))"),
    "https://en.wikipedia.org/wiki/A_(b)"
  );
  // A Korean letter straight after an address belongs to the sentence, as a chat app reads it.
  assert_eq!(address_as_written("https://example.com/\u{c8fc}\u{c18c}"), "https://example.com/");
}

#[test]
fn a_link_needs_its_parentheses_and_no_space() {
  assert!(markdown_link_at(&chars("[a](b c)"), 0).is_none());
  assert!(markdown_link_at(&chars("[a] (b)"), 0).is_none());
  assert_eq!(markdown_link_at(&chars("[a [b]](c(d))"), 0).map(|link| link.url), Some("c(d)".into()));
}
