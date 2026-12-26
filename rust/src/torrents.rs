//! Plays a torrent while it downloads, with librqbit.
//!
//! One torrent plays at a time, and leaving its movie stops it, both ways. What was downloaded
//! stays, and the next time carries on from there. mpv reads the movie through `TorrentStream`, so
//! there's no web server in between.
//!
//! Movies the person asked to download (see `downloads.rs`) go on beside it, each a `Job`. A
//! torrent that's playing and also downloading is only opened once. `arrange` has each of them do
//! what it should.

use crate::library::{Download, Here, LOWEST_UPLOAD, Library, State};
use crate::movie_files::MovieFiles;
use crate::mpv::{ByteStream, OpenStream};
use crate::timekeeper::Parts;
use librqbit::dht::DhtPersistenceConfig;
use librqbit::limits::LimitsConfig;
use librqbit::storage::{BoxStorageFactory, StorageFactory, StorageFactoryExt, TorrentStorage};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, Magnet, ManagedTorrent,
    ManagedTorrentShared, Session, SessionOptions, TorrentMetadata,
    api::{Api, TorrentIdOrHash},
};
use std::collections::{BTreeSet, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt};
use tokio::runtime::Runtime;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// What mpv opens to play the current torrent.
pub const ADDRESS: &str = "backrow://torrent";
pub const PROTOCOL: &str = "backrow";

/// Torrents opened within this time of each other share a session.
const GOES_QUIET: Duration = Duration::from_secs(5);
/// Past this much in one go, mpv is reading ahead.
const READS_AHEAD: usize = 1024 * 1024;
pub const VIDEO_EXTENSIONS: [&str; 10] = [
    "mkv", "mp4", "m4v", "webm", "avi", "mov", "ts", "m2ts", "wmv", "mpg",
];

#[derive(Clone, Debug, PartialEq)]
pub struct TorrentFile {
    pub index: usize,
    pub name: String,
    pub size: u64,
}

/// A torrent whose file list is known.
#[derive(Clone)]
pub struct Found {
    pub info_hash: String,
    pub name: String,
    /// For the room, so friends find the same people.
    pub magnet: String,
    pub videos: Vec<TorrentFile>,
    bytes: bytes::Bytes,
    peers: Vec<std::net::SocketAddr>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    /// Looking through what's already on this PC.
    pub checking: bool,
    /// How much of the movie is here, 0 to 1.
    pub part: f64,
    pub bytes_per_sec: u64,
    pub up_bytes_per_sec: u64,
    pub people: usize,
    pub paused: bool,
}

struct Current {
    /// Later torrents have higher numbers.
    number: u64,
    handle: Arc<ManagedTorrent>,
    file: usize,
    size: u64,
    stop: CancellationToken,
    /// Where it's downloaded to. None when the person's own file is being shared: nothing
    /// downloads.
    files: Option<MovieFiles>,
}

impl Current {
    fn is_own(&self) -> bool {
        self.files.is_none()
    }

    fn is_whole(&self) -> bool {
        let here = self.handle.stats().file_progress.get(self.file).copied();
        here.unwrap_or(0) >= self.size
    }
}

/// A torrent the person asked to download movies from.
struct Job {
    found: Found,
    files: MovieFiles,
    /// The movies to get now. Without any it's paused.
    wanted: BTreeSet<usize>,
    /// Why it stopped.
    problem: Option<String>,
}

/// How the download of one movie is going.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Going {
    /// Looking through what's already on this PC.
    pub checking: bool,
    /// It has to wait for something else.
    pub waits: bool,
    pub here: u64,
    /// Where it is, once it's whole.
    pub path: Option<PathBuf>,
    pub bytes_per_sec: u64,
    pub people: usize,
    pub problem: Option<String>,
}

struct Shared {
    library: Arc<Library>,
    /// Hears of a download that waits for an answer: keep or delete.
    on_ended: Box<dyn Fn(Download) + Send + Sync>,
    paused: AtomicBool,
    data: PathBuf,
    /// Runs while torrents are being searched or downloaded, and says nothing to anyone otherwise.
    session: tokio::sync::Mutex<Option<Arc<Session>>>,
    /// How many searches and downloads were started.
    starts: AtomicU64,
    current: Mutex<Option<Current>>,
    /// By info hash.
    jobs: Mutex<HashMap<String, Job>>,
    /// The jobs wait: what's being watched needs the whole connection.
    jobs_wait: AtomicBool,
    /// Starting and stopping torrents run one at a time.
    turn: tokio::sync::Mutex<()>,
    number: AtomicU64,
    /// Reads that began before this moment are given up: the person has moved on in the movie.
    moved_on: watch::Sender<Instant>,
}

pub struct Torrents {
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
    /// Stops the search that's going on.
    stop_search: CancellationToken,
    /// Stops the download that's going on.
    stop: CancellationToken,
    /// The number of the last torrent that was told to stop.
    stopped: u64,
}

impl Torrents {
    pub fn new(
        library: Arc<Library>,
        on_ended: impl Fn(Download) + Send + Sync + 'static,
    ) -> Result<Torrents, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let shared = Shared {
            library,
            on_ended: Box::new(on_ended),
            paused: AtomicBool::new(false),
            data: crate::folders::data(),
            session: tokio::sync::Mutex::new(None),
            starts: AtomicU64::new(0),
            current: Mutex::new(None),
            jobs: Mutex::new(HashMap::new()),
            jobs_wait: AtomicBool::new(false),
            turn: tokio::sync::Mutex::new(()),
            number: AtomicU64::new(0),
            moved_on: watch::Sender::new(Instant::now()),
        };
        Ok(Torrents {
            shared: Arc::new(shared),
            runtime: Some(runtime),
            stop_search: CancellationToken::new(),
            stop: CancellationToken::new(),
            stopped: 0,
        })
    }

    fn runtime(&self) -> &Runtime {
        self.runtime.as_ref().expect("runs until it's dropped")
    }

    /// Gets the file list of a magnet link, which people sharing it have to send. Goes on until
    /// someone does, or `stop_search`. What's playing carries on.
    pub fn find(
        &mut self,
        magnet: String,
        done: impl FnOnce(Result<Found, String>) + Send + 'static,
    ) {
        self.stop_search();
        self.shared.starts.fetch_add(1, Ordering::Relaxed);
        let (shared, stop) = (self.shared.clone(), self.stop_search.clone());
        self.runtime().spawn(async move {
            tokio::select! {
                biased;
                () = stop.cancelled() => {}
                found = shared.find(magnet) => done(found),
            }
        });
    }

    /// Downloads one file of a torrent, what's being watched first. `done` is called once it can be
    /// played from `ADDRESS`.
    pub fn play(
        &mut self,
        found: Found,
        file: usize,
        done: impl FnOnce(Result<(), String>) + Send + 'static,
    ) {
        self.stop();
        self.shared.starts.fetch_add(1, Ordering::Relaxed);
        let number = self.shared.number.fetch_add(1, Ordering::Relaxed) + 1;
        let (shared, stop) = (self.shared.clone(), self.stop.clone());
        self.runtime().spawn(async move {
            let played = shared.play(found, file, number, &stop).await;
            if !stop.is_cancelled() {
                done(played);
            }
        });
    }

    /// Stops looking for people. What's playing carries on.
    pub fn stop_search(&mut self) {
        std::mem::take(&mut self.stop_search).cancel();
        self.go_quiet();
    }

    /// Stops searching, downloading and sharing. The files stay.
    pub fn stop(&mut self) {
        self.stop_all(None);
    }

    /// The same, for watching an own copy instead: what was downloaded goes, unless it was kept.
    pub fn stop_for_copy(&mut self, info_hash: &str, copy: &Path) {
        self.stop_all(Some((info_hash.into(), copy.into())));
    }

    fn stop_all(&mut self, for_copy: Option<(String, PathBuf)>) {
        self.stop_search();
        let upto = self.shared.number.load(Ordering::Relaxed);
        if self.stopped == upto && for_copy.is_none() {
            return;
        }
        self.stopped = upto;
        std::mem::take(&mut self.stop).cancel();
        let shared = self.shared.clone();
        self.runtime()
            .spawn(async move { shared.stop(upto, for_copy).await });
    }

    /// Checks a file of the person's own against a torrent's. The very same file is shared with
    /// the people downloading it, and `done` hears whether it is. It's only ever read.
    pub fn share(
        &mut self,
        magnet: String,
        file: usize,
        copy: PathBuf,
        done: impl FnOnce(bool) + Send + 'static,
    ) {
        self.shared.starts.fetch_add(1, Ordering::Relaxed);
        let number = self.shared.number.fetch_add(1, Ordering::Relaxed) + 1;
        let (shared, stop) = (self.shared.clone(), self.stop.clone());
        self.runtime().spawn(async move {
            let shares = shared.share(magnet, file, copy, number, &stop).await;
            if !stop.is_cancelled() {
                done(shares.unwrap_or_else(|e| {
                    eprintln!("{e}");
                    false
                }));
            }
        });
    }

    /// Ends the session soon, unless something is started or still going on.
    fn go_quiet(&self) {
        let starts = self.shared.starts.load(Ordering::Relaxed);
        let shared = self.shared.clone();
        self.runtime().spawn(async move {
            tokio::time::sleep(GOES_QUIET).await;
            shared.close(starts).await;
        });
    }

    /// Pauses the download or carries on with it. Another movie starts without a pause.
    pub fn pause(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
        let shared = self.shared.clone();
        self.runtime()
            .spawn(async move { shared.apply_pause().await });
    }

    /// Goes by the speed limits as they are now.
    pub fn apply_limits(&self) {
        let shared = self.shared.clone();
        self.runtime().spawn(async move {
            if let Some(session) = &*shared.session.lock().await {
                let limits = shared.limits();
                session.ratelimits.set_upload_bps(limits.upload_bps);
                session.ratelimits.set_download_bps(limits.download_bps);
            }
        });
    }

    /// Gives up a read that's been waiting since before `at`. When the person goes somewhere else
    /// in the movie, mpv only gets there after the read it's in.
    pub fn move_on(&self, at: Instant) {
        self.shared.moved_on.send_replace(at);
    }

    pub fn progress(&self) -> Option<Progress> {
        let current = self.shared.current.lock().unwrap();
        let current = current.as_ref().filter(|current| !current.is_own())?;
        let stats = current.handle.stats();
        let here = stats.file_progress.get(current.file).copied().unwrap_or(0);
        let live = stats.live.as_ref();
        Some(Progress {
            checking: matches!(
                stats.state,
                librqbit::TorrentStatsState::Initializing { .. }
            ),
            part: here as f64 / current.size.max(1) as f64,
            bytes_per_sec: live.map_or(0, |live| live.download_speed.as_bytes()),
            up_bytes_per_sec: live.map_or(0, |live| live.upload_speed.as_bytes()),
            people: live.map_or(0, |live| live.snapshot.peer_stats.live as usize),
            paused: self.shared.paused.load(Ordering::Relaxed),
        })
    }

    /// Notes how much of the current torrent is here.
    pub fn note(&self) {
        let shared = self.shared.clone();
        // The list is saved to disk, which can take a moment.
        self.runtime().spawn_blocking(move || {
            let handle = {
                let current = shared.current.lock().unwrap();
                let current = current.as_ref().filter(|current| !current.is_own());
                current.map(|current| current.handle.clone())
            };
            let Some(handle) = handle else { return };
            let info_hash = handle.info_hash().as_string();
            if let Some(here) = shared.how_much(&info_hash, &handle) {
                shared.library.note(&info_hash, here);
            }
        });
    }

    /// Gets the file list of a magnet link beside whatever else goes on, until it's cancelled.
    pub fn look_up(
        &self,
        magnet: String,
        done: impl FnOnce(Result<Found, String>) + Send + 'static,
    ) -> CancellationToken {
        self.shared.starts.fetch_add(1, Ordering::Relaxed);
        let (shared, stop) = (self.shared.clone(), CancellationToken::new());
        let stopped = stop.clone();
        self.runtime().spawn(async move {
            tokio::select! {
                biased;
                () = stopped.cancelled() => {}
                found = shared.find(magnet) => done(found),
            }
        });
        stop
    }

    /// Downloads a movie into `folder`, whether it's watched or not, until `pause_job` or
    /// `end_job`.
    pub fn start_job(&self, found: Found, file: usize, folder: PathBuf) {
        self.shared.starts.fetch_add(1, Ordering::Relaxed);
        let mut jobs = self.shared.jobs.lock().unwrap();
        let job = jobs.entry(found.info_hash.clone()).or_insert_with(|| Job {
            found,
            files: MovieFiles { folder },
            wanted: BTreeSet::new(),
            problem: None,
        });
        job.wanted.insert(file);
        job.problem = None;
        drop(jobs);
        self.arrange();
    }

    /// Leaves the movie for later. The torrent stays ready, to go on at once.
    pub fn pause_job(&self, info_hash: &str, file: usize) {
        if let Some(job) = self.shared.jobs.lock().unwrap().get_mut(info_hash) {
            job.wanted.remove(&file);
        }
        self.arrange();
    }

    /// The torrent has no more movies to download. `then` runs once its files are let go.
    pub fn end_job(&self, info_hash: &str, then: impl FnOnce() + Send + 'static) {
        self.shared.jobs.lock().unwrap().remove(info_hash);
        let (shared, info_hash) = (self.shared.clone(), info_hash.to_string());
        self.runtime().spawn(async move {
            {
                let _turn = shared.turn.lock().await;
                shared.let_go(&info_hash).await;
            }
            tokio::task::spawn_blocking(then).await.ok();
        });
        self.go_quiet();
    }

    /// Whether the jobs wait for what's being watched.
    pub fn hold_jobs(&self, wait: bool) {
        self.shared.jobs_wait.store(wait, Ordering::Relaxed);
    }

    /// Whether this torrent is the one that's open.
    pub fn is_current(&self, info_hash: &str) -> bool {
        let current = self.shared.current.lock().unwrap();
        let current = current.as_ref().filter(|current| !current.is_own());
        current.is_some_and(|current| current.handle.info_hash().as_string() == info_hash)
    }

    /// Has every torrent do what it should.
    pub fn arrange(&self) {
        let shared = self.shared.clone();
        self.runtime().spawn(async move {
            // Another is at it, and is asked again soon.
            if let Ok(_turn) = shared.turn.try_lock() {
                shared.arrange().await;
            }
        });
    }

    /// None while the torrent hasn't been opened.
    pub fn going(&self, info_hash: &str, file: usize) -> Option<Going> {
        let jobs = self.shared.jobs.lock().unwrap();
        let job = jobs.get(info_hash)?;
        if job.problem.is_some() {
            return Some(Going {
                problem: job.problem.clone(),
                ..Going::default()
            });
        }
        let (wanted, files) = (job.wanted.len().max(1), job.files.clone());
        drop(jobs);
        let session = self.shared.session.try_lock().ok()?;
        let Some(handle) = session.as_ref()?.get(hash_id(info_hash)?) else {
            // It isn't opened before it's its turn.
            return Some(Going {
                waits: true,
                ..Going::default()
            });
        };
        let stats = handle.stats();
        let live = stats.live.as_ref();
        let here = stats.file_progress.get(file).copied().unwrap_or(0);
        let path = handle.with_metadata(|torrent| {
            let size = torrent.file_infos.get(file)?.len;
            files.path(torrent, file).filter(|_| here >= size)
        });
        let is_wanted = (handle.only_files()).is_none_or(|files| files.contains(&file));
        Some(Going {
            checking: matches!(
                stats.state,
                librqbit::TorrentStatsState::Initializing { .. }
            ),
            waits: handle.is_paused() || !is_wanted,
            here,
            path: path.ok().flatten(),
            // The torrent only knows how fast all of it comes.
            bytes_per_sec: live.map_or(0, |live| live.download_speed.as_bytes()) / wanted as u64,
            people: live.map_or(0, |live| live.snapshot.peer_stats.live as usize),
            problem: stats.error,
        })
    }

    /// Lets mpv read the current torrent.
    pub fn opener(&self) -> OpenStream {
        let (shared, runtime) = (self.shared.clone(), self.runtime().handle().clone());
        Box::new(move || {
            let (handle, file, size, stop) = {
                let current = shared.current.lock().unwrap();
                let current = current.as_ref()?;
                (
                    current.handle.clone(),
                    current.file,
                    current.size,
                    current.stop.child_token(),
                )
            };
            let stream = runtime
                .block_on(async {
                    tokio::select! {
                        () = stop.cancelled() => None,
                        stream = handle.stream(file) => Some(stream),
                    }
                })?
                .ok()?;
            let cancel = stop.clone();
            let stream = TorrentStream {
                stream: Box::new(stream),
                size,
                runtime: runtime.clone(),
                stop,
                moved_on: shared.moved_on.subscribe(),
                run: 0,
            };
            Some((
                Box::new(stream) as Box<dyn ByteStream>,
                Box::new(move || cancel.cancel()) as Box<dyn Fn() + Send + Sync>,
            ))
        })
    }
}

impl Torrents {
    /// Tells which parts of the current torrent's movie are here, whenever it's called. Reading
    /// only those leaves the order the rest arrives in to mpv.
    pub fn parts(&self) -> impl Fn() -> Option<Parts> + Send + Sync + use<> {
        let (shared, runtime) = (self.shared.clone(), self.runtime().handle().clone());
        move || {
            let (handle, file, size, files) = {
                let current = shared.current.lock().unwrap();
                let current = current.as_ref()?;
                let files = current.files.clone()?;
                (current.handle.clone(), current.file, current.size, files)
            };
            let session = runtime.block_on(async { shared.session.lock().await.clone() })?;
            let id = TorrentIdOrHash::Hash(handle.info_hash());
            let (here, _) = Api::new(session, None).api_dump_haves(id).ok()?;
            let (path, begins, piece) = handle
                .with_metadata(|torrent| {
                    let begins = torrent.file_infos.get(file)?.offset_in_torrent;
                    let piece = u64::from(torrent.lengths().default_piece_length());
                    Some((files.path(torrent, file)?, begins, piece))
                })
                .ok()??;
            let from = move |at: u64| {
                let first = (begins + at) / piece;
                let pieces = here.iter().by_vals().skip(first as usize);
                let count = pieces.take_while(|here| *here).count() as u64;
                ((first + count) * piece)
                    .saturating_sub(begins + at)
                    .min(size.saturating_sub(at))
            };
            Some(Parts {
                path,
                size,
                from: Box::new(from),
            })
        }
    }
}

impl Drop for Torrents {
    fn drop(&mut self) {
        self.stop_search.cancel();
        self.stop.cancel();
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        let shared = self.shared.clone();
        // Writes what has arrived and says goodbye, within reason.
        runtime.block_on(async move {
            let goodbye = async {
                shared.jobs.lock().unwrap().clear();
                shared.stop(u64::MAX, None).await;
                shared.close(shared.starts.load(Ordering::Relaxed)).await;
            };
            tokio::time::timeout(Duration::from_secs(3), goodbye)
                .await
                .ok();
        });
        runtime.shutdown_timeout(Duration::from_secs(1));
    }
}

impl Shared {
    async fn session(&self) -> Result<Arc<Session>, String> {
        let mut session = self.session.lock().await;
        if let Some(session) = &*session {
            return Ok(session.clone());
        }
        std::fs::create_dir_all(&self.data).ok();
        let kept = DhtPersistenceConfig {
            config_filename: Some(self.data.join("dht.json")),
            ..Default::default()
        };
        // Another player on this PC may be using what was kept.
        let started = match self.start(Some(kept)).await {
            Ok(started) => started,
            Err(_) => self
                .start(None)
                .await
                .map_err(|e| format!("Torrents don't work here: {e:#}"))?,
        };
        Ok(session.insert(started).clone())
    }

    fn limits(&self) -> LimitsConfig {
        let settings = self.library.settings();
        let per_sec = |kilobytes: u32| NonZeroU32::new(kilobytes.saturating_mul(1024));
        LimitsConfig {
            upload_bps: per_sec(settings.upload_limit.max(LOWEST_UPLOAD)),
            download_bps: per_sec(settings.download_limit),
        }
    }

    async fn apply_pause(&self) {
        let handle = {
            let current = self.current.lock().unwrap();
            current.as_ref().map(|current| current.handle.clone())
        };
        let Some(handle) = handle else { return };
        if handle.wait_until_initialized().await.is_err() {
            return;
        }
        let _turn = self.turn.lock().await;
        self.arrange().await;
    }

    /// Has every torrent do what it should: the one that's playing, and the jobs. It has to be the
    /// caller's turn. One that's still looking through its files is left for the next time.
    async fn arrange(&self) {
        let session = match self.session_for_jobs().await {
            Ok(Some(session)) => session,
            Ok(None) => return,
            Err(e) => {
                let mut jobs = self.jobs.lock().unwrap();
                for job in jobs.values_mut() {
                    job.problem = Some(e.clone());
                }
                return;
            }
        };
        let current = {
            let current = self.current.lock().unwrap();
            let current = current.as_ref().filter(|current| !current.is_own());
            current.map(|current| {
                let info_hash = current.handle.info_hash().as_string();
                (info_hash, current.file, current.is_whole())
            })
        };
        let paused = self.paused.load(Ordering::Relaxed);
        // What's being watched goes first.
        let is_busy = matches!(&current, Some((.., false)) if !paused);
        let jobs_wait = is_busy || self.jobs_wait.load(Ordering::Relaxed);
        let mut all: Vec<(String, BTreeSet<usize>, bool)> = Vec::new();
        for (info_hash, job) in self.jobs.lock().unwrap().iter() {
            if !matches!(&current, Some((playing, ..)) if playing == info_hash) {
                let runs = !job.wanted.is_empty() && !jobs_wait && job.problem.is_none();
                all.push((info_hash.clone(), job.wanted.clone(), runs));
            }
        }
        if let Some((info_hash, file, whole)) = current {
            let jobs = self.jobs.lock().unwrap();
            let mut wanted = BTreeSet::from([file]);
            if let Some(job) = jobs.get(&info_hash).filter(|_| whole) {
                wanted.extend(&job.wanted);
            }
            all.push((info_hash, wanted, !paused));
        }
        for (info_hash, wanted, runs) in all {
            if let Err(e) = self.set_up(&session, &info_hash, &wanted, runs).await {
                let mut jobs = self.jobs.lock().unwrap();
                match jobs.get_mut(&info_hash) {
                    Some(job) if job.problem.is_some() => {}
                    Some(job) => job.problem = Some(e),
                    None => eprintln!("Couldn't pause or carry on: {e}"),
                }
            }
        }
    }

    async fn arrange_soon(&self) {
        let _turn = self.turn.lock().await;
        self.arrange().await;
    }

    /// The session, started if there's a job to do.
    async fn session_for_jobs(&self) -> Result<Option<Arc<Session>>, String> {
        let any = {
            let jobs = self.jobs.lock().unwrap();
            jobs.values().any(|job| !job.wanted.is_empty())
        };
        if any {
            return self.session().await.map(Some);
        }
        Ok(self.session.lock().await.clone())
    }

    /// Has a torrent download these files, or wait.
    async fn set_up(
        &self,
        session: &Arc<Session>,
        info_hash: &str,
        wanted: &BTreeSet<usize>,
        runs: bool,
    ) -> Result<(), String> {
        let explain = |e: anyhow::Error| format!("{e:#}");
        let known = hash_id(info_hash).and_then(|id| session.get(id));
        // One that stopped with a problem is opened anew when the person tries again.
        let known = known.filter(|handle| !(runs && handle.stats().error.is_some()));
        let Some(handle) = known else {
            let job = {
                let jobs = self.jobs.lock().unwrap();
                let job = jobs.get(info_hash).filter(|_| runs);
                job.map(|job| (job.found.clone(), job.files.clone()))
            };
            if let Some((found, files)) = job {
                add(session, found, files, wanted.iter().copied().collect()).await?;
            }
            return Ok(());
        };
        let stats = handle.stats();
        match stats.state {
            librqbit::TorrentStatsState::Initializing { .. } => return Ok(()),
            librqbit::TorrentStatsState::Error => {
                return Err(stats.error.unwrap_or_default());
            }
            _ => {}
        }
        let mut now = handle.only_files().unwrap_or_default();
        now.sort_unstable();
        if !wanted.is_empty() && !wanted.iter().eq(&now) {
            // One that has all it wanted closed its files, and opens them again after a pause.
            if stats.finished && !handle.is_paused() {
                session.pause(&handle).await.map_err(explain)?;
            }
            let wanted = wanted.iter().copied().collect();
            let changed = session.update_only_files(&handle, &wanted).await;
            changed.map_err(explain)?;
        }
        match (runs, handle.is_paused()) {
            (true, true) => session.unpause(&handle).await.map_err(explain),
            (false, false) => session.pause(&handle).await.map_err(explain),
            _ => Ok(()),
        }
    }

    /// Takes a torrent out of the session, unless something still needs it. It has to be the
    /// caller's turn.
    async fn let_go(&self, info_hash: &str) {
        let has_job = self.jobs.lock().unwrap().contains_key(info_hash);
        let is_playing = {
            let current = self.current.lock().unwrap();
            let playing = current.as_ref().map(|current| current.handle.info_hash());
            playing.is_some_and(|playing| playing.as_string() == info_hash)
        };
        if has_job || is_playing {
            return;
        }
        if let (Some(session), Some(id)) = (&*self.session.lock().await, hash_id(info_hash)) {
            session.delete(id, false).await.ok();
        }
    }

    async fn start(&self, kept: Option<DhtPersistenceConfig>) -> anyhow::Result<Arc<Session>> {
        Session::new_with_opts(
            self.library.folder(),
            SessionOptions {
                dht: Some(DhtSessionConfig {
                    persistence: kept,
                    ..Default::default()
                }),
                // Only connects outwards, so Windows' firewall has nothing to ask about.
                listen: None,
                disable_local_service_discovery: true,
                ratelimits: self.limits(),
                // Some PCs have IPv6 turned off.
                ipv4_only: std::net::UdpSocket::bind("[::]:0").is_err(),
                ..Default::default()
            },
        )
        .await
    }

    /// Ends the session if nothing was started since.
    async fn close(&self, starts: u64) {
        let mut session = self.session.lock().await;
        if self.starts.load(Ordering::Relaxed) == starts
            && self.current.lock().unwrap().is_none()
            && self.jobs.lock().unwrap().is_empty()
            && let Some(session) = session.take()
        {
            session.stop().await;
        }
    }

    async fn find(&self, magnet: String) -> Result<Found, String> {
        let parsed = Magnet::parse(&magnet).map_err(|_| "That isn't a valid magnet link.")?;
        let hash = parsed
            .as_id20()
            .ok_or("That kind of magnet link isn't supported.")?
            .as_string();
        // Known from an earlier time: no need to wait for people to send it.
        let known = self.data.join("torrents").join(format!("{hash}.torrent"));
        if let Ok(bytes) = tokio::fs::read(&known).await
            && let Ok(found) = read_torrent(bytes.into(), Some(magnet.clone()))
        {
            return Ok(found);
        }
        let session = self.session().await?;
        let listed = loop {
            let list = AddTorrentOptions {
                list_only: true,
                ..Default::default()
            };
            match session
                .add_torrent(AddTorrent::from_url(&magnet), Some(list))
                .await
            {
                Ok(AddTorrentResponse::ListOnly(listed)) => break listed,
                Ok(_) => return Err("That torrent is already open.".into()),
                // Nobody answered. Someone may come later.
                Err(_) => tokio::time::sleep(Duration::from_secs(5)).await,
            }
        };
        let mut found = read_torrent(listed.torrent_bytes, Some(magnet))?;
        found.peers = listed.seen_peers;
        if let Some(folder) = known.parent() {
            tokio::fs::create_dir_all(folder).await.ok();
            tokio::fs::write(&known, &found.bytes).await.ok();
        }
        Ok(found)
    }

    async fn play(
        &self,
        found: Found,
        file: usize,
        number: u64,
        stop: &CancellationToken,
    ) -> Result<(), String> {
        let session = self.session().await?;
        let turn = self.turn.lock().await;
        self.stop_current(u64::MAX, None).await;
        if stop.is_cancelled() {
            return Ok(());
        }
        let size = found
            .videos
            .iter()
            .find(|video| video.index == file)
            .ok_or("That movie isn't in the torrent.")?
            .size;
        self.paused.store(false, Ordering::Relaxed);
        let folder = self.library.start(&found.info_hash, &found.name, file);
        let files = MovieFiles { folder };
        let info_hash = found.info_hash.clone();
        // One that's downloading already is only opened once.
        let handle = match add(&session, found, files.clone(), vec![file]).await {
            Ok(handle) => handle,
            Err(e) => {
                self.library.end(&info_hash, None);
                return Err(e);
            }
        };
        *self.current.lock().unwrap() = Some(Current {
            number,
            handle: handle.clone(),
            file,
            size,
            stop: stop.clone(),
            files: Some(files),
        });
        self.arrange().await;
        drop(turn);
        tokio::select! {
            () = stop.cancelled() => Ok(()),
            ready = handle.wait_until_initialized() => {
                self.arrange_soon().await;
                ready.map_err(|e| format!("Couldn't start the download: {e:#}"))
            }
        }
    }

    async fn share(
        &self,
        magnet: String,
        file: usize,
        copy: PathBuf,
        number: u64,
        stop: &CancellationToken,
    ) -> Result<bool, String> {
        // The pieces' fingerprints come with the file list.
        let found = tokio::select! {
            () = stop.cancelled() => return Ok(false),
            found = self.find(magnet) => found?,
        };
        let size = crate::own_files::about(&copy).map_or(0, |file| file.len());
        let same = |video: &TorrentFile| video.index == file && video.size == size;
        if !found.videos.iter().any(same) {
            return Ok(false);
        }
        let session = self.session().await?;
        let turn = self.turn.lock().await;
        if stop.is_cancelled() {
            return Ok(false);
        }
        self.stop_current(u64::MAX, None).await;
        if self.jobs.lock().unwrap().contains_key(&found.info_hash) {
            // The torrent is open already, with the files it downloads.
            return Ok(false);
        }
        let trackers = Magnet::parse(&found.magnet).map_or(Vec::new(), |magnet| magnet.trackers);
        let options = AddTorrentOptions {
            // Nothing is wanted from anyone.
            only_files: Some(Vec::new()),
            storage_factory: Some(OwnCopy { file, copy }.boxed()),
            trackers: Some(trackers),
            initial_peers: Some(found.peers),
            ..Default::default()
        };
        let added = session
            .add_torrent(AddTorrent::from_bytes(found.bytes), Some(options))
            .await
            .map_err(|e| format!("Couldn't share the copy: {e:#}"))?;
        let handle = added.into_handle().ok_or("That torrent can't be shared.")?;
        *self.current.lock().unwrap() = Some(Current {
            number,
            handle: handle.clone(),
            file,
            size,
            stop: stop.clone(),
            files: None,
        });
        drop(turn);
        tokio::select! {
            () = stop.cancelled() => return Ok(false),
            ready = handle.wait_until_initialized() => {
                ready.map_err(|e| format!("Couldn't check the copy: {e:#}"))?;
            }
        }
        let here = handle.stats().file_progress.get(file).copied();
        let piece = handle
            .with_metadata(|torrent| torrent.lengths().default_piece_length())
            .map_or(0, u64::from);
        // The first and last piece may be shared with files next to it, which aren't here.
        let is_it = here.unwrap_or(0) > 0 && here.unwrap_or(0) + 2 * piece >= size;
        if !is_it {
            self.stop(number, None).await;
        }
        Ok(is_it)
    }

    async fn stop(&self, upto: u64, for_copy: Option<(String, PathBuf)>) {
        let _turn = self.turn.lock().await;
        self.stop_current(upto, for_copy).await;
        self.arrange().await;
    }

    async fn stop_current(&self, upto: u64, for_copy: Option<(String, PathBuf)>) {
        let ended = self.end_current(upto).await;
        let library = self.library.clone();
        if let Some((info_hash, copy)) = for_copy {
            // Never the copy itself, should someone pick a file BackRow downloaded.
            let goes = move |download: &Download| {
                download.state == State::Pending && !copy.starts_with(&download.dir)
            };
            let discard = move || {
                if library.download(&info_hash).is_some_and(|d| goes(&d)) {
                    library.delete(&info_hash).ok();
                }
            };
            tokio::task::spawn_blocking(discard).await.ok();
        } else if let Some(download) = ended {
            (self.on_ended)(download);
        }
    }

    /// Returns the download when it waits for an answer now.
    async fn end_current(&self, upto: u64) -> Option<Download> {
        let ended = self
            .current
            .lock()
            .unwrap()
            .take_if(|current| current.number <= upto);
        let ended = ended?;
        ended.stop.cancel();
        let info_hash = ended.handle.info_hash().as_string();
        let here = self.how_much(&info_hash, &ended.handle);
        let own = ended.is_own();
        self.let_go(&info_hash).await;
        drop(ended);
        if own {
            return None;
        }
        let library = self.library.clone();
        // It may have to wait for the player to let go of the movie.
        let ended = tokio::task::spawn_blocking(move || library.end(&info_hash, here)).await;
        ended.ok().flatten()
    }

    /// How much of the files played so far is here. None while that isn't known.
    fn how_much(&self, info_hash: &str, handle: &ManagedTorrent) -> Option<Here> {
        let stats = handle.stats();
        if stats.file_progress.is_empty() {
            return None;
        }
        let sizes: Vec<u64> = handle
            .with_metadata(|torrent| torrent.file_infos.iter().map(|file| file.len).collect())
            .ok()?;
        let opened = self.library.download(info_hash)?.opened_files;
        let sum = |all: &[u64]| opened.iter().filter_map(|i| all.get(*i)).sum::<u64>();
        Some(Here {
            bytes: stats.file_progress.iter().sum(),
            progress: sum(&stats.file_progress) as f64 / sum(&sizes).max(1) as f64,
        })
    }
}

fn hash_id(info_hash: &str) -> Option<TorrentIdOrHash> {
    TorrentIdOrHash::parse(info_hash).ok()
}

/// Opens a torrent that's downloaded. One that's open already stays as it is.
async fn add(
    session: &Arc<Session>,
    found: Found,
    files: MovieFiles,
    wanted: Vec<usize>,
) -> Result<Arc<ManagedTorrent>, String> {
    if let Some(id) = hash_id(&found.info_hash)
        && (session.get(id)).is_some_and(|stopped| stopped.stats().error.is_some())
    {
        // It's another try, which begins anew.
        session.delete(id, false).await.ok();
    }
    let trackers = Magnet::parse(&found.magnet).map_or(Vec::new(), |magnet| magnet.trackers);
    let options = AddTorrentOptions {
        only_files: Some(wanted),
        output_folder: Some(files.folder.to_string_lossy().into_owned()),
        // Carries on with what an earlier time downloaded.
        overwrite: true,
        storage_factory: Some(files.boxed()),
        trackers: Some(trackers),
        initial_peers: Some(found.peers),
        ..Default::default()
    };
    let added = session
        .add_torrent(AddTorrent::from_bytes(found.bytes), Some(options))
        .await
        .map(AddTorrentResponse::into_handle);
    match added {
        Ok(Some(handle)) => Ok(handle),
        failed => {
            let why = failed.err().map(|e| format!(": {e:#}")).unwrap_or_default();
            Err(format!("Couldn't start the download{why}"))
        }
    }
}

/// Stands in for a torrent's files with the one the person has. It never writes.
#[derive(Clone)]
struct OwnCopy {
    file: usize,
    copy: PathBuf,
}

struct OwnCopyFile {
    from: OwnCopy,
    /// Reads take turns: a file has one place it's read from.
    open: Mutex<std::fs::File>,
}

impl StorageFactory for OwnCopy {
    type Storage = OwnCopyFile;

    fn create(&self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<OwnCopyFile> {
        Ok(self.open()?)
    }

    fn clone_box(&self) -> BoxStorageFactory {
        self.clone().boxed()
    }
}

impl OwnCopy {
    fn open(&self) -> std::io::Result<OwnCopyFile> {
        Ok(OwnCopyFile {
            from: self.clone(),
            open: Mutex::new(crate::own_files::open(&self.copy)?),
        })
    }
}

impl TorrentStorage for OwnCopyFile {
    fn init(&mut self, _: &ManagedTorrentShared, _: &TorrentMetadata) -> anyhow::Result<()> {
        Ok(())
    }

    fn pread_exact(&self, file: usize, offset: u64, buffer: &mut [u8]) -> anyhow::Result<()> {
        anyhow::ensure!(file == self.from.file, "only the movie is here");
        let mut open = self.open.lock().unwrap();
        open.seek(SeekFrom::Start(offset))?;
        Ok(open.read_exact(buffer)?)
    }

    fn pwrite_all(&self, _: usize, _: u64, _: &[u8]) -> anyhow::Result<()> {
        anyhow::bail!("the person's own file is never changed")
    }

    fn remove_file(&self, _: usize, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    fn remove_directory_if_empty(&self, _: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    fn ensure_file_length(&self, _: usize, _: u64) -> anyhow::Result<()> {
        Ok(())
    }

    fn take(&self) -> anyhow::Result<Box<dyn TorrentStorage>> {
        Ok(Box::new(self.from.open()?))
    }
}

/// Reads a `.torrent` file. `magnet` is the link it came from, if it came from one.
pub fn read_torrent(bytes: bytes::Bytes, magnet: Option<String>) -> Result<Found, String> {
    const INVALID: &str = "That isn't a valid .torrent file.";
    let torrent = librqbit::torrent_from_bytes(&bytes).map_err(|_| INVALID)?;
    let info_hash = torrent.info_hash.as_string();
    let trackers: Vec<String> = torrent
        .iter_announce()
        .filter_map(|tracker| std::str::from_utf8(tracker.as_ref()).ok())
        .filter(|tracker| !tracker.is_empty())
        .map(str::to_string)
        .collect();
    let info = torrent.info.data.validate().map_err(|_| INVALID)?;
    let mut videos: Vec<TorrentFile> = info
        .iter_file_details()
        .enumerate()
        .map(|(index, file)| TorrentFile {
            index,
            name: file.filename.to_string(),
            size: file.len,
        })
        .filter(|file| is_video(&file.name))
        .collect();
    if videos.is_empty() {
        return Err("There's no movie in that torrent.".into());
    }
    videos.sort_by(|a, b| a.name.cmp(&b.name));
    let name = info
        .name()
        .map_or_else(|| videos[0].name.clone(), |name| name.to_string());
    let magnet = magnet.unwrap_or_else(|| magnet_for(&info_hash, &name, &trackers));
    drop(info);
    Ok(Found {
        info_hash,
        name,
        magnet,
        videos,
        bytes,
        peers: Vec::new(),
    })
}

fn is_video(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(_, end)| VIDEO_EXTENSIONS.contains(&end.to_lowercase().as_str()))
}

fn magnet_for(info_hash: &str, name: &str, trackers: &[String]) -> String {
    let mut link = format!("magnet:?xt=urn:btih:{info_hash}&dn={}", escape(name));
    for tracker in trackers {
        link += &format!("&tr={}", escape(tracker));
    }
    link
}

fn escape(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

trait Bytes: AsyncRead + AsyncSeek + Send + Unpin {}
impl<T: AsyncRead + AsyncSeek + Send + Unpin> Bytes for T {}

/// The movie as mpv reads it: a read waits until that part has been downloaded.
struct TorrentStream {
    stream: Box<dyn Bytes>,
    size: u64,
    runtime: tokio::runtime::Handle,
    stop: CancellationToken,
    moved_on: watch::Receiver<Instant>,
    /// Bytes read since mpv last chose a place to read from.
    run: usize,
}

impl ByteStream for TorrentStream {
    fn read(&mut self, buffer: &mut [u8]) -> Option<usize> {
        let began = Instant::now();
        let (stream, stop, moved_on) = (&mut self.stream, &self.stop, &mut self.moved_on);
        // Giving up is only for reading ahead. A short run is mpv on its way to a new place, and
        // without the movie's index, which it reads then, it would search the whole movie.
        let reads_ahead = self.run >= READS_AHEAD;
        let read = self
            .runtime
            .block_on(async {
                tokio::select! {
                    biased;
                    () = stop.cancelled() => None,
                    read = stream.read(buffer) => Some(read),
                    _ = moved_on.wait_for(|at| *at > began), if reads_ahead => None,
                }
            })?
            .ok()?;
        self.run += read;
        Some(read)
    }

    fn seek(&mut self, to: u64) -> bool {
        self.run = 0;
        let stream = &mut self.stream;
        self.runtime
            .block_on(async { stream.seek(std::io::SeekFrom::Start(to)).await })
            .is_ok()
    }

    fn size(&self) -> u64 {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two movies and a text file, in a torrent with one tracker.
    fn torrent() -> bytes::Bytes {
        let file =
            |name: &str, size: u64| format!("d6:lengthi{size}e4:pathl{}:{name}ee", name.len());
        let files = [
            file("b المقابلة.mkv", 20),
            file("notes.txt", 5),
            file("a.MP4", 10),
        ]
        .concat();
        let mut bytes = format!(
            "d8:announce22:http://tracker.test/an4:infod5:filesl{files}e4:name12:Charade 1963\
             12:piece lengthi16384e6:pieces20:"
        )
        .into_bytes();
        bytes.extend([7; 20]);
        bytes.extend(b"ee");
        bytes.into()
    }

    #[test]
    fn lists_the_movies_in_a_torrent() {
        let found = read_torrent(torrent(), None).unwrap();
        let videos: Vec<_> = found
            .videos
            .iter()
            .map(|video| (video.index, video.name.as_str(), video.size))
            .collect();
        assert_eq!(videos, [(2, "a.MP4", 10), (0, "b المقابلة.mkv", 20)]);
        assert_eq!(found.name, "Charade 1963");
    }

    #[test]
    fn makes_a_link_friends_can_use() {
        let found = read_torrent(torrent(), None).unwrap();
        assert_eq!(
            found.magnet,
            format!(
                "magnet:?xt=urn:btih:{}&dn=Charade%201963&tr=http%3A%2F%2Ftracker.test%2Fan",
                found.info_hash
            )
        );
        let link = Magnet::parse(&found.magnet).unwrap();
        assert_eq!(link.as_id20().unwrap().as_string(), found.info_hash);
        assert_eq!(link.trackers, ["http://tracker.test/an"]);
        assert_eq!(link.name.as_deref(), Some("Charade 1963"));
    }

    #[test]
    fn keeps_the_link_it_came_from() {
        let link = "magnet:?xt=urn:btih:0&ws=x".to_string();
        assert_eq!(
            read_torrent(torrent(), Some(link.clone())).unwrap().magnet,
            link
        );
    }

    #[test]
    fn refuses_what_is_not_a_torrent() {
        assert!(read_torrent(bytes::Bytes::from_static(b"<html>"), None).is_err());
    }
}
