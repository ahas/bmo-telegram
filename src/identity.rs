//! The unit's own key, `env/identity/telegram.token` under the platform's data root, which every call on another
//! unit is made under first (docs/boundary-api.md, 「The unit's key」).

use std::path::Path;

use bmo_chain::Retried;

/// The namespace of the unit's key and of its objects.
pub const NAMESPACE: &str = "telegram";

/// The key under `data_root`; none where there is no root or no key, which leaves a call as it went before keys.
pub fn key(data_root: Option<&Path>) -> Option<String> {
  bmo_chain::identity_key(data_root?, NAMESPACE).ok()
}

/// Whether a unit refused a call's credential, so the call goes once more as it went before keys.
pub fn refused(status: u16) -> bool {
  matches!(status, 401 | 403)
}

pub static RECEIVER: Retried = Retried::new("telegram", "the receiver");
pub static AGENCY: Retried = Retried::new("telegram", "agency");
pub static ACCOUNT_SERVICE: Retried = Retried::new("telegram", "the account service");
