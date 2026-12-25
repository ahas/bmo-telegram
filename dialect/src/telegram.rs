//! What one Telegram message holds, counted in UTF-16 units after the markup is parsed, and a voice's reading
//! folded under it.

use unicode_segmentation::UnicodeSegmentation;

use bmo_text::js::units;

/// One message's text.
pub const TEXT_LIMIT: usize = 4096;

/// A file's caption on an account without Premium, the only size a sender can count on.
pub const CAPTION_LIMIT: usize = 1024;

/// The reading a voice was spoken from, folded under the voice: its first part as the voice's caption, the rest as
/// replies of one message each, every part an expandable quote of its escaped words. A part ends where the next
/// whole character a reader sees as one would not fit, and only a character that alone exceeds a part is
/// divided between its code points; nothing is dropped.
pub fn transcript_parts(text: &str) -> Vec<String> {
  let mut parts = Folds {
    done: vec![],
    part: String::new(),
    limit: CAPTION_LIMIT,
  };

  for cluster in text.graphemes(true) {
    if units(cluster) > parts.limit {
      for point in cluster.chars() {
        parts.append(point.encode_utf8(&mut [0; 4]));
      }
    } else {
      parts.append(cluster);
    }
  }

  if !parts.part.is_empty() {
    parts.done.push(parts.part);
  }

  parts.done.iter().map(|part| bmo_text::format::expandable(part)).collect()
}

// The parts a reading is folded into as it is read: those done, the one being filled, and how far it may run.
struct Folds {
  done: Vec<String>,
  part: String,
  limit: usize,
}

impl Folds {
  fn append(&mut self, piece: &str) {
    if units(&self.part) + units(piece) > self.limit {
      if !self.part.is_empty() {
        self.done.push(std::mem::take(&mut self.part));
      }

      self.limit = if self.done.is_empty() { CAPTION_LIMIT } else { TEXT_LIMIT };
    }

    self.part.push_str(piece);
  }
}
