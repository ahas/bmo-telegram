//! The relation store stood in: the relations that hold, each written one kept beside them, and a store that does
//! not answer.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use bmo_telegram::relations::{Relations, Tuple};

/// A store holding the relations given and every one written since.
#[derive(Default)]
pub struct KeptRelations {
  pub held: Mutex<BTreeSet<Tuple>>,
  pub written: Mutex<Vec<Tuple>>,
}

impl KeptRelations {
  /// A store in which each of `held` holds.
  pub fn holding(held: impl IntoIterator<Item = Tuple>) -> Self {
    Self {
      held: Mutex::new(held.into_iter().collect()),
      written: Mutex::default(),
    }
  }
}

#[async_trait]
impl Relations for KeptRelations {
  async fn check(&self, tuple: &Tuple) -> Result<bool, String> {
    Ok(self.held.lock().unwrap().contains(tuple))
  }

  async fn write(&self, tuple: &Tuple) -> Result<(), String> {
    self.written.lock().unwrap().push(tuple.clone());
    self.held.lock().unwrap().insert(tuple.clone());

    Ok(())
  }
}

/// A store that does not answer its first `silent` checks, then answers as `kept` does; every check counted.
pub struct Waking {
  pub silent: usize,
  pub kept: KeptRelations,
  pub asked: AtomicUsize,
  pub configured: bool,
}

impl Waking {
  /// A store silent for `silent` checks, then holding `held`.
  pub fn after(silent: usize, held: impl IntoIterator<Item = Tuple>) -> Self {
    Self {
      silent,
      kept: KeptRelations::holding(held),
      asked: AtomicUsize::new(0),
      configured: true,
    }
  }

  /// A deployment naming no store: never answering, and saying it is not configured.
  pub fn unnamed() -> Self {
    Self {
      configured: false,
      ..Self::after(usize::MAX, [])
    }
  }
}

#[async_trait]
impl Relations for Waking {
  async fn check(&self, tuple: &Tuple) -> Result<bool, String> {
    if self.asked.fetch_add(1, Ordering::SeqCst) < self.silent {
      return Err("the store did not answer yet".to_owned());
    }

    self.kept.check(tuple).await
  }

  async fn write(&self, tuple: &Tuple) -> Result<(), String> {
    self.kept.write(tuple).await
  }

  fn configured(&self) -> bool {
    self.configured
  }
}

/// A store that answers nothing.
pub struct Silent;

#[async_trait]
impl Relations for Silent {
  async fn check(&self, _tuple: &Tuple) -> Result<bool, String> {
    Err("the store did not answer".to_owned())
  }

  async fn write(&self, _tuple: &Tuple) -> Result<(), String> {
    Err("the store did not answer".to_owned())
  }
}
