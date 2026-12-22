//! Plays a torrent while it downloads, with librqbit.
//!
//! One torrent runs at a time, and only while its movie is open: leaving it stops everything, both
//! ways. What was downloaded stays, and the next time carries on from there. mpv reads the movie
//! through `TorrentStream`, so there's no web server in between.

use crate::mpv::{ByteStream, OpenStream};
use librqbit::dht::DhtPersistenceConfig;
use librqbit::limits::LimitsConfig;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, DhtSessionConfig, Magnet, ManagedTorrent,
    Session, SessionOptions, api::TorrentIdOrHash,
};
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt};
use tokio::runtime::Runtime;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// What mpv opens to play the current torrent.
pub const ADDRESS: &str = "backrow://torrent";
pub const PROTOCOL: &str = "backrow";

/// As in the BackRow app.
const UPLOAD_BYTES_PER_SEC: u32 = 50 * 1024;
/// Torrents opened within this time of each other share a session.
const GOES_QUIET: Duration = Duration::from_secs(5);
/// Past this much in one go, mpv is reading ahead.
const READS_AHEAD: usize = 1024 * 1024;
const VIDEO_EXTENSIONS: [&str; 10] = [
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
    pub people: usize,
}

struct Current {
    /// Later torrents have higher numbers.
    number: u64,
    handle: Arc<ManagedTorrent>,
    file: usize,
    size: u64,
    stop: CancellationToken,
}

struct Shared {
    folder: PathBuf,
    data: PathBuf,
    /// Runs while torrents are being searched or downloaded, and says nothing to anyone otherwise.
    session: tokio::sync::Mutex<Option<Arc<Session>>>,
    /// How many searches and downloads were started.
    starts: AtomicU64,
    current: Mutex<Option<Current>>,
    /// Starting and stopping torrents run one at a time.
    turn: tokio::sync::Mutex<()>,
    number: AtomicU64,
    /// Reads that began before this moment are given up: the person has moved on in the movie.
    moved_on: watch::Sender<Instant>,
}

pub struct Torrents {
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
    /// Stops the search or download that's going on.
    stop: CancellationToken,
}

impl Torrents {
    pub fn new() -> Result<Torrents, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let own = "BackRow player test";
        let folder = std::env::var_os("BACKROW_FOLDER").map(PathBuf::from);
        let data = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir);
        let shared = Shared {
            data: folder
                .as_ref()
                .map_or(data.join(own), |folder| folder.join(".data")),
            folder: folder.unwrap_or_else(|| {
                dirs::video_dir()
                    .or_else(dirs::download_dir)
                    .unwrap_or(data)
                    .join(own)
            }),
            session: tokio::sync::Mutex::new(None),
            starts: AtomicU64::new(0),
            current: Mutex::new(None),
            turn: tokio::sync::Mutex::new(()),
            number: AtomicU64::new(0),
            moved_on: watch::Sender::new(Instant::now()),
        };
        Ok(Torrents {
            shared: Arc::new(shared),
            runtime: Some(runtime),
            stop: CancellationToken::new(),
        })
    }

    fn runtime(&self) -> &Runtime {
        self.runtime.as_ref().expect("runs until it's dropped")
    }

    /// Gets the file list of a magnet link, which people sharing it have to send. Goes on until
    /// someone does, or `stop`.
    pub fn find(
        &mut self,
        magnet: String,
        done: impl FnOnce(Result<Found, String>) + Send + 'static,
    ) {
        self.stop();
        self.shared.starts.fetch_add(1, Ordering::Relaxed);
        let (shared, stop) = (self.shared.clone(), self.stop.clone());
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

    /// Stops searching, downloading and sharing. The files stay.
    pub fn stop(&mut self) {
        std::mem::take(&mut self.stop).cancel();
        let upto = self.shared.number.load(Ordering::Relaxed);
        let starts = self.shared.starts.load(Ordering::Relaxed);
        let shared = self.shared.clone();
        self.runtime().spawn(async move {
            shared.stop(upto).await;
            tokio::time::sleep(GOES_QUIET).await;
            shared.close(starts).await;
        });
    }

    /// Gives up a read that's been waiting since before `at`. When the person goes somewhere else
    /// in the movie, mpv only gets there after the read it's in.
    pub fn move_on(&self, at: Instant) {
        self.shared.moved_on.send_replace(at);
    }

    pub fn progress(&self) -> Option<Progress> {
        let current = self.shared.current.lock().unwrap();
        let current = current.as_ref()?;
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
            people: live.map_or(0, |live| live.snapshot.peer_stats.live as usize),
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

impl Drop for Torrents {
    fn drop(&mut self) {
        self.stop.cancel();
        let Some(runtime) = self.runtime.take() else {
            return;
        };
        let shared = self.shared.clone();
        // Writes what has arrived and says goodbye, within reason.
        runtime.block_on(async move {
            let goodbye = async {
                shared.stop(u64::MAX).await;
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

    async fn start(&self, kept: Option<DhtPersistenceConfig>) -> anyhow::Result<Arc<Session>> {
        Session::new_with_opts(
            self.folder.clone(),
            SessionOptions {
                dht: Some(DhtSessionConfig {
                    persistence: kept,
                    ..Default::default()
                }),
                // Only connects outwards, so Windows' firewall has nothing to ask about.
                listen: None,
                disable_local_service_discovery: true,
                ratelimits: LimitsConfig {
                    upload_bps: NonZeroU32::new(UPLOAD_BYTES_PER_SEC),
                    download_bps: None,
                },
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
        let _turn = self.turn.lock().await;
        self.stop_current(u64::MAX).await;
        if stop.is_cancelled() {
            return Ok(());
        }
        let size = found
            .videos
            .iter()
            .find(|video| video.index == file)
            .ok_or("That movie isn't in the torrent.")?
            .size;
        let trackers = Magnet::parse(&found.magnet).map_or(Vec::new(), |magnet| magnet.trackers);
        let options = AddTorrentOptions {
            only_files: Some(vec![file]),
            // Carries on with what an earlier time downloaded.
            overwrite: true,
            trackers: Some(trackers),
            initial_peers: Some(found.peers),
            ..Default::default()
        };
        let handle = session
            .add_torrent(AddTorrent::from_bytes(found.bytes), Some(options))
            .await
            .map_err(|e| format!("Couldn't start the download: {e:#}"))?
            .into_handle()
            .ok_or("Couldn't start the download.")?;
        *self.current.lock().unwrap() = Some(Current {
            number,
            handle: handle.clone(),
            file,
            size,
            stop: stop.clone(),
        });
        tokio::select! {
            () = stop.cancelled() => Ok(()),
            ready = handle.wait_until_initialized() => {
                ready.map_err(|e| format!("Couldn't start the download: {e:#}"))
            }
        }
    }

    async fn stop(&self, upto: u64) {
        let _turn = self.turn.lock().await;
        self.stop_current(upto).await;
    }

    async fn stop_current(&self, upto: u64) {
        let ended = self
            .current
            .lock()
            .unwrap()
            .take_if(|current| current.number <= upto);
        let Some(ended) = ended else { return };
        ended.stop.cancel();
        if let Some(session) = &*self.session.lock().await {
            let id = TorrentIdOrHash::Hash(ended.handle.info_hash());
            session.delete(id, false).await.ok();
        }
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
