//! The profile pictures the service keeps (docs/reader.md, 「Profile pictures」): each picture a resident took,
//! handed over as its bytes, written to `avatars/<kind>/<id>.jpg` in the data folder, with a record of when each was
//! taken beside them, so the protocol's avatar routes answer them after a restart too.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use bmo_chat::{ChatAvatar, ChatAvatarKind};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
  kind: ChatAvatarKind,
  id: i64,
  taken_at: i64,
}

/// The pictures kept in a folder, and their record.
#[derive(Debug)]
pub struct KeptAvatars {
  folder: PathBuf,
  record: Mutex<BTreeMap<(String, i64), (ChatAvatarKind, i64)>>,
}

impl KeptAvatars {
  /// The pictures kept in `folder`, their record read back from `record.json` there.
  pub fn in_folder(folder: PathBuf) -> Self {
    let kept: Vec<Kept> = std::fs::read(folder.join("record.json"))
      .ok()
      .and_then(|bytes| serde_json::from_slice(&bytes).ok())
      .unwrap_or_default();
    let record = kept
      .into_iter()
      .map(|one| ((one.kind.to_string(), one.id), (one.kind, one.taken_at)))
      .collect();

    Self {
      folder,
      record: Mutex::new(record),
    }
  }

  /// The folder the pictures stand in.
  pub fn folder(&self) -> &Path {
    &self.folder
  }

  /// Where the picture of `kind` and `id` stands.
  pub fn path(&self, kind: ChatAvatarKind, id: i64) -> PathBuf {
    self.folder.join(kind.to_string()).join(format!("{id}.jpg"))
  }

  fn keep_record(&self, record: &BTreeMap<(String, i64), (ChatAvatarKind, i64)>) -> Result<(), String> {
    let kept: Vec<Kept> = record
      .iter()
      .map(|((_, id), (kind, taken_at))| Kept {
        kind: *kind,
        id: *id,
        taken_at: *taken_at,
      })
      .collect();

    std::fs::create_dir_all(&self.folder).map_err(|why| why.to_string())?;
    std::fs::write(self.folder.join("record.json"), serde_json::to_vec(&kept).unwrap_or_default())
      .map_err(|why| why.to_string())
  }

  /// A picture kept, taken at `taken_at`.
  pub fn keep(&self, kind: ChatAvatarKind, id: i64, taken_at: i64, bytes: &[u8]) -> Result<(), String> {
    let path = self.path(kind, id);

    if let Some(parent) = path.parent() {
      std::fs::create_dir_all(parent).map_err(|why| why.to_string())?;
    }

    std::fs::write(&path, bytes).map_err(|why| format!("{}: {why}", path.display()))?;

    let mut record = self.record.lock().unwrap_or_else(PoisonError::into_inner);

    record.insert((kind.to_string(), id), (kind, taken_at));
    self.keep_record(&record)
  }

  /// A subject that shows no picture any more: its file taken down.
  pub fn forget(&self, kind: ChatAvatarKind, id: i64) -> Result<(), String> {
    let _ = std::fs::remove_file(self.path(kind, id));
    let mut record = self.record.lock().unwrap_or_else(PoisonError::into_inner);

    if record.remove(&(kind.to_string(), id)).is_some() {
      self.keep_record(&record)?;
    }

    Ok(())
  }

  /// Every picture kept, with when it was taken.
  pub fn listed(&self) -> Vec<ChatAvatar> {
    self
      .record
      .lock()
      .unwrap_or_else(PoisonError::into_inner)
      .iter()
      .map(|((_, id), (kind, taken_at))| ChatAvatar {
        kind: *kind,
        id: *id,
        taken_at: *taken_at,
      })
      .collect()
  }
}
