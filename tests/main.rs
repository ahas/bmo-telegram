//! The crate's one test harness (bmo-chat's docs/conventions.md, 「Rust builds」): each file of tests a
//! module of it, sharing the process.

mod support;

mod acts;
mod avatar;
mod config;
mod designed;
mod dm_rooms;
mod empty_slot;
mod file_ids;
mod file_sends;
mod gathering;
mod lines;
mod owner;
mod people;
mod picture_sends;
mod policy;
mod quotes;
mod reading;
mod receiver_link;
mod relations;
mod renumbered;
mod repository;
mod road;
mod seam;
mod sends;
mod served;
mod supervisor_accounts;
mod supervisor_bots;
