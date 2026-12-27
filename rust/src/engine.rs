//! What plays and why, on a thread of its own: it takes the person's clicks, the room's messages
//! and mpv's events in one queue, keeps the movie in step with the room, and publishes a
//! `Snapshot` for the window to draw. The window never waits for mpv or the network.

// Named in full, since the phone's app reads this file from elsewhere.
#[path = "engine/captions.rs"]
mod captions;
#[path = "engine/fill.rs"]
mod fill;
#[path = "engine/own_copy.rs"]
mod own_copy;
#[path = "engine/saved.rs"]
mod saved;

pub use captions::{Flash, Line, Search, Showing, SubtitleView, TimedState, is_same};
pub use own_copy::{CopyView, Sharing};

use crate::addon_parse::StreamSource;
use crate::addons::Addons;
use crate::copies::{Copies, Copy, Timing};
use crate::downloads::{Downloads, Shown};
use crate::library::{Download, Library};
use crate::links::{self, Link};
use crate::mpv::{Kind, Mpv, MpvEvent, Value, Watcher};
use crate::others::Other;
use crate::own_files;
use crate::parties::{self, Party};
use crate::playing::{PickedFrom, Watch};
use crate::protocol::{
    ChatMessage, ClientMessage, Invite, Invited, MAX_CHAT_LENGTH, MAX_NAME_LENGTH, Member,
    MemberCopy, MemberStats, Playback, ServerMessage, Source, Status, TitleRef,
};
use crate::room::{self, Identity, Room, RoomEvent};
use crate::server;
use crate::shell::Waker;
use crate::sound::Sound;
use crate::subtitle_search::{self, SubtitleSearch};
use crate::subtitles::{self, Choice, Look};
use crate::sync::{
    Aim, ClockSync, Correction, DRIFT_IGNORE_SEC, DRIFT_SEEK_SEC, RanOut, Wish, drift_correction,
    expected_position, now_ms,
};
use crate::timekeeper::Outcome;
use crate::torrents::{ADDRESS, Found, PROTOCOL, Progress, TorrentFile, Torrents, read_torrent};
use crate::web::Fetch;
use captions::Captions;
use own_copy::file_source;
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(500);
/// Short hiccups don't pause the room: a stall is reported once it lasts this long.
const STALL_REPORT: Duration = Duration::from_secs(2);
/// For this long after a seek began, mpv may still name the place it's leaving.
const SEEK_BEGINS: Duration = Duration::from_millis(700);
/// A seek ends on a frame, not always at the very moment that was asked for.
const ABOUT_A_FRAME: f64 = 0.05;
/// How long a seek gets before the read in its way is given up.
const SEEK_SETTLES: Duration = Duration::from_millis(300);
/// A place this close after what mpv holds is what arrives next anyway.
const NEXT_SEC: f64 = 5.0;
/// A stall is repeated now and then, so a reconnect doesn't lose it.
const RESEND_TICKS: u32 = 10;
/// Friends hear how the download is doing this often.
const STATS_TICKS: u32 = 4;
/// A download that's a link plays after this long, whether its link could be checked or not.
const LINK_WAITS: Duration = Duration::from_secs(4);
/// A party is saved this soon after something happens in it, and else this often.
const SAVE_SOON: Duration = Duration::from_secs(1);
const SAVE_EVERY: Duration = Duration::from_secs(15);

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
    /// A file on this PC to play instead of downloading it. Friends still get the torrent.
    pub own_copy: Option<PathBuf>,
}

pub enum Command {
    /// A movie or a subtitle file from this PC.
    Open(PathBuf, Playing),
    /// Looks up a magnet link, to pick a movie from it, or plays a direct link to a video.
    Find(String, Playing),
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
    /// Carries on with something that was started here, from where it stopped: in its party while
    /// that's open, and else in a new one. The person has confirmed they may share it.
    CarryOn {
        name: String,
        source: Source,
        position: f64,
        /// The party, if it's still open.
        code: Option<String>,
    },
    /// The PC or phone was asleep, or is on another network: see `Room::check`.
    #[allow(dead_code)]
    CheckRoom,
    LeaveRoom,
    /// These three are the host's.
    EndRoom,
    Remove(String),
    /// Back to the start, for everyone.
    Stop,
    TogglePlay,
    /// Whatever the movie does now, or is about to do. Only the phone's app asks for this.
    #[allow(dead_code)]
    Pause,
    Seek(f64),
    Jump(f64),
    Subtitles(Choice),
    /// Off, or back to the last ones.
    ToggleSubtitles,
    AddSubtitles(PathBuf),
    /// This much later than they'd be, or earlier.
    SetSubtitleOffset(f64),
    /// Moves them by this much, from the keyboard.
    ShiftSubtitles(f64),
    /// Whether the list of lines to press is open.
    ListLines(bool),
    /// The person hears this line right now: when it starts in the subtitles, as they came.
    HearLine(f64),
    SubtitleLook(Look),
    /// Whether subtitles are timed to the movie, or shown as they come.
    TimeSubtitles(bool),
    /// Looks for the movie's subtitles online, if that hasn't been done.
    FindSubtitles,
    /// A file on this PC to watch instead of what the room plays.
    UseCopy(PathBuf),
    UseRoomCopy,
    /// Shows the person's own copy a step later for each 1, or earlier for each -1.
    ShiftCopy(f64),
    Audio(i64),
    Volume(f64),
    ToggleMute,
    Chat(String),
    /// Moves subtitles up by this part of the picture's height, while the controls are showing.
    LiftSubtitles(f64),
    /// Fills the screen, or shows the whole picture: see `Worker::fill`.
    #[allow(dead_code)]
    Fill(Option<f64>),
    /// Takes back having pressed play while the others weren't ready yet.
    NotReady,
    PauseDownload(bool),
    /// The same, but it only waits: for the app to be on screen, say. The download that the person
    /// asked for isn't paused by it.
    #[allow(dead_code)]
    HoldDownload(bool),
    /// Downloads a title, to have it here. The person has confirmed they may.
    Download {
        watch: Watch,
        poster: Option<String>,
        from: StreamSource,
        picked: Option<PickedFrom>,
    },
    /// Pauses one of `Snapshot::downloads`, by its key, or goes on with it.
    PauseOne(String, bool),
    /// Cancels one of them, or deletes it.
    DeleteOne(String),
    /// Whether they may use the connection there is.
    #[allow(dead_code)]
    AllowDownloads(bool),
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
    /// Its number among all the file's streams, which the room knows it by.
    #[serde(rename = "ff-index")]
    pub stream: Option<u32>,
    /// It comes from another file.
    #[serde(default)]
    pub external: bool,
    #[serde(default)]
    pub forced: bool,
    #[serde(default, rename = "hearing-impaired")]
    pub hearing_impaired: bool,
}

impl Track {
    pub fn is_in_file(&self, kind: &str) -> bool {
        self.kind == kind && !self.external
    }

    pub fn is_stream(&self, stream: u32) -> bool {
        self.is_in_file("sub") && self.stream == Some(stream)
    }

    pub fn language(&self) -> Option<&str> {
        self.lang.as_deref().map(|code| match code {
            "ar" | "ara" => "Arabic",
            "en" | "eng" => "English",
            "fr" | "fre" | "fra" => "French",
            "es" | "spa" => "Spanish",
            "de" | "ger" | "deu" => "German",
            "it" | "ita" => "Italian",
            "tr" | "tur" => "Turkish",
            "ja" | "jpn" => "Japanese",
            "ko" | "kor" => "Korean",
            other => other,
        })
    }

    /// "Arabic · Forced"
    pub fn name(&self) -> String {
        let parts: Vec<&str> = self
            .language()
            .into_iter()
            .chain(self.title.as_deref())
            .collect();
        if parts.is_empty() {
            format!("Track {}", self.id)
        } else {
            parts.join(" · ")
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RoomView {
    pub code: String,
    pub invite_token: String,
    /// The short code that stands for both, once the room server has given it.
    pub invite_code: Option<String>,
    /// The room server gave none, so there's only the link.
    pub has_no_code: bool,
    pub member_id: String,
    pub is_host: bool,
    /// Joined, and the connection is up.
    pub online: bool,
    pub members: Vec<Member>,
    pub chat: Vec<ChatMessage>,
    pub playback: Option<Playback>,
    pub round_trip_ms: Option<f64>,
}

impl RoomView {
    /// How many are here now.
    pub fn here(&self) -> usize {
        self.members.iter().filter(|m| m.connected).count()
    }

    pub fn me(&self) -> Option<&Member> {
        self.members.iter().find(|m| m.id == self.member_id)
    }

    /// This person has pressed play, for when everyone has.
    pub fn is_ready(&self) -> bool {
        self.me().is_some_and(|me| me.ready == Some(true))
    }

    /// Whether this room resumes only together. Room servers from before that say nothing of it.
    pub fn waits_for_all(&self) -> bool {
        self.members.len() > 1 && self.members.iter().any(|m| m.ready.is_some())
    }

    /// The movie is stopped, and goes on only once everyone has pressed play.
    pub fn asks_everyone(&self) -> bool {
        let Some(playback) = &self.playback else {
            return false;
        };
        let last = playback.last_action.as_ref().map(|last| last.kind.as_str());
        let stopped = match playback.status {
            Status::Paused => true,
            // A movie that was just picked starts by itself.
            Status::Idle => playback.source.is_some() && last != Some("source"),
            Status::Playing | Status::Waiting => false,
        };
        stopped && self.waits_for_all()
    }

    /// The host removes people. While the host isn't connected, anyone can, so nobody is stuck.
    pub fn can_remove(&self) -> bool {
        let host_is_here = self.members.iter().any(|m| m.is_host && m.connected);
        self.is_host || (self.waits_for_all() && !host_is_here)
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
    /// In a room that hasn't said yet what it plays.
    pub entering: bool,
    /// Opening a room, before there's one to show.
    pub opening_room: bool,
    /// Asking the room server which party an invite code is for.
    pub finding_party: bool,
    pub title: Option<String>,
    /// The room plays something this PC needs its own file for.
    pub needs_file: Option<String>,
    /// A torrent the person is opening.
    pub finding: Option<Finding>,
    /// A link the person pasted is being tried.
    pub trying_link: bool,
    /// Something that shows for a moment, and which one it is.
    pub flash: Option<(u32, Flash)>,
    pub subtitles: SubtitleView,
    /// The person's own copy, when they're watching one.
    pub copy: Option<CopyView>,
    /// The file they picked for this movie has moved or changed.
    pub copy_missing: bool,
    /// What came of the `Command::PlayTitle` with this number: what plays now, or why nothing does.
    pub answer: Option<(u32, Result<Source, String>)>,
    /// Since when the open movie, a torrent, has been waiting for people who share it.
    pub fetching: Option<Instant>,
    pub download: Option<Progress>,
    /// What the person asked to download, newest first.
    pub downloads: Arc<Vec<Shown>>,
    pub loaded: bool,
    /// It can't be played here.
    pub failed: bool,
    pub loading: bool,
    pub buffering: bool,
    pub time: f64,
    pub duration: f64,
    pub playing: bool,
    /// It has played to its very end, and stands still there.
    pub at_end: bool,
    pub tracks: Vec<Track>,
    pub sound: Sound,
    /// How far this copy is from where the room is, in seconds.
    pub drift: Option<f64>,
    /// The picture's width by its height, as it's shown.
    pub shape: Option<f64>,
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
    /// The room's own invite code, by the room's number.
    InviteCode(u32, Option<String>),
    /// The party a typed code is for, and the name to join it with.
    InviteFound(u32, String, Result<Invite, String>),
    /// The number tells the current torrent's events from an earlier one's.
    TorrentFound(u32, Result<Found, String>),
    TorrentReady(u32, Result<(), String>),
    /// Whether the person's copy is the torrent's very file. The number is the torrent's.
    CopyChecked(u32, bool),
    DownloadEnded(Download),
    LinkOpened(u32, Result<Link, String>),
    /// A download that's a link is about to be played. The addon may have given a new link.
    LinkChecked(u32, String, Option<String>),
    SubtitleText(u32, Result<String, String>),
    SubtitlesFound(u32, Result<subtitle_search::Results, String>),
    /// Other subtitles to time the chosen ones through, by the search's number, and whether there
    /// are more.
    OtherSubtitles(u32, Vec<Other>, bool),
    /// How timing them to the movie goes, by the same number as `SubtitleText`.
    SubtitlesTimed(u32, Outcome),
}

#[derive(Clone)]
pub struct Engine {
    input: Sender<Input>,
    snapshot: Arc<Mutex<Snapshot>>,
    done: Arc<Mutex<Option<std::thread::JoinHandle<()>>>>,
}

impl Engine {
    pub fn start(mpv: Mpv, library: Arc<Library>, addons: Arc<Addons>, waker: Waker) -> Engine {
        let (input, inputs) = channel();
        let link = Arc::default();
        if let Err(e) = mpv.serve(links::PROTOCOL, links::opener(Arc::clone(&link))) {
            eprintln!("Links won't play: {e}");
        }
        let fetch = crate::web::fetcher();
        let search = SubtitleSearch::new(addons.clone(), &crate::folders::data(), fetch.clone());
        let captions = Captions::new(Arc::new(search));
        let sound = Sound::open_in(&crate::folders::data());
        if let Some(sound) = sound {
            mpv.set("volume", &format!("{:.0}", sound.volume)).ok();
            mpv.set("mute", if sound.muted { "yes" } else { "no" }).ok();
        }
        let snapshot = Arc::new(Mutex::new(Snapshot {
            sound: sound.unwrap_or_default(),
            subtitles: SubtitleView {
                look: captions.look(),
                ..SubtitleView::default()
            },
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
                ("dwidth", Kind::Int),
                ("dheight", Kind::Int),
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
        let downloads = Downloads::open(library.clone(), addons.clone(), fetch.clone());
        let worker = Worker {
            mpv,
            _watcher: watcher,
            library,
            addons,
            fetch,
            input: input.clone(),
            shared: snapshot.clone(),
            waker,
            view: snapshot.lock().unwrap().clone(),
            room: None,
            room_number: 0,
            opening: 0,
            begin: None,
            carries_on: false,
            party: None,
            party_changed: false,
            party_saved: Instant::now(),
            download_noted: Instant::now(),
            downloads,
            downloads_seen: Instant::now(),
            downloads_wait: false,
            sound_saved: sound.unwrap_or_default(),
            told_stats: false,
            clock: ClockSync::default(),
            media: Media::default(),
            sync: Follow::default(),
            torrents: None,
            torrent_number: 0,
            search_number: 0,
            found: None,
            wanted: None,
            captions,
            copies: Copies::open(),
            link,
            link_number: 0,
            link_for: None,
            picture: (0, 0),
            filled: None,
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
    /// It was downloaded before, whole, and plays from there.
    saved: Option<PathBuf>,
    /// What to give the room instead of `source`: this is a copy of it.
    offer: Option<Source>,
    /// How this file's time goes with the room's.
    timing: Timing,
    /// How long this file is, in its own time.
    length: f64,
    sharing: Option<Sharing>,
    /// Where to start, when it takes over from another source of the same movie.
    start_at: Option<f64>,
    loaded: bool,
    failed: bool,
    paused: bool,
    seeking: bool,
    /// When the last seek began.
    sought: Option<Instant>,
    /// It goes to what arrives next.
    is_next: bool,
    /// Up to where mpv held the movie, in the file's own time.
    held_until: f64,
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
    ran_out: RanOut,
    /// It ran out, and goes on once there's enough ahead.
    gathering: bool,
    /// The room version this copy already pressed play for, so it presses once per new movie.
    auto_started: Option<u64>,
    /// The room has been given this movie, and hasn't answered yet or plays it already.
    offered: bool,
    /// The room has been told which copy this is.
    copy_sent: bool,
    /// Where this person asked the room to go, until it's there.
    aim: Option<Aim>,
    /// What this person asked for with the play button, until the room does it.
    wish: Option<Wish>,
}

struct Worker {
    mpv: Mpv,
    _watcher: Watcher,
    library: Arc<Library>,
    addons: Arc<Addons>,
    fetch: Fetch,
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
    /// The person asked for the movie, not only for the party it's in, so it starts by itself
    /// while nobody else is there.
    carries_on: bool,
    /// This PC's copy of the party it's in.
    party: Option<Party>,
    party_changed: bool,
    party_saved: Instant,
    /// When the list of downloads last heard how much of the movie is here.
    download_noted: Instant,
    /// What the person asked to download, when it was last looked at, and whether it waits for the
    /// movie that's playing.
    downloads: Downloads,
    downloads_seen: Instant,
    downloads_wait: bool,
    sound_saved: Sound,
    /// Whether friends see how this PC's download is doing.
    told_stats: bool,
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
    captions: Captions,
    copies: Copies,
    /// The link that's playing, for mpv to read.
    link: Arc<Mutex<Option<Link>>>,
    /// Goes up with every link that's tried.
    link_number: u32,
    link_for: Option<LinkFor>,
    /// The picture's width and height, as they came last.
    picture: (i64, i64),
    /// The picture fills the screen, and this part of it is cut off at the bottom.
    filled: Option<f64>,
}

/// What a link is being tried for.
enum LinkFor {
    /// The person chose it. The number is `Command::PlayTitle`'s; a pasted link has none.
    Playing {
        number: Option<u32>,
        source: Source,
        playing: Box<Playing>,
    },
    /// The room plays it.
    Room,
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
    /// The person's, for the new room.
    name: String,
}

impl Worker {
    fn run(mut self, inputs: &Receiver<Input>) {
        let mut next_tick = Instant::now() + TICK;
        self.show_downloads();
        self.publish();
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
                Ok(Input::InviteCode(number, code)) => {
                    if number == self.room_number
                        && let Some(room) = &mut self.view.room
                    {
                        room.has_no_code = code.is_none();
                        room.invite_code = code;
                    }
                }
                Ok(Input::InviteFound(number, name, invite)) => {
                    if number == self.opening {
                        self.view.finding_party = false;
                        match invite {
                            Ok(invite) => self.join_invited(&name, invite),
                            Err(problem) => self.notice(problem),
                        }
                    }
                }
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
                Ok(Input::CopyChecked(number, shares)) => self.copy_checked(number, shares),
                Ok(Input::LinkOpened(number, link)) if number == self.link_number => {
                    self.link_opened(link);
                }
                Ok(Input::LinkOpened(..)) => {}
                Ok(Input::LinkChecked(number, key, url)) if number == self.link_number => {
                    self.link_checked(&key, url);
                }
                Ok(Input::LinkChecked(..)) => {}
                Ok(Input::SubtitleText(number, text)) => self.subtitle_text(number, text),
                Ok(Input::SubtitlesFound(number, found)) => self.subtitles_found(number, found),
                Ok(Input::OtherSubtitles(number, others, more)) => {
                    self.others_came(number, others, more);
                }
                Ok(Input::SubtitlesTimed(number, outcome)) => self.subtitles_timed(number, outcome),
                Err(RecvTimeoutError::Timeout) => {
                    next_tick = Instant::now() + TICK;
                    let news = self.follow_downloads();
                    if self.media.source.is_none()
                        && self.room.is_none()
                        && self.view.finding.is_none()
                    {
                        // Nothing else changes by itself while browsing.
                        if news {
                            self.publish();
                        }
                        continue;
                    }
                    self.save_sound();
                    self.tick();
                }
            }
            self.publish();
        }
        self.save_sound();
        self.save_party();
        self.downloads.close();
        if let Some(room) = self.room.take() {
            room.leave();
        }
        // Before the torrent it may be reading.
        self.mpv.command(&["stop"]).ok();
    }

    fn save_sound(&mut self) {
        if self.view.sound != self.sound_saved {
            self.sound_saved = self.view.sound;
            self.sound_saved.save_in(&crate::folders::data());
        }
    }

    fn publish(&mut self) {
        let media = &self.media;
        self.view.number += 1;
        self.view.loaded = media.loaded;
        self.view.failed = media.source.is_some() && media.failed;
        self.view.loading = media.source.is_some() && !media.loaded && !media.failed;
        self.view.buffering =
            media.loaded && (media.starved || media.seeking || self.sync.gathering);
        self.view.playing = match self.playback() {
            Some(playback) if self.follows_room() && self.is_online() => match &self.sync.wish {
                Some(wish) => wish.play,
                // While the room waits for someone it goes on by itself, so it can be paused.
                None => matches!(playback.status, Status::Playing | Status::Waiting),
            },
            _ => media.loaded && !media.paused,
        };
        self.view.at_end = media.loaded && media.ended;
        self.view.download = self.torrents.as_ref().and_then(Torrents::progress);
        self.view.trying_link =
            matches!(self.link_for, Some(LinkFor::Playing { number: None, .. }));
        self.view.title = media.source.as_ref().map(|source| {
            let source = media.offer.as_ref().unwrap_or(source);
            let name = media.name.as_deref();
            name.unwrap_or_else(|| source.title()).to_string()
        });
        self.view.source = match &self.view.room {
            Some(room) => room.playback.as_ref().and_then(|p| p.source.clone()),
            None => media.offer.clone().or(media.source.clone()),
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

    fn is_online(&self) -> bool {
        self.view.room.as_ref().is_some_and(|room| room.online)
    }

    /// Whether the room can't be reached and nobody else is in it. The movie then does what this
    /// person wants, and the room follows once it's back.
    fn is_on_its_own(&self) -> bool {
        let room = self.view.room.as_ref();
        room.is_some_and(|room| !room.online && room.members.len() < 2) && self.follows_room()
    }

    fn send(&self, message: ClientMessage) {
        if let Some(room) = &self.room {
            room.send(message);
        }
    }

    /// Where this copy is, in the room's time.
    fn time(&self) -> f64 {
        let at = self.mpv.double("time-pos");
        at.map_or(self.view.time, |at| self.media.timing.to_room(at))
    }

    // ---- the person's clicks ----

    fn command(&mut self, command: Command) {
        match command {
            Command::Open(path, playing) => self.open_file(&path, playing),
            Command::Find(address, playing) => self.find(address, playing),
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
            // Friends have to know who comes in.
            Command::JoinRoom { name, .. } | Command::Rejoin { name, .. }
                if name.trim().is_empty() =>
            {
                self.notice(NO_NAME);
            }
            Command::JoinRoom { name, invite } => {
                self.view.notice = None;
                match Invited::parse(&invite) {
                    Ok(Invited::Link(invite)) => self.join_invited(&name, invite),
                    Ok(Invited::Code(code)) => self.find_party(name, code),
                    Err(problem) => self.notice(problem),
                }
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
                self.begin_again(Begin {
                    source,
                    position: party.position_sec,
                    name,
                });
            }
            Command::CarryOn {
                name,
                source,
                position,
                code,
            } => {
                (self.view.notice, self.view.closed) = (None, None);
                let begin = Begin {
                    source,
                    position,
                    name,
                };
                match code.and_then(|code| parties::get(&code)) {
                    Some(party) => {
                        let (code, token) = (party.code.clone(), party.invite_token.clone());
                        // For when the room turns out to be gone. Only the host may share it.
                        let (hosted, alone) = (party.hosted, party.others().is_empty());
                        self.join(&begin.name, code, token, party);
                        // Nobody watches without the others: with friends, it waits for a press.
                        (self.begin, self.carries_on) = (hosted.then_some(begin), alone);
                    }
                    None => self.begin_again(begin),
                }
            }
            Command::CheckRoom => {
                if let Some(room) = &self.room {
                    room.check();
                }
            }
            Command::LeaveRoom => self.leave_room(),
            Command::EndRoom => self.send(ClientMessage::EndRoom),
            Command::Remove(member_id) => self.send(ClientMessage::Kick { member_id }),
            Command::Stop => {
                if self.follows_room() && !self.is_on_its_own() {
                    let base_version = self.playback().map_or(0, |p| p.version);
                    self.send(ClientMessage::Stop { base_version });
                } else if self.media.loaded {
                    self.pause(true);
                    self.seek(0.0);
                }
            }
            Command::TogglePlay => {
                let play = !self.view.playing;
                if self.follows_room() && !self.is_on_its_own() {
                    self.play_for_everyone(play);
                } else if self.media.loaded {
                    if play && self.media.ended {
                        self.seek(0.0);
                    }
                    self.pause(!play);
                }
            }
            Command::Pause => {
                let status = self.playback().map(|playback| playback.status);
                if !self.follows_room() || self.is_on_its_own() {
                    self.pause(true);
                } else if matches!(status, Some(Status::Paused | Status::Idle)) {
                    self.not_ready();
                } else {
                    self.play_for_everyone(false);
                }
            }
            Command::Seek(to) => self.seek_everyone(to),
            Command::Jump(by) => {
                let from = match (&self.sync.aim, self.playback()) {
                    // Pressed again before the room got there.
                    (Some(aim), _) => aim.to,
                    (None, Some(playback)) if self.follows_room() && self.is_online() => {
                        expected_position(playback, self.room_now())
                    }
                    _ => self.place(),
                };
                self.seek_everyone(from + by);
            }
            Command::Subtitles(choice) => self.choose_subtitles(choice),
            Command::ToggleSubtitles => self.toggle_subtitles(),
            Command::AddSubtitles(path) => self.add_subtitles(&path),
            Command::SetSubtitleOffset(to) => self.set_offset(to),
            Command::ShiftSubtitles(by) => {
                let now = self.view.subtitles.movie.offset_sec;
                self.shift_subtitles(now + by, true);
            }
            Command::ListLines(open) => self.list_lines(open),
            Command::HearLine(line) => self.hear_line(line),
            Command::SubtitleLook(look) => self.set_look(look),
            Command::TimeSubtitles(times) => self.set_times(times),
            Command::FindSubtitles => self.find_subtitles(),
            Command::UseCopy(path) => self.use_copy(&path),
            Command::UseRoomCopy => self.use_room_copy(),
            Command::ShiftCopy(way) => self.shift_copy(way),
            Command::Audio(id) => {
                self.mpv.set("aid", &id.to_string()).ok();
                self.keep_sound(id);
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
            Command::LiftSubtitles(part) => self.lift_subtitles(part),
            Command::Fill(below) => self.fill(below),
            Command::NotReady => self.not_ready(),
            Command::PauseDownload(paused) => {
                if let Some(torrents) = &self.torrents {
                    torrents.pause(paused);
                }
                if let Some(source) = self.media.source.clone() {
                    self.downloads
                        .pause_playing(&source, paused, self.torrents.as_ref());
                    self.show_downloads();
                }
            }
            Command::HoldDownload(waits) => {
                if let Some(torrents) = &self.torrents {
                    torrents.pause(waits);
                }
            }
            Command::Download {
                watch,
                poster,
                from,
                picked,
            } => {
                let torrents = self.torrents.as_ref();
                let added = self.downloads.add(watch, poster, from, picked, torrents);
                if let Err(problem) = added {
                    self.notice(problem);
                }
                self.show_downloads();
            }
            Command::PauseOne(key, paused) => {
                self.downloads.pause(&key, paused, self.torrents.as_ref());
                self.show_downloads();
            }
            Command::DeleteOne(key) => {
                if let Err(problem) = self.downloads.delete(&key, self.torrents.as_ref()) {
                    self.notice(problem);
                }
                self.show_downloads();
            }
            Command::AllowDownloads(allowed) => {
                self.downloads.allow(allowed);
                self.follow_downloads();
            }
            Command::ApplyLimits => {
                if let Some(torrents) = &self.torrents {
                    torrents.apply_limits();
                }
            }
            Command::Quit => {}
        }
    }

    /// Plays or pauses the room's movie. Like a seek, it happens here at once where it can, and the
    /// room follows.
    fn play_for_everyone(&mut self, play: bool) {
        // Cut off from the others, it waits for them as they do.
        if !self.is_online() {
            return;
        }
        if self.media.loaded && (!play || self.can_start()) {
            self.pause(!play);
            if let Some(wish) = &mut self.sync.wish {
                // Pressed again before the room's answer to the first, which decides what's asked.
                wish.play = play;
                return;
            }
            self.sync.wish = Some(Wish::new(play));
        }
        self.ask_to_play(play);
        if play {
            self.show_ready(true);
        }
    }

    /// Takes back having pressed play, while the others weren't ready yet.
    fn not_ready(&mut self) {
        // It may have been the last one, and the room not have said so yet.
        if self.sync.wish.take().is_some() {
            self.apply(false);
        }
        let Some(playback) = self.playback() else {
            return;
        };
        let (position_sec, base_version) = (playback.position_sec, playback.version);
        self.send(ClientMessage::Pause {
            position_sec,
            base_version,
        });
        self.show_ready(false);
    }

    fn ask_to_play(&self, play: bool) {
        let Some(playback) = self.playback() else {
            return;
        };
        let base_version = playback.version;
        self.send(if play {
            ClientMessage::Play {
                position_sec: playback.position_sec,
                base_version,
            }
        } else {
            ClientMessage::Pause {
                position_sec: self.place().max(0.0),
                base_version,
            }
        });
    }

    /// Whether the room will play as soon as this person asks: nobody else has to say so first.
    fn can_start(&self) -> bool {
        let Some(room) = &self.view.room else {
            return false;
        };
        let status = room.playback.as_ref().map(|playback| playback.status);
        let is_stopped = matches!(status, Some(Status::Paused | Status::Idle));
        let mut others = room.members.iter().filter(|m| m.id != room.member_id);
        others.all(|m| {
            is_stopped && m.connected && !m.buffering && !m.failed && m.ready != Some(false)
        })
    }

    /// Shows this person as ready, or not, before the room says so too.
    fn show_ready(&mut self, ready: bool) {
        if let Some(room) = self.view.room.as_mut()
            && let Some(me) = room.members.iter_mut().find(|m| m.id == room.member_id)
            && me.ready.is_some()
        {
            me.ready = Some(ready);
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
        if !self.follows_room() || self.is_on_its_own() {
            return self.seek(to);
        }
        if !self.is_online() {
            return;
        }
        match &mut self.sync.aim {
            // The room drops a second one that comes before its answer to the first.
            Some(aim) => aim.to = to,
            None => self.ask_to_seek(to),
        }
        // The answer can take a while, most of all while a download fills the connection. The movie
        // goes there now, and the room and everyone else a moment later.
        self.seek(to);
    }

    fn ask_to_seek(&mut self, to: f64) {
        self.sync.aim = Some(Aim::new(to));
        let base_version = self.playback().map_or(0, |p| p.version);
        self.send(ClientMessage::Seek {
            position_sec: to,
            base_version,
        });
    }

    /// Where the movie is, or where it's on its way to.
    fn place(&self) -> f64 {
        if self.sync.aim.is_some() || self.is_leaving() {
            self.view.time
        } else {
            self.time()
        }
    }

    /// Whether the last seek has only begun, so that mpv may not have left yet.
    fn is_leaving(&self) -> bool {
        self.media.seeking
            || ((self.media.sought).is_some_and(|at| at.elapsed() < SEEK_BEGINS)
                && (self.time() - self.view.time).abs() > 1.0)
    }

    fn open_file(&mut self, path: &Path, playing: Playing) {
        self.view.notice = None;
        let is_torrent = own_files::name(path).to_lowercase().ends_with(".torrent");
        if subtitles::is_subtitle_file(path) {
            return self.add_subtitles(path);
        }
        if is_torrent {
            let mut bytes = Vec::new();
            return match own_files::open(path)
                .and_then(|mut file| file.read_to_end(&mut bytes))
                .map_err(|e| format!("Couldn't open that file: {e}"))
                .and_then(|_| read_torrent(bytes.into(), None))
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
        // A guest's file is their copy of what the room plays. A host's is the room's next movie,
        // unless it's the one the room is waiting for.
        let guest = self.view.room.as_ref().is_some_and(|room| !room.is_host);
        let waiting = self.view.needs_file.is_some();
        if guest || waiting {
            return self.use_copy(path);
        }
        let copy = match Copy::of(path) {
            Ok(copy) => copy,
            Err(problem) => return self.notice(problem),
        };
        let mut source = file_source(path, copy.size, None);
        if let Source::File { about, .. } = &mut source {
            about.clone_from(&playing.about);
        }
        // To find it again when it's carried on with.
        self.copies.set(&source.key(), Some(copy));
        if self.wanted.is_none() {
            self.stop_search();
        }
        self.load(
            &own_files::address(path),
            Media {
                source: Some(source),
                own_file: Some(path.into()),
                ..Media::default()
            },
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
        if let Some(item) = self.downloads.whole_from(&from) {
            return self.play_item(number, &item, playing);
        }
        match from {
            StreamSource::Url(url) => {
                self.play_link(url, Some(number), playing);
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

    /// Tries a link the person chose. What plays now carries on until it works.
    fn play_link(&mut self, url: String, number: Option<u32>, playing: Playing) {
        let source = Source::Url {
            url: url.clone(),
            title: playing.title.clone(),
            about: playing.about.clone(),
        };
        self.try_link(
            url,
            LinkFor::Playing {
                number,
                source,
                playing: Box::new(playing),
            },
        );
    }

    fn try_link(&mut self, url: String, link_for: LinkFor) {
        self.link_number += 1;
        self.link_for = Some(link_for);
        let (number, input) = (self.link_number, self.input.clone());
        let (addons, fetch) = (self.addons.clone(), self.fetch.clone());
        std::thread::spawn(move || {
            let link = links::open(&url, |address| addons.is_own(address), &fetch);
            input.send(Input::LinkOpened(number, link)).ok();
        });
    }

    fn link_opened(&mut self, link: Result<Link, String>) {
        match (link, self.link_for.take()) {
            (_, None) => {}
            (
                Ok(link),
                Some(LinkFor::Playing {
                    number,
                    source,
                    playing,
                }),
            ) => {
                let spot = self.spot(&playing);
                self.set_link(link);
                self.load(
                    links::ADDRESS,
                    Media {
                        source: Some(source.clone()),
                        ..Media::default()
                    },
                );
                self.begin_playing(*playing, spot);
                self.offer_movie();
                if let Some(number) = number {
                    self.view.answer = Some((number, Ok(source)));
                }
            }
            (Ok(link), Some(LinkFor::Room)) => {
                self.set_link(link);
                self.open_in_mpv(links::ADDRESS);
            }
            (Err(problem), Some(LinkFor::Playing { number, .. })) => match number {
                Some(number) => self.view.answer = Some((number, Err(problem))),
                None => self.notice(problem),
            },
            (Err(problem), Some(LinkFor::Room)) => {
                self.media.failed = true;
                self.notice(problem);
            }
        }
    }

    fn load(&mut self, address: &str, media: Media) {
        self.stop_torrent();
        self.prepare(media);
        self.open_in_mpv(address);
    }

    /// A new movie is on its way.
    fn prepare(&mut self, media: Media) {
        self.media = Media {
            paused: true,
            rate: 1.0,
            ..media
        };
        self.sync = Follow {
            auto_started: self.sync.auto_started,
            // Either way the room waits for this copy, until it hears otherwise.
            reported: self.sync.reported || self.sync.failure_reported,
            ..Follow::default()
        };
        self.view.needs_file = None;
        (self.view.copy, self.view.copy_missing) = (None, false);
        (self.view.time, self.view.duration, self.view.drift) = (0.0, 0.0, None);
        self.view.tracks.clear();
        self.subtitles_for_movie();
        self.pause(true);
        self.apply_rate();
    }

    fn open_in_mpv(&mut self, address: &str) {
        // Movies that arrive as they play are read ahead, and wait while there's nothing to show.
        let arrives = address.contains("://") && !address.starts_with("fdclose:");
        self.mpv
            .set("cache", if arrives { "yes" } else { "auto" })
            .ok();
        // A track that's turned on once the movie is open misses the line that's being said.
        let sid = if self.has_subtitles_inside() {
            "auto"
        } else {
            "no"
        };
        self.mpv.set("sid", sid).ok();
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

    fn find(&mut self, address: String, playing: Playing) {
        if !self.may_pick() {
            return;
        }
        self.stop_search();
        self.view.notice = None;
        if !address.starts_with("magnet:") {
            return self.play_link(address, None, playing);
        }
        let magnet = address;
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
            let name = wanted.file_name.as_deref();
            let index = wanted_file(&found.videos, wanted.file_index, name);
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
        if let Some(path) = &playing.own_copy {
            match Copy::of(path) {
                Ok(copy) => self.copies.set(&source.key(), Some(copy)),
                Err(problem) => return self.notice(problem),
            }
        }
        if let Some(copy) = self.known_copy(&source) {
            self.play_copy(source, &copy);
            self.begin_playing(playing, spot);
            return self.offer_movie();
        }
        if let Some(path) = self.downloads.whole(&source) {
            self.play_saved(source, path);
            self.begin_playing(playing, spot);
            return self.offer_movie();
        }
        // It arrives anyway while it's watched, so it isn't paused any more.
        self.downloads
            .pause_playing(&source, false, self.torrents.as_ref());
        let missing = self.view.copy_missing;
        self.unload();
        self.prepare(Media {
            source: Some(source),
            ..Media::default()
        });
        self.view.copy_missing = missing;
        if missing {
            self.notice("Your copy was moved or changed, so this downloads instead");
        }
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
        self.prepare(Media {
            source: Some(source.clone()),
            stands_for: Some(source),
            ..Media::default()
        });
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
        if matches!(self.link_for, Some(LinkFor::Playing { .. })) {
            self.link_number += 1;
            self.link_for = None;
        }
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
        self.forget_torrent();
        if let Some(torrents) = &mut self.torrents {
            torrents.stop();
            self.send_stats();
        }
    }

    /// What's still being looked up or opened isn't wanted any more.
    fn forget_torrent(&mut self) {
        self.torrent_number += 1;
        self.search_number += 1;
        self.link_number += 1;
        (self.found, self.wanted, self.link_for) = (None, None, None);
        (self.view.finding, self.view.fetching) = (None, None);
    }

    fn unload(&mut self) {
        self.stop_torrent();
        self.mpv.command(&["stop"]).ok();
        self.media = Media::default();
        (self.view.copy, self.view.copy_missing) = (None, false);
        self.subtitles_for_movie();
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
        let to = self.media.timing.to_file(to).max(0.0);
        if let Some(until) = self.mpv.double("demuxer-cache-time") {
            self.media.held_until = until;
        }
        self.media.is_next = (0.0..NEXT_SEC).contains(&(to - self.media.held_until));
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
            self.apply_rate();
        }
    }

    fn apply_rate(&mut self) {
        let speed = self.media.rate * self.media.timing.scale;
        self.mpv.set("speed", &speed.to_string()).ok();
    }

    fn set_length(&mut self, length: f64) {
        self.media.length = length;
        self.view.duration = self.media.timing.to_room(length);
    }

    // ---- mpv ----

    fn mpv_event(&mut self, event: MpvEvent) {
        match event {
            MpvEvent::FileLoaded => {
                self.media.loaded = true;
                self.view.fetching = None;
                if let Some(length) = self.mpv.double("duration") {
                    self.set_length(length);
                }
                self.line_up();
                self.start_subtitles();
                if self.view.room.is_none()
                    && let Some(start_at) = self.media.start_at.take()
                {
                    self.seek(start_at);
                }
                self.offer_movie();
                self.apply(false);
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
            // It stays open at its end, and says so in a property.
            MpvEvent::Ended => {}
            MpvEvent::Log(line) => eprintln!("mpv {line}"),
        }
    }

    fn property(&mut self, name: &str, value: Value) {
        let flag = value == Value::Flag(true);
        match (name, value) {
            ("duration", Value::Double(length)) => self.set_length(length),
            ("pause", _) => self.media.paused = flag,
            ("seeking", _) => self.media.seeking = flag,
            ("paused-for-cache", _) => self.media.starved = flag,
            ("eof-reached", _) => self.media.ended = flag,
            ("track-list", Value::Text(json)) => {
                self.view.tracks = serde_json::from_str(&json).unwrap_or_default();
                // Other subtitles may stay on a filled screen another way.
                if self.filled.is_some() {
                    self.apply_look();
                }
            }
            ("dwidth", Value::Int(pixels)) => self.take_size(true, pixels),
            ("dheight", Value::Int(pixels)) => self.take_size(false, pixels),
            ("volume", Value::Double(v)) => self.view.sound.volume = v,
            ("mute", _) => self.view.sound.muted = flag,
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
        let (number, server, input) = (self.opening, server::address(), self.input.clone());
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

    /// Opens a new room with a movie from before.
    fn begin_again(&mut self, begin: Begin) {
        self.open_room(&begin.name);
        self.begin = Some(begin);
    }

    fn stop_opening(&mut self) {
        self.opening += 1;
        (self.view.opening_room, self.view.finding_party) = (false, false);
        self.begin = None;
    }

    /// Asks the room server which party a code is for, then joins it.
    fn find_party(&mut self, name: String, code: String) {
        self.stop_opening();
        self.view.finding_party = true;
        let (number, server, input) = (self.opening, server::address(), self.input.clone());
        std::thread::spawn(move || {
            let invite = room::find_invite(&server, &code);
            input.send(Input::InviteFound(number, name, invite)).ok();
        });
    }

    fn join_invited(&mut self, name: &str, invite: Invite) {
        // Back in a party this PC was in, it's the same person, and still the host.
        let before = parties::get(&invite.code).unwrap_or_default();
        self.join(name, invite.code, invite.invite_token, before);
    }

    /// The code to give friends. Without one there's still the link.
    fn ask_invite_code(&self) {
        let Some(room) = self.view.room.as_ref().filter(|r| r.invite_code.is_none()) else {
            return;
        };
        let invite = Invite {
            code: room.code.clone(),
            invite_token: room.invite_token.clone(),
        };
        let (number, server, input) = (self.room_number, server::address(), self.input.clone());
        std::thread::spawn(move || {
            let mut code = room::invite_code(&server, &invite);
            for _ in 0..2 {
                if code.is_none() {
                    std::thread::sleep(Duration::from_secs(1));
                    code = room::invite_code(&server, &invite);
                }
            }
            input.send(Input::InviteCode(number, code)).ok();
        });
    }

    fn room_opened(&mut self, identity: Result<Identity, String>) {
        self.view.opening_room = false;
        match identity {
            Ok(identity) => self.enter(identity),
            Err(e) => {
                if let Some(begin) = self.begin.take()
                    && self.media.source.is_none()
                {
                    self.open_movie(begin.source);
                    self.media.start_at = Some(begin.position);
                }
                if self.media.source.is_some() {
                    self.notice("Couldn't open a room, so you're watching alone for now.");
                    eprintln!("{e}");
                    self.start_alone();
                } else {
                    self.view.needs_file = None;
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
        self.carries_on = false;
        let mut party = parties::get(&identity.code).unwrap_or_else(|| Party {
            code: identity.code.clone(),
            first_joined_at: now_ms(),
            ..Party::default()
        });
        party.invite_token.clone_from(&identity.invite_token);
        party.member_id.clone_from(&identity.member_id);
        party.host_key.clone_from(&identity.host_key);
        self.party = Some(party);
        self.party_changed = false;
        self.room_number += 1;
        self.clock = ClockSync::default();
        self.sync = Follow::default();
        self.forget_host_subtitles();
        self.view.room = Some(RoomView {
            code: identity.code.clone(),
            invite_token: identity.invite_token.clone(),
            member_id: identity.member_id.clone(),
            is_host: identity.host_key.is_some(),
            ..RoomView::default()
        });
        let (input, number) = (self.input.clone(), self.room_number);
        self.room = Some(Room::join(&server::address(), identity, move |event| {
            input.send(Input::Room(number, event)).ok();
        }));
        self.view.entering = true;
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
        let on_its_own = self.is_on_its_own().then(|| self.place());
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
            party.source = Some(source.clone());
            party.position_sec = on_its_own.unwrap_or_else(|| expected_position(playback, now));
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
        if let Some(begin) = self.begin.take().filter(|_| over) {
            // Only the movie was asked for, and the room was gone already.
            self.party = None;
            self.leave_room();
            return self.begin_again(begin);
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

    /// The room can't be reached. Nobody watches without the others, so the movie waits here as
    /// it does there, unless nobody else is in the room.
    fn cut_off(&mut self) {
        let Some(room) = self.view.room.as_mut().filter(|room| room.online) else {
            return;
        };
        room.online = false;
        (self.sync.aim, self.sync.wish) = (None, None);
        if self.follows_room() && self.media.loaded {
            self.set_rate(1.0);
            if !self.is_on_its_own() {
                self.pause(true);
            }
        }
    }

    fn room_event(&mut self, event: RoomEvent) {
        // Where the movie got to, and whether it plays, while the room couldn't be reached.
        let went_on = (self.is_on_its_own() && self.media.loaded)
            .then(|| (self.place(), !self.media.paused && !self.media.ended));
        let Some(room) = self.view.room.as_mut() else {
            return;
        };
        let news = |message: &ServerMessage| !matches!(message, ServerMessage::Pong { .. });
        self.party_changed |= matches!(&event, RoomEvent::Message(message) if news(message));
        match event {
            RoomEvent::Connected => {}
            RoomEvent::Dropped => self.cut_off(),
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
                    subtitles,
                    subtitle_pick,
                    subtitle_shift,
                } => {
                    (room.member_id, room.is_host, room.online) = (member_id, is_host, true);
                    (room.members, room.chat) = (members, chat);
                    self.ask_invite_code();
                    // What was sent before a connection dropped may not have got there.
                    (self.sync.offered, self.sync.copy_sent) = (false, false);
                    self.view.entering = false;
                    if let Some(begin) = self.begin.take()
                        && playback.source.is_none()
                        && is_host
                    {
                        self.view.entering = true;
                        self.send(ClientMessage::SetSource {
                            source: begin.source,
                            rights_confirmed: true,
                            position_sec: (begin.position > 1.0).then_some(begin.position),
                        });
                    }
                    self.captions.host_has(subtitle_pick, subtitle_shift);
                    let alone = self.view.room.as_ref().is_some_and(|r| r.members.len() < 2);
                    if let Some((at, plays)) = went_on.filter(|_| alone) {
                        // The room stayed where the connection dropped, and follows now.
                        self.sync.aim = Some(Aim::new(at));
                        self.sync.wish = Some(Wish::new(plays));
                    }
                    self.new_playback(playback);
                    self.offer_movie();
                    self.shared_subtitles(subtitles);
                }
                ServerMessage::Subtitles { subtitles } => self.shared_subtitles(subtitles),
                ServerMessage::Subtitle { id, text } => self.subtitle_from_room(id, text),
                ServerMessage::SubtitlePick { subtitle_pick } => self.host_picked(subtitle_pick),
                ServerMessage::SubtitleShift { subtitle_shift } => {
                    self.host_shifted(subtitle_shift);
                }
                ServerMessage::State { playback } => self.new_playback(playback),
                ServerMessage::Members { members } => {
                    room.members = members;
                    let is_starting = self.sync.wish.as_ref().is_some_and(|wish| wish.play);
                    if is_starting && !self.can_start() {
                        // Someone came, or isn't ready after all.
                        self.sync.wish = None;
                        self.apply(false);
                    }
                }
                ServerMessage::Chat { message } => room.chat.push(message),
                ServerMessage::Pong {
                    client_time,
                    server_time,
                } => {
                    self.clock.add_sample(client_time, server_time, now_ms());
                    room.round_trip_ms = self.clock.round_trip();
                }
                ServerMessage::Closed { reason } => self.room_closed(reason),
                ServerMessage::Error { message } => {
                    self.view.entering = false;
                    self.notice(message);
                }
                ServerMessage::Other => {}
            },
        }
    }

    fn new_playback(&mut self, playback: Playback) {
        let source = playback.source.clone();
        let Some(room) = self.view.room.as_mut() else {
            return;
        };
        let action = playback.last_action.clone();
        room.playback = Some(playback);
        let (aim, wish) = (self.sync.aim.take(), self.sync.wish.take());
        let Some(source) = source else { return };
        self.view.entering = false;
        if !self.follows_room() {
            self.sync.copy_sent = false;
            let mine = self.media.source.as_ref();
            let is_mine = mine.is_some_and(|mine| mine.same(&source));
            let guest = self.view.room.as_ref().is_some_and(|room| !room.is_host);
            let is_file = matches!(source, Source::File { .. });
            if is_mine || (guest && is_file && self.media.own_file.is_some()) {
                // Already open here: the same file, or one opened just before joining.
                if let Some(copy) = self.media.own_file.as_deref().map(Copy::of) {
                    self.copies.set(&source.key(), copy.ok());
                }
                self.media.stands_for = Some(source);
            } else {
                self.open_movie(source);
            }
        }
        let kind = action.as_ref().map_or("", |did| did.kind.as_str());
        let went_there = aim.is_some() && kind == "seek";
        if self.follows_room()
            && let Some(to) = aim.and_then(|aim| aim.left_over(action.as_ref()))
        {
            self.ask_to_seek(to);
            self.view.time = to;
        }
        let status = self.playback().map(|playback| playback.status);
        let is_wished = wish.is_some();
        self.sync.wish = wish.filter(|wish| {
            self.follows_room()
                && status.is_some_and(|status| wish.is_left(status, kind))
                && (!wish.play || self.can_start())
        });
        let Some(play) = self.sync.wish.as_ref().map(|wish| wish.play) else {
            return self.apply(went_there || is_wished);
        };
        // The room did something else first, or this person changed their mind since.
        if kind == "seek" && !went_there {
            self.apply(false);
        }
        self.sync.wish = Some(Wish::new(play));
        self.ask_to_play(play);
    }

    /// Opens this PC's copy of a movie: the person's own file, one that was downloaded, or what the
    /// link or torrent gives.
    fn open_movie(&mut self, source: Source) {
        let own = self.copies.of(&source.key()).is_some();
        if let Some(path) = self.downloads.whole(&source).filter(|_| !own) {
            self.play_saved(source, path);
        } else if let Source::Url { url, .. } = &source {
            let url = url.clone();
            self.unload();
            self.prepare(Media {
                source: Some(source.clone()),
                stands_for: Some(source),
                ..Media::default()
            });
            self.try_link(url, LinkFor::Room);
        } else if let Some(copy) = self.known_copy(&source) {
            self.play_copy(source, &copy);
        } else if matches!(source, Source::Torrent { .. }) {
            let missing = self.view.copy_missing;
            self.follow_torrent(source);
            self.view.copy_missing = missing;
            if missing {
                self.notice("Your copy was moved or changed, so this downloads instead");
            }
        } else {
            self.unload();
            self.view.needs_file = Some(source.title().to_string());
        }
    }

    /// A host's newly opened movie becomes the room's.
    fn offer_movie(&mut self) {
        let Some(room) = &self.view.room else { return };
        // Given a second time, it would start over: only the first says where to carry on from.
        let is_there = self.follows_room() || self.sync.offered;
        if !room.is_host || !room.online || is_there || self.media.failed {
            return;
        }
        let offer = self.media.offer.as_ref().or(self.media.source.as_ref());
        let source = match offer {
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
                duration_sec: (self.media.length > 0.0).then_some(self.media.length),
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
        (self.sync.offered, self.sync.copy_sent) = (true, false);
        // A link the person pasted came without the question.
        let pasted = matches!(source, Source::Url { title: None, .. });
        self.send(ClientMessage::SetSource {
            source,
            rights_confirmed: !pasted,
            position_sec: (position > 1.0).then_some(position),
        });
    }

    /// Goes where the room is now. `is_answer` says that the room went where this person asked, so
    /// the movie is there already.
    fn apply(&mut self, is_answer: bool) {
        if !self.follows_room() || !self.media.loaded {
            return;
        }
        let playback = self.playback().expect("following it").clone();
        let target = expected_position(&playback, self.room_now());
        let playing = playback.status == Status::Playing;
        let at = if self.is_leaving() {
            self.view.time
        } else {
            self.time()
        };
        // While playing, small gaps are left to drift correction; when paused, everyone lands on
        // the same frame.
        let tolerance = match (playing, is_answer) {
            (true, false) => DRIFT_IGNORE_SEC,
            // It left before the room did. Going there again would only be seen as a stutter.
            (true, true) => DRIFT_SEEK_SEC,
            (false, false) => 0.01,
            (false, true) => ABOUT_A_FRAME,
        };
        // Still on the way to where this person asked: what the room says is of before that.
        if self.sync.aim.is_none() && (at - target).abs() > tolerance {
            self.seek(target);
        }
        self.set_rate(1.0);
        let plays = self.sync.wish.as_ref().map_or(playing, |wish| wish.play);
        self.pause(!plays || self.is_held_back(target));
    }

    /// An own copy that's shown later hasn't begun yet at this moment of the room's.
    fn is_held_back(&self, at: f64) -> bool {
        self.media.timing.to_file(at) < 0.0
    }

    fn tick(&mut self) {
        self.line_up();
        self.tick_subtitles();
        if self.sync.aim.as_ref().is_some_and(Aim::is_lost) {
            self.sync.aim = None;
            // The room never went there.
            self.apply(false);
        }
        if self.sync.wish.as_ref().is_some_and(Wish::is_lost) {
            self.sync.wish = None;
            self.apply(false);
        }
        if self.media.loaded && self.sync.aim.is_none() && !self.is_leaving() {
            self.view.time = self.time();
        }
        // mpv only leaves for the new place once the read it's in ends, which may be waiting for
        // a part nobody has sent. mpv takes a read that's given up for the end of the movie, unless
        // it's about to leave: then it holds nothing yet of where it goes. And near the end of what
        // it holds, FFmpeg remembers that end.
        if self.media.seeking
            && !self.media.is_next
            && let (Some(at), Some(torrents)) = (self.media.sought, &self.torrents)
            && at.elapsed() > SEEK_SETTLES
            && self.mpv.double("demuxer-cache-time").is_none()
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
        self.sync.gathering = false;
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
                    duration_sec: (self.media.length > 0.0).then_some(self.media.length),
                }),
            });
        }

        // Not opened yet, or behind: the room waits for this copy.
        self.sync.gathering = follows && self.sync.reported && !self.has_enough();
        let stalled = !follows
            || !self.media.loaded
            || self.media.starved
            || self.sync.gathering
            || (self.media.seeking && !self.media.ended);
        if stalled {
            let since = *self.sync.stalled_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= STALL_REPORT && (!self.sync.reported || repeat) {
                if !self.sync.reported && self.media.starved {
                    self.sync.ran_out.again();
                }
                self.report(true);
            }
        } else {
            self.sync.stalled_since = None;
            if self.sync.reported {
                self.report(false);
            }
        }

        // A movie that was just picked starts by itself, once a copy is ready. So does one that's
        // carried on with, unless someone else is there: then everyone presses play.
        let fresh = playback.status == Status::Idle
            && playback
                .last_action
                .as_ref()
                .is_some_and(|action| action.kind == "source");
        let is_stopped = matches!(playback.status, Status::Paused | Status::Idle);
        let is_alone = (self.view.room.as_ref()).is_some_and(|room| room.members.len() < 2);
        let picks_up = self.carries_on && is_stopped && is_alone;
        self.carries_on &= picks_up && stalled;
        if !stalled && (fresh || picks_up) && self.sync.auto_started != Some(playback.version) {
            self.sync.auto_started = Some(playback.version);
            self.send(ClientMessage::Play {
                position_sec: playback.position_sec,
                base_version: playback.version,
            });
        }

        let is_asked = self.sync.wish.is_some();
        if stalled || is_asked || playback.status != Status::Playing || self.media.ended {
            return;
        }
        let expected = expected_position(&playback, self.room_now());
        let held = self.is_held_back(expected);
        if held || self.media.paused {
            return self.pause(held);
        }
        if self.sync.aim.is_some() {
            return;
        }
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

    /// Whether there's enough of the movie ahead to go on, for a copy that ran out of it.
    fn has_enough(&self) -> bool {
        let Some(needs) = self.sync.ran_out.needs() else {
            return true;
        };
        let download = self.torrents.as_ref().and_then(Torrents::progress);
        // No more comes while the download is paused, or once mpv holds all it can.
        self.media.ended
            || download.is_some_and(|download| download.paused)
            || self.mpv.text("demuxer-cache-idle").as_deref() == Some("yes")
            || (self.mpv.double("demuxer-cache-duration")).is_none_or(|ahead| ahead >= needs)
    }

    /// Tells friends how this PC's download is doing.
    fn send_stats(&mut self) {
        let Some(progress) = self.torrents.as_ref().and_then(Torrents::progress) else {
            if std::mem::take(&mut self.told_stats) {
                self.send(ClientMessage::Stats { stats: None });
            }
            return;
        };
        self.told_stats = true;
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
pub fn wanted_file(videos: &[TorrentFile], index: Option<usize>, name: Option<&str>) -> usize {
    let named = |video: &&TorrentFile| {
        let own = last_part(&video.name).to_lowercase();
        name.is_some_and(|name| name.to_lowercase() == own)
    };
    let numbered = videos.iter().find(|v| Some(v.index) == index);
    numbered
        .or_else(|| videos.iter().find(named))
        .or_else(|| videos.iter().max_by_key(|video| video.size))
        .map_or(0, |video| video.index)
}

/// The name of a file without its folders.
pub fn last_part(name: &str) -> &str {
    name.rsplit(['/', '\\']).next().unwrap_or(name)
}

fn magnet_name(magnet: &str) -> String {
    librqbit::Magnet::parse(magnet)
        .ok()
        .and_then(|magnet| magnet.name)
        .unwrap_or_else(|| "a torrent".into())
}

/// Said to someone who wants to join a party without a name.
pub const NO_NAME: &str = "Write your name, so friends know it's you.";

/// A room that someone watches alone in opens without asking for a name.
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
        let pick = |index, name| wanted_file(&videos, index, name);
        assert_eq!(pick(Some(4), Some("E01.mkv")), 4);
        // The number is of something that isn't a video, so the name counts.
        assert_eq!(pick(Some(0), Some("e01.MKV")), 1);
        assert_eq!(pick(None, None), 2);
    }
}
