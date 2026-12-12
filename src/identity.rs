//! The unit's own key, `env/identity/telegram.token` under the platform's data root, which every call on another
//! unit is made under first (docs/boundary-api.md, 「The unit's key」).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The namespace of the unit's key and of its objects.
pub const NAMESPACE: &str = "telegram";

/// The platform's data root: `BMO_DATA_DIR`, else `~/.local/share/bmo/data`; none where neither is known.
pub fn data_root() -> Option<PathBuf> {
  std::env::var_os("BMO_DATA_DIR")
    .filter(|root| !root.is_empty())
    .map(PathBuf::from)
    .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share/bmo/data")))
}

/// The key under `data_root`; none where there is no root or no key, which leaves a call as it went before keys.
pub fn key(data_root: Option<&Path>) -> Option<String> {
  bmo_chain::identity_key(data_root?, NAMESPACE).ok()
}

/// Whether a unit refused a call's credential, so the call goes once more as it went before keys.
pub fn refused(status: u16) -> bool {
  matches!(status, 401 | 403)
}

/// One called unit's refusal of the key, said once for the process and with no credential in it.
#[derive(Debug)]
pub struct Retried {
  whom: &'static str,
  said: AtomicBool,
}

impl Retried {
  const fn new(whom: &'static str) -> Self {
    Self {
      whom,
      said: AtomicBool::new(false),
    }
  }

  /// The retry said, the first time alone.
  pub fn say(&self) {
    if !self.said.swap(true, Ordering::Relaxed) {
      eprintln!("telegram: {} refused the unit's key and was asked again without it", self.whom);
    }
  }
}

pub static RECEIVER: Retried = Retried::new("the receiver");
pub static NODE_SERVICE: Retried = Retried::new("the node service");
pub static AGENCY: Retried = Retried::new("agency");
pub static ACCOUNT_SERVICE: Retried = Retried::new("the account service");
