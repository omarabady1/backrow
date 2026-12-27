//! The Rust part of the Android app: everything but the screens, which are in Kotlin.
//!
//! What it does is the Windows app's own code, from `rust/src`: browsing, addons, torrents, the
//! player, the room, chat and subtitles. Where that needs something of the system or the window,
//! the phone has a file of its own with the same name: `folders`, `own_files`, `pictures` and
//! `shell`. `app.rs` ties it together as the Windows app's `ui.rs` does, and `view` turns it into
//! what the screens show.

// The Windows app's files. Some of what they offer is only used there.
#[allow(dead_code)]
#[path = "../../../rust/src/addon_parse.rs"]
mod addon_parse;
#[allow(dead_code)]
#[path = "../../../rust/src/addons.rs"]
mod addons;
#[allow(dead_code)]
#[path = "../../../rust/src/align.rs"]
mod align;
#[allow(dead_code)]
#[path = "../../../rust/src/browse.rs"]
mod browse;
#[allow(dead_code)]
#[path = "../../../rust/src/catalog.rs"]
mod catalog;
#[allow(dead_code)]
#[path = "../../../rust/src/copies.rs"]
mod copies;
#[allow(dead_code)]
#[path = "../../../rust/src/disk_cache.rs"]
mod disk_cache;
#[allow(dead_code)]
#[path = "../../../rust/src/downloads.rs"]
mod downloads;
#[allow(dead_code, unused_imports)]
#[path = "../../../rust/src/engine.rs"]
mod engine;
#[allow(dead_code)]
#[path = "../../../rust/src/library.rs"]
mod library;
#[allow(dead_code)]
#[path = "../../../rust/src/links.rs"]
mod links;
#[allow(dead_code)]
#[path = "../../../rust/src/listen.rs"]
mod listen;
#[allow(dead_code)]
#[path = "../../../rust/src/movie_files.rs"]
mod movie_files;
#[allow(dead_code)]
#[path = "../../../rust/src/movie_index.rs"]
mod movie_index;
#[allow(dead_code)]
#[path = "../../../rust/src/mpv.rs"]
mod mpv;
#[allow(dead_code)]
#[path = "../../../rust/src/my_list.rs"]
mod my_list;
#[allow(dead_code)]
#[path = "../../../rust/src/others.rs"]
mod others;
#[allow(dead_code)]
#[path = "../../../rust/src/parties.rs"]
mod parties;
#[allow(dead_code)]
#[path = "../../../rust/src/playing.rs"]
mod playing;
#[allow(dead_code)]
#[path = "../../../rust/src/protocol.rs"]
mod protocol;
#[allow(dead_code)]
#[path = "../../../rust/src/release.rs"]
mod release;
#[allow(dead_code)]
#[path = "../../../rust/src/releases.rs"]
mod releases;
#[allow(dead_code)]
#[path = "../../../rust/src/room.rs"]
mod room;
#[allow(dead_code)]
#[path = "../../../rust/src/server.rs"]
mod server;
#[allow(dead_code)]
#[path = "../../../rust/src/show_picks.rs"]
mod show_picks;
#[allow(dead_code)]
#[path = "../../../rust/src/skips.rs"]
mod skips;
#[allow(dead_code)]
#[path = "../../../rust/src/sound.rs"]
mod sound;
#[path = "../../../rust/src/subtitle_menu.rs"]
mod subtitle_menu;
#[allow(dead_code)]
#[path = "../../../rust/src/subtitle_search.rs"]
mod subtitle_search;
#[allow(dead_code)]
#[path = "../../../rust/src/subtitles.rs"]
mod subtitles;
#[allow(dead_code)]
#[path = "../../../rust/src/sync.rs"]
mod sync;
#[allow(dead_code)]
#[path = "../../../rust/src/timekeeper.rs"]
mod timekeeper;
#[allow(dead_code)]
#[path = "../../../rust/src/torrents.rs"]
mod torrents;
#[allow(dead_code)]
#[path = "../../../rust/src/watching.rs"]
mod watching;
#[allow(dead_code)]
#[path = "../../../rust/src/web.rs"]
mod web;

mod app;
mod folders;
mod own_files;
#[cfg(target_os = "android")]
mod phone;
mod pictures;
mod player;
mod shell;
#[cfg(target_os = "android")]
mod updates;
mod view;

pub use app::{App, Start};
