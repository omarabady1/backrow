//! How loud this person plays movies, kept between starts in sound.json.

use crate::addons::write_whole;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sound {
    /// 0 to 100, as mpv counts it.
    pub volume: f64,
    pub muted: bool,
}

impl Default for Sound {
    fn default() -> Sound {
        Sound {
            volume: 100.0,
            muted: false,
        }
    }
}

pub fn file(data: &Path) -> PathBuf {
    data.join("sound.json")
}

impl Sound {
    /// None when it was never changed.
    pub fn open_in(data: &Path) -> Option<Sound> {
        let sound: Sound = serde_json::from_slice(&std::fs::read(file(data)).ok()?).ok()?;
        (0.0..=100.0).contains(&sound.volume).then_some(sound)
    }

    /// Best effort: without it the next start is as loud as this one was.
    pub fn save_in(&self, data: &Path) {
        if let Ok(json) = serde_json::to_vec(self) {
            write_whole(&file(data), &json).ok();
        }
    }
}
