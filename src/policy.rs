//! The provider's fixed values and English words, read from `policy/telegram.toml` (docs/telegram.md): what it
//! declares, how it reads what Telegram answers, the reasons it refuses with, as bmo-chat's refusal codes, how
//! it handles a picture, the names it gives a file with no name of its own, and the placeholders a message is
//! handed over as.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use bmo_chat::{ChatCapability, ChatRefusal, MissedPictureReason};
use serde::Deserialize;

/// The policy, read once from the file the crate is built with.
pub static POLICY: LazyLock<Policy> = LazyLock::new(|| {
  Policy::read(include_str!("../policy/telegram.toml")).expect("policy/telegram.toml is the policy's shape")
});

/// The whole of `policy/telegram.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Policy {
  pub telegram: Platform,
  pub people: People,
  pub refusals: Refusals,
  pub pictures: Pictures,
  pub owner: Owner,
  pub typing: Typing,
  pub gathering: Gathering,
  pub kinds: Kinds,
}

/// A person's own account, read on their node (docs/people.md): what it signs in with, the program carried there,
/// the commands that place it, run it and start its resident, and the reasons a call for it is refused with.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct People {
  pub sign_in_secret: String,
  pub sign_in_fields: Vec<String>,
  pub shell_probe: String,
  pub program_powershell: String,
  pub program_linux: String,
  pub placed_powershell: String,
  pub placed_linux: String,
  pub place_powershell: String,
  pub place_linux: String,
  pub run_powershell: String,
  pub run_linux: String,
  pub resident_linux_clear: Vec<String>,
  pub resident_linux: Vec<String>,
  pub resident_powershell: String,
  pub own_way: String,
  pub no_node: String,
  pub account_unnamed: String,
  pub start_unnamed: String,
  pub code_sent: String,
  pub code_wrong: String,
  pub password_needed: String,
  pub password_wrong: String,
  pub sign_in_missing: String,
  pub signed_out: String,
  pub flood: String,
}

/// What the provider declares, and how it reads what Telegram answers.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Platform {
  pub label: String,
  pub can: Vec<ChatCapability>,
  pub gone_descriptions: Vec<String>,
  pub unchanged_description: String,
  pub caption_refused_descriptions: Vec<String>,
  pub unwritable_descriptions: Vec<String>,
}

/// The provider's own reasons, each the detail of a `platform` refusal.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refusals {
  pub message_gone: String,
  pub sticker_missing: String,
  pub sticker_unset: String,
  pub mode_down: String,
  pub mode_missing: String,
  pub owner_verb: String,
  pub avatar_unmarked: String,
  pub avatar_edit: String,
  pub avatar_unprefixed: String,
  pub not_own_line: String,
  pub line_unknown: String,
  pub read_only: String,
  pub typing_account: String,
}

/// A picture's placeholder, why one did not go, and how one is redrawn.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pictures {
  pub mark: String,
  pub refused: String,
  pub failed: String,
  pub left_out: String,
  pub upload_quality: u8,
  pub kept_threshold_bytes: usize,
  pub kept_max_dimension: u32,
  pub kept_quality: u8,
}

/// A send in a person's own account: the largest file it carries, and why a file is left out before anything
/// goes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Owner {
  pub largest_bytes: u64,
  pub empty_file: String,
  pub too_large: String,
  pub megabytes: String,
}

/// A person's typing as a person's account hears it: how long a mark stands unless it is told again.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Typing {
  pub lasts_ms: u64,
}

/// What the provider gathers of a message: why a file was not kept, and the names a file with none is given.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gathering {
  pub file_not_kept: String,
  pub voice_name: String,
  pub sound_name: String,
  pub video_name: String,
  pub video_note_name: String,
  pub gif_name: String,
  pub video_fallback_extension: String,
  pub audio_extensions: BTreeMap<String, String>,
  pub video_extensions: BTreeMap<String, String>,
}

/// The placeholder each kind of message is handed over as.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Kinds {
  pub forwarded: String,
  pub forwarded_bare: String,
  pub forwarded_chat: String,
  pub photo: String,
  pub location: String,
  pub location_live: String,
  pub venue: String,
  pub contact: String,
  pub poll: String,
  pub dice: String,
  pub sticker: String,
  pub sticker_set: String,
  pub video: String,
  pub video_note: String,
  pub gif: String,
  pub voice: String,
  pub audio: String,
  pub document: String,
  pub unnamed_file: String,
  pub story: String,
  pub paid_media: String,
  pub giveaway: String,
  pub joined: String,
  pub left: String,
  pub pinned: String,
  pub pinned_message: String,
  pub renamed: String,
  pub photo_changed: String,
  pub photo_deleted: String,
  pub call_started: String,
  pub call_ended: String,
}

impl Policy {
  /// The policy a TOML text states, or why it is not the policy's shape.
  pub fn read(text: &str) -> Result<Self, toml::de::Error> {
    toml::from_str(text)
  }

  fn platform(&self, detail: String) -> ChatRefusal {
    ChatRefusal::Platform {
      label: self.telegram.label.clone(),
      detail,
    }
  }

  /// A call for a person's account that cannot act now, `why` saying what it wants.
  pub fn unavailable(&self, why: String) -> ChatRefusal {
    ChatRefusal::AccountUnavailable {
      label: self.telegram.label.clone(),
      detail: why,
    }
  }

  // An edit or a deletion of a line the provider does not change in the voice asked.
  fn unchangeable(&self, why: &str) -> ChatRefusal {
    ChatRefusal::Unchangeable {
      label: self.telegram.label.clone(),
      detail: why.to_owned(),
    }
  }

  /// An act refused because Telegram no longer has the message, `why` in Telegram's own words.
  pub fn message_gone(&self, why: &str) -> ChatRefusal {
    ChatRefusal::Gone {
      label: self.telegram.label.clone(),
      detail: fill(&self.refusals.message_gone, &[("why", why)]),
    }
  }

  /// A sticker the set does not carry.
  pub fn sticker_missing(&self, set: &str, emoji: &str) -> ChatRefusal {
    self.platform(fill(&self.refusals.sticker_missing, &[("set", set), ("emoji", emoji)]))
  }

  /// A sticker asked for where no sticker set is configured.
  pub fn sticker_unset(&self) -> ChatRefusal {
    self.platform(self.refusals.sticker_unset.clone())
  }

  /// A call for a person that names no account of theirs.
  pub fn account_required(&self, why: &str) -> ChatRefusal {
    ChatRefusal::AccountRequired {
      label: self.telegram.label.clone(),
      detail: why.to_owned(),
    }
  }

  /// A send asked to be spoken in a mode that is not running, `why` the mode's own reason, or in one the
  /// provider does not read by, where there is none.
  pub fn mode_down(&self, mode: &str, why: Option<&str>) -> ChatRefusal {
    let why = why.unwrap_or(&self.refusals.mode_missing);

    self.unavailable(fill(&self.refusals.mode_down, &[("mode", mode), ("why", why)]))
  }

  /// A send in a person's own account of a verb it does not carry.
  pub fn owner_verb(&self, verb: &str) -> ChatRefusal {
    self.platform(fill(&self.refusals.owner_verb, &[("verb", verb)]))
  }

  /// A reaction or a pin, the `verb`, in the avatar's voice, which nothing on it could mark as the agent's.
  pub fn avatar_unmarked(&self, verb: &str) -> ChatRefusal {
    self.platform(fill(&self.refusals.avatar_unmarked, &[("verb", verb)]))
  }

  /// A send in the avatar's voice that names no prefix to mark its words with.
  pub fn avatar_unprefixed(&self) -> ChatRefusal {
    self.platform(self.refusals.avatar_unprefixed.clone())
  }

  /// An edit in the avatar's voice, which could put the agent's words into a line the owner typed.
  pub fn avatar_edit(&self) -> ChatRefusal {
    self.unchangeable(&self.refusals.avatar_edit)
  }

  /// An edit in a person's voice of a line that is not the account's own.
  pub fn not_own_line(&self) -> ChatRefusal {
    self.unchangeable(&self.refusals.not_own_line)
  }

  /// A send in any voice but the owner's own into a room the bot is not in.
  pub fn read_only(&self) -> ChatRefusal {
    ChatRefusal::ReadOnly {
      label: self.telegram.label.clone(),
      detail: self.refusals.read_only.clone(),
    }
  }

  /// A message Telegram takes from this account in this room no more, in Telegram's own description.
  pub fn unwritable(&self, description: &str) -> ChatRefusal {
    ChatRefusal::ReadOnly {
      label: self.telegram.label.clone(),
      detail: description.to_owned(),
    }
  }

  /// A typing send in the bot's voice for an account the provider holds no Telegram account of.
  pub fn typing_account(&self) -> ChatRefusal {
    self.platform(self.refusals.typing_account.clone())
  }

  /// A call for a person's account refused with one of the people's reasons, its marks filled.
  pub fn person(&self, reason: &str, marks: &[(&str, &str)]) -> ChatRefusal {
    self.unavailable(fill(reason, marks))
  }

  /// A send Telegram refused, in Telegram's own description of it.
  pub fn refused(&self, description: &str) -> ChatRefusal {
    self.platform(description.to_owned())
  }

  /// Why a picture did not go: Telegram refused it without saying why, or the last try failed with `fault`.
  pub fn picture_failed(&self, fault: Option<&str>) -> MissedPictureReason {
    let detail = match fault {
      Some(fault) => fill(&self.pictures.failed, &[("fault", fault)]),
      None => self.pictures.refused.clone(),
    };

    MissedPictureReason::Platform { detail }
  }

  /// Why a picture was left out of an album that went.
  pub fn picture_left_out(&self) -> MissedPictureReason {
    MissedPictureReason::Platform {
      detail: self.pictures.left_out.clone(),
    }
  }
}

/// A line with each `{name}` mark filled by its value; a mark with no value stands as it is written.
pub fn fill(line: &str, values: &[(&str, &str)]) -> String {
  let mut out = String::new();
  let mut rest = line;

  while let Some(open) = rest.find('{') {
    out.push_str(&rest[..open]);

    let after = &rest[open + 1..];
    let name_end = after
      .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
      .unwrap_or(after.len());
    let value = (name_end > 0 && after[name_end..].starts_with('}'))
      .then(|| values.iter().find(|(name, _)| *name == &after[..name_end]))
      .flatten();

    match value {
      Some((_, value)) => {
        out.push_str(value);
        rest = &after[name_end + 1..];
      }
      None => {
        out.push('{');
        rest = after;
      }
    }
  }

  out + rest
}
