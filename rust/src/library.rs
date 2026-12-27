//! The settings and the list of downloads, in backrow.json, in the released app's format.
//!
//! Each torrent downloads into a folder of its own in the movies folder and never moves, so the
//! same movie always carries on from what's there. When its party ends, a download is kept (with
//! "always keep" on) or waits for an answer, and is deleted after 7 days without one. What the
//! person asked to download (see `downloads.rs`) is always kept.

use crate::addons::write_whole;
use crate::sync::now_ms;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const DELETE_AFTER_MS: u64 = 7 * 24 * 60 * 60 * 1000;
/// Download speeds to pick from, in KB/s: none, 100, 50, 20, 10, 5 and 2 Mbps.
pub const DOWNLOAD_LIMITS: [u32; 7] = [0, 12_500, 6250, 2500, 1250, 625, 250];
/// Torrents send 16 KB at a time, so a lower limit would stop them altogether.
pub const LOWEST_UPLOAD: u32 = 16;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(rename = "uploadLimitKBps")]
    pub upload_limit: u32,
    /// 0 is no limit.
    #[serde(rename = "downloadLimitKBps")]
    pub download_limit: u32,
    #[serde(rename = "alwaysKeep")]
    pub always_keep: bool,
    /// None until the person picks one.
    #[serde(rename = "downloadFolder")]
    pub folder: Option<PathBuf>,
    /// The next episode starts at the end of one, without being asked to.
    #[serde(rename = "nextByItself")]
    pub next_by_itself: bool,
    /// Finds out where a movie's intro and credits are, for a button past them.
    #[serde(rename = "skipButtons")]
    pub skip_buttons: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            upload_limit: 50,
            download_limit: 0,
            always_keep: false,
            folder: None,
            next_by_itself: true,
            skip_buttons: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// In use by a party.
    Active,
    /// Waiting for an answer: keep or delete.
    Pending,
    Kept,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub info_hash: String,
    pub name: String,
    pub state: State,
    /// How much of it is here.
    pub size_bytes: u64,
    pub ended_at: Option<u64>,
    pub delete_at: Option<u64>,
    pub dir: PathBuf,
    /// The person kept it, and it stays kept when it's watched again.
    pub in_kept: bool,
    /// The files played from it, by number, and how much of them is here, 0 to 1.
    #[serde(default)]
    pub opened_files: Vec<usize>,
    #[serde(default)]
    pub progress: Option<f64>,
}

/// How much of a torrent was here when its party ended.
#[derive(Clone, Copy, Debug)]
pub struct Here {
    pub bytes: u64,
    pub progress: f64,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    pub settings: Settings,
    pub downloads: Vec<Download>,
}

pub struct Library {
    file: PathBuf,
    /// The movies folder until the person picks one.
    suggested: PathBuf,
    saved: Mutex<Saved>,
    changes: AtomicU64,
    /// Those that are on their way out, which can take a moment.
    deleting: Mutex<HashSet<String>>,
}

pub fn file(data: &Path) -> PathBuf {
    data.join("backrow.json")
}

fn now() -> u64 {
    now_ms() as u64
}

impl Saved {
    /// The place in the list of a torrent that a file of is wanted from. A new one gets a folder
    /// of its own in `folder`.
    fn claim(&mut self, folder: &Path, info_hash: &str, name: &str, file: usize) -> usize {
        let known = self.downloads.iter().position(|d| d.info_hash == info_hash);
        let at = known.unwrap_or_else(|| {
            let taken = |dir: &Path| {
                let lower = |dir: &Path| dir.to_string_lossy().to_lowercase();
                dir.exists() || self.downloads.iter().any(|d| lower(&d.dir) == lower(dir))
            };
            let name = folder_name(name);
            let dir = std::iter::once(folder.join(&name))
                .chain((2..).map(|n| folder.join(format!("{name} ({n})"))))
                .find(|dir| !taken(dir))
                .expect("some number is free");
            self.downloads.push(Download {
                info_hash: info_hash.into(),
                name: String::new(),
                state: State::Kept,
                size_bytes: 0,
                ended_at: None,
                delete_at: None,
                dir,
                in_kept: false,
                opened_files: Vec::new(),
                progress: None,
            });
            self.downloads.len() - 1
        });
        let download = &mut self.downloads[at];
        download.name = name.into();
        if !download.opened_files.contains(&file) {
            download.opened_files.push(file);
        }
        at
    }
}

impl Library {
    pub fn open(data: &Path, suggested: PathBuf) -> Library {
        let file = file(data);
        let mut saved: Saved = std::fs::read(&file)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default();
        // One that's still in use means the app stopped mid-party. That party is over.
        let always_keep = saved.settings.always_keep;
        for download in &mut saved.downloads {
            if download.state == State::Active {
                download.end(always_keep, now());
            }
        }
        Library {
            file,
            suggested,
            saved: Mutex::new(saved),
            changes: AtomicU64::new(0),
            deleting: Mutex::default(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Saved> {
        self.saved.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Goes up with every change.
    pub fn changes(&self) -> u64 {
        self.changes.load(Ordering::Relaxed)
    }

    fn save(&self, saved: &Saved) -> Result<(), String> {
        self.changes.fetch_add(1, Ordering::Relaxed);
        let json = serde_json::to_vec_pretty(saved).map_err(|e| e.to_string())?;
        write_whole(&self.file, &json).map_err(|e| format!("Couldn't save that: {e}"))
    }

    pub fn settings(&self) -> Settings {
        self.lock().settings.clone()
    }

    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<(), String> {
        let mut saved = self.lock();
        change(&mut saved.settings);
        saved.settings.upload_limit = saved.settings.upload_limit.max(LOWEST_UPLOAD);
        self.save(&saved)
    }

    /// Where new downloads go.
    pub fn folder(&self) -> PathBuf {
        let folder = self.lock().settings.folder.clone();
        folder.unwrap_or_else(|| self.suggested.clone())
    }

    /// Changes the movies folder, after checking that a movie can be saved in it.
    pub fn set_folder(&self, folder: PathBuf) -> Result<(), String> {
        let trial = folder.join(format!("backrow-{}", now()));
        // Android takes only some kinds of files in some folders.
        std::fs::create_dir_all(&trial)
            .and_then(|()| std::fs::write(trial.join("trial.part"), ""))
            .and_then(|()| std::fs::remove_dir_all(&trial))
            .map_err(|e| format!("BackRow can't save movies there: {e}"))?;
        self.change_settings(|settings| settings.folder = Some(folder))
    }

    /// Newest first.
    pub fn downloads(&self) -> Vec<Download> {
        let mut all = self.lock().downloads.clone();
        all.retain(|download| !self.is_deleting(&download.info_hash));
        all.reverse();
        all
    }

    pub fn is_deleting(&self, info_hash: &str) -> bool {
        self.deleting.lock().unwrap().contains(info_hash)
    }

    pub fn set_deleting(&self, info_hash: &str, on: bool) {
        let mut deleting = self.deleting.lock().unwrap();
        if on {
            deleting.insert(info_hash.into());
        } else {
            deleting.remove(info_hash);
        }
    }

    pub fn download(&self, info_hash: &str) -> Option<Download> {
        let saved = self.lock();
        let found = saved.downloads.iter().find(|d| d.info_hash == info_hash);
        found.cloned()
    }

    /// A party starts using a torrent. Returns the folder it downloads into: the one it has, or a
    /// new one with its name. Never one that was there already, because deleting the download
    /// deletes its folder.
    pub fn start(&self, info_hash: &str, name: &str, file: usize) -> PathBuf {
        let folder = self.folder();
        let mut saved = self.lock();
        let at = saved.claim(&folder, info_hash, name, file);
        let download = &mut saved.downloads[at];
        download.state = State::Active;
        (download.ended_at, download.delete_at) = (None, None);
        let dir = download.dir.clone();
        self.save(&saved).ok();
        dir
    }

    /// The person asked to download this, so it's kept. Returns the folder for it, as `start` does.
    /// `id` is a torrent's info hash, or stands for a link.
    pub fn take(&self, id: &str, name: &str, file: usize) -> PathBuf {
        let folder = self.folder();
        let mut saved = self.lock();
        let at = saved.claim(&folder, id, name, file);
        let download = &mut saved.downloads[at];
        if download.state != State::Active {
            download.state = State::Kept;
        }
        (download.in_kept, download.delete_at) = (true, None);
        let dir = download.dir.clone();
        self.save(&saved).ok();
        dir
    }

    /// Deletes one of a download's movies, and with the last of them its whole folder.
    pub fn delete_movie(&self, id: &str, file: usize, path: Option<&Path>) -> Result<(), String> {
        let Some(download) = self.download(id) else {
            return Ok(());
        };
        if download.opened_files.iter().all(|opened| *opened == file) {
            return self.delete(id);
        }
        if let Some(path) = path.filter(|path| path.starts_with(&download.dir)) {
            again(|| std::fs::remove_file(path)).map_err(|e| format!("Couldn't delete it: {e}"))?;
        }
        let mut saved = self.lock();
        if let Some(download) = saved.downloads.iter_mut().find(|d| d.info_hash == id) {
            download.opened_files.retain(|opened| *opened != file);
        }
        self.save(&saved)
    }

    /// How much of a movie in use is here now, for the list to know if the PC goes off meanwhile.
    pub fn note(&self, info_hash: &str, here: Here) {
        let mut saved = self.lock();
        let mut all = saved.downloads.iter_mut();
        let is_growing = |d: &Download| d.state == State::Active || d.in_kept;
        let found = all.find(|d| d.info_hash == info_hash && is_growing(d));
        if let Some(download) = found.filter(|d| d.size_bytes != here.bytes) {
            (download.size_bytes, download.progress) = (here.bytes, Some(here.progress));
            self.save(&saved).ok();
        }
    }

    /// The party using a torrent is over. `here` is None when that isn't known, because what was
    /// there was still being looked through. Returns the download if it waits for an answer now.
    pub fn end(&self, info_hash: &str, here: Option<Here>) -> Option<Download> {
        let mut saved = self.lock();
        let always_keep = saved.settings.always_keep;
        let at = saved
            .downloads
            .iter()
            .position(|d| d.info_hash == info_hash && d.state == State::Active)?;
        let download = &mut saved.downloads[at];
        if let Some(here) = here {
            (download.size_bytes, download.progress) = (here.bytes, Some(here.progress));
        }
        let nothing = here.map_or(!download.dir.exists(), |here| here.bytes == 0);
        if nothing && !download.in_kept {
            // Nothing worth asking about.
            let dir = saved.downloads.remove(at).dir;
            self.save(&saved).ok();
            drop(saved);
            delete_folder(&dir).ok();
            return None;
        }
        download.end(always_keep, now());
        let ended = download.clone();
        self.save(&saved).ok();
        (ended.state == State::Pending).then_some(ended)
    }

    pub fn keep(&self, info_hash: &str) -> Result<(), String> {
        let mut saved = self.lock();
        let found = saved
            .downloads
            .iter_mut()
            .find(|d| d.info_hash == info_hash && d.state != State::Active);
        if let Some(download) = found {
            (download.state, download.in_kept, download.delete_at) = (State::Kept, true, None);
        }
        self.save(&saved)
    }

    /// Deletes a download and its files. It stays on the list if they can't be.
    pub fn delete(&self, info_hash: &str) -> Result<(), String> {
        let Some(download) = self.download(info_hash) else {
            return Ok(());
        };
        if download.state == State::Active {
            return Err("A party is using it.".into());
        }
        delete_folder(&download.dir).map_err(|e| format!("Couldn't delete it: {e}"))?;
        let mut saved = self.lock();
        saved.downloads.retain(|d| d.info_hash != info_hash);
        self.save(&saved)
    }

    /// Deletes the downloads whose time is up.
    pub fn sweep(&self) {
        self.sweep_at(now());
    }

    fn sweep_at(&self, now: u64) {
        let late =
            |d: &Download| d.state == State::Pending && d.delete_at.is_some_and(|at| at <= now);
        let late: Vec<String> = {
            let saved = self.lock();
            let late = saved.downloads.iter().filter(|d| late(d));
            late.map(|d| d.info_hash.clone()).collect()
        };
        for info_hash in late {
            // One that can't be deleted now is tried again the next time.
            self.delete(&info_hash).ok();
        }
    }
}

impl Download {
    fn end(&mut self, always_keep: bool, now: u64) {
        self.ended_at = Some(now);
        if always_keep || self.in_kept {
            (self.state, self.in_kept, self.delete_at) = (State::Kept, true, None);
        } else {
            self.state = State::Pending;
            self.delete_at = Some(now + DELETE_AFTER_MS);
        }
    }

    /// "1.4 GB, 45% downloaded"
    pub fn how_much(&self) -> String {
        let size = size(self.size_bytes);
        match self.progress {
            Some(part) if part >= 1.0 => format!("{size}, fully downloaded"),
            Some(part) => format!("{size}, {:.0}% downloaded", (part * 100.0).floor()),
            // The PC went off before anything was noted.
            None if self.size_bytes == 0 => "Unfinished".into(),
            None => size,
        }
    }
}

pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.0;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0)
    } else {
        format!("{megabytes:.0} MB")
    }
}

fn delete_folder(dir: &Path) -> std::io::Result<()> {
    again(|| std::fs::remove_dir_all(dir))
}

/// Deletes something. The player may take a moment to let go of the movie.
fn again(delete: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    let mut tries = 0;
    loop {
        match delete() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) if tries < 8 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(250));
            }
            done => return done,
        }
    }
}

/// A folder name for a movie: its name without the video's ending, safe on Windows.
pub fn folder_name(name: &str) -> String {
    let name = match name.rsplit_once('.') {
        Some((start, end)) if crate::protocol::is_video_ending(end) => start,
        _ => name,
    };
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words: Vec<&str> = clean.split_whitespace().collect();
    let short: String = words.join(" ").chars().take(120).collect();
    let short = short.trim_end_matches(['.', ' ']);
    if short.is_empty() {
        "Movie".into()
    } else {
        short.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(folder: &Path) -> Library {
        Library::open(&folder.join("data"), folder.join("movies"))
    }

    const SOME: Option<Here> = Some(Here {
        bytes: 5_000_000,
        progress: 0.456,
    });

    /// A download with a file in its folder.
    fn play(library: &Library, hash: &str, name: &str) -> PathBuf {
        let dir = library.start(hash, name, 0);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mkv"), "movie").unwrap();
        dir
    }

    #[test]
    fn asks_and_deletes_after_a_week() {
        let folder = tempfile::tempdir().unwrap();
        let library = library(folder.path());
        let dir = play(&library, "aa", "Charade: 1963.mkv");
        assert_eq!(dir, folder.path().join("movies").join("Charade 1963"));
        let asked = library.end("aa", SOME).unwrap();
        assert_eq!(asked.how_much(), "5 MB, 45% downloaded");
        library.sweep_at(now() + DELETE_AFTER_MS - 10_000);
        assert!(dir.exists());
        library.sweep_at(now() + DELETE_AFTER_MS + 10_000);
        assert!(!dir.exists() && library.downloads().is_empty());
    }

    #[test]
    fn what_is_kept_stays_kept_and_carries_on() {
        let folder = tempfile::tempdir().unwrap();
        let first = library(folder.path());
        let dir = play(&first, "aa", "Charade");
        first.end("aa", SOME);
        first.keep("aa").unwrap();
        // Read again, as after a restart.
        let again = library(folder.path());
        assert_eq!(again.start("aa", "Charade", 1), dir);
        assert!(again.end("aa", SOME).is_none());
        again.sweep_at(u64::MAX);
        let kept = again.download("aa").unwrap();
        assert_eq!((kept.state, kept.opened_files), (State::Kept, vec![0, 1]));
        assert!(dir.exists());
    }

    #[test]
    fn deletes_what_was_asked_for_one_movie_at_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let library = library(folder.path());
        let dir = library.take("aa", "Night Shift", 1);
        assert_eq!(library.take("aa", "Night Shift", 2), dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (first, second) = (dir.join("1.mkv"), dir.join("2.mkv"));
        std::fs::write(&first, "movie").unwrap();
        std::fs::write(&second, "movie").unwrap();
        // A party watches one of them, and nobody's asked about it at the end.
        library.start("aa", "Night Shift", 1);
        assert!(library.end("aa", SOME).is_none());
        library.sweep_at(u64::MAX);
        library.delete_movie("aa", 1, Some(&first)).unwrap();
        assert!(!first.exists() && second.exists());
        // It's off the list before its files are gone.
        library.set_deleting("aa", true);
        assert!(library.downloads().is_empty());
        library.delete_movie("aa", 2, Some(&second)).unwrap();
        library.set_deleting("aa", false);
        assert!(!dir.exists() && library.downloads().is_empty());
    }

    #[test]
    fn never_uses_a_folder_that_was_there() {
        let folder = tempfile::tempdir().unwrap();
        let library = library(folder.path());
        let own = folder.path().join("movies").join("Charade");
        std::fs::create_dir_all(&own).unwrap();
        assert_eq!(
            play(&library, "aa", "Charade"),
            own.with_file_name("Charade (2)")
        );
        assert_eq!(
            play(&library, "bb", "charade"),
            own.with_file_name(if cfg!(windows) {
                "charade (3)"
            } else {
                "charade"
            })
        );
        library.end("aa", SOME);
        library.delete("aa").unwrap();
        assert!(own.exists());
    }

    #[test]
    fn nothing_downloaded_leaves_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let library = library(folder.path());
        let dir = play(&library, "aa", "Charade");
        let nothing = Here {
            bytes: 0,
            progress: 0.0,
        };
        assert!(library.end("aa", Some(nothing)).is_none());
        assert!(!dir.exists() && library.downloads().is_empty());
    }

    #[test]
    fn knows_how_much_was_here_when_the_pc_went_off() {
        let folder = tempfile::tempdir().unwrap();
        let before = library(folder.path());
        play(&before, "aa", "Charade");
        before.note("aa", SOME.unwrap());
        let after = library(folder.path());
        // It's over, so what's still on its way about it doesn't count.
        after.note(
            "aa",
            Here {
                bytes: 1,
                progress: 0.1,
            },
        );
        let ended = after.download("aa").unwrap();
        assert_eq!(ended.how_much(), "5 MB, 45% downloaded");
    }

    /// Left while what was there was still being looked through.
    #[test]
    fn keeps_what_it_has_not_looked_at() {
        let folder = tempfile::tempdir().unwrap();
        let library = library(folder.path());
        let dir = play(&library, "aa", "Charade");
        library.end("aa", SOME);
        library.start("aa", "Charade", 0);
        let ended = library.end("aa", None).unwrap();
        assert_eq!(ended.size_bytes, 5_000_000);
        assert!(dir.exists());
    }

    #[test]
    fn a_party_cut_short_is_over_at_the_next_start() {
        let folder = tempfile::tempdir().unwrap();
        play(&library(folder.path()), "aa", "Charade");
        let again = library(folder.path());
        assert_eq!(again.downloads()[0].state, State::Pending);
        again.change_settings(|s| s.always_keep = true).unwrap();
        again.start("aa", "Charade", 0);
        assert!(again.end("aa", SOME).is_none());
        assert_eq!(again.downloads()[0].state, State::Kept);
    }

    #[test]
    fn reads_the_released_apps_list() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let list = r#"{"settings":{"uploadLimitKBps":80,"downloadLimitKBps":2500,"alwaysKeep":true,
            "downloadFolder":"D:\\Movies"},"downloads":[{"infoHash":"aa","name":"Charade",
            "state":"kept","sizeBytes":7,"endedAt":1797978366821,"deleteAt":null,"dir":"D:\\Movies\\Charade",
            "inKept":true}]}"#;
        std::fs::write(data.join("backrow.json"), list).unwrap();
        let library = library(folder.path());
        assert_eq!(library.settings().download_limit, 2500);
        assert_eq!(library.folder(), PathBuf::from("D:\\Movies"));
        assert!(library.download("aa").unwrap().in_kept);
    }
}
