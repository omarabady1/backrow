//! Watching a file of the person's own instead of downloading the room's movie: which file each
//! movie has here, and how one of another release lines up with the room's.

use crate::addons::write_whole;
use crate::own_files;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// Movies whose file is remembered.
const MOST: usize = 200;
/// Timing is nudged this far at a time, up to this much either way.
pub const DELAY_STEP_SEC: f64 = 0.5;
pub const MAX_DELAY_SEC: f64 = 600.0;
/// Copies whose lengths differ by less are the same cut.
pub const SAME_LENGTH_SEC: f64 = 1.0;
/// A film of 23.976 or 24 pictures a second released at 25 (PAL) plays 4% faster, so it's this
/// much shorter.
const SPEED_UPS: [f64; 2] = [24000.0 / 1001.0 / 25.0, 24.0 / 25.0];
/// Lengths this close to a speed-up count as one, trims and logos aside.
const SPEED_TOLERANCE: f64 = 0.003;

/// The person's file for a movie. The room only hears that it's their own, and how long it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Copy {
    pub path: PathBuf,
    pub size: u64,
    /// When it was last changed, in milliseconds.
    pub modified: u64,
    /// The person's nudge: positive shows everything that much later than it would be.
    pub delay_sec: f64,
}

impl Copy {
    pub fn of(path: &Path) -> Result<Copy, String> {
        let file = own_files::about(path).map_err(|e| format!("Couldn't open that file: {e}"))?;
        if !file.is_file() {
            return Err("That's a folder. Pick the movie file inside it.".into());
        }
        let modified = file.modified().ok();
        let modified = modified.and_then(|at| at.duration_since(UNIX_EPOCH).ok());
        Ok(Copy {
            path: path.into(),
            size: file.len(),
            modified: modified.map_or(0, |at| at.as_millis() as u64),
            delay_sec: 0.0,
        })
    }

    /// Whether the file is still where it was, and still the same one.
    pub fn is_there(&self) -> bool {
        Copy::of(&self.path).is_ok_and(|now| now.size == self.size && now.modified == self.modified)
    }
}

/// Kept in copies.json by the movie's key, the newest first.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Copies(Vec<(String, Copy)>);

fn file(folder: &Path) -> PathBuf {
    folder.join("copies.json")
}

impl Copies {
    pub fn open() -> Copies {
        Copies::open_in(&crate::folders::data())
    }

    pub fn open_in(folder: &Path) -> Copies {
        let json = std::fs::read(file(folder)).ok();
        json.and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// Best effort: without it the choice lasts until the app closes.
    pub fn save_in(&self, folder: &Path) {
        if let Ok(json) = serde_json::to_vec(self) {
            write_whole(&file(folder), &json).ok();
        }
    }

    /// Adds what the released app knew of a movie, unless something newer is known.
    pub fn add_older(&mut self, movie: &str, copy: Copy) {
        if self.of(movie).is_none() && self.0.len() < MOST {
            self.0.push((movie.into(), copy));
        }
    }

    pub fn of(&self, movie: &str) -> Option<&Copy> {
        let found = self.0.iter().find(|(known, _)| known == movie);
        found.map(|(_, copy)| copy)
    }

    pub fn set(&mut self, movie: &str, copy: Option<Copy>) {
        if self.of(movie) == copy.as_ref() {
            return;
        }
        self.0.retain(|(known, _)| known != movie);
        if let Some(copy) = copy {
            self.0.insert(0, (movie.into(), copy));
        }
        self.0.truncate(MOST);
        self.save_in(&crate::folders::data());
    }
}

/// How a copy lines up with the room, which runs on the clock of the copy it's measured against:
/// a moment in this file is `room * scale - delay`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    /// Below 1 for a sped-up copy.
    pub scale: f64,
    pub delay_sec: f64,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            scale: 1.0,
            delay_sec: 0.0,
        }
    }
}

impl Timing {
    pub fn to_file(self, room: f64) -> f64 {
        room * self.scale - self.delay_sec
    }

    pub fn to_room(self, file: f64) -> f64 {
        (file + self.delay_sec) / self.scale
    }
}

/// How a copy compares with the one the room goes by.
#[derive(Clone, Debug, PartialEq)]
pub struct Match {
    /// "the torrent", or whose copy it is.
    pub against: String,
    /// Seconds longer, or shorter below 0, once a speed-up is allowed for.
    pub gap_sec: f64,
    pub scale: f64,
}

impl Match {
    pub fn new(copy_sec: f64, against: String, their_sec: f64) -> Match {
        let scale = speed_scale(copy_sec, their_sec);
        Match {
            against,
            gap_sec: copy_sec - their_sec * scale,
            scale,
        }
    }

    pub fn is_same_cut(&self) -> bool {
        self.gap_sec.abs() < SAME_LENGTH_SEC
    }

    pub fn is_sped_up(&self) -> bool {
        self.scale != 1.0
    }
}

/// 1, unless one is a frame-rate speed-up of the other.
fn speed_scale(copy_sec: f64, their_sec: f64) -> f64 {
    if copy_sec <= 0.0 || their_sec <= 0.0 {
        return 1.0;
    }
    let ratio = copy_sec / their_sec;
    let all = SPEED_UPS.into_iter().flat_map(|up| [up, 1.0 / up]);
    let best = all.fold(1.0, |best: f64, scale| {
        if (ratio - scale).abs() < (ratio - best).abs() {
            scale
        } else {
            best
        }
    });
    if (ratio - best).abs() < SPEED_TOLERANCE {
        best
    } else {
        1.0
    }
}

/// "In step", "1.5 s later"
pub fn delay_name(seconds: f64) -> String {
    if seconds.abs() < 0.01 {
        return "In step".into();
    }
    let way = if seconds > 0.0 { "later" } else { "earlier" };
    format!("{:.1} s {way}", seconds.abs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_for_a_frame_rate_speed_up() {
        let film = 7200.0;
        let pal = Match::new(film * 0.95904, "the torrent".into(), film);
        assert!(pal.is_sped_up() && pal.is_same_cut(), "{pal:?}");
        let pal = Match::new(film * 0.96 + 5.0, "the torrent".into(), film);
        assert!(pal.is_sped_up() && !pal.is_same_cut(), "{pal:?}");
        assert!((pal.gap_sec - 5.0).abs() < 0.01);
        // The other way round, and an ordinary longer cut.
        assert!(Match::new(film, "Sam".into(), film * 0.96).scale > 1.0);
        assert_eq!(Match::new(film + 900.0, "Sam".into(), film).scale, 1.0);
        assert_eq!(Match::new(film, "Sam".into(), 0.0).scale, 1.0);
    }

    #[test]
    fn lines_up_with_the_room() {
        let timing = Timing {
            scale: 0.96,
            delay_sec: 2.0,
        };
        assert_eq!(timing.to_file(100.0), 94.0);
        assert!((timing.to_room(94.0) - 100.0).abs() < 1e-9);
    }

    #[test]
    fn notices_a_changed_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("film.mkv");
        std::fs::write(&path, "one").unwrap();
        let copy = Copy::of(&path).unwrap();
        assert!(copy.is_there());
        std::fs::write(&path, "another").unwrap();
        assert!(!copy.is_there());
        assert!(Copy::of(folder.path()).is_err());
        assert_eq!(delay_name(-1.5), "1.5 s earlier");
        assert_eq!(delay_name(0.0), "In step");
    }
}
