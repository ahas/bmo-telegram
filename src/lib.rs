//! The Telegram chat provider, `bmo-telegram` (docs/boundary-api.md): the bot account's connection to the Bot
//! API, the provider's declaration, the send verbs and the `telegram-html` dialect, served as bmo-chat's provider
//! routes. Every person's own account is read on their node by the person's program built from `reader/`, reached
//! through the runs of `agency/machines` (docs/people.md).

pub mod accounts;
pub mod acts;
pub mod admission;
pub mod agency;
pub mod albums;
pub mod attach;
pub mod avatar;
pub mod bot_api;
pub mod compose;
pub mod config;
pub mod dm_rooms;
pub mod echoes;
pub mod file_ids;
pub mod files;
pub mod gather;
pub mod identity;
pub mod journal;
pub mod kept_avatars;
pub mod kinds;
pub mod lines;
pub mod machines;
pub mod members;
pub mod own_numbers;
pub mod owner;
pub mod people;
pub mod person_rooms;
pub mod pictures;
pub mod policy;
pub mod provider;
pub mod reader;
pub mod reading;
pub mod receiver_link;
pub mod relations;
pub mod renumbered;
pub mod routes;
pub mod seam;
pub mod seen;
pub mod send;
pub mod telegram;
pub mod wire;

/// The provider's key, as every hand-over carries it.
pub const VIA: &str = "telegram";

/// The version this build answers with on its health: the set's, which the testbed hands the build as `BMO_VERSION`, else
/// the manifest's placeholder (bmo-chat's `docs/conventions.md`, 「Versions」).
pub const VERSION: &str = match option_env!("BMO_VERSION") {
  Some(version) => version,
  None => env!("CARGO_PKG_VERSION"),
};
