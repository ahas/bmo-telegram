//! The records the provider keeps in its data folder, one to a line, each added at the end as it is made.

use std::io::Write;
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The records `file` holds, oldest first; none where it does not stand, and a line that does not read, as one a
/// stop cut short, is left out.
pub fn read<T: DeserializeOwned>(file: &Path) -> Vec<T> {
  std::fs::read(file)
    .unwrap_or_default()
    .split(|byte| *byte == b'\n')
    .filter_map(|line| serde_json::from_slice(line).ok())
    .collect()
}

/// `record` added at the end of `file`, which is made where it does not stand.
pub fn append(file: &Path, record: &impl Serialize) -> std::io::Result<()> {
  let mut line = serde_json::to_vec(record)?;

  line.push(b'\n');
  std::fs::OpenOptions::new().create(true).append(true).open(file)?.write_all(&line)
}
