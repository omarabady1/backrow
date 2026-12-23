//! What plays and why, on a thread of its own: it takes the person's clicks, the room's messages
//! and mpv's events in one queue, keeps the movie in step with the room, and publishes a
//! `Snapshot` for the window to draw. The window never waits for mpv or the network.

use crate::addon_parse::StreamSource;
use crate::library::{Download, Library};
use crate::mpv::{Kind, Mpv, MpvEvent, Value, Watcher};
use crate::parties::{self, Party};
use crate::protocol::{
    ChatMessage, ClientMessage, MAX_CHAT_LENGTH, MAX_NAME_LENGTH, Member, MemberCopy, MemberStats,
    Playback, RoomSettings, ServerMessage, Source, Status, TitleRef, parse_invite,
};
use crate::room::{self, Identity, Room, RoomEvent};
use crate::sync::{
    ClockSync, Correction, DRIFT_IGNORE_SEC, drift_correction, expected_position, now_ms,
};
use crate::torrents::{ADDRESS, Found, PROTOCOL, Progress, TorrentFile, Torrents, read_torrent};
use rune::Waker;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(500);
/// Short hiccups don't pause the room: a stall is reported once it lasts this long.
const STALL_REPORT: Duration = Duration::from_secs(2);
/// How long a seek gets before the read in its way is given up.
const SEEK_SETTLES: Duration = Duration::from_millis(300);
/// A stall is repeated now and then, so a reconnect doesn't lose it.
const RESEND_TICKS: u32 = 10;
/// Friends hear how the download is doing this often.
const STATS_TICKS: u32 = 4;
/// A party is saved this soon after something happens in it, and else this often.
const SAVE_SOON: Duration = Duration::from_secs(1);
const SAVE_EVERY: Duration = Duration::from_secs(15);
const SUBTITLE_EXTENSIONS: [&str; 5] = ["srt", "ass", "ssa", "vtt", "sub"];

/// What a title is played as.
#[derive(Clone, Debug, Default)]
pub struct Playing {
    /// The person's name, to open a room of its own for the movie. None plays it without one.
    pub party: Option<String>,
    /// What to call it, when that's better than its file's name.
    pub title: Option<String>,
    pub about: Option<TitleRef>,
    /// It's what's playing now, from another source: it carries on from the same spot.
    pub carries_on: bool,
}

pub enum Command {
    /// A movie or a subtitle file from this PC.
    Open(PathBuf, Playing),
    /// Looks up a magnet link, to pick a movie from it.
    FindTorrent(String),
    /// Plays one of the movies `Finding` lists. The person has confirmed they may share it.
    PlayTorrent(usize, Playing),
    /// Plays a title from what an addon gives for it. `Snapshot::answer` says how it went, by
    /// this number. The person has confirmed they may share it.
    PlayTitle {
        number: u32,
        from: StreamSource,
        playing: Playing,
    },
    CancelTorrent,
    /// Closes the movie, when there's no room.
    Close,
    ForgetNotice,
    /// The person has read how the party ended.
    ForgetClosed,
    StartRoom {
        name: String,
    },
    JoinRoom {
        name: String,
        invite: String,
    },
    /// Goes back to a party this PC was in.
    Rejoin {
        name: String,
        code: String,
    },
    /// Opens a new room with an earlier party's movie, where it stopped. The person has confirmed
    /// they may share it.
    StartAgain {
        name: String,
        code: String,
    },
    LeaveRoom,
    /// These three are the host's.
    EndRoom,
    Remove(String),
    WaitForSlow(bool),
    /// Back to the start, for everyone.
    Stop,
    TogglePlay,
    Seek(f64),
    Jump(f64),
    /// None turns subtitles off.
    Subtitles(Option<i64>),
    Audio(i64),
    Volume(f64),
    ToggleMute,
    Chat(String),
    /// Moves subtitles up by this part of the picture's height, while the controls are showing.
    LiftSubtitles(f64),
    SkipWaiting,
    PauseDownload(bool),
    /// The speed limits have changed.
    ApplyLimits,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Track {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    #[serde(default)]
    pub selected: bool,
}

#[derive(Clone, Debug, Default)]
pub struct RoomView {
    pub code: String,
    pub invite_token: String,
    pub member_id: String,
    pub is_host: bool,
    /// Joined, and the connection is up.
    pub online: bool,
    pub members: Vec<Member>,
    pub chat: Vec<ChatMessage>,
    pub playback: Option<Playback>,
    pub round_trip_ms: Option<f64>,
    /// Everyone pauses while someone is loading.
    pub wait_for_slow: bool,
}

impl RoomView {
    /// How many are here now.
    pub fn here(&self) -> usize {
        self.members.iter().filter(|m| m.connected).count()
    }
}

/// How a party ended for this person.
#[derive(Clone, Debug)]
pub struct Closed {
    /// As the room says it: ended, kicked, full, badInvite, replaced or gone.
    pub reason: String,
    pub code: String,
    pub source: Option<Source>,
    pub people: usize,
    pub messages: usize,
}

/// A torrent on its way to being played.
#[derive(Clone, Debug)]
pub struct Finding {
    pub name: String,
    pub since: Instant,
    /// The movies in it, once someone has sent the list.
    pub videos: Option<Vec<TorrentFile>>,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// Which one this is: a new one has a higher number.
    pub number: u64,
    pub room: Option<RoomView>,
    pub closed: Option<Closed>,
    /// A download that now waits for an answer, and which one this is.
    pub ended: Option<(u32, Download)>,
    /// What's playing, as the room knows it.
    pub source: Option<Source>,
    /// Opening a room, before there's one to show.
    pub opening_room: bool,
    pub title: Option<String>,
    /// The room plays something this PC needs its own file for.
    pub needs_file: Option<String>,
    /// A torrent the person is opening.
    pub finding: Option<Finding>,
    /// What came of the `Command::PlayTitle` with this number: what plays now, or why nothing does.
    pub answer: Option<(u32, Result<Source, String>)>,
    /// Since when the open movie, a torrent, has been waiting for people who share it.
    pub fetching: Option<Instant>,
    pub download: Option<Progress>,
    pub loaded: bool,
    /// It can't be played here.
    pub failed: bool,
    pub loading: bool,
    pub buffering: bool,
    pub time: f64,
    pub duration: f64,
    pub playing: bool,
    pub tracks: Vec<Track>,
    pub volume: f64,
    pub muted: bool,
    /// How far this copy is from where the room is, in seconds.
    pub drift: Option<f64>,
    pub decoder: Option<String>,
    pub swapchain: i64,
    pub notice: Option<String>,
}

enum Input {
    Command(Command),
    Mpv(MpvEvent),
    /// The number tells the current room's events from one just left.
    Room(u32, RoomEvent),
    /// The number tells it from an opening the person has given up.
    RoomOpened(u32, Result<Identity, String>),
    /// The number tells the current torrent's events from an earlier one's.
    TorrentFound(u32, Result<Found, String>),
    TorrentReady(u32, Result<(), String>),
    DownloadEnded(Download),
}

#[derive(Clone)]
pub struct Engine {
    input: Sender<Input>,
    snapshot: Arc<Mutex<Snapshot>>,
    done: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}

impl Engine {
    pub fn start(mpv: Mpv, server: String, library: Arc<Library>, waker: Waker) -> Engine {
        let (input, inputs) = channel();
        let snapshot = Arc::new(Mutex::new(Snapshot {
            volume: 100.0,
            ..Snapshot::default()
        }));
        let events = input.clone();
        let watcher = mpv.watch(
            &[
                ("duration", Kind::Double),
                ("pause", Kind::Flag),
                ("seeking", Kind::Flag),
                ("paused-for-cache", Kind::Flag),
                ("eof-reached", Kind::Flag),
                ("track-list", Kind::Text),
                ("volume", Kind::Double),
                ("mute", Kind::Flag),
                ("hwdec-current", Kind::Text),
                ("display-swapchain", Kind::Int),
            ],
            if std::env::var_os("BACKROW_LOG").is_some() {
                "v"
            } else {
                "warn"
            },
            move |event| {
                events.send(Input::Mpv(event)).ok();
            },
        );
        let worker = Worker {
            mpv,
            _watcher: watcher,
            server,
            library,
            input: input.clone(),
            shared: snapshot.clone(),
            waker,
            view: snapshot.lock().unwrap().clone(),
            room: None,
            room_number: 0,
            opening: 0,
            begin: None,
            party: None,
            party_changed: false,
            party_saved: Instant::now(),
            download_noted: Instant::now(),
            clock: ClockSync::default(),
            media: Media::default(),
            sync: Follow::default(),
            torrents: None,
            torrent_number: 0,
            search_number: 0,
            found: None,
            wanted: None,
        };
        let thread = std::thread::spawn(move || worker.run(&inputs));
        Engine {
            input,
            snapshot,
            done: Arc::new(Mutex::new(Some(thread))),
        }
    }

    pub fn send(&self, command: Command) {
        self.input.send(Input::Command(command)).ok();
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap().clone()
    }

    /// Leaves the room and stops mpv. Waits for both.
    pub fn quit(&self) {
        self.send(Command::Quit);
        if let Some(thread) = self.done.lock().unwrap().take() {
            thread.join().ok();
        }
    }
}

/// The movie this PC has open.
#[derive(Default)]
struct Media {
    /// What to call it, when that's better than its file's name.
    name: Option<String>,
    /// As the room would describe it.
    source: Option<Source>,
    /// The room's source this copy stands for; None for a file opened outside a room.
    stands_for: Option<Source>,
    own_file: Option<PathBuf>,
    /// Where to start, when it takes over from another source of the same movie.
    start_at: Option<f64>,
    loaded: bool,
    failed: bool,
    paused: bool,
    seeking: bool,
    /// When the last seek began.
    sought: Option<Instant>,
    starved: bool,
    ended: bool,
    rate: f64,
}

/// Where following the room has got to.
#[derive(Default)]
struct Follow {
    ticks: u32,
    stalled_since: Option<Instant>,
    reported: bool,
    failure_reported: bool,
    /// The room version this copy already pressed play for, so it presses once per new movie.
    auto_started: Option<u64>,
    /// The room has been told which copy this is.
    copy_sent: bool,
}

struct Worker {
    mpv: Mpv,
    _watcher: Watcher,
    server: String,
    library: Arc<Library>,
    input: Sender<Input>,
    shared: Arc<Mutex<Snapshot>>,
    waker: Waker,
    view: Snapshot,
    room: Option<Room>,
    room_number: u32,
    /// Goes up with every room that's asked for.
    opening: u32,
    /// An earlier party's movie, for the room that's opening, and where it stopped.
    begin: Option<Begin>,
    /// This PC's copy of the party it's in.
    party: Option<Party>,
    party_changed: bool,
    party_saved: Instant,
    /// When the list of downloads last heard how much of the movie is here.
    download_noted: Instant,
    clock: ClockSync,
    media: Media,
    sync: Follow,
    /// Made when the first torrent is opened.
    torrents: Option<Torrents>,
    torrent_number: u32,
    /// The same for the search for one, which goes on beside what's playing.
    search_number: u32,
    /// What `view.finding` lists.
    found: Option<Found>,
    /// The title a torrent is being looked up for.
    wanted: Option<Wanted>,
}

/// A title to play from a torrent, and which of its files the addon meant.
struct Wanted {
    number: u32,
    playing: Playing,
    file_index: Option<usize>,
    file_name: Option<String>,
}

struct Begin {
    source: Source,
    position: f64,
    own_file: Option<PathBuf>,
}

impl Worker {
    fn run(mut self, inputs: &Receiver<Input>) {
        let mut next_tick = Instant::now() + TICK;
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match inputs.recv_timeout(wait) {
                Ok(Input::Command(Command::Quit)) | Err(RecvTimeoutError::Disconnected) => break,
                Ok(Input::Command(command)) => self.command(command),
                Ok(Input::Mpv(event)) => self.mpv_event(event),
                Ok(Input::Room(number, event)) if number == self.room_number => {
                    self.room_event(event);
                }
                Ok(Input::Room(..)) => {}
                Ok(Input::RoomOpened(number, identity)) if number == self.opening => {
                    self.room_opened(identity);
                }
                Ok(Input::RoomOpened(..)) => {}
                Ok(Input::DownloadEnded(download)) => {
                    let number = self.view.ended.as_ref().map_or(0, |(number, _)| *number);
                    self.view.ended = Some((number + 1, download));
                }
                Ok(Input::TorrentFound(number, found)) if number == self.search_number => {
                    self.torrent_found(found);
                }
                Ok(Input::TorrentReady(number, ready)) if number == self.torrent_number => {
                    self.torrent_ready(ready);
                }
                Ok(Input::TorrentFound(..) | Input::TorrentReady(..)) => {}
                Err(RecvTimeoutError::Timeout) => {
                    next_tick = Instant::now() + TICK;
                    if self.media.source.is_none()
                        && self.room.is_none()
                        && self.view.finding.is_none()
                    {
                        // Nothing changes by itself while browsing.
                        continue;
                    }
                    self.tick();
                }
            }
            self.publish();
        }
        self.save_party();
        if let Some(room) = self.room.take() {
            room.leave();
        }
        // Before the torrent it may be reading.
        self.mpv.command(&["stop"]).ok();
    }

    fn publish(&mut self) {
        let media = &self.media;
        self.view.number += 1;
        self.view.loaded = media.loaded;
        self.view.failed = media.source.is_some() && media.failed;
        self.view.loading = media.source.is_some() && !media.loaded && !media.failed;
        self.view.buffering = media.loaded && (media.starved || media.seeking);
        self.view.playing = match self.playback() {
            Some(playback) if self.follows_room() => playback.status == Status::Playing,
            _ => media.loaded && !media.paused,
        };
        self.view.download = self.torrents.as_ref().and_then(Torrents::progress);
        self.view.title = media.source.as_ref().map(|source| {
            let name = media.name.as_deref();
            name.unwrap_or_else(|| source.title()).to_string()
        });
        self.view.source = match &self.view.room {
            Some(room) => room.playback.as_ref().and_then(|p| p.source.clone()),
            None => media.source.clone(),
        };
        *self.shared.lock().unwrap() = self.view.clone();
        (self.waker)();
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.view.notice = Some(text.into());
    }

    fn playback(&self) -> Option<&Playback> {
        self.view.room.as_ref()?.playback.as_ref()
    }

    /// Whether the open movie is the one the room is playing.
    fn follows_room(&self) -> bool {
        match (
            self.playback().and_then(|p| p.source.as_ref()),
            &self.media.stands_for,
        ) {
            (Some(room), Some(mine)) => room.same(mine),
            _ => false,
        }
    }

    fn send(&self, message: ClientMessage) {
        if let Some(room) = &self.room {
            room.send(message);
        }
    }

    fn time(&self) -> f64 {
        self.mpv.double("time-pos").unwrap_or(self.view.time)
    }

    // ---- the person's clicks ----

    fn command(&mut self, command: Command) {
        match command {
            Command::Open(path, playing) => self.open_file(&path, playing),
            Command::FindTorrent(magnet) => self.find_torrent(magnet),
            Command::PlayTorrent(index, playing) => self.play_found(index, playing),
            Command::CancelTorrent => self.stop_search(),
            Command::PlayTitle {
                number,
                from,
                playing,
            } => self.play_title(number, from, playing),
            Command::Close => {
                if self.room.is_none() {
                    self.stop_opening();
                    self.view.notice = None;
                    self.unload();
                }
            }
            Command::ForgetClosed => self.view.closed = None,
            Command::ForgetNotice => self.view.notice = None,
            Command::StartRoom { name } => {
                self.view.notice = None;
                self.open_room(&name);
            }
            Command::JoinRoom { name, invite } => {
                let Some((code, invite_token)) = parse_invite(&invite) else {
                    return self.notice("That isn't an invite link. It looks like …/r/ABC234#t=…");
                };
                // Back in a party this PC was in, it's the same person, and still the host.
                let before = parties::get(&code).unwrap_or_default();
                self.join(&name, code, invite_token, before);
            }
            Command::Rejoin { name, code } => {
                if let Some(party) = parties::get(&code) {
                    self.join(&name, code, party.invite_token.clone(), party);
                }
            }
            Command::StartAgain { name, code } => {
                let Some(party) = parties::get(&code) else {
                    return;
                };
                let Some(source) = party.source else { return };
                (self.view.notice, self.view.closed) = (None, None);
                self.open_room(&name);
                self.begin = Some(Begin {
                    source,
                    position: party.position_sec,
                    own_file: party.own_file,
                });
            }
            Command::LeaveRoom => self.leave_room(),
            Command::EndRoom => self.send(ClientMessage::EndRoom),
            Command::Remove(member_id) => self.send(ClientMessage::Kick { member_id }),
            Command::WaitForSlow(enabled) => {
                self.send(ClientMessage::SetWaitForBuffering { enabled });
            }
            Command::Stop => {
                if self.follows_room() {
                    let base_version = self.playback().map_or(0, |p| p.version);
                    self.send(ClientMessage::Stop { base_version });
                } else if self.media.loaded {
                    self.pause(true);
                    self.seek(0.0);
                }
            }
            Command::TogglePlay => {
                let play = !self.view.playing;
                let at = self.time();
                if self.follows_room() {
                    let playback = self.playback().expect("following it");
                    let base_version = playback.version;
                    let position_sec = if play {
                        playback.position_sec
                    } else {
                        at.max(0.0)
                    };
                    self.send(if play {
                        ClientMessage::Play {
                            position_sec,
                            base_version,
                        }
                    } else {
                        ClientMessage::Pause {
                            position_sec,
                            base_version,
                        }
                    });
                } else if self.media.loaded {
                    if play && self.media.ended {
                        self.seek(0.0);
                    }
                    self.pause(!play);
                }
            }
            Command::Seek(to) => self.seek_everyone(to),
            Command::Jump(by) => {
                let from = match self.playback() {
                    Some(playback) if self.follows_room() => {
                        expected_position(playback, self.room_now())
                    }
                    _ => self.time(),
                };
                self.seek_everyone(from + by);
            }
            Command::Subtitles(id) => {
                let id = id.map_or("no".to_string(), |id| id.to_string());
                self.mpv.set("sid", &id).ok();
            }
            Command::Audio(id) => {
                self.mpv.set("aid", &id.to_string()).ok();
            }
            Command::Volume(volume) => {
                self.mpv.set("volume", &format!("{volume:.0}")).ok();
                self.mpv.set("mute", "no").ok();
            }
            Command::ToggleMute => self.mpv.send(&["cycle", "mute"]),
            Command::Chat(text) => {
                let text: String = text.trim().chars().take(MAX_CHAT_LENGTH).collect();
                if !text.is_empty() {
                    self.send(ClientMessage::Chat { text });
                }
            }
            Command::LiftSubtitles(part) => {
                let at = format!("{:.1}", 100.0 - part * 100.0);
                self.mpv.send(&["set", "sub-pos", &at]);
            }
            Command::SkipWaiting => self.send(ClientMessage::SkipWaiting),
            Command::PauseDownload(paused) => {
                if let Some(torrents) = &self.torrents {
                    torrents.pause(paused);
                }
            }
            Command::ApplyLimits => {
                if let Some(torrents) = &self.torrents {
                    torrents.apply_limits();
                }
            }
            Command::Quit => {}
        }
    }

    fn seek_everyone(&mut self, to: f64) {
        if !self.media.loaded {
            return;
        }
        let end = if self.view.duration > 0.0 {
            self.view.duration
        } else {
            f64::MAX
        };
        let to = to.clamp(0.0, end);
        if self.follows_room() {
            let base_version = self.playback().map_or(0, |p| p.version);
            self.send(ClientMessage::Seek {
                position_sec: to,
                base_version,
            });
        } else {
            self.seek(to);
        }
    }

    fn open_file(&mut self, path: &Path, playing: Playing) {
        self.view.notice = None;
        let extension = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if SUBTITLE_EXTENSIONS.contains(&extension.as_str()) {
            if self.media.loaded
                && let Err(e) = self
                    .mpv
                    .command(&["sub-add", &path.to_string_lossy(), "select"])
            {
                self.notice(format!("Couldn't read those subtitles: {e}"));
            }
            return;
        }
        if extension == "torrent" {
            return match std::fs::read(path)
                .map_err(|e| format!("Couldn't open that file: {e}"))
                .and_then(|bytes| read_torrent(bytes.into(), None))
            {
                Ok(found) => {
                    if self.may_pick() {
                        self.stop_search();
                        self.torrent_found(Ok(found));
                    }
                }
                Err(e) => self.notice(e),
            };
        }
        let file_size = match std::fs::metadata(path) {
            Ok(file) if file.is_file() => file.len(),
            Ok(_) => return self.notice("That's a folder. Pick the movie file inside it."),
            Err(e) => return self.notice(format!("Couldn't open that file: {e}")),
        };
        let source = Source::File {
            file_name: path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default(),
            file_size,
            duration_sec: None,
            about: playing.about.clone(),
        };
        let room = self.playback().and_then(|p| p.source.clone());
        let guest = self.view.room.as_ref().is_some_and(|room| !room.is_host);
        // A guest's file is their copy of what the room plays. A host's is the room's next movie,
        // unless it's the one the room is waiting for.
        let stands_for = room.filter(|room| guest || room.same(&source));
        if self.wanted.is_none() {
            self.stop_search();
        }
        self.load(
            &path.to_string_lossy(),
            source,
            stands_for,
            Some(path.into()),
        );
        self.begin_playing(playing, None);
    }

    /// The movie is opening: it's named, and gets a room of its own if it has none.
    fn begin_playing(&mut self, playing: Playing, start_at: Option<f64>) {
        self.media.name = playing.title;
        self.media.start_at = start_at;
        if let Some(name) = playing.party {
            self.open_room(&name);
        }
        self.start_alone();
    }

    /// They asked to watch it, so it starts by itself. A room starts it once everyone's ready.
    fn start_alone(&mut self) {
        if self.view.room.is_none() && !self.view.opening_room {
            self.pause(false);
        }
    }

    /// Where the movie is now, for another source of it to carry on from.
    fn spot(&self, playing: &Playing) -> Option<f64> {
        if !playing.carries_on {
            return None;
        }
        Some(match self.playback() {
            Some(playback) if playback.source.is_some() => {
                expected_position(playback, self.room_now())
            }
            _ => self.time(),
        })
    }

    fn play_title(&mut self, number: u32, from: StreamSource, playing: Playing) {
        self.stop_search();
        (self.view.notice, self.view.answer) = (None, None);
        match from {
            StreamSource::Url(url) => {
                let source = Source::Url {
                    url: url.clone(),
                    title: playing.title.clone(),
                    about: playing.about.clone(),
                };
                let spot = self.spot(&playing);
                self.load(&url, source.clone(), None, None);
                self.begin_playing(playing, spot);
                self.offer_movie();
                self.view.answer = Some((number, Ok(source)));
            }
            StreamSource::Torrent {
                magnet,
                file_index,
                file_name,
            } => {
                self.wanted = Some(Wanted {
                    number,
                    playing,
                    file_index,
                    file_name,
                });
                self.look_up(magnet);
            }
        }
    }

    fn load(
        &mut self,
        address: &str,
        source: Source,
        stands_for: Option<Source>,
        own_file: Option<PathBuf>,
    ) {
        self.stop_torrent();
        self.prepare(source, stands_for, own_file);
        self.open_in_mpv(address);
    }

    /// A new movie is on its way.
    fn prepare(&mut self, source: Source, stands_for: Option<Source>, own_file: Option<PathBuf>) {
        self.media = Media {
            source: Some(source),
            stands_for,
            own_file,
            paused: true,
            rate: 1.0,
            ..Media::default()
        };
        self.sync = Follow {
            auto_started: self.sync.auto_started,
            reported: self.sync.reported,
            ..Follow::default()
        };
        self.view.needs_file = None;
        (self.view.time, self.view.duration, self.view.drift) = (0.0, 0.0, None);
        self.view.tracks.clear();
        self.pause(true);
        self.set_rate(1.0);
    }

    fn open_in_mpv(&mut self, address: &str) {
        // Movies that arrive as they play are read ahead, and wait while there's nothing to show.
        let arrives = address.contains("://");
        self.mpv
            .set("cache", if arrives { "yes" } else { "auto" })
            .ok();
        if let Err(e) = self.mpv.command(&["loadfile", address]) {
            self.media.failed = true;
            self.notice(format!("Couldn't open it: {e}"));
        }
    }

    // ---- torrents ----

    /// Only the host picks the room's movie.
    fn may_pick(&mut self) -> bool {
        let guest = self.view.room.as_ref().is_some_and(|room| !room.is_host);
        if guest {
            self.notice("Only the host can pick the movie.");
        }
        !guest
    }

    fn torrents(&mut self) -> Option<&mut Torrents> {
        if self.torrents.is_none() {
            let input = self.input.clone();
            let ended = move |download| {
                input.send(Input::DownloadEnded(download)).ok();
            };
            let made = Torrents::new(self.library.clone(), ended).and_then(|torrents| {
                self.mpv.serve(PROTOCOL, torrents.opener())?;
                Ok(torrents)
            });
            match made {
                Ok(torrents) => self.torrents = Some(torrents),
                Err(e) => self.notice(format!("Torrents don't work here: {e}")),
            }
        }
        self.torrents.as_mut()
    }

    fn find_torrent(&mut self, magnet: String) {
        if !self.may_pick() {
            return;
        }
        self.stop_search();
        self.view.notice = None;
        self.view.finding = Some(Finding {
            name: magnet_name(&magnet),
            since: Instant::now(),
            videos: None,
        });
        self.look_up(magnet);
    }

    /// Asks the people sharing a torrent for its file list, which comes to `torrent_found`.
    fn look_up(&mut self, magnet: String) {
        self.search_number += 1;
        let (number, input) = (self.search_number, self.input.clone());
        let found = move |found| {
            input.send(Input::TorrentFound(number, found)).ok();
        };
        let Some(torrents) = self.torrents() else {
            let why = self.view.notice.take().unwrap_or_default();
            return self.torrent_found(Err(why));
        };
        torrents.find(magnet, found);
    }

    /// The file list is here. The person picks from it, or a guest gets what the room plays.
    fn torrent_found(&mut self, found: Result<Found, String>) {
        let found = match found {
            Ok(found) => found,
            Err(e) => {
                if let Some(wanted) = self.wanted.take() {
                    self.view.answer = Some((wanted.number, Err(e)));
                    return;
                }
                if self.view.finding.take().is_none() {
                    self.media.failed = true;
                    self.view.fetching = None;
                }
                return self.notice(e);
            }
        };
        if let Some(wanted) = self.wanted.take() {
            let index = wanted_file(&found.videos, &wanted);
            self.play_file(found, index, wanted.playing);
            let source = self.media.source.clone();
            self.view.answer = source.map(|source| (wanted.number, Ok(source)));
            return;
        }
        if let (None, Some(Source::Torrent { file_index, .. })) =
            (&self.view.finding, &self.media.source)
            && self.view.fetching.is_some()
        {
            let index = *file_index as usize;
            return self.fetch(found, index);
        }
        self.view.notice = None;
        self.view.finding = Some(Finding {
            name: found.name.clone(),
            since: Instant::now(),
            videos: Some(found.videos.clone()),
        });
        self.found = Some(found);
    }

    fn play_found(&mut self, index: usize, playing: Playing) {
        if let Some(found) = self.found.take() {
            self.play_file(found, index, playing);
        }
    }

    fn play_file(&mut self, found: Found, index: usize, playing: Playing) {
        self.view.finding = None;
        let Some(video) = found.videos.iter().find(|video| video.index == index) else {
            return;
        };
        let source = Source::Torrent {
            magnet: found.magnet.clone(),
            info_hash: found.info_hash.clone(),
            file_index: index as u32,
            file_name: last_part(&video.name).to_string(),
            file_size: video.size,
            about: playing.about.clone(),
        };
        let spot = self.spot(&playing);
        self.unload();
        self.prepare(source, None, None);
        self.begin_playing(playing, spot);
        self.fetch(found, index);
        // Friends start looking for it now, not once it plays here.
        self.offer_movie();
    }

    /// What the room plays is a torrent: this PC downloads it too.
    fn follow_torrent(&mut self, source: Source) {
        let Source::Torrent { magnet, .. } = &source else {
            return;
        };
        let magnet = magnet.clone();
        self.unload();
        self.prepare(source.clone(), Some(source), None);
        self.view.fetching = Some(Instant::now());
        self.look_up(magnet);
    }

    fn fetch(&mut self, found: Found, index: usize) {
        self.torrent_number += 1;
        let (number, input) = (self.torrent_number, self.input.clone());
        self.view.fetching.get_or_insert_with(Instant::now);
        if let Some(torrents) = self.torrents() {
            torrents.play(found, index, move |ready| {
                input.send(Input::TorrentReady(number, ready)).ok();
            });
        } else {
            self.media.failed = true;
        }
    }

    fn torrent_ready(&mut self, ready: Result<(), String>) {
        match ready {
            Ok(()) => {
                self.open_in_mpv(ADDRESS);
                self.start_alone();
            }
            Err(e) => {
                self.view.fetching = None;
                self.media.failed = true;
                self.notice(e);
            }
        }
    }

    /// Forgets a torrent that was being looked up.
    fn stop_search(&mut self) {
        if self.view.finding.is_none() && self.wanted.is_none() {
            return;
        }
        self.search_number += 1;
        (self.found, self.wanted, self.view.finding) = (None, None, None);
        if let Some(torrents) = &mut self.torrents {
            torrents.stop_search();
        }
    }

    /// Nothing downloads or uploads unless its movie is open.
    fn stop_torrent(&mut self) {
        self.torrent_number += 1;
        self.search_number += 1;
        (self.found, self.wanted) = (None, None);
        (self.view.finding, self.view.fetching) = (None, None);
        if let Some(torrents) = &mut self.torrents {
            let ran = torrents.progress().is_some();
            torrents.stop();
            if ran {
                self.send(ClientMessage::Stats { stats: None });
            }
        }
    }

    fn unload(&mut self) {
        self.stop_torrent();
        self.mpv.command(&["stop"]).ok();
        self.media = Media::default();
        (self.view.time, self.view.duration, self.view.drift) = (0.0, 0.0, None);
        self.view.tracks.clear();
    }

    fn pause(&mut self, paused: bool) {
        self.media.paused = paused;
        self.mpv
            .set("pause", if paused { "yes" } else { "no" })
            .ok();
    }

    fn seek(&mut self, to: f64) {
        self.view.time = to;
        self.media.seeking = true;
        self.media.sought = Some(Instant::now());
        self.media.ended = false;
        if self
            .mpv
            .command(&["seek", &format!("{to:.3}"), "absolute+exact"])
            .is_err()
        {
            self.media.seeking = false;
        }
    }

    fn set_rate(&mut self, rate: f64) {
        if self.media.rate != rate {
            self.media.rate = rate;
            self.mpv.set("speed", &rate.to_string()).ok();
        }
    }

    // ---- mpv ----

    fn mpv_event(&mut self, event: MpvEvent) {
        match event {
            MpvEvent::FileLoaded => {
                self.media.loaded = true;
                self.view.fetching = None;
                if let Some(duration) = self.mpv.double("duration") {
                    self.view.duration = duration;
                }
                if self.view.room.is_none()
                    && let Some(start_at) = self.media.start_at.take()
                {
                    self.seek(start_at);
                }
                self.offer_movie();
                self.apply();
            }
            MpvEvent::Failed(reason) => {
                self.view.fetching = None;
                self.media.loaded = false;
                self.media.failed = true;
                let title = self
                    .media
                    .source
                    .as_ref()
                    .map_or("the movie", Source::title);
                let hint = match reason.as_str() {
                    "unrecognized file format" => ". The file may be damaged or incomplete.",
                    _ => "",
                };
                self.notice(format!("Couldn't play {title}: {reason}{hint}"));
            }
            MpvEvent::Property(name, value) => self.property(&name, value),
            MpvEvent::Log(line) => eprintln!("mpv {line}"),
        }
    }

    fn property(&mut self, name: &str, value: Value) {
        let flag = value == Value::Flag(true);
        match (name, value) {
            ("duration", Value::Double(d)) => self.view.duration = d,
            ("pause", _) => self.media.paused = flag,
            ("seeking", _) => self.media.seeking = flag,
            ("paused-for-cache", _) => self.media.starved = flag,
            ("eof-reached", _) => self.media.ended = flag,
            ("track-list", Value::Text(json)) => {
                self.view.tracks = serde_json::from_str(&json).unwrap_or_default();
            }
            ("volume", Value::Double(v)) => self.view.volume = v,
            ("mute", _) => self.view.muted = flag,
            ("hwdec-current", Value::Text(decoder)) => {
                self.view.decoder = (decoder != "no" && !decoder.is_empty()).then_some(decoder);
            }
            ("display-swapchain", value) => {
                self.view.swapchain = if let Value::Int(address) = value {
                    address
                } else {
                    0
                };
            }
            _ => {}
        }
    }

    // ---- the room ----

    /// Asks for a new room, which this person hosts.
    fn open_room(&mut self, name: &str) {
        if self.room.is_some() || self.view.opening_room {
            return;
        }
        self.view.opening_room = true;
        self.opening += 1;
        let (number, server, input) = (self.opening, self.server.clone(), self.input.clone());
        let name = tidy_name(name);
        std::thread::spawn(move || {
            let opened = room::create(&server).map(|room| Identity {
                code: room.code,
                invite_token: room.invite_token,
                member_id: member_id(),
                name,
                host_key: Some(room.host_key),
            });
            input.send(Input::RoomOpened(number, opened)).ok();
        });
    }

    fn stop_opening(&mut self) {
        self.opening += 1;
        self.view.opening_room = false;
        self.begin = None;
    }

    fn room_opened(&mut self, identity: Result<Identity, String>) {
        self.view.opening_room = false;
        match identity {
            Ok(identity) => self.enter(identity),
            Err(e) => {
                self.begin = None;
                if self.media.source.is_some() {
                    self.notice("Couldn't open a room, so you're watching alone for now.");
                    eprintln!("{e}");
                    self.start_alone();
                } else {
                    self.notice(e);
                }
            }
        }
    }

    /// Goes into a room someone opened earlier. `before` is what this PC knows of it.
    fn join(&mut self, name: &str, code: String, invite_token: String, before: Party) {
        self.stop_opening();
        self.view.notice = None;
        self.enter(Identity {
            code,
            invite_token,
            member_id: if before.member_id.is_empty() {
                member_id()
            } else {
                before.member_id
            },
            name: tidy_name(name),
            host_key: before.host_key,
        });
    }

    fn enter(&mut self, identity: Identity) {
        self.leave_room();
        self.view.closed = None;
        let mut party = parties::get(&identity.code).unwrap_or_else(|| Party {
            code: identity.code.clone(),
            first_joined_at: now_ms(),
            ..Party::default()
        });
        party.invite_token.clone_from(&identity.invite_token);
        party.member_id.clone_from(&identity.member_id);
        party.host_key.clone_from(&identity.host_key);
        if let Some(begin) = &self.begin {
            party.own_file.clone_from(&begin.own_file);
        }
        self.party = Some(party);
        self.party_changed = false;
        self.room_number += 1;
        self.clock = ClockSync::default();
        self.sync = Follow::default();
        self.view.room = Some(RoomView {
            code: identity.code.clone(),
            invite_token: identity.invite_token.clone(),
            member_id: identity.member_id.clone(),
            is_host: identity.host_key.is_some(),
            wait_for_slow: true,
            ..RoomView::default()
        });
        let (input, number) = (self.input.clone(), self.room_number);
        self.room = Some(Room::join(&self.server, identity, move |event| {
            input.send(Input::Room(number, event)).ok();
        }));
    }

    fn leave_room(&mut self) {
        self.save_party();
        self.party = None;
        let Some(room) = self.room.take() else { return };
        self.room_number += 1;
        std::thread::spawn(move || room.leave());
        self.view.room = None;
        self.view.needs_file = None;
        self.view.drift = None;
        self.set_rate(1.0);
        // Nothing plays or downloads outside the party it was for.
        self.unload();
    }

    /// Brings this PC's copy of the party up to date and saves it.
    fn save_party(&mut self) {
        let now = self.room_now();
        let (Some(party), Some(room)) = (&mut self.party, &self.view.room) else {
            return;
        };
        // Nothing is known of a room that never let this person in.
        let Some(playback) = &room.playback else {
            return;
        };
        party.hosted |= room.is_host;
        if room.online {
            party.last_seen_at = now_ms();
            party.state = parties::State::Open;
        }
        if let Some(source) = &playback.source {
            if party
                .source
                .as_ref()
                .is_some_and(|before| !before.same(source))
            {
                party.own_file = None;
            }
            party.source = Some(source.clone());
            party.position_sec = expected_position(playback, now);
        }
        if self.media.stands_for.is_some() && self.media.own_file.is_some() {
            party.own_file.clone_from(&self.media.own_file);
        }
        party.take_in(&room.members, &room.chat);
        parties::save(party);
        self.party_changed = false;
        self.party_saved = Instant::now();
    }

    fn save_party_if_due(&mut self) {
        let since = self.party_saved.elapsed();
        if since >= SAVE_EVERY || (self.party_changed && since >= SAVE_SOON) {
            self.save_party();
        }
    }

    fn room_closed(&mut self, reason: String) {
        let over = matches!(reason.as_str(), "ended" | "gone");
        // It may never have let this person in.
        self.save_party();
        if let Some(party) = self.party.as_mut().filter(|p| over && p.last_seen_at > 0.0) {
            party.state = parties::State::Closed;
            parties::save(party);
        }
        if let Some(room) = &self.view.room {
            self.view.closed = Some(Closed {
                reason,
                code: room.code.clone(),
                source: room.playback.as_ref().and_then(|p| p.source.clone()),
                people: self.party.as_ref().map_or(0, |party| party.people.len()),
                messages: room.chat.len(),
            });
        }
        self.party = None;
        self.leave_room();
    }

    fn room_now(&self) -> f64 {
        now_ms() + self.clock.offset()
    }

    fn room_event(&mut self, event: RoomEvent) {
        let Some(room) = self.view.room.as_mut() else {
            return;
        };
        let news = |message: &ServerMessage| !matches!(message, ServerMessage::Pong { .. });
        self.party_changed |= matches!(&event, RoomEvent::Message(message) if news(message));
        match event {
            RoomEvent::Connected => {}
            RoomEvent::Dropped => room.online = false,
            RoomEvent::Message(message) => match *message {
                ServerMessage::Hello { protocol_version } => {
                    if protocol_version > crate::protocol::PROTOCOL_VERSION {
                        self.notice("This BackRow is out of date, so some things may not work.");
                    }
                }
                ServerMessage::Joined {
                    member_id,
                    is_host,
                    playback,
                    members,
                    chat,
                    settings,
                } => {
                    (room.member_id, room.is_host, room.online) = (member_id, is_host, true);
                    (room.members, room.chat) = (members, chat);
                    room.wait_for_slow = settings.wait_for_buffering;
                    self.sync.copy_sent = false;
                    if playback.source.is_none()
                        && is_host
                        && let Some(begin) = self.begin.take()
                    {
                        self.send(ClientMessage::SetSource {
                            source: begin.source,
                            rights_confirmed: true,
                            position_sec: (begin.position > 1.0).then_some(begin.position),
                        });
                    }
                    self.new_playback(playback);
                    self.offer_movie();
                }
                ServerMessage::State { playback } => self.new_playback(playback),
                ServerMessage::Settings {
                    settings: RoomSettings { wait_for_buffering },
                } => room.wait_for_slow = wait_for_buffering,
                ServerMessage::Members { members } => room.members = members,
                ServerMessage::Chat { message } => room.chat.push(message),
                ServerMessage::Pong {
                    client_time,
                    server_time,
                } => {
                    self.clock.add_sample(client_time, server_time, now_ms());
                    room.round_trip_ms = self.clock.round_trip();
                }
                ServerMessage::Closed { reason } => self.room_closed(reason),
                ServerMessage::Error { message } => self.notice(message),
                ServerMessage::Other => {}
            },
        }
    }

    fn new_playback(&mut self, playback: Playback) {
        let source = playback.source.clone();
        let Some(room) = self.view.room.as_mut() else {
            return;
        };
        room.playback = Some(playback);
        let Some(source) = source else { return };
        if !self.follows_room() {
            self.sync.copy_sent = false;
            let room_is_mine = room_is_mine(self.view.room.as_ref());
            let mine = self.media.source.as_ref();
            if mine.is_some_and(|mine| mine.same(&source))
                || (self.media.own_file.is_some()
                    && self.media.stands_for.is_none()
                    && !room_is_mine)
            {
                // Already open here: the same file, or one opened just before joining.
                self.media.stands_for = Some(source);
            } else if let Source::Url { url, .. } = &source {
                if url.starts_with("https://") || url.starts_with("http://") {
                    let url = url.clone();
                    self.load(&url, source.clone(), Some(source), None);
                }
            } else if matches!(source, Source::Torrent { .. }) {
                self.follow_torrent(source);
            } else if let Some(own) = self.own_file_for(&source) {
                let path = own.to_string_lossy().into_owned();
                self.load(&path, source.clone(), Some(source), Some(own));
            } else {
                self.unload();
                self.view.needs_file = Some(source.title().to_string());
            }
        }
        self.apply();
    }

    /// The file this person watched it from the last time, if it's still there.
    fn own_file_for(&self, source: &Source) -> Option<PathBuf> {
        let party = self.party.as_ref()?;
        let same = party
            .source
            .as_ref()
            .is_none_or(|before| before.same(source));
        party.own_file.clone().filter(|file| same && file.is_file())
    }

    /// A host's newly opened movie becomes the room's.
    fn offer_movie(&mut self) {
        let Some(room) = &self.view.room else { return };
        if !room.is_host || !room.online || self.follows_room() || self.media.failed {
            return;
        }
        let source = match &self.media.source {
            // Nothing is shared: everyone opens a file of their own.
            Some(Source::File {
                file_name,
                file_size,
                about,
                ..
            }) if self.media.loaded => Source::File {
                about: about.clone(),
                file_name: file_name.clone(),
                file_size: *file_size,
                duration_sec: (self.view.duration > 0.0).then_some(self.view.duration),
            },
            // The rights were confirmed when it was picked: see `Command::PlayTorrent` and
            // `Command::PlayTitle`.
            Some(source @ (Source::Torrent { .. } | Source::Url { .. })) => source.clone(),
            _ => return,
        };
        let position = self
            .media
            .start_at
            .take()
            .unwrap_or_else(|| if self.media.loaded { self.time() } else { 0.0 });
        self.media.stands_for = Some(source.clone());
        self.sync.copy_sent = false;
        self.send(ClientMessage::SetSource {
            source,
            rights_confirmed: true,
            position_sec: (position > 1.0).then_some(position),
        });
    }

    /// Goes where the room is now.
    fn apply(&mut self) {
        if !self.follows_room() || !self.media.loaded {
            return;
        }
        let playback = self.playback().expect("following it").clone();
        let target = expected_position(&playback, self.room_now());
        let playing = playback.status == Status::Playing;
        // While playing, small gaps are left to drift correction; when paused, everyone lands on
        // the same frame.
        let tolerance = if playing { DRIFT_IGNORE_SEC } else { 0.01 };
        if (self.time() - target).abs() > tolerance {
            self.seek(target);
        }
        self.set_rate(1.0);
        self.pause(!playing);
    }

    fn tick(&mut self) {
        if self.media.loaded && !self.media.seeking {
            self.view.time = self.time();
        }
        // mpv only leaves for the new place once the read it's in ends, which may be waiting for
        // a part nobody has sent. A seek within what mpv holds is done by now.
        if self.media.seeking
            && let (Some(at), Some(torrents)) = (self.media.sought, &self.torrents)
            && at.elapsed() > SEEK_SETTLES
        {
            torrents.move_on(at);
        }
        if let Some(torrents) = &self.torrents
            && self.download_noted.elapsed() >= SAVE_EVERY
        {
            torrents.note();
            self.download_noted = Instant::now();
        }
        self.view.drift = None;
        self.sync.ticks += 1;
        let repeat = self.sync.ticks.is_multiple_of(RESEND_TICKS);
        let online = self.view.room.as_ref().is_some_and(|room| room.online);
        if online {
            self.save_party_if_due();
            if self.sync.ticks.is_multiple_of(STATS_TICKS) {
                self.send_stats();
            }
        }
        let Some(playback) = self.playback().cloned() else {
            return;
        };
        if !online || playback.source.is_none() {
            return;
        }

        if self.media.failed && self.media.stands_for.is_some() {
            if !self.sync.failure_reported || repeat {
                self.send(ClientMessage::Buffering {
                    is_buffering: false,
                    failed: true,
                });
            }
            self.sync.failure_reported = true;
            return;
        }

        let follows = self.follows_room();
        if follows && self.media.loaded && !self.sync.copy_sent {
            self.sync.copy_sent = true;
            self.send(ClientMessage::Copy {
                copy: Some(MemberCopy {
                    own: self.media.own_file.is_some(),
                    duration_sec: (self.view.duration > 0.0).then_some(self.view.duration),
                }),
            });
        }

        // Not opened yet, or behind: the room waits for this copy.
        let stalled = !follows
            || !self.media.loaded
            || self.media.starved
            || (self.media.seeking && !self.media.ended);
        if stalled {
            let since = *self.sync.stalled_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= STALL_REPORT && (!self.sync.reported || repeat) {
                self.report(true);
            }
        } else {
            self.sync.stalled_since = None;
            if self.sync.reported {
                self.report(false);
            }
        }

        // A movie that was just picked starts by itself, once a copy is ready.
        let fresh = playback.status == Status::Idle
            && playback
                .last_action
                .as_ref()
                .is_some_and(|action| action.kind == "source");
        if !stalled && fresh && self.sync.auto_started != Some(playback.version) {
            self.sync.auto_started = Some(playback.version);
            self.send(ClientMessage::Play {
                position_sec: playback.position_sec,
                base_version: playback.version,
            });
        }

        if stalled || playback.status != Status::Playing || self.media.ended {
            return;
        }
        if self.media.paused {
            self.pause(false);
            return;
        }
        let expected = expected_position(&playback, self.room_now());
        let actual = self.time();
        self.view.drift = Some(actual - expected);
        match drift_correction(expected, actual) {
            Correction::None => self.set_rate(1.0),
            Correction::Rate(rate) => self.set_rate(rate),
            Correction::Seek => {
                self.set_rate(1.0);
                self.seek(expected);
            }
        }
    }

    /// Tells friends how this PC's download is doing.
    fn send_stats(&self) {
        let Some(progress) = self.torrents.as_ref().and_then(Torrents::progress) else {
            return;
        };
        let ahead = self.mpv.double("demuxer-cache-duration").unwrap_or(0.0);
        self.send(ClientMessage::Stats {
            stats: Some(MemberStats {
                download_bps: progress.bytes_per_sec as f64,
                upload_bps: progress.up_bytes_per_sec as f64,
                progress: progress.part.clamp(0.0, 1.0),
                peers: progress.people as u32,
                buffered_sec: ahead.max(0.0).round(),
            }),
        });
    }

    fn report(&mut self, is_buffering: bool) {
        self.sync.reported = is_buffering;
        self.send(ClientMessage::Buffering {
            is_buffering,
            failed: false,
        });
    }
}

/// The file an addon means: the one it numbers or names, else the biggest video.
fn wanted_file(videos: &[TorrentFile], wanted: &Wanted) -> usize {
    let named = |video: &&TorrentFile| {
        let name = last_part(&video.name);
        let wanted = wanted.file_name.as_deref();
        wanted.is_some_and(|wanted| wanted.to_lowercase() == name.to_lowercase())
    };
    let numbered = videos.iter().find(|v| Some(v.index) == wanted.file_index);
    numbered
        .or_else(|| videos.iter().find(named))
        .or_else(|| videos.iter().max_by_key(|video| video.size))
        .map_or(0, |video| video.index)
}

/// The name of a file without its folders.
fn last_part(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

fn magnet_name(magnet: &str) -> String {
    librqbit::Magnet::parse(magnet)
        .ok()
        .and_then(|magnet| magnet.name)
        .unwrap_or_else(|| "a torrent".into())
}

fn room_is_mine(room: Option<&RoomView>) -> bool {
    room.is_some_and(|room| room.is_host)
}

fn tidy_name(name: &str) -> String {
    let name: String = name.trim().chars().take(MAX_NAME_LENGTH).collect();
    if name.is_empty() {
        "Guest".into()
    } else {
        name
    }
}

fn member_id() -> String {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_file_an_addon_means() {
        let file = |index, name: &str, size| TorrentFile {
            index,
            name: name.into(),
            size,
        };
        let videos = [
            file(1, "Show/E01.mkv", 10),
            file(2, "Show/E02.mkv", 30),
            file(4, "Show/E03.mkv", 20),
        ];
        let pick = |file_index, file_name: Option<&str>| {
            let wanted = Wanted {
                number: 0,
                playing: Playing::default(),
                file_index,
                file_name: file_name.map(Into::into),
            };
            wanted_file(&videos, &wanted)
        };
        assert_eq!(pick(Some(4), Some("E01.mkv")), 4);
        // The number is of something that isn't a video, so the name counts.
        assert_eq!(pick(Some(0), Some("e01.MKV")), 1);
        assert_eq!(pick(None, None), 2);
    }
}
