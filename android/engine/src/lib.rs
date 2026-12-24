//! The Rust part of the Android app: mpv playing the movie, the room, and staying in step with it.
//! The room, its messages, the clock and mpv are the Windows app's own files.

#[path = "../../../rust/src/mpv.rs"]
#[allow(dead_code)]
mod mpv;
#[path = "../../../rust/src/protocol.rs"]
#[allow(dead_code)]
pub mod protocol;
#[path = "../../../rust/src/room.rs"]
#[allow(dead_code)]
pub mod room;
#[path = "../../../rust/src/sync.rs"]
#[allow(dead_code)]
pub mod sync;
#[path = "../../../rust/src/web.rs"]
#[allow(dead_code)]
mod web;

mod engine;
#[cfg(target_os = "android")]
mod phone;

pub use engine::{Command, Engine, Person, RoomView, Snapshot, Track};

/// The parts of the Windows app's modules that the shared files name.
mod subtitles {
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub enum Language {
        #[serde(rename = "ar")]
        Arabic,
        #[serde(rename = "en")]
        English,
    }

    #[derive(Clone, Debug, PartialEq)]
    #[allow(dead_code)]
    pub enum Choice {
        Off,
        File {
            stream: u32,
        },
        Online {
            id: String,
            language: Language,
            release: String,
        },
    }
}

mod torrents {
    pub const VIDEO_EXTENSIONS: [&str; 10] = [
        "mkv", "mp4", "m4v", "webm", "avi", "mov", "ts", "m2ts", "wmv", "mpg",
    ];
}
