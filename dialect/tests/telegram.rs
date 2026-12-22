//! What one Telegram message holds: a voice's reading folded under it.

use telegram_dialect::js::units;
use telegram_dialect::telegram::{CAPTION_LIMIT, transcript_parts};

#[test]
fn a_reading_is_folded_under_its_voice_as_a_caption_and_messages_with_nothing_lost() {
  assert_eq!(
    transcript_parts("a <b> & c"),
    vec!["<blockquote expandable>a &lt;b&gt; &amp; c</blockquote>"]
  );
  assert!(transcript_parts("").is_empty());

  let long = "word ".repeat(1_000);
  let parts = transcript_parts(&long);
  let inner = |part: &str| {
    part
      .trim_start_matches("<blockquote expandable>")
      .trim_end_matches("</blockquote>")
      .to_owned()
  };

  assert_eq!(parts.len(), 2);
  assert_eq!(units(&inner(&parts[0])), CAPTION_LIMIT);
  assert_eq!(parts.iter().map(|part| inner(part)).collect::<String>(), long);
}
