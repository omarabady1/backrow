//! Plays a movie in step with a room, on a thread of its own, and hands the screen a snapshot to
//! draw. It keeps to a room as the Windows app's `engine.rs` does, without torrents, subtitle files
//! and own copies' timing.

use crate::mpv::{Kind, Mpv, MpvEvent, Value, Watcher};
use crate::protocol::{
    ClientMessage, Invite, Invited, MAX_NAME_LENGTH, MemberCopy, Playback, ServerMessage, Source,
    Status, spaced,
};
use crate::room::{self, Identity, Room, RoomEvent};
use crate::sync::{
    Aim, ClockSync, Correction, DRIFT_IGNORE_SEC, DRIFT_SEEK_SEC, Wish, drift_correction,
    expected_position, now_ms,
};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(250);
/// How long this copy may be behind before the room hears of it.
const STALL_REPORT: Duration = Duration::from_secs(2);
/// How long mpv may take to leave for another place.
const SEEK_BEGINS: Duration = Duration::from_millis(700);
const ABOUT_A_FRAME: f64 = 0.05;
/// What the room must know is said again after this many ticks, in case it got lost.
const RESEND_TICKS: u32 = 20;

/// What the person did. The Kotlin app sends these as JSON.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// Opens a room, which this person hosts.
    Start {
        name: String,
    },
    /// Goes into the room of an invite code or link.
    Join {
        name: String,
        invite: String,
    },
    Leave,
    /// A file on this phone, by an address mpv can open.
    Open {
        address: String,
        name: String,
        size: u64,
    },
    Link {
        address: String,
    },
    TogglePlay,
    /// The app is no longer on screen.
    Hidden,
    Seek {
        to: f64,
    },
    Jump {
        by: f64,
    },
    /// Turns on a subtitle track, or none.
    Subtitle {
        id: Option<i64>,
    },
    ForgetNotice,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Track {
    pub id: i64,
    pub label: String,
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Person {
    pub name: String,
    pub me: bool,
    pub host: bool,
    /// Pressed play since the movie stopped.
    pub ready: bool,
    /// Why the room waits for them, if it does.
    pub trouble: Option<&'static str>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct RoomView {
    /// The digits friends type, once the room server gave them.
    pub code: Option<String>,
    pub online: bool,
    pub host: bool,
    pub people: Vec<Person>,
    /// Stopped, and goes on once everyone has pressed play.
    pub asks_everyone: bool,
    /// The room waits for someone's copy.
    pub waiting: bool,
    /// How far this phone is from the room, in milliseconds, while playing.
    pub drift_ms: Option<i64>,
}

/// Everything the screen shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Snapshot {
    pub title: Option<String>,
    /// The movie is open and can be played.
    pub loaded: bool,
    pub loading: bool,
    /// What the play button shows; the room may be ahead of it for a moment.
    pub playing: bool,
    pub buffering: bool,
    pub time: f64,
    pub duration: f64,
    pub subtitles: Vec<Track>,
    /// "1920×1080 HEVC · decoded by the phone's chip · 0 frames dropped"
    pub how: String,
    pub notice: Option<String>,
    /// Asking the room server for a room or a code.
    pub entering: bool,
    /// The room plays this one, and this phone needs a copy of its own.
    pub needs_file: Option<String>,
    pub room: Option<RoomView>,
}

enum Input {
    Command(Command),
    Mpv(MpvEvent),
    Room(u32, RoomEvent),
    Entered(u32, Result<Identity, String>),
    Code(u32, Option<String>),
}

pub type Waker = Box<dyn Fn() + Send + Sync>;

#[derive(Clone)]
pub struct Engine {
    input: Sender<Input>,
    snapshot: Arc<Mutex<Snapshot>>,
    mpv: Mpv,
}

/// How mpv should behave whatever shows its picture.
const OPTIONS: [(&str, &str); 24] = [
    ("config", "no"),
    ("load-scripts", "no"),
    ("ytdl", "no"),
    ("input-default-bindings", "no"),
    ("osc", "no"),
    ("osd-level", "0"),
    ("terminal", "no"),
    ("idle", "yes"),
    ("pause", "yes"),
    ("keep-open", "yes"),
    ("hr-seek", "yes"),
    ("sub-auto", "no"),
    ("slang", "ara,ar,eng,en"),
    ("subs-fallback", "yes"),
    // After a jump, the line that's being said shows too.
    ("demuxer-mkv-subtitle-preroll", "yes"),
    ("sub-font-size", "44"),
    ("sub-border-size", "2.5"),
    // A phone has less memory to spare than a PC.
    ("demuxer-max-bytes", "64MiB"),
    ("demuxer-max-back-bytes", "32MiB"),
    // Links come from the host, so only what a link needs may be opened.
    ("load-unsafe-playlists", "no"),
    ("access-references", "no"),
    ("tls-verify", "yes"),
    ("save-position-on-quit", "no"),
    ("audio-client-name", "BackRow"),
];

impl Engine {
    /// `server` is the room server's address. `waker` is called whenever there's a new snapshot.
    pub fn start(
        server: &str,
        options: &[(String, String)],
        waker: Waker,
    ) -> Result<Engine, String> {
        let mut all: Vec<(String, String)> = OPTIONS
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        all.extend_from_slice(options);
        let mpv = Mpv::new(&all)?;
        let (input, inputs) = channel();
        let events = input.clone();
        let watcher = mpv.watch(
            &[
                ("duration", Kind::Double),
                ("pause", Kind::Flag),
                ("seeking", Kind::Flag),
                ("paused-for-cache", Kind::Flag),
                ("eof-reached", Kind::Flag),
                ("track-list", Kind::Text),
                ("hwdec-current", Kind::Text),
            ],
            "warn",
            move |event| {
                events.send(Input::Mpv(event)).ok();
            },
        );
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let worker = Worker {
            mpv: mpv.clone(),
            _watcher: watcher,
            server: server.trim_end_matches('/').to_string(),
            input: input.clone(),
            shared: Arc::clone(&snapshot),
            waker,
            view: Snapshot::default(),
            media: Media::default(),
            room: None,
            number: 0,
            clock: ClockSync::default(),
            sync: Follow::default(),
        };
        std::thread::Builder::new()
            .name("backrow-engine".into())
            .spawn(move || worker.run(&inputs))
            .map_err(|e| e.to_string())?;
        Ok(Engine {
            input,
            snapshot,
            mpv,
        })
    }

    pub fn send(&self, command: Command) {
        self.input.send(Input::Command(command)).ok();
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap().clone()
    }

    /// Sets one of mpv's properties, before returning.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub(crate) fn set(&self, name: &str, value: &str) {
        if let Err(e) = self.mpv.set(name, value) {
            eprintln!("mpv: {name}={value}: {e}");
        }
    }
}

/// The room as it's known here.
#[derive(Default)]
struct Party {
    identity: Option<Identity>,
    connection: Option<Room>,
    member_id: String,
    host: bool,
    online: bool,
    code: Option<String>,
    playback: Option<Playback>,
    members: Vec<crate::protocol::Member>,
}

/// The movie that's open here.
#[derive(Default)]
struct Media {
    source: Option<Source>,
    /// What the room calls it, when it's the room's movie.
    stands_for: Option<Source>,
    own: bool,
    loaded: bool,
    failed: bool,
    paused: bool,
    seeking: bool,
    starved: bool,
    ended: bool,
    sought: Option<Instant>,
    length: f64,
    rate: f64,
    video: String,
    decoder: Option<String>,
    subtitles: Vec<Track>,
}

/// What was said to the room, and is still to be answered.
#[derive(Default)]
struct Follow {
    aim: Option<Aim>,
    wish: Option<Wish>,
    offered: bool,
    copy_sent: bool,
    failure_sent: bool,
    reported: bool,
    stalled_since: Option<Instant>,
    auto_started: Option<u64>,
    ticks: u32,
    drift: Option<f64>,
}

struct Worker {
    mpv: Mpv,
    _watcher: Watcher,
    server: String,
    input: Sender<Input>,
    shared: Arc<Mutex<Snapshot>>,
    waker: Waker,
    view: Snapshot,
    media: Media,
    room: Option<Party>,
    /// Goes up with every room, so that late news of the last one is told apart.
    number: u32,
    clock: ClockSync,
    sync: Follow,
}

impl Worker {
    fn run(mut self, inputs: &Receiver<Input>) {
        let mut next_tick = Instant::now() + TICK;
        loop {
            let wait = next_tick.saturating_duration_since(Instant::now());
            match inputs.recv_timeout(wait) {
                Ok(Input::Command(command)) => self.command(command),
                Ok(Input::Mpv(event)) => self.mpv_event(event),
                Ok(Input::Room(number, event)) if number == self.number => self.room_event(event),
                Ok(Input::Entered(number, found)) if number == self.number => {
                    self.view.entering = false;
                    match found {
                        Ok(identity) => self.enter(identity),
                        Err(problem) => self.notice(problem),
                    }
                }
                Ok(Input::Code(number, code)) if number == self.number => {
                    if let Some(room) = &mut self.room {
                        room.code = code;
                    }
                }
                Ok(_) => {}
                Err(RecvTimeoutError::Timeout) => {
                    self.tick();
                    next_tick = Instant::now() + TICK;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.show();
        }
    }

    /// Hands the screen what changed, if anything did.
    fn show(&mut self) {
        let media = &self.media;
        let open = media.source.is_some();
        self.view.loaded = media.loaded;
        self.view.loading = open && !media.loaded && !media.failed;
        self.view.buffering = media.loaded && (media.starved || media.seeking);
        self.view.duration = media.length;
        self.view.subtitles.clone_from(&media.subtitles);
        self.view.playing = match self.playback() {
            Some(playback) if self.follows_room() => match &self.sync.wish {
                Some(wish) => wish.play,
                None => playback.status == Status::Playing,
            },
            _ => media.loaded && !media.paused,
        };
        self.view.title = self
            .playback()
            .and_then(|playback| playback.source.as_ref())
            .or(media.source.as_ref())
            .map(Source::movie_name);
        self.view.room = self.room.as_ref().map(|room| room.view(self.sync.drift));
        let mut shared = self.shared.lock().unwrap();
        if *shared != self.view {
            shared.clone_from(&self.view);
            drop(shared);
            (self.waker)();
        }
    }

    fn notice(&mut self, text: impl Into<String>) {
        self.view.notice = Some(text.into());
    }

    fn playback(&self) -> Option<&Playback> {
        self.room.as_ref()?.playback.as_ref()
    }

    fn is_online(&self) -> bool {
        self.room.as_ref().is_some_and(|room| room.online)
    }

    /// Whether the open movie is the one the room is playing.
    fn follows_room(&self) -> bool {
        let room = self.playback().and_then(|p| p.source.as_ref());
        match (room, &self.media.stands_for) {
            (Some(room), Some(mine)) => room.same(mine),
            _ => false,
        }
    }

    fn send(&self, message: ClientMessage) {
        if let Some(connection) = self.room.as_ref().and_then(|r| r.connection.as_ref()) {
            connection.send(message);
        }
    }

    fn time(&self) -> f64 {
        self.mpv.double("time-pos").unwrap_or(self.view.time)
    }

    // ---- the person's touches ----

    fn command(&mut self, command: Command) {
        match command {
            Command::Start { name } => {
                let server = self.server.clone();
                self.look_for(move || {
                    let made = room::create(&server)?;
                    Ok(Identity {
                        code: made.code,
                        invite_token: made.invite_token,
                        member_id: member_id(),
                        name: tidy_name(&name),
                        host_key: Some(made.host_key),
                    })
                });
            }
            Command::Join { name, invite } => {
                let invited = match Invited::parse(&invite) {
                    Ok(invited) => invited,
                    Err(problem) => return self.notice(problem),
                };
                let server = self.server.clone();
                self.look_for(move || {
                    let invite = match invited {
                        Invited::Link(invite) => invite,
                        Invited::Code(digits) => room::find_invite(&server, &digits)?,
                    };
                    Ok(Identity {
                        code: invite.code,
                        invite_token: invite.invite_token,
                        member_id: member_id(),
                        name: tidy_name(&name),
                        host_key: None,
                    })
                });
            }
            Command::Leave => {
                self.leave_room();
                self.unload();
                self.view.notice = None;
            }
            Command::Open {
                address,
                name,
                size,
            } => self.open_file(&address, name, size),
            Command::Link { address } => self.open_link(address.trim()),
            Command::TogglePlay => self.play(!self.view.playing),
            Command::Hidden => {
                if self.view.playing {
                    self.play(false);
                }
            }
            Command::Seek { to } => self.seek_everyone(to),
            Command::Jump { by } => {
                let from = self.sync.aim.as_ref().map_or(self.view.time, |aim| aim.to);
                self.seek_everyone(from + by);
            }
            Command::Subtitle { id } => {
                let track = id.map_or("no".into(), |id| id.to_string());
                self.mpv.set("sid", &track).ok();
            }
            Command::ForgetNotice => self.view.notice = None,
        }
    }

    /// Asks the room server for something, on another thread.
    fn look_for(&mut self, find: impl FnOnce() -> Result<Identity, String> + Send + 'static) {
        if self.view.entering {
            return;
        }
        self.leave_room();
        self.view.notice = None;
        self.view.entering = true;
        let (number, input) = (self.number, self.input.clone());
        std::thread::spawn(move || input.send(Input::Entered(number, find())).ok());
    }

    /// Plays or pauses for everyone. It happens here at once where it can, and the room follows.
    fn play(&mut self, play: bool) {
        if !self.media.loaded {
            return;
        }
        if !self.follows_room() {
            if play && self.media.ended {
                self.seek(0.0);
            }
            return self.pause(!play);
        }
        if self.is_online() && (!play || self.can_start()) {
            self.pause(!play);
            if let Some(wish) = &mut self.sync.wish {
                // Pressed again before the room's answer to the first.
                wish.play = play;
                return;
            }
            self.sync.wish = Some(Wish::new(play));
        }
        // The play button is also the way to say "not ready after all".
        let ready = self.room.as_ref().is_some_and(|room| {
            room.members
                .iter()
                .any(|m| m.id == room.member_id && m.ready == Some(true))
        });
        self.ask_to_play(play && !ready);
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
        let Some(room) = &self.room else {
            return false;
        };
        let status = room.playback.as_ref().map(|playback| playback.status);
        let is_stopped = matches!(status, Some(Status::Paused | Status::Idle));
        let mut others = room.members.iter().filter(|m| m.id != room.member_id);
        others.all(|m| {
            is_stopped && m.connected && !m.buffering && !m.failed && m.ready != Some(false)
        })
    }

    fn seek_everyone(&mut self, to: f64) {
        if !self.media.loaded {
            return;
        }
        let end = Some(self.media.length).filter(|length| *length > 0.0);
        let to = to.clamp(0.0, end.unwrap_or(f64::MAX));
        if self.follows_room() {
            match &mut self.sync.aim {
                // The room drops a second one that comes before its answer to the first.
                Some(aim) => aim.to = to,
                None => self.ask_to_seek(to),
            }
            if !self.is_online() {
                self.view.time = to;
                return;
            }
        }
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

    // ---- the movie ----

    fn open_file(&mut self, address: &str, name: String, size: u64) {
        self.view.notice = None;
        let file = Source::File {
            file_name: name,
            file_size: size,
            duration_sec: None,
            about: None,
        };
        // A guest's file is their copy of the room's movie; a host's becomes the room's.
        let of_room = self
            .room
            .as_ref()
            .filter(|room| !room.host)
            .and_then(|room| room.playback.as_ref()?.source.clone())
            .filter(|source| !matches!(source, Source::Url { .. }));
        let guest = self.room.as_ref().is_some_and(|room| !room.host);
        if guest && of_room.is_none() {
            return self.notice("Only the host can pick the movie.");
        }
        self.load(
            address,
            Media {
                source: Some(file),
                stands_for: of_room,
                own: true,
                ..Media::default()
            },
        );
    }

    fn open_link(&mut self, address: &str) {
        self.view.notice = None;
        if self.room.as_ref().is_some_and(|room| !room.host) {
            return self.notice("Only the host can pick the movie.");
        }
        let url = match crate::web::check(address, self.is_local()) {
            Ok(url) => url.to_string(),
            Err(problem) => return self.notice(problem),
        };
        let source = Source::Url {
            url: url.clone(),
            title: None,
            about: None,
        };
        self.load(
            &url,
            Media {
                source: Some(source),
                ..Media::default()
            },
        );
    }

    /// Only a room server on this very network, for testing, may name addresses on it.
    fn is_local(&self) -> bool {
        self.server.starts_with("http://")
    }

    /// Opens what the room plays, or asks for the person's own copy of it.
    fn open_rooms(&mut self, source: Source) {
        self.unload();
        let Source::Url { url, .. } = &source else {
            self.view.needs_file = Some(source.movie_name());
            return;
        };
        match crate::web::check(url, self.is_local()) {
            Ok(url) => self.load(
                url.as_str(),
                Media {
                    source: Some(source.clone()),
                    stands_for: Some(source),
                    ..Media::default()
                },
            ),
            Err(problem) => self.notice(format!("Can't open the host's link: {problem}")),
        }
    }

    fn load(&mut self, address: &str, media: Media) {
        self.unload();
        self.media = Media {
            paused: true,
            rate: 1.0,
            ..media
        };
        self.mpv.set("pause", "yes").ok();
        self.mpv.set("sid", "auto").ok();
        if let Err(e) = self.mpv.command(&["loadfile", address]) {
            self.media.failed = true;
            self.notice(format!("Couldn't open it: {e}"));
        }
    }

    fn unload(&mut self) {
        if self.media.source.is_some() {
            self.mpv.command(&["stop"]).ok();
            self.mpv.set("speed", "1").ok();
        }
        self.media = Media::default();
        self.sync = Follow {
            ticks: self.sync.ticks,
            ..Follow::default()
        };
        self.view.needs_file = None;
        self.view.how.clear();
        self.view.time = 0.0;
    }

    fn pause(&mut self, paused: bool) {
        self.media.paused = paused;
        let paused = if paused { "yes" } else { "no" };
        self.mpv.set("pause", paused).ok();
    }

    fn seek(&mut self, to: f64) {
        self.view.time = to;
        self.media.seeking = true;
        self.media.sought = Some(Instant::now());
        self.media.ended = false;
        let place = format!("{to:.3}");
        if self
            .mpv
            .command(&["seek", &place, "absolute+exact"])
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

    fn mpv_event(&mut self, event: MpvEvent) {
        match event {
            MpvEvent::FileLoaded => {
                self.media.loaded = true;
                self.media.length = self.mpv.double("duration").unwrap_or(0.0);
                self.offer_movie();
                if self.room.is_none() {
                    self.pause(false);
                }
                self.apply(false);
            }
            MpvEvent::Failed(reason) => {
                (self.media.loaded, self.media.failed) = (false, true);
                let title = self.view.title.clone().unwrap_or("the movie".into());
                self.notice(format!("Couldn't play {title}: {reason}"));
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
            ("duration", Value::Double(length)) => self.media.length = length,
            ("pause", _) => self.media.paused = flag,
            ("seeking", _) => self.media.seeking = flag,
            ("paused-for-cache", _) => self.media.starved = flag,
            ("eof-reached", _) => self.media.ended = flag,
            ("track-list", Value::Text(json)) => {
                let tracks: Vec<RawTrack> = serde_json::from_str(&json).unwrap_or_default();
                self.media.subtitles = subtitles(&tracks);
                self.media.video = tracks.iter().find_map(RawTrack::video).unwrap_or_default();
            }
            ("hwdec-current", Value::Text(decoder)) => {
                self.media.decoder = Some(decoder).filter(|name| name != "no" && !name.is_empty());
            }
            _ => {}
        }
    }

    /// How the movie is decoded, and how well this phone keeps up.
    fn how(&self) -> String {
        let dropped = |name: &str| self.mpv.double(name).unwrap_or(0.0);
        let dropped = dropped("frame-drop-count") + dropped("decoder-frame-drop-count");
        let decoder = match &self.media.decoder {
            Some(name) => format!("decoded by the phone's video chip ({name})"),
            None => "decoded by the processor".into(),
        };
        format!(
            "{} · {decoder} · {dropped:.0} frames dropped",
            self.media.video
        )
    }

    // ---- the room ----

    fn enter(&mut self, identity: Identity) {
        self.unload();
        self.number += 1;
        self.clock = ClockSync::default();
        let (input, number) = (self.input.clone(), self.number);
        let connection = Room::join(&self.server, identity.clone(), move |event| {
            input.send(Input::Room(number, event)).ok();
        });
        self.room = Some(Party {
            member_id: identity.member_id.clone(),
            host: identity.host_key.is_some(),
            identity: Some(identity),
            connection: Some(connection),
            ..Party::default()
        });
    }

    fn leave_room(&mut self) {
        self.number += 1;
        self.view.entering = false;
        if let Some(connection) = self.room.take().and_then(|room| room.connection) {
            std::thread::spawn(move || connection.leave());
            self.unload();
        }
    }

    /// The code to give friends.
    fn ask_code(&self) {
        let Some(room) = self.room.as_ref().filter(|room| room.code.is_none()) else {
            return;
        };
        let Some(who) = &room.identity else { return };
        let invite = Invite {
            code: who.code.clone(),
            invite_token: who.invite_token.clone(),
        };
        let (number, server, input) = (self.number, self.server.clone(), self.input.clone());
        std::thread::spawn(move || {
            let code = (0..3).find_map(|attempt| {
                std::thread::sleep(Duration::from_secs(attempt));
                room::invite_code(&server, &invite)
            });
            input.send(Input::Code(number, code)).ok();
        });
    }

    fn room_now(&self) -> f64 {
        now_ms() + self.clock.offset()
    }

    fn room_event(&mut self, event: RoomEvent) {
        let Some(room) = self.room.as_mut() else {
            return;
        };
        match event {
            RoomEvent::Connected => {}
            RoomEvent::Dropped => room.online = false,
            RoomEvent::Message(message) => match *message {
                ServerMessage::Joined {
                    member_id,
                    is_host,
                    playback,
                    members,
                    ..
                } => {
                    (room.member_id, room.host, room.online) = (member_id, is_host, true);
                    room.members = members;
                    self.ask_code();
                    // What was sent before a connection dropped may not have got there.
                    (self.sync.offered, self.sync.copy_sent) = (false, false);
                    self.new_playback(playback);
                    self.offer_movie();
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
                ServerMessage::Pong {
                    client_time,
                    server_time,
                } => self.clock.add_sample(client_time, server_time, now_ms()),
                ServerMessage::Closed { reason } => {
                    self.leave_room();
                    self.notice(match reason.as_str() {
                        "ended" | "gone" => "The party has ended.",
                        "badInvite" => "That invite doesn't open this party.",
                        "full" => "The party is full.",
                        "kicked" => "The host removed you from the party.",
                        _ => "You left the party.",
                    });
                }
                ServerMessage::Error { message } if !message.is_empty() => self.notice(message),
                _ => {}
            },
        }
    }

    fn new_playback(&mut self, playback: Playback) {
        let source = playback.source.clone();
        let action = playback.last_action.clone();
        let Some(room) = self.room.as_mut() else {
            return;
        };
        room.playback = Some(playback);
        let (aim, wish) = (self.sync.aim.take(), self.sync.wish.take());
        let Some(source) = source else { return };
        if !self.follows_room() {
            self.sync.copy_sent = false;
            let mine = self.media.source.as_ref();
            if mine.is_some_and(|mine| mine.same(&source)) {
                self.media.stands_for = Some(source);
            } else {
                self.open_rooms(source);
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

    /// A host's newly opened movie becomes the room's.
    fn offer_movie(&mut self) {
        let Some(room) = &self.room else { return };
        let is_there = self.follows_room() || self.sync.offered;
        if !room.host || !room.online || is_there || !self.media.loaded {
            return;
        }
        let Some(mut source) = self.media.source.clone() else {
            return;
        };
        if let Source::File { duration_sec, .. } = &mut source {
            *duration_sec = Some(self.media.length).filter(|length| *length > 0.0);
        }
        self.media.stands_for = Some(source.clone());
        (self.sync.offered, self.sync.copy_sent) = (true, false);
        self.send(ClientMessage::SetSource {
            source,
            rights_confirmed: false,
            position_sec: None,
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
            (true, true) => DRIFT_SEEK_SEC,
            (false, false) => 0.01,
            (false, true) => ABOUT_A_FRAME,
        };
        if self.sync.aim.is_none() && (at - target).abs() > tolerance {
            self.seek(target);
        }
        self.set_rate(1.0);
        let plays = self.sync.wish.as_ref().map_or(playing, |wish| wish.play);
        self.pause(!plays);
    }

    fn tick(&mut self) {
        if self.sync.aim.as_ref().is_some_and(Aim::is_lost) {
            self.sync.aim = None;
            // The room never went there.
            self.apply(false);
        }
        if self.sync.wish.as_ref().is_some_and(Wish::is_lost) {
            self.sync.wish = None;
            self.apply(false);
        }
        if self.media.loaded {
            if self.sync.aim.is_none() && !self.is_leaving() {
                self.view.time = self.time();
            }
            self.view.how = self.how();
        }
        self.sync.drift = None;
        self.sync.ticks += 1;
        let Some(playback) = self.playback().cloned() else {
            return;
        };
        if !self.is_online() || playback.source.is_none() {
            return;
        }
        let repeat = self.sync.ticks.is_multiple_of(RESEND_TICKS);
        if self.media.failed && self.media.stands_for.is_some() {
            if !self.sync.failure_sent || repeat {
                self.send(ClientMessage::Buffering {
                    is_buffering: false,
                    failed: true,
                });
            }
            self.sync.failure_sent = true;
            return;
        }
        let follows = self.follows_room();
        if follows && self.media.loaded && !self.sync.copy_sent {
            self.sync.copy_sent = true;
            self.send(ClientMessage::Copy {
                copy: Some(MemberCopy {
                    own: self.media.own,
                    duration_sec: Some(self.media.length).filter(|length| *length > 0.0),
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
        let last = playback.last_action.as_ref();
        let fresh =
            playback.status == Status::Idle && last.is_some_and(|action| action.kind == "source");
        if !stalled && fresh && self.sync.auto_started != Some(playback.version) {
            self.sync.auto_started = Some(playback.version);
            self.send(ClientMessage::Play {
                position_sec: playback.position_sec,
                base_version: playback.version,
            });
        }
        let is_asked = self.sync.wish.is_some() || self.sync.aim.is_some();
        if stalled || is_asked || playback.status != Status::Playing || self.media.ended {
            return;
        }
        if self.media.paused {
            return self.pause(false);
        }
        let expected = expected_position(&playback, self.room_now());
        let actual = self.time();
        self.sync.drift = Some(actual - expected);
        match drift_correction(expected, actual) {
            Correction::None => self.set_rate(1.0),
            Correction::Rate(rate) => self.set_rate(rate),
            Correction::Seek => {
                self.set_rate(1.0);
                self.seek(expected);
            }
        }
    }

    fn report(&mut self, is_buffering: bool) {
        self.sync.reported = is_buffering;
        self.send(ClientMessage::Buffering {
            is_buffering,
            failed: false,
        });
    }
}

impl Party {
    fn view(&self, drift: Option<f64>) -> RoomView {
        let status = self.playback.as_ref().map(|playback| playback.status);
        let picked = self.playback.as_ref().is_some_and(|playback| {
            let last = playback.last_action.as_ref();
            playback.source.is_some() && last.is_none_or(|last| last.kind != "source")
        });
        RoomView {
            code: self.code.as_deref().map(spaced),
            online: self.online,
            host: self.host,
            people: self.members.iter().map(|m| self.person(m)).collect(),
            asks_everyone: match status {
                Some(Status::Paused) => true,
                // A movie that was just picked starts by itself.
                Some(Status::Idle) => picked,
                _ => false,
            },
            waiting: status == Some(Status::Waiting),
            drift_ms: drift.map(|drift| (drift * 1000.0).round() as i64),
        }
    }

    fn person(&self, member: &crate::protocol::Member) -> Person {
        Person {
            name: member.name.clone(),
            me: member.id == self.member_id,
            host: member.is_host,
            ready: member.ready == Some(true),
            trouble: if !member.connected {
                Some("reconnecting")
            } else if member.failed {
                Some("can't play it")
            } else if member.buffering {
                Some("loading")
            } else {
                None
            },
        }
    }
}

/// One of mpv's `track-list`.
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct RawTrack {
    id: i64,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    lang: Option<String>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    codec: Option<String>,
    #[serde(default)]
    selected: bool,
    #[serde(default)]
    demux_w: Option<u32>,
    #[serde(default)]
    demux_h: Option<u32>,
}

impl RawTrack {
    fn video(&self) -> Option<String> {
        let (width, height) = (self.demux_w?, self.demux_h?);
        let codec = self.codec.as_deref().unwrap_or("video").to_uppercase();
        (self.kind == "video" && self.selected).then(|| format!("{width}×{height} {codec}"))
    }
}

fn subtitles(tracks: &[RawTrack]) -> Vec<Track> {
    let tracks = tracks.iter().filter(|track| track.kind == "sub");
    tracks
        .map(|track| {
            let language = track.lang.as_deref().map(|code| match code {
                "ar" | "ara" => "Arabic",
                "en" | "eng" => "English",
                other => other,
            });
            let parts: Vec<&str> = language.into_iter().chain(track.title.as_deref()).collect();
            Track {
                id: track.id,
                label: if parts.is_empty() {
                    format!("Track {}", track.id)
                } else {
                    parts.join(" · ")
                },
                on: track.selected,
            }
        })
        .collect()
}

fn member_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn tidy_name(name: &str) -> String {
    let name: String = name.trim().chars().take(MAX_NAME_LENGTH).collect();
    if name.is_empty() {
        "Guest".into()
    } else {
        name
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_kotlin_app_sends() {
        let read = |json| serde_json::from_str::<Command>(json).unwrap();
        assert_eq!(read(r#"{"do":"togglePlay"}"#), Command::TogglePlay);
        assert_eq!(
            read(r#"{"do":"seek","to":12.5}"#),
            Command::Seek { to: 12.5 }
        );
        assert_eq!(
            read(r#"{"do":"subtitle","id":null}"#),
            Command::Subtitle { id: None }
        );
    }

    #[test]
    fn names_tracks_for_people() {
        let raw = r#"[{"id":1,"type":"video","codec":"hevc","selected":true,"demux-w":1920,"demux-h":1080},
            {"id":1,"type":"sub","lang":"ara","selected":true},
            {"id":2,"type":"sub","lang":"ara","title":"Styled"},{"id":3,"type":"sub"}]"#;
        let tracks: Vec<RawTrack> = serde_json::from_str(raw).unwrap();
        let labels: Vec<_> = subtitles(&tracks).into_iter().map(|t| t.label).collect();
        assert_eq!(labels, ["Arabic", "Arabic · Styled", "Track 3"]);
        assert_eq!(tracks[0].video().unwrap(), "1920×1080 HEVC");
    }
}
