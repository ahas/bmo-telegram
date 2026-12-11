//! Markdown read into Telegram's HTML: the pairs, the blocks, the fold and the division into messages.

use telegram_dialect::js::chars;
use telegram_dialect::markdown::{
  code_markup, convert_markdown, folded_markup, markdown_parts, sent_length,
};

fn markup(source: &str) -> String {
  convert_markdown(source).markup
}

#[test]
fn pairs_codes_and_links_become_their_tags() {
  assert_eq!(
    markup("**bold** and *it* and ~~gone~~ and ||hid||"),
    "<b>bold</b> and <i>it</i> and <s>gone</s> and <tg-spoiler>hid</tg-spoiler>"
  );
  assert_eq!(markup("a `x < y` b"), "a <code>x &lt; y</code> b");
  assert_eq!(markup("[site](https://example.com)"), "<a href=\"https://example.com\">site</a>");
  assert_eq!(markup("2**3 and server/**/*.ts"), "2**3 and server/**/*.ts");
}

#[test]
fn a_persons_own_link_is_a_link_and_another_scheme_is_not() {
  assert_eq!(markup("[Ada](tg://user?id=42)"), "<a href=\"tg://user?id=42\">Ada</a>");
  assert_eq!(convert_markdown("[Ada](tg://user?id=42)").plain, "Ada");
  assert_eq!(markup("[Ada](tg://user?id=a)"), "Ada tg://user?id=a");
}

#[test]
fn a_code_inside_a_bold_splits_the_bold_around_it() {
  assert_eq!(markup("**a `b` c**"), "<b>a </b><code>b</code><b> c</b>");
}

#[test]
fn blocks_are_laid_flat_and_spaced_as_written() {
  let converted = convert_markdown("# Title\n\n- one\n- two\n\n---\n\n> quoted\n\n```rust\nfn x() {}\n```");

  assert_eq!(
    converted.markup,
    "Title\n\n\u{2022} one\n\u{2022} two\n\n<blockquote>quoted</blockquote>\n\n<pre><code class=\"language-rust\">fn x() {}</code></pre>"
  );
  assert_eq!(converted.plain, "Title\n\n\u{2022} one\n\u{2022} two\n\nquoted\n\nfn x() {}");
}

#[test]
fn a_table_is_laid_flat_into_its_cells() {
  assert_eq!(markup("| a | b |\n|---|---|\n| `x|y` | 2 |"), "a \u{b7} b\n<code>x|y</code> \u{b7} 2");
}

#[test]
fn only_the_first_bold_stands_unless_each_is_a_whole_line() {
  assert_eq!(markup("**a** and **b**"), "<b>a</b> and b");
  assert_eq!(markup("- **a**\n- **b**"), "\u{2022} <b>a</b>\n\u{2022} <b>b</b>");
}

#[test]
fn a_long_text_folds_behind_a_quote_with_its_conclusion_open() {
  let body = (0..12).map(|at| format!("line {at} of the body")).collect::<Vec<_>>().join("\n");
  let converted = convert_markdown(&format!("Opening.\n\n{body}\n\nThat is all."));

  assert_eq!(
    code_markup(&converted),
    Some(format!("Opening.\n\n<blockquote expandable>{body}</blockquote>\n\nThat is all."))
  );
}

#[test]
fn a_short_text_never_folds_however_its_send_asked() {
  let three = "The song did not come out. The run that was sent could not reach the song pipeline, so there \
is no audio. The lyrics are kept, so it has to be taken up again from a seat that can run it.";
  let paragraphs =
    "First.\n\nSecond paragraph of a few words.\n\nThird paragraph, still short.\n\nThat is all.";

  assert_eq!(folded_markup(&convert_markdown(three)), None);
  assert_eq!(folded_markup(&convert_markdown(paragraphs)), None);
  assert_eq!(code_markup(&convert_markdown(three)), None, "plain text, nothing to mark up");
}

#[test]
fn a_long_text_asked_for_a_fold_folds_through_the_dialect_too() {
  let body = (0..12).map(|at| format!("line {at} of the body")).collect::<Vec<_>>().join("\n");
  let converted = convert_markdown(&format!("Opening.\n\n{body}\n\nThat is all."));

  assert_eq!(folded_markup(&converted), code_markup(&converted));
  assert!(folded_markup(&converted).is_some());
}

#[test]
fn a_text_past_the_limit_is_divided_with_its_fence_closed_and_opened_again() {
  let code = (0..40).map(|at| format!("let value_{at} = {at};")).collect::<Vec<_>>().join("\n");
  let parts = markdown_parts(&format!("Before.\n\n```rust\n{code}\n```"), 300);

  assert!(parts.len() > 2);
  assert!(parts.iter().all(|part| sent_length(&chars(part)) <= 300));
  assert!(parts[1].starts_with("```rust\n"));
  assert!(parts[1].ends_with("\n```"));
}
