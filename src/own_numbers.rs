//! The accounts' own numbers on Telegram.

use std::collections::BTreeSet;
use std::sync::{PoisonError, RwLock};

/// The numbers the people's accounts speak under on Telegram, each learnt from its account's resident or sign-in, by
/// which a line the bot account reads is known as an account's own (docs/telegram.md, 「The account's voice」,
/// 「The avatar」).
#[derive(Debug, Default)]
pub struct OwnNumbers(RwLock<BTreeSet<i64>>);

impl OwnNumbers {
  /// The numbers known so far: `numbers`.
  pub fn of(numbers: impl IntoIterator<Item = i64>) -> Self {
    Self(RwLock::new(numbers.into_iter().filter(|number| *number != 0).collect()))
  }

  /// Whether `number` is an account's own.
  pub fn holds(&self, number: i64) -> bool {
    self.0.read().unwrap_or_else(PoisonError::into_inner).contains(&number)
  }

  /// `number` known as an account's own.
  pub fn add(&self, number: i64) {
    if number != 0 {
      self.0.write().unwrap_or_else(PoisonError::into_inner).insert(number);
    }
  }
}
