//! The movies and episodes the person asked to download, in downloads.json. Unlike what a party
//! downloads, these go on whether they're watched or not, carry on after BackRow was closed, and
//! stay until they're deleted. The files are in the library's folders (see `library.rs`).
//!
//! Torrents download in `torrents.rs`, and links here, each on a thread of its own. `follow` is
//! called about twice a second: it starts and stops them, and sees how far they are.

use crate::addon_parse::StreamSource;
use crate::addons::{Addons, write_whole};
use crate::engine::{last_part, wanted_file};
use crate::library::{Download, Here, Library, folder_name, size};
use crate::links::{self, Ended, NotOpened};
use crate::playing::{PickedFrom, Used, Watch, is_playing};
use crate::protocol::{Source, TitleRef, is_video_ending};
use crate::torrents::{Found, Torrents};
use crate::web::Fetch;
use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

/// How far they are is saved this often.
const SAVE_EVERY: Duration = Duration::from_secs(15);
/// How often the finished ones are looked for on the disk.
const LOOK_EVERY: Duration = Duration::from_secs(10);
/// A link's speed is the average over this long.
const SPEED_OVER: Duration = Duration::from_secs(4);
/// How many times in a row an addon is asked for another link before giving up.
const NEW_LINKS: u32 = 3;
const LONGEST_REST: Duration = Duration::from_secs(30);

/// A movie or episode to download, or that is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub watch: Watch,
    pub poster: Option<String>,
    pub from: StreamSource,
    pub picked: Option<PickedFrom>,
    /// As a room knows it. None for a torrent whose files aren't known yet.
    pub source: Option<Source>,
    /// What the library knows it by.
    pub stored: Option<String>,
    pub path: Option<PathBuf>,
    /// 0 while it isn't known.
    pub size: u64,
    pub here: u64,
    pub paused: bool,
    pub done: bool,
    /// Why it stopped.
    #[serde(default)]
    pub problem: Option<String>,
}

impl Item {
    pub fn key(&self) -> String {
        key(&self.watch)
    }

    /// How much of it is here, 0 to 1.
    pub fn part(&self) -> f64 {
        if self.done {
            return 1.0;
        }
        (self.here as f64 / self.size.max(1) as f64).min(1.0)
    }

    fn file(&self) -> usize {
        match &self.source {
            Some(Source::Torrent { file_index, .. }) => *file_index as usize,
            _ => 0,
        }
    }

    fn runs(&self) -> bool {
        !self.done && !self.paused && self.problem.is_none()
    }

    fn is_torrent(&self) -> bool {
        matches!(self.from, StreamSource::Torrent { .. })
    }
}

/// A movie or episode, by the kind and id that addons know it by.
pub fn key(watch: &Watch) -> String {
    format!("{}/{}", watch.kind, watch.id)
}

/// What a download is doing.
#[derive(Clone, Debug, PartialEq)]
pub enum Doing {
    /// Looking for people who share it, or asking the link.
    Looking,
    /// Looking through what's already here.
    Checking,
    /// The movie that's being watched goes first.
    Waiting,
    /// There's no connection it may use.
    Offline,
    Arriving {
        bytes_per_sec: u64,
        people: Option<usize>,
    },
    Paused,
    Stopped(String),
    Done,
    /// It was whole, and its file isn't there anymore.
    Gone,
}

/// A download as the pages show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub item: Item,
    pub doing: Doing,
}

/// The one of a movie or episode.
pub fn find<'a>(all: &'a [Shown], watch: &Watch) -> Option<&'a Shown> {
    let is_it = |own: &Watch| own.kind == watch.kind && own.id == watch.id;
    all.iter().find(|shown| is_it(&shown.item.watch))
}

/// Whether an addon's source is surely this movie, and not another one of the same torrent.
fn means(from: &StreamSource, source: &Source) -> bool {
    let named = match (from, source) {
        (
            StreamSource::Torrent {
                file_index: None,
                file_name,
                ..
            },
            Source::Torrent { file_name: own, .. },
        ) => file_name
            .as_ref()
            .is_some_and(|name| name.eq_ignore_ascii_case(last_part(own))),
        _ => true,
    };
    named && is_playing(from, source)
}

/// What parties downloaded: all that's kept, without what the person asked for.
pub fn from_parties(mut kept: Vec<Download>, asked: &[Shown]) -> Vec<Download> {
    kept.retain(|download| {
        let stored = Some(&download.info_hash);
        !asked
            .iter()
            .any(|shown| shown.item.stored.as_ref() == stored)
    });
    kept
}

impl Shown {
    /// Whether it can be watched: from its file, or while it arrives.
    pub fn can_play(&self) -> bool {
        !matches!(self.doing, Doing::Stopped(_) | Doing::Gone)
    }

    pub fn is_here(&self) -> bool {
        self.doing == Doing::Done
    }

    /// "1.2 of 4.1 GB", "4.1 GB" once it's whole, or nothing while that isn't known.
    pub fn amount(&self) -> String {
        match (self.item.done, self.item.size) {
            (_, 0) => String::new(),
            (true, whole) => size(whole),
            (false, whole) => format!("{} of {}", size(self.item.here), size(whole)),
        }
    }

    /// What it's doing, in a line: "27.2 Mbps, 12 min left".
    pub fn line(&self) -> String {
        match &self.doing {
            Doing::Looking if self.item.is_torrent() => "Finding people who share it".into(),
            Doing::Looking => "Getting ready".into(),
            Doing::Checking => "Checking what's already here".into(),
            Doing::Waiting => "Waits for the movie you're watching".into(),
            Doing::Offline => "Waits for the internet".into(),
            Doing::Paused => "Paused".into(),
            Doing::Stopped(why) => why.clone(),
            Doing::Done => "Downloaded".into(),
            Doing::Gone => "Its file isn't there anymore".into(),
            Doing::Arriving {
                bytes_per_sec: 0,
                people: Some(0),
            } => "Finding people who share it".into(),
            Doing::Arriving {
                bytes_per_sec: 0, ..
            } => "Getting ready".into(),
            Doing::Arriving { bytes_per_sec, .. } => {
                let left = self.item.size.saturating_sub(self.item.here);
                let speed = *bytes_per_sec as f64 * 8.0 / 1e6;
                format!("{speed:.1} Mbps, {}", time_left(left / bytes_per_sec))
            }
        }
    }
}

/// "1 h 12 min left"
fn time_left(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60).max(1);
    match (minutes / 60, minutes % 60) {
        (0, 1) => "about a minute left".into(),
        (0, minutes) => format!("{minutes} min left"),
        (hours, _) if hours >= 24 => "more than a day left".into(),
        (hours, 0) => format!("{hours} h left"),
        (hours, minutes) => format!("{hours} h {minutes} min left"),
    }
}

/// A download, and what goes on for it now.
struct Entry {
    item: Item,
    job: Option<Job>,
    /// A link's file, once it has one. The player reads what's here from it.
    saved: Arc<OnceLock<links::Saved>>,
    /// How much was here at which moment, to tell a link's speed.
    past: VecDeque<(Instant, u64)>,
    doing: Doing,
}

enum Job {
    /// Waits for a torrent's file list.
    Looking(CancellationToken, Answer),
    Torrent,
    Link(Arc<LinkJob>),
}

type Answer = Arc<Mutex<Option<Result<Found, String>>>>;

/// What a link's thread and `follow` tell each other.
#[derive(Default)]
struct LinkJob {
    stopped: AtomicBool,
    waits: AtomicBool,
    is_offline: AtomicBool,
    news: Mutex<News>,
}

#[derive(Default)]
struct News {
    /// The addon gave another link for the same video.
    url: Option<String>,
    size: Option<u64>,
    is_whole: bool,
    problem: Option<String>,
}

pub struct Downloads {
    file: PathBuf,
    library: Arc<Library>,
    addons: Arc<Addons>,
    fetch: Fetch,
    /// Newest first.
    all: Vec<Entry>,
    /// Whether they may use the connection there is.
    allowed: bool,
    /// Torrents with a movie that's being deleted. They start again after it.
    deleting: Arc<Mutex<HashSet<String>>>,
    /// What went wrong with a deletion.
    not_deleted: Arc<Mutex<Option<String>>>,
    saved_at: Instant,
    looked_at: Option<Instant>,
}

impl Entry {
    fn new(item: Item) -> Entry {
        let saved = OnceLock::new();
        if let (false, Some(path)) = (item.is_torrent(), &item.path) {
            saved.set(links::Saved::new(path.clone())).ok();
        }
        Entry {
            doing: if item.done {
                Doing::Done
            } else {
                Doing::Looking
            },
            item,
            job: None,
            saved: Arc::new(saved),
            past: VecDeque::new(),
        }
    }

    /// Bytes a second, from how much was here before.
    fn speed(&mut self) -> u64 {
        let now = Instant::now();
        self.past.push_back((now, self.item.here));
        while (self.past.get(1)).is_some_and(|(at, _)| now - *at >= SPEED_OVER) {
            self.past.pop_front();
        }
        let (since, before) = self.past[0];
        let over = (now - since).as_secs_f64();
        if over < 0.9 {
            return 0;
        }
        (self.item.here.saturating_sub(before) as f64 / over) as u64
    }

    /// Ends what goes on for it. The torrent stays ready to go on.
    fn stop(&mut self, torrents: Option<&Torrents>) {
        match self.job.take() {
            Some(Job::Looking(stop, _)) => stop.cancel(),
            Some(Job::Link(job)) => job.stopped.store(true, Ordering::Relaxed),
            Some(Job::Torrent) => {
                if let (Some(torrents), Some(hash)) = (torrents, &self.item.stored) {
                    torrents.pause_job(hash, self.item.file());
                }
            }
            None => {}
        }
        self.past.clear();
    }
}

impl Downloads {
    pub fn open(library: Arc<Library>, addons: Arc<Addons>, fetch: Fetch) -> Downloads {
        Downloads::open_in(&crate::folders::data(), library, addons, fetch)
    }

    fn open_in(
        folder: &Path,
        library: Arc<Library>,
        addons: Arc<Addons>,
        fetch: Fetch,
    ) -> Downloads {
        let file = folder.join("downloads.json");
        let items: Vec<Item> = std::fs::read(&file)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default();
        Downloads {
            file,
            library,
            addons,
            fetch,
            all: items.into_iter().map(Entry::new).collect(),
            // The phone's app says so once it knows which connection it's on.
            allowed: !cfg!(target_os = "android"),
            deleting: Arc::default(),
            not_deleted: Arc::default(),
            saved_at: Instant::now(),
            looked_at: None,
        }
    }

    /// Best effort: without it a download is forgotten when BackRow closes.
    pub fn save(&mut self) {
        self.saved_at = Instant::now();
        let items: Vec<&Item> = self.all.iter().map(|entry| &entry.item).collect();
        if let Ok(json) = serde_json::to_vec_pretty(&items) {
            write_whole(&self.file, &json).ok();
        }
        let mut told = HashSet::new();
        for item in items {
            let Some(stored) = item.stored.as_ref().filter(|id| told.insert(*id)) else {
                continue;
            };
            let same = self.all.iter().map(|entry| &entry.item);
            let same = same.filter(|item| item.stored.as_ref() == Some(stored));
            let (here, all) = same.fold((0, 0), |(here, all), item| {
                (here + item.here, all + item.size)
            });
            let progress = here as f64 / all.max(1) as f64;
            let here = Here {
                bytes: here,
                progress,
            };
            self.library.note(stored, here);
        }
    }

    pub fn shown(&self) -> Vec<Shown> {
        let show = |entry: &Entry| Shown {
            item: entry.item.clone(),
            doing: entry.doing.clone(),
        };
        self.all.iter().map(show).collect()
    }

    fn at(&mut self, key: &str) -> Option<&mut Entry> {
        self.all.iter_mut().find(|entry| entry.item.key() == key)
    }

    /// Downloads a movie or episode from this source. The person has confirmed they may.
    pub fn add(
        &mut self,
        watch: Watch,
        poster: Option<String>,
        from: StreamSource,
        picked: Option<PickedFrom>,
        torrents: Option<&Torrents>,
    ) -> Result<(), String> {
        let key = key(&watch);
        if let Some(known) = self.at(&key) {
            if known.item.from == from && known.doing != Doing::Gone {
                self.pause(&key, false, torrents);
                return Ok(());
            }
            // Another source takes the place of the one before.
            self.delete(&key, torrents)?;
        }
        let source = match &from {
            StreamSource::Url(url) => Some(Source::Url {
                url: url.clone(),
                title: Some(watch.title.clone()),
                about: Some(about(&watch)),
            }),
            StreamSource::Torrent { .. } => None,
        };
        let item = Item {
            watch,
            poster,
            from,
            picked,
            source,
            stored: None,
            path: None,
            size: 0,
            here: 0,
            paused: false,
            done: false,
            problem: None,
        };
        self.all.insert(0, Entry::new(item));
        self.save();
        Ok(())
    }

    /// Pauses a download, or goes on with it. One that stopped tries again.
    pub fn pause(&mut self, key: &str, paused: bool, torrents: Option<&Torrents>) {
        let Some(entry) = self.at(key).filter(|entry| !entry.item.done) else {
            return;
        };
        (entry.item.paused, entry.item.problem) = (paused, None);
        if paused {
            entry.stop(torrents);
            entry.doing = Doing::Paused;
        } else if entry.job.is_none() {
            entry.doing = Doing::Looking;
        }
        self.save();
    }

    /// The same for the one that's playing, if it's one of these.
    pub fn pause_playing(&mut self, source: &Source, paused: bool, torrents: Option<&Torrents>) {
        let is_it = |entry: &&Entry| entry.item.source.as_ref().is_some_and(|s| s.same(source));
        let found = self.all.iter().find(is_it).map(|entry| entry.item.key());
        if let Some(key) = found {
            self.pause(&key, paused, torrents);
        }
    }

    /// Cancels a download, or deletes one that's whole. Its file goes too.
    pub fn delete(&mut self, key: &str, torrents: Option<&Torrents>) -> Result<(), String> {
        let Some(at) = self.all.iter().position(|entry| entry.item.key() == key) else {
            return Ok(());
        };
        let stored = self.all[at].item.stored.clone();
        if let (Some(hash), Some(torrents)) = (&stored, torrents)
            && torrents.is_current(hash)
        {
            return Err("It's playing. Leave the movie first.".into());
        }
        let mut entry = self.all.remove(at);
        entry.stop(torrents);
        let Some(stored) = stored else {
            self.save();
            return Ok(());
        };
        // The others of its torrent start again once it's gone, and look at what's left.
        for other in &mut self.all {
            if other.item.stored.as_ref() == Some(&stored) {
                other.job = None;
            }
        }
        self.deleting.lock().unwrap().insert(stored.clone());
        let (library, deleting) = (self.library.clone(), self.deleting.clone());
        let (id, not_deleted) = (stored.clone(), self.not_deleted.clone());
        let file = entry.item.file();
        let path = entry.item.path.clone();
        let delete = move || {
            if let Err(problem) = library.delete_movie(&id, file, path.as_deref()) {
                *not_deleted.lock().unwrap() = Some(problem);
            }
            deleting.lock().unwrap().remove(&id);
        };
        match torrents {
            Some(torrents) if entry.item.is_torrent() => torrents.end_job(&stored, delete),
            _ => {
                std::thread::spawn(delete);
            }
        }
        self.save();
        Ok(())
    }

    /// Why a deletion didn't work, once.
    pub fn problem(&self) -> Option<String> {
        self.not_deleted.lock().unwrap().take()
    }

    pub fn allow(&mut self, allowed: bool) {
        self.allowed = allowed;
    }

    /// The file of a movie that's whole.
    pub fn whole(&self, source: &Source) -> Option<PathBuf> {
        let is_it =
            |item: &&Item| item.done && item.source.as_ref().is_some_and(|s| s.same(source));
        let item = self.all.iter().map(|entry| &entry.item).find(is_it)?;
        item.path.clone().filter(|path| path.is_file())
    }

    /// The one that's whole and from this source.
    pub fn whole_from(&self, from: &StreamSource) -> Option<Item> {
        let is_it = |item: &&Item| {
            let source = item.source.as_ref().filter(|_| item.done);
            source.is_some_and(|source| item.from == *from || means(from, source))
        };
        let item = self.all.iter().map(|entry| &entry.item).find(is_it)?;
        let is_there = item.path.as_ref().is_some_and(|path| path.is_file());
        is_there.then(|| item.clone())
    }

    /// Where a link is being saved, for the player.
    pub fn saved_link(&self, url: &str) -> Option<Arc<OnceLock<links::Saved>>> {
        let is_it =
            |entry: &&Entry| matches!(&entry.item.from, StreamSource::Url(own) if own == url);
        self.all.iter().find(is_it).map(|entry| entry.saved.clone())
    }

    /// Whether a torrent is to be downloaded, which needs `Torrents`.
    pub fn needs_torrents(&self) -> bool {
        let needs = |item: &Item| item.is_torrent() && item.runs();
        self.allowed && self.all.iter().any(|entry| needs(&entry.item))
    }

    /// Starts and stops them, and sees how far they are. `waits` has them wait for `playing`, the
    /// movie that's open. Whether there's something new to show.
    pub fn follow(
        &mut self,
        torrents: Option<&Torrents>,
        waits: bool,
        playing: Option<&Source>,
    ) -> bool {
        let before: Vec<Doing> = self.all.iter().map(|entry| entry.doing.clone()).collect();
        let amounts: Vec<u64> = self.all.iter().map(|entry| entry.item.here).collect();
        let mut news = false;
        for at in 0..self.all.len() {
            let source = self.all[at].item.source.as_ref();
            let is_playing = source.is_some_and(|own| playing.is_some_and(|p| p.same(own)));
            news |= self.follow_one(at, torrents, waits && !is_playing);
        }
        if let Some(torrents) = torrents {
            torrents.hold_jobs(waits);
            torrents.arrange();
        }
        // The disk may be asleep, and nobody should wait for it while a movie plays.
        if playing.is_none() && self.looked_at.is_none_or(|at| at.elapsed() > LOOK_EVERY) {
            self.looked_at = Some(Instant::now());
            for entry in self.all.iter_mut().filter(|entry| entry.item.done) {
                let is_there = entry.item.path.as_ref().is_some_and(|path| path.is_file());
                entry.doing = if is_there { Doing::Done } else { Doing::Gone };
            }
        }
        let moved = self.all.iter().map(|entry| entry.item.here).ne(amounts);
        if news || (moved && self.saved_at.elapsed() > SAVE_EVERY) {
            self.save();
        }
        news || moved || self.all.iter().map(|entry| &entry.doing).ne(&before)
    }

    /// Whether something changed that's worth saving now.
    fn follow_one(&mut self, at: usize, torrents: Option<&Torrents>, waits: bool) -> bool {
        let entry = &mut self.all[at];
        if entry.item.done {
            return false;
        }
        if !entry.item.runs() || !self.allowed {
            entry.stop(torrents);
            entry.doing = match &entry.item.problem {
                Some(problem) => Doing::Stopped(problem.clone()),
                None if entry.item.paused => Doing::Paused,
                None => Doing::Offline,
            };
            return false;
        }
        match &entry.job {
            None => {
                self.begin(at, torrents);
                false
            }
            Some(Job::Looking(_, answer)) => {
                let Some(answer) = answer.lock().unwrap().take() else {
                    entry.doing = Doing::Looking;
                    return false;
                };
                self.found(at, answer, torrents);
                true
            }
            Some(Job::Torrent) => self.follow_torrent(at, torrents),
            Some(Job::Link(job)) => {
                let job = job.clone();
                job.waits.store(waits, Ordering::Relaxed);
                self.follow_link(at, &job)
            }
        }
    }

    fn begin(&mut self, at: usize, torrents: Option<&Torrents>) {
        let entry = &mut self.all[at];
        let stored = entry.item.stored.clone();
        if stored.is_some_and(|stored| self.deleting.lock().unwrap().contains(&stored)) {
            return;
        }
        entry.doing = Doing::Looking;
        entry.job = match &entry.item.from {
            StreamSource::Torrent { magnet, .. } => {
                let Some(torrents) = torrents else {
                    entry.item.problem = Some("Torrents don't work here".into());
                    return;
                };
                let answer = Answer::default();
                let found = answer.clone();
                let stop = torrents.look_up(magnet.clone(), move |answer| {
                    *found.lock().unwrap() = Some(answer);
                });
                Some(Job::Looking(stop, answer))
            }
            StreamSource::Url(_) => {
                let job = Arc::new(LinkJob::default());
                let saver = LinkSaver {
                    job: job.clone(),
                    item: entry.item.clone(),
                    saved: entry.saved.clone(),
                    library: self.library.clone(),
                    addons: self.addons.clone(),
                    fetch: self.fetch.clone(),
                };
                let stored = link_id(&entry.item);
                let path = entry.item.path.clone();
                if path.is_none() {
                    // Its folder is there from the start. The file gets its name from the link.
                    self.library.take(&stored, &entry.item.watch.title, 0);
                }
                entry.item.stored = Some(stored);
                std::thread::spawn(move || saver.run());
                Some(Job::Link(job))
            }
        };
    }

    /// A torrent's file list is here.
    fn found(&mut self, at: usize, answer: Result<Found, String>, torrents: Option<&Torrents>) {
        let entry = &mut self.all[at];
        entry.job = None;
        let (found, torrents) = match (answer, torrents) {
            (Ok(found), Some(torrents)) => (found, torrents),
            (Err(problem), _) => {
                entry.item.problem = Some(problem);
                return;
            }
            _ => return,
        };
        let StreamSource::Torrent {
            file_index,
            file_name,
            ..
        } = &entry.item.from
        else {
            return;
        };
        let file = wanted_file(&found.videos, *file_index, file_name.as_deref());
        let Some(video) = found.videos.iter().find(|video| video.index == file) else {
            return;
        };
        entry.item.source = Some(Source::Torrent {
            magnet: found.magnet.clone(),
            info_hash: found.info_hash.clone(),
            file_index: file as u32,
            file_name: last_part(&video.name).to_string(),
            file_size: video.size,
            about: Some(about(&entry.item.watch)),
        });
        entry.item.size = video.size;
        entry.item.stored = Some(found.info_hash.clone());
        let folder = self.library.take(&found.info_hash, &found.name, file);
        torrents.start_job(found, file, folder);
        entry.job = Some(Job::Torrent);
        entry.doing = Doing::Checking;
    }

    fn follow_torrent(&mut self, at: usize, torrents: Option<&Torrents>) -> bool {
        let entry = &mut self.all[at];
        let (Some(torrents), Some(hash)) = (torrents, entry.item.stored.clone()) else {
            return false;
        };
        let file = entry.item.file();
        let Some(going) = torrents.going(&hash, file) else {
            return false;
        };
        if let Some(problem) = going.problem {
            entry.stop(Some(torrents));
            entry.item.problem = Some(explain(&problem));
            return true;
        }
        if going.checking {
            entry.doing = Doing::Checking;
            return false;
        }
        entry.item.here = going.here.min(entry.item.size);
        entry.doing = if going.waits {
            Doing::Waiting
        } else {
            Doing::Arriving {
                bytes_per_sec: going.bytes_per_sec,
                people: Some(going.people),
            }
        };
        let Some(path) = going.path.filter(|_| going.here >= entry.item.size) else {
            return false;
        };
        (entry.item.path, entry.item.done, entry.job) = (Some(path), true, None);
        entry.doing = Doing::Done;
        let of_it = |entry: &Entry| entry.item.stored.as_ref() == Some(&hash) && !entry.item.done;
        if self.all.iter().any(of_it) {
            torrents.pause_job(&hash, file);
        } else {
            torrents.end_job(&hash, || ());
        }
        true
    }

    fn follow_link(&mut self, at: usize, job: &LinkJob) -> bool {
        let entry = &mut self.all[at];
        let mut news = std::mem::take(&mut *job.news.lock().unwrap());
        if let Some(url) = news.url.take() {
            entry.item.use_url(url);
        }
        let is_new = news.size.is_some() || news.is_whole || news.problem.is_some();
        if let Some(size) = news.size {
            entry.item.size = size;
        }
        if let Some(saved) = entry.saved.get() {
            entry.item.path = Some(saved.path.clone());
            entry.item.here = saved.here();
        }
        let speed = entry.speed();
        entry.doing = if job.waits.load(Ordering::Relaxed) {
            Doing::Waiting
        } else if job.is_offline.load(Ordering::Relaxed) {
            Doing::Offline
        } else if entry.item.size == 0 {
            Doing::Looking
        } else {
            Doing::Arriving {
                bytes_per_sec: speed,
                people: None,
            }
        };
        if news.is_whole {
            entry.item.done = true;
            (entry.job, entry.doing) = (None, Doing::Done);
        } else if news.problem.is_some() {
            entry.job = None;
            entry.item.problem = news.problem;
        }
        is_new
    }

    /// Before a link that's here is played: friends get the link, which may have expired. Returns
    /// a way to get one that works.
    pub fn freshen(&self, item: &Item) -> impl FnOnce() -> Option<String> + Send + use<> {
        let (item, addons, fetch) = (item.clone(), self.addons.clone(), self.fetch.clone());
        move || {
            let StreamSource::Url(url) = &item.from else {
                return None;
            };
            match links::try_open(url, |address| addons.is_own(address), &fetch) {
                Err(NotOpened::ForGood(_)) => another_link(&item, &addons).ok().flatten(),
                _ => None,
            }
        }
    }

    pub fn use_url(&mut self, key: &str, url: String) -> Option<Item> {
        let entry = self.at(key)?;
        entry.item.use_url(url);
        let item = entry.item.clone();
        self.save();
        Some(item)
    }

    /// Everything stops, as far as it got.
    pub fn close(&mut self) {
        for entry in &mut self.all {
            if let Some(Job::Link(job)) = &entry.job {
                job.stopped.store(true, Ordering::Relaxed);
            }
        }
        self.save();
    }
}

impl Item {
    /// The addon gave another link for the same video.
    fn use_url(&mut self, new: String) {
        if let Some(Source::Url { url, .. }) = &mut self.source {
            url.clone_from(&new);
        }
        self.from = StreamSource::Url(new);
    }
}

fn about(watch: &Watch) -> TitleRef {
    TitleRef {
        kind: watch.kind.clone(),
        id: watch.id.clone(),
    }
}

/// What the library knows a link's video by.
fn link_id(item: &Item) -> String {
    format!("link:{}", item.key())
}

/// What a torrent says when it stops, for people to read.
fn explain(problem: &str) -> String {
    // Linux and Windows each have a number for a full disk.
    let is_full = ["os error 28", "os error 112"];
    if is_full.iter().any(|full| problem.contains(full)) {
        return FULL.into();
    }
    // The first line has it, and the rest is where in the program.
    let first = problem.lines().next().unwrap_or_default();
    format!("It stopped: {first}")
}

const FULL: &str = "There's no room left. Make some, then try again.";

/// Another link for the same video, from the addon that gave the first. An error means that it
/// couldn't be asked.
fn another_link(item: &Item, addons: &Addons) -> Result<Option<String>, String> {
    let (Some(picked), Some(source)) = (&item.picked, &item.source) else {
        return Ok(None);
    };
    let watch = &item.watch;
    let answer = addons.streams(&picked.addon_id, &watch.kind, &watch.id)?;
    let used = Used::of(source, item.picked.clone());
    let at = used.find(&picked.addon_id, &answer.streams);
    Ok(at.and_then(|at| match &answer.streams[at].from {
        StreamSource::Url(url) => Some(url.clone()),
        StreamSource::Torrent { .. } => None,
    }))
}

/// Saves a link's video, on a thread of its own.
struct LinkSaver {
    job: Arc<LinkJob>,
    item: Item,
    saved: Arc<OnceLock<links::Saved>>,
    library: Arc<Library>,
    addons: Arc<Addons>,
    fetch: Fetch,
}

impl LinkSaver {
    fn run(mut self) {
        // Tries in a row without the internet, and with links that didn't work.
        let (mut tries, mut new_links) = (0, 0);
        while !self.is_stopped() {
            if self.job.waits.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
            let before = self.saved.get().map_or(0, links::Saved::here);
            let ended = self.try_once();
            if self.saved.get().map_or(0, links::Saved::here) > before {
                (tries, new_links) = (0, 0);
            }
            let why = match ended {
                Ok(Ended::Whole) => return self.job.news.lock().unwrap().is_whole = true,
                Ok(Ended::Stopped) => return,
                Ok(Ended::NotSaved(e)) => return self.fail(explain(&e.to_string())),
                Ok(Ended::Dropped) | Err(NotOpened::ForNow(_)) => {
                    self.rest(&mut tries);
                    continue;
                }
                Ok(Ended::Gone) => "The link stopped working.".to_string(),
                Err(NotOpened::ForGood(why)) => why,
            };
            new_links += 1;
            match another_link(&self.item, &self.addons) {
                Ok(Some(url)) if new_links <= NEW_LINKS => {
                    self.job.news.lock().unwrap().url = Some(url.clone());
                    self.item.use_url(url);
                }
                Err(_) if new_links <= NEW_LINKS => self.rest(&mut tries),
                _ => return self.fail(why),
            }
        }
    }

    fn is_stopped(&self) -> bool {
        self.job.stopped.load(Ordering::Relaxed)
    }

    fn fail(&self, why: String) {
        self.job.news.lock().unwrap().problem = Some(why);
    }

    /// Waits before another try, longer each time.
    fn rest(&self, tries: &mut u32) {
        if self.job.waits.load(Ordering::Relaxed) {
            return;
        }
        *tries += 1;
        // A connection that only dropped is back at once.
        self.job.is_offline.store(*tries > 1, Ordering::Relaxed);
        let long = Duration::from_secs(1 << (*tries).min(5)).min(LONGEST_REST);
        let until = Instant::now() + long;
        while Instant::now() < until && !self.is_stopped() {
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn try_once(&mut self) -> Result<Ended, NotOpened> {
        let StreamSource::Url(url) = &self.item.from else {
            return Ok(Ended::Stopped);
        };
        let link = links::try_open(url, |address| self.addons.is_own(address), &self.fetch)?;
        self.job.is_offline.store(false, Ordering::Relaxed);
        let saved = self.saved.get_or_init(|| {
            let title = &self.item.watch.title;
            let folder = self.library.take(&link_id(&self.item), title, 0);
            links::Saved::new(folder.join(file_name(title, link.name.as_deref())))
        });
        if let Some(folder) = saved.path.parent()
            && let Err(e) = std::fs::create_dir_all(folder)
        {
            return Ok(Ended::NotSaved(e));
        }
        let size = std::mem::replace(&mut self.item.size, link.size);
        let is_other = size > 0 && size != link.size;
        if (is_other || saved.here() > link.size)
            && let Err(e) = saved.start_over()
        {
            return Ok(Ended::NotSaved(e));
        }
        self.job.news.lock().unwrap().size = Some(link.size);
        let limit = || u64::from(self.library.settings().download_limit) * 1024;
        Ok(links::save(
            &link,
            saved,
            &self.job.stopped,
            &self.job.waits,
            limit,
        ))
    }
}

/// The name of a link's file: the title, with the video's own ending.
fn file_name(title: &str, link: Option<&str>) -> String {
    let ending = link.and_then(|name| name.rsplit_once('.'));
    let ending = ending.map(|(_, ending)| ending.to_lowercase());
    let ending = ending.filter(|ending| is_video_ending(ending));
    format!(
        "{}.{}",
        folder_name(title),
        ending.as_deref().unwrap_or("mp4")
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::tests::answer;

    const URL: &str = "https://films.test/a/film.mkv?key=1";
    const FRESH: &str = "https://films.test/a/film.mkv?key=2";

    fn movie() -> Vec<u8> {
        (0..300_000u32).map(|i| (i % 251) as u8).collect()
    }

    /// Serves the movie by one address. The others have expired. The addon at addon.test gives
    /// that address.
    fn server(works: &'static str) -> Fetch {
        Arc::new(move |url, ask| {
            if url.host_str() == Some("addon.test") {
                let json = if url.path().ends_with("manifest.json") {
                    r#"{"id": "films", "name": "Films", "version": "1", "types": ["movie"],
                        "resources": ["stream"], "catalogs": []}"#
                        .to_string()
                } else {
                    format!(r#"{{"streams": [{{"name": "1080p", "url": "{works}"}}]}}"#)
                };
                return Ok(answer(200, None, json));
            }
            if url.as_str() != works {
                return Ok(answer(403, None, ""));
            }
            let (first, last) = ask.range.expect("a part");
            let movie = movie();
            let part = movie[first as usize..=last as usize].to_vec();
            let mut answer = answer(206, None, part);
            answer.whole = Some(movie.len() as u64);
            Ok(answer)
        })
    }

    fn open(folder: &Path, fetch: Fetch) -> Downloads {
        let library = Library::open(folder, folder.join("movies"));
        let addons = Addons::open(folder, fetch.clone());
        Downloads::open_in(folder, Arc::new(library), Arc::new(addons), fetch)
    }

    fn watch(id: &str) -> Watch {
        Watch {
            kind: "movie".into(),
            id: id.into(),
            title: "Charade (1963)".into(),
            show: None,
        }
    }

    fn picked() -> PickedFrom {
        PickedFrom {
            addon_id: "films".into(),
            group: None,
            info_hash: None,
            name: "1080p".into(),
            description: None,
        }
    }

    /// Follows them until this is so of the first.
    fn follow_until(downloads: &mut Downloads, is_so: impl Fn(&Shown) -> bool) -> Shown {
        let since = Instant::now();
        loop {
            downloads.follow(None, false, None);
            let first = downloads.shown().remove(0);
            if is_so(&first) {
                return first;
            }
            assert!(since.elapsed() < Duration::from_secs(20), "still {first:?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_link_is_downloaded_kept_and_deleted() {
        let folder = tempfile::tempdir().unwrap();
        let mut downloads = open(folder.path(), server(URL));
        let from = StreamSource::Url(URL.into());
        let add =
            |downloads: &mut Downloads| downloads.add(watch("tt1"), None, from.clone(), None, None);
        add(&mut downloads).unwrap();
        assert!(downloads.whole_from(&from).is_none());
        let done = follow_until(&mut downloads, Shown::is_here);
        let path = done.item.path.clone().unwrap();
        assert_eq!(path.file_name().unwrap(), "Charade (1963).mkv");
        assert!(std::fs::read(&path).unwrap() == movie());
        assert_eq!(done.line(), "Downloaded");

        // BackRow is started again. The library must not ask about it, or delete it.
        let mut downloads = open(folder.path(), server(URL));
        assert!(downloads.shown()[0].is_here());
        assert_eq!(
            downloads.whole_from(&from).unwrap().path,
            Some(path.clone())
        );
        let kept = downloads.library.downloads();
        assert_eq!((kept.len(), kept[0].size_bytes), (1, 300_000));
        assert!(kept[0].in_kept);
        // Asking again changes nothing.
        add(&mut downloads).unwrap();
        assert!(downloads.shown()[0].is_here());

        downloads.delete("movie/tt1", None).unwrap();
        assert!(downloads.shown().is_empty());
        let since = Instant::now();
        while path.exists() && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!path.parent().unwrap().exists());
        assert!(open(folder.path(), server(URL)).shown().is_empty());
    }

    #[test]
    fn carries_on_from_what_is_here() {
        let folder = tempfile::tempdir().unwrap();
        let mut downloads = open(folder.path(), server(URL));
        let from = StreamSource::Url(URL.into());
        downloads.add(watch("tt1"), None, from, None, None).unwrap();
        downloads.pause("movie/tt1", true, None);
        let paused = follow_until(&mut downloads, |_| true);
        assert_eq!(paused.doing, Doing::Paused);

        // Some of it came before BackRow was closed, and its bytes are marked.
        let path = folder.path().join("Some.mkv");
        std::fs::write(&path, [9; 1000]).unwrap();
        downloads.all[0].item.path = Some(path.clone());
        downloads.save();
        let mut downloads = open(folder.path(), server(URL));
        assert_eq!(follow_until(&mut downloads, |_| true).doing, Doing::Paused);
        downloads.pause("movie/tt1", false, None);
        follow_until(&mut downloads, Shown::is_here);
        let now = std::fs::read(&path).unwrap();
        assert!(now[..1000] == [9; 1000] && now[1000..] == movie()[1000..]);
    }

    #[test]
    fn gets_a_new_link_for_one_that_expired() {
        let folder = tempfile::tempdir().unwrap();
        let mut downloads = open(folder.path(), server(FRESH));
        downloads
            .addons
            .add("https://addon.test/manifest.json")
            .unwrap();
        let id = downloads.addons.list();
        let id = id
            .iter()
            .find(|addon| addon.name == "Films")
            .unwrap()
            .id
            .clone();
        let picked = PickedFrom {
            addon_id: id,
            ..picked()
        };
        let from = StreamSource::Url(URL.into());
        downloads
            .add(watch("tt1"), None, from, Some(picked), None)
            .unwrap();
        let done = follow_until(&mut downloads, Shown::is_here);
        assert_eq!(done.item.from, StreamSource::Url(FRESH.into()));
        // Friends get the one that works.
        assert_eq!(done.item.source.unwrap().key(), format!("u:{FRESH}"));
    }

    #[test]
    fn says_when_a_link_does_not_work() {
        let folder = tempfile::tempdir().unwrap();
        let mut downloads = open(folder.path(), server(FRESH));
        let from = StreamSource::Url(URL.into());
        downloads.add(watch("tt1"), None, from, None, None).unwrap();
        let stopped = follow_until(&mut downloads, |shown| shown.item.problem.is_some());
        assert!(stopped.item.problem.unwrap().contains("expired"));
        let shown = follow_until(&mut downloads, |_| true);
        assert!(!shown.can_play());
    }

    #[test]
    fn says_how_a_download_is_going() {
        let item = Item {
            watch: watch("tt1"),
            poster: None,
            from: StreamSource::Url(URL.into()),
            picked: None,
            source: None,
            stored: None,
            path: None,
            size: 4_000_000_000,
            here: 1_000_000_000,
            paused: false,
            done: false,
            problem: None,
        };
        let shown = Shown {
            item,
            doing: Doing::Arriving {
                bytes_per_sec: 1_000_000,
                people: None,
            },
        };
        assert_eq!(shown.amount(), "1.0 GB of 4.0 GB");
        assert_eq!(shown.line(), "8.0 Mbps, 50 min left");
        assert_eq!(time_left(59), "about a minute left");
        assert_eq!(time_left(3600 + 61), "1 h 2 min left");
    }

    #[test]
    fn tells_the_episodes_of_a_torrent_apart() {
        let magnet = format!("magnet:?xt=urn:btih:{}", "a".repeat(40));
        let episode = Source::Torrent {
            magnet: magnet.clone(),
            info_hash: "a".repeat(40),
            file_index: 3,
            file_name: "Night Shift/Night Shift S01E01.mkv".into(),
            file_size: 1,
            about: None,
        };
        let from = |file_index, file_name: Option<&str>| StreamSource::Torrent {
            magnet: magnet.clone(),
            file_index,
            file_name: file_name.map(Into::into),
        };
        assert!(means(&from(Some(3), None), &episode));
        assert!(!means(&from(Some(1), None), &episode));
        assert!(means(&from(None, Some("night shift s01e01.mkv")), &episode));
        assert!(!means(
            &from(None, Some("Night Shift S01E02.mkv")),
            &episode
        ));
        assert!(!means(&from(None, None), &episode));
    }
}
