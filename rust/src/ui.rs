//! The window: the movie edge to edge, with the controls and chat drawn over it.

use crate::browse::{Browse, SEARCH};
use crate::browse_view::{browsing, return_to_place, sources_drawer, torn_page};
use crate::captions_view::{Tab, first_tab, flash_line, track_menu};
use crate::catalog::Category;
use crate::downloads::{Item, find};
use crate::downloads_view::downloads_page;
use crate::engine::{Command, Engine, Finding, Flash, Playing, Snapshot};
use crate::full_screen;
use crate::join_view::NAME_FIELD;
use crate::library::{Library, Settings};
use crate::lines_view::{Lines, follow_lines, lines_menu};
use crate::mpv::Mpv;
use crate::parties::{self, Party};
use crate::people_view::{fits_both, free_width, side};
use crate::player::{MESSAGE_SHOWS, bottom_bar, done_by, looking, middle, top_bar};
use crate::player_panels::{
    closed_sheet, copy_card, ended_card, episodes_panel, host_sheet, place_episodes, question_card,
    update_card,
};
use crate::playing::{PlayingTitle, Watch};
use crate::protocol::{Invited, TitleRef, code_digits, spaced};
use crate::settings_view::settings_page;
use crate::skips::Skips;
use crate::skips_view;
use crate::sound::Sound;
use crate::subtitles::{self, Choice, Look, OFFSET_STEP_SEC};
use crate::ticket::{Opening, TORN_FOR};
use crate::torrents::{TorrentFile, VIDEO_EXTENSIONS};
use crate::updates::{self, Updates};
use crate::video::Video;
use crate::watching::{Offer, Watched};
use crate::widgets::*;
use crate::{room, server};
use rune::{
    Anim, Color, Cursor, Cx, El, FileDialogOptions, Key, KeyEvent, PointerEvent, ScrollSpec,
    TextEdit, Tx, Waker, col, el, row, text,
};
use std::cell::Cell;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the secret in an invite link is. One that's typed by hand isn't whole before that.
const TOKEN_LENGTH: usize = 22;
/// The controls fade this long after the mouse last moved.
const HIDE_AFTER: Duration = Duration::from_millis(2500);
/// How long a problem shows while browsing.
const NOTICE_SHOWS: Duration = Duration::from_secs(8);
/// How long the question about a movie shows after leaving its party.
const ENDED_SHOWS: Duration = Duration::from_secs(4);
/// How long it says who paused or moved the movie.
const DONE_SHOWS: Duration = Duration::from_secs(4);
/// The engine has heard of a press within this, even when it's busy.
const ENGINE_HEARS: Duration = Duration::from_secs(1);
/// A playhead this close to where it was put is there.
const SAME_PLACE_SEC: f64 = 1.0;
/// A second press on the movie within this long of the first makes it a double-click.
const SECOND_PRESS: Duration = Duration::from_millis(350);
/// A press on the movie waits this long for a second one before it plays or pauses. Most
/// double-clicks are faster, and a longer wait feels slow.
const PRESS_WAITS: Duration = Duration::from_millis(200);
/// What the player says this soon after it was asked for something is the answer.
const ANSWER_SHOWS: Duration = Duration::from_millis(500);
/// "Copied" shows this long.
const COPIED_SHOWS: Duration = Duration::from_secs(2);
/// How long a line about subtitles or volume shows.
const FLASH_SHOWS: Duration = Duration::from_secs(3);
/// Movies whose time is up are deleted at the start, and again this often.
const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);
/// Pictures that come within this long of each other show together. Each time, the window is laid out
/// again, and dozens come at once while scrolling.
const TOGETHER: Duration = Duration::from_millis(80);
/// How far the movie got is saved this often, and when it's left.
const NOTE_EVERY: Duration = Duration::from_secs(15);
/// How much of the picture's foot the controls cover, in points.
const CONTROLS_TAKE: f32 = 98.0;
pub const JUMP_SEC: f64 = 10.0;
/// Something to be sure about first.
#[derive(Clone, PartialEq)]
pub enum Question {
    Leave,
    EndParty,
    Remove {
        id: String,
        name: String,
    },
    ForgetParty(String),
    DeleteDownload {
        info_hash: String,
        name: String,
    },
    /// One the person asked to download, by its key.
    DeleteOne {
        key: String,
        name: String,
        done: bool,
    },
    /// An invite link was opened while friends are here.
    JoinOther(String),
}

/// What opens over the page or the movie. See `Ui::front`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Front {
    Title,
    Sources,
    Addons,
    PastParty,
    Settings,
    Downloads,
    Closed,
    HostTools,
    /// A torrent that's being looked for, or a question.
    Asking,
}

/// An invite link that someone joins with on the ticket, which has its code on it instead.
#[derive(Default)]
pub struct TicketLink {
    link: String,
    /// The 8 digits that stand for the same party, once the room server said.
    code: Option<String>,
    /// There's no code to be had for it, but the link still works.
    pub has_no_code: bool,
}

impl TicketLink {
    /// What gets someone in who has this on the ticket. For the link's own code that's the link: it
    /// says which room it is, and the room server needn't be asked.
    fn way_in(&self, typed: &str) -> String {
        let digits = code_digits(typed).filter(|digits| !digits.is_empty());
        if typed.trim().is_empty() || (digits.is_some() && digits == self.code) {
            self.link.clone()
        } else {
            typed.trim().into()
        }
    }
}

/// Which kind of invite was copied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Copied {
    Code,
    Link,
}

/// The link on the ticket, and the code the room server gave for it, if it has.
type LinkCode = Arc<Mutex<Option<(String, Option<String>)>>>;

pub struct Ui {
    engine: Option<Engine>,
    pub video: Option<Video>,
    mpv: Option<Mpv>,
    waker: Option<Waker>,
    /// Why nothing can play here.
    broken: Option<String>,
    pub s: Snapshot,
    pub name: TextEdit,
    pub invite: TextEdit,
    /// The invite link that `invite` stands for.
    pub ticket_link: Option<TicketLink>,
    /// A link and its code, just in from the room server.
    link_code: LinkCode,
    /// A magnet link, or a link to a video.
    pub address: TextEdit,
    pub draft: TextEdit,
    pub browse: Browse,
    /// The page for joining a party is open.
    pub joining: bool,
    /// How far the ticket on that page has come.
    pub opening: Opening,
    /// The ticket is on its page, and sets out once that has been drawn.
    ticket_waits: bool,
    /// They asked to join with the ticket, and it's torn once the room lets them in.
    admits: bool,
    /// When the ticket was torn. Its page is over the room until it's gone.
    pub torn: Option<Instant>,
    /// They pressed a way into a party without having written their name.
    pub nameless: bool,
    pub library: Arc<Library>,
    /// The parts of what's playing to skip, and when the next episode comes.
    pub skips: Skips,
    /// How many changes to the library have been drawn.
    library_seen: u64,
    /// The parties this PC was in, as the sheet lists them, and whether it lists all of them.
    pub parties: Vec<Party>,
    pub all_parties: bool,
    /// The one that's being read.
    pub past: Option<Party>,
    pub settings_open: bool,
    /// The page of what's downloaded.
    pub downloads_open: bool,
    /// The download that's about to play, by its key, with the number of the try.
    opening_download: Option<(u32, Item)>,
    pub settings_problem: Option<String>,
    /// What came of a deletion that ran on another thread.
    not_deleted: Arc<Mutex<Option<String>>>,
    /// The upload limit as it's being typed.
    pub upload: TextEdit,
    pub question: Option<Question>,
    pub host_tools: bool,
    pub download_open: bool,
    /// The invite was copied in this room, so friends may be on their way.
    pub invited: bool,
    /// The title a file of the person's own is being opened for.
    file_title: Option<PlayingTitle>,
    /// When the question about a movie appeared.
    ended: Option<Instant>,
    /// When someone last did something to the movie.
    done: Option<Instant>,
    /// Counts the tries to play a title.
    tries: u32,
    /// When the notice on screen appeared.
    noticed: Instant,
    /// When pictures last came on screen.
    pictured: Instant,
    /// What's on screen for a while only, as last drawn: controls, notice, message, "Copied",
    /// the question about a movie, who did what, the line that flashes, the torn ticket.
    passing: [bool; 8],
    /// Which movie of a torrent is picked; None is the first one listed.
    picked: Option<usize>,
    /// A line that shows for a moment, and since when.
    pub flash: Option<(Flash, Instant)>,
    /// Which part of the subtitle menu is open.
    pub tab: Tab,
    /// A file on this PC to play instead of downloading the torrent that's being opened.
    own_copy: Option<PathBuf>,
    /// The person has the rights to share what they picked.
    pub rights: bool,
    pub chat_open: bool,
    /// The list of who's in the room, above the chat.
    pub people_open: bool,
    /// When the movie was last pressed, and whether that still has to play or pause it.
    pressed: Option<Instant>,
    to_toggle: bool,
    /// How the person wants subtitles to look, once they've said so here.
    look: Option<Look>,
    /// How far the open movie got, as last seen, and when that was last saved.
    watched: Option<Watched>,
    noted: Instant,
    /// When the player was last asked for something.
    asked: Cell<Option<Instant>>,
    /// Whether the window fills the screen, as it was when it was last drawn.
    fills_screen: Cell<bool>,
    /// Whether the chat and the people were open before the window filled the screen. They close
    /// for that, and come back after it.
    before_full: Option<(bool, bool)>,
    /// The room that's opening is for friends, so it starts with the list and its invite.
    expects_friends: bool,
    pub tracks_open: bool,
    /// The list of lines to press, over the subtitle menu, while it's open.
    pub lines: Option<Lines>,
    /// Where the person is dragging the playhead to.
    pub scrub: Option<f64>,
    /// Where on the seek bar the mouse is, from its left end.
    pub pointing: Option<f32>,
    /// Where they let go of it, and when, until the engine has heard.
    sought: Option<(f64, Instant)>,
    moved: Instant,
    pub controls: bool,
    /// The newest chat message, and when it arrived.
    pub heard: Option<(u64, Instant)>,
    pub copied: Option<(Copied, Instant)>,
    size: (u32, u32),
    /// The window's height, in points.
    height: f32,
    /// A file named on the command line.
    first_file: Option<PathBuf>,
    first_magnet: Option<String>,
    /// An invite named on the command line.
    pub updates: Updates,
    pub update: updates::Status,
    /// BackRow starts again once the update is in.
    reopen: bool,
    /// The person looked for one themselves, and the page says that it did.
    pub update_asked: bool,
    /// The line about an update was closed. It's installed when BackRow closes.
    pub update_waits: bool,
    first_invite: Option<String>,
    first_link: Option<String>,
    first_room: bool,
}

pub struct Launch {
    /// None for the one used last.
    pub name: Option<String>,
    pub file: Option<PathBuf>,
    pub magnet: Option<String>,
    pub invite: Option<String>,
    pub start_room: bool,
}

impl Ui {
    pub fn new(launch: Launch) -> Ui {
        let browse = Browse::new();
        let name = launch
            .name
            .unwrap_or_else(|| browse.remembered.name.clone());
        let library = Library::open(&crate::folders::data(), crate::folders::movies());
        let upload = library.settings().upload_limit.to_string();
        Ui {
            engine: None,
            video: None,
            mpv: None,
            waker: None,
            broken: None,
            s: Snapshot::default(),
            name: TextEdit::new(name),
            invite: TextEdit::new(""),
            ticket_link: None,
            link_code: Arc::default(),
            address: TextEdit::new(""),
            draft: TextEdit::new(""),
            browse,
            joining: false,
            opening: Opening::new(),
            ticket_waits: false,
            admits: false,
            torn: None,
            nameless: false,
            library: Arc::new(library),
            skips: Skips::new(&crate::folders::data(), crate::web::fetcher()),
            library_seen: 0,
            parties: Vec::new(),
            all_parties: false,
            past: None,
            settings_open: false,
            downloads_open: false,
            opening_download: None,
            settings_problem: None,
            not_deleted: Arc::default(),
            upload: TextEdit::new(upload),
            question: None,
            host_tools: false,
            download_open: false,
            invited: false,
            file_title: None,
            ended: None,
            done: None,
            tries: 0,
            noticed: Instant::now(),
            pictured: Instant::now(),
            passing: [false; 8],
            flash: None,
            tab: Tab::default(),
            own_copy: None,
            picked: None,
            rights: false,
            chat_open: false,
            people_open: false,
            pressed: None,
            to_toggle: false,
            look: None,
            watched: None,
            noted: Instant::now(),
            asked: Cell::new(None),
            fills_screen: Cell::new(false),
            before_full: None,
            expects_friends: false,
            tracks_open: false,
            lines: None,
            scrub: None,
            pointing: None,
            sought: None,
            moved: Instant::now(),
            controls: true,
            heard: None,
            copied: None,
            size: (0, 0),
            height: 720.0,
            first_file: launch.file,
            first_magnet: launch.magnet,
            updates: Updates::default(),
            update: updates::Status::default(),
            reopen: false,
            update_asked: false,
            update_waits: false,
            first_invite: launch.invite,
            first_link: None,
            first_room: launch.start_room,
        }
    }

    pub fn send(&self, command: Command) {
        self.asked.set(Some(Instant::now()));
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    /// Goes to another place in the movie, for everyone.
    pub fn seek(&mut self, to: f64) {
        self.s.time = to;
        self.sought = Some((to, Instant::now()));
        self.send(Command::Seek(to));
    }

    /// The mouse is this far along the seek bar.
    pub fn point_at(&mut self, x: f32) {
        self.moved = Instant::now();
        self.set_controls(true);
        self.pointing = Some(x);
    }

    fn set_controls(&mut self, showing: bool) {
        if self.controls != showing {
            self.controls = showing;
            self.pointing = None;
            self.lift_subtitles();
        }
    }

    /// Keeps subtitles off the controls, which take as much room in a small window.
    fn lift_subtitles(&self) {
        let part = CONTROLS_TAKE / self.height.max(1.0);
        let part = if self.controls { part.min(0.3) } else { 0.0 };
        self.send(Command::LiftSubtitles(f64::from(part)));
    }

    /// Has the window fill the screen, or stop doing that.
    fn fill_screen(&self, fill: bool, tx: &mut Tx) {
        if fill != self.fills_screen.get() {
            full_screen::about_to_change(fill);
        }
        tx.set_full_screen(fill);
    }

    pub fn toggle_full_screen(&self, tx: &mut Tx) {
        self.fill_screen(!self.fills_screen.get(), tx);
    }

    /// A press on the movie plays or pauses it, and two in a row fill the screen. The first waits
    /// to see if there's a second: a pause would stop the movie for everyone in the room.
    fn press_movie(&mut self, tx: &mut Tx) {
        let again = self.pressed.is_some_and(|at| at.elapsed() < SECOND_PRESS);
        if !again {
            (self.pressed, self.to_toggle) = (Some(Instant::now()), true);
            tx.wake_after(PRESS_WAITS);
        } else if std::mem::take(&mut self.to_toggle) {
            self.toggle_full_screen(tx);
        }
    }

    /// Plays or pauses for a press on the movie that no second one followed.
    fn take_press(&mut self, tx: &mut Tx) {
        let Some(at) = self.pressed.filter(|_| self.to_toggle) else {
            return;
        };
        let left = PRESS_WAITS.saturating_sub(at.elapsed());
        if !left.is_zero() {
            tx.wake_after(left);
        } else {
            self.to_toggle = false;
            if !self.at_start() {
                self.send(Command::TogglePlay);
            }
        }
    }

    /// A press on the button in the middle: ready for the movie to go on, or not after all. It comes
    /// up where a press on the movie just paused it, so a second one in a row isn't meant for it.
    pub fn press_ready(&mut self) {
        let again = self.pressed.is_some_and(|at| at.elapsed() < SECOND_PRESS);
        self.pass_over_press();
        if again {
            return;
        }
        let ready = self.s.room.as_ref().is_some_and(|room| room.is_ready());
        self.send(if ready {
            Command::NotReady
        } else {
            Command::TogglePlay
        });
    }

    /// Closes what the player's buttons opened, by a press beside it.
    fn close_menus(&mut self) {
        (self.tracks_open, self.download_open) = (false, false);
        self.pass_over_press();
    }

    /// Whatever covered the movie is closing: a second press in a row isn't meant for the movie.
    fn pass_over_press(&mut self) {
        (self.pressed, self.to_toggle) = (Some(Instant::now()), false);
    }

    /// Changes how subtitles look. It shows at once, also while the player is still at it.
    pub fn set_look(&mut self, look: Look) {
        self.look = Some(look);
        self.s.subtitles.look = look;
        self.send(Command::SubtitleLook(look));
    }

    pub fn window_height(&self) -> f32 {
        self.height
    }

    /// The person's name for friends, kept for next time. None when they haven't written one.
    fn written_name(&mut self) -> Option<String> {
        let name = self.name.text.trim().to_string();
        if name.is_empty() {
            return None;
        }
        if self.browse.remembered.name != name {
            self.browse.remembered.name.clone_from(&name);
            self.browse.remember();
        }
        Some(name)
    }

    /// The name for a room that opens with a movie, where nobody is asked for one: when the field
    /// is empty it's the last one they wrote, and before they ever did, their account's.
    pub fn take_name(&mut self) -> String {
        if let Some(name) = self.written_name() {
            return name;
        }
        let last = self.browse.remembered.name.clone();
        self.name.replace_text(&last);
        if last.is_empty() {
            let account = if cfg!(windows) { "USERNAME" } else { "USER" };
            return std::env::var(account).unwrap_or_default();
        }
        last
    }

    /// The name to go to a party with. Without one nobody gets in: the ticket asks for it.
    fn name_for_party(&mut self, tx: &mut Tx) -> Option<String> {
        let name = self.written_name();
        self.admits = false;
        if name.is_none() {
            if !self.joining {
                self.show_joining();
            }
            (self.past, self.nameless) = (None, true);
            tx.focus_when_shown(NAME_FIELD, true);
        }
        name
    }

    pub fn start_room(&mut self) {
        let name = self.take_name();
        self.expects_friends = true;
        self.send(Command::StartRoom { name });
    }

    /// Starts a party from the page for joining one, where the name is asked for.
    pub fn start_party(&mut self, tx: &mut Tx) {
        if self.name_for_party(tx).is_some() {
            self.start_room();
        }
    }

    pub fn show_joining(&mut self) {
        if !self.joining {
            self.opening.put_back();
        }
        (self.joining, self.all_parties, self.nameless) = (true, false, false);
        self.parties = parties::all();
        self.send(Command::ForgetNotice);
    }

    /// A move that starts while the page is being put together is skipped, so this one waits.
    pub fn ticket_is_here(&mut self, tx: &mut Tx) {
        self.ticket_waits = true;
        tx.wake_after(Duration::from_millis(1));
    }

    pub fn rejoin(&mut self, code: String, tx: &mut Tx) {
        if let Some(name) = self.name_for_party(tx) {
            self.send(Command::Rejoin { name, code });
        }
    }

    pub fn read_party(&mut self, code: &str) {
        (self.past, self.rights) = (parties::get(code), false);
    }

    pub fn start_again(&mut self, code: String, tx: &mut Tx) {
        let asks = self.past.as_ref().is_some_and(Party::needs_rights);
        if asks && !self.rights {
            return;
        }
        if let Some(name) = self.name_for_party(tx) {
            self.send(Command::StartAgain { name, code });
        }
    }

    // ---- carrying on with what was started ----

    /// Sees how far the movie is. It's saved now and then, and when another one or none is open.
    fn follow_watching(&mut self) {
        let playing = self.s.source.clone();
        let is_over = self.watched.as_ref().is_some_and(|watched| {
            !playing
                .as_ref()
                .is_some_and(|source| source.same(&watched.source))
        });
        if is_over {
            self.note_watching();
            self.watched = None;
            self.browse.learn_watching();
        }
        // Before it's loaded, and on its way to another place, the time isn't where it is.
        let Some(source) = playing.filter(|_| self.s.loaded && !self.s.buffering) else {
            return;
        };
        if self.s.duration <= 0.0 {
            return;
        }
        let room = self.s.room.as_ref();
        let friends = room.into_iter().flat_map(|room| {
            let others = room.members.iter().filter(|m| m.id != room.member_id);
            others.map(|m| m.name.clone())
        });
        let mut friends: Vec<String> = friends.collect();
        // Those who left earlier watched it too.
        let before = self.watched.take().map(|watched| watched.friends);
        for name in before.unwrap_or_default() {
            if !friends.contains(&name) {
                friends.push(name);
            }
        }
        self.watched = Some(Watched {
            title: self.browse.remembered.titles.of(&source).cloned(),
            source,
            position_sec: self.s.time,
            length_sec: Some(self.s.duration),
            party: room.map(|room| room.code.clone()),
            hosted: room.is_none_or(|room| room.is_host),
            friends,
            known: Default::default(),
        });
        if self.noted.elapsed() >= NOTE_EVERY {
            self.note_watching();
        }
    }

    fn note_watching(&mut self) {
        self.noted = Instant::now();
        if let Some(watched) = &self.watched {
            self.browse.note_watching(watched.clone());
        }
    }

    /// Carries on with what a card on Home is for.
    pub fn carry_on(&mut self, key: &str) {
        let Some(watched) = self.browse.watching.get(key).cloned() else {
            return;
        };
        if self.s.opening_room {
            return;
        }
        if let Some(Offer::Next(_)) = watched.offer() {
            let next = self.browse.next_of(key);
            if !next.is_some_and(|next| self.play_download(&next)) {
                self.browse.watch_next(key);
            }
            return;
        }
        self.browse.carrying_on = Some(key.into());
        let party = watched.party.as_deref().and_then(parties::get);
        // The room may have gone on to another movie.
        let plays = |party: &&Party| {
            let source = party.source.as_ref();
            source.is_some_and(|source| source.same(&watched.source))
        };
        let party = party.as_ref().filter(plays);
        let open = party.filter(|party| party.is_open());
        if open.is_none() && !watched.hosted {
            // Someone else confirmed the rights then, so this person has to now.
            match (party, watched.watch()) {
                (Some(party), _) => self.read_party(&party.code.clone()),
                (None, Some(watch)) => self.browse.find_sources(watch, None, None),
                (None, None) => {}
            }
            return;
        }
        let code = open.map(|party| party.code.clone());
        let name = self.take_name();
        self.send(Command::CarryOn {
            name,
            source: watched.source,
            position: watched.position_sec,
            code,
        });
    }

    // ---- downloads and settings ----

    pub fn open_downloads(&mut self) {
        (self.downloads_open, self.settings_problem) = (true, None);
    }

    /// Looks for a source to download this from.
    pub fn choose_download(&mut self, watch: Watch) {
        let known = find(&self.s.downloads, &watch);
        let poster = known.and_then(|shown| shown.item.poster.clone());
        self.browse.find_to_download(watch, poster);
    }

    pub fn pause_one(&mut self, key: &str, paused: bool) {
        self.send(Command::PauseOne(key.into(), paused));
    }

    pub fn delete_one(&mut self, key: &str) {
        self.send(Command::DeleteOne(key.into()));
    }

    /// Plays a movie or episode from its download, whether that's whole or not. False if there's
    /// none to play from.
    pub fn play_download(&mut self, watch: &Watch) -> bool {
        let shown = find(&self.s.downloads, watch).filter(|shown| shown.can_play());
        let Some(item) = shown.map(|shown| shown.item.clone()) else {
            return false;
        };
        self.tries += 1;
        let number = self.tries;
        self.close_sources();
        let carries_on = self
            .playing_title()
            .is_some_and(|title| title.id.as_ref() == Some(&watch.id));
        let playing = self.playing(watch, carries_on);
        let from = item.from.clone();
        self.opening_download = Some((number, item));
        self.send(Command::PlayTitle {
            number,
            from,
            playing,
        });
        true
    }

    pub fn is_opening(&self, key: &str) -> bool {
        let opening = self.opening_download.as_ref();
        opening.is_some_and(|(_, item)| item.key() == key)
    }

    /// Plays a movie or episode from its download, or looks for a source to play.
    pub fn watch(&mut self, watch: Watch) {
        if !self.play_download(&watch) {
            self.browse.find_sources(watch, None, None);
        }
    }

    pub fn open_settings(&mut self) {
        (self.settings_open, self.settings_problem) = (true, None);
        let limit = self.library.settings().upload_limit.to_string();
        self.upload.replace_text(&limit);
    }

    pub fn close_settings(&mut self) {
        (self.settings_open, self.update_asked) = (false, false);
        self.take_name();
        self.take_upload_limit();
    }

    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        self.settings_problem = self.library.change_settings(change).err();
        self.send(Command::ApplyLimits);
    }

    pub fn take_upload_limit(&mut self) {
        let typed: Option<u32> = self.upload.text.trim().parse().ok();
        let before = self.library.settings().upload_limit;
        if let Some(limit) = typed.filter(|limit| *limit != before) {
            self.change_settings(|settings| settings.upload_limit = limit);
        }
        let now = self.library.settings().upload_limit.to_string();
        self.upload.replace_text(&now);
    }

    /// Closes the line about the movie that waits for an answer. It can be kept later.
    pub fn close_ended(&mut self) {
        self.ended = None;
    }

    pub fn keep_download(&mut self, info_hash: &str) {
        self.settings_problem = self.library.keep(info_hash).err();
    }

    /// Deletes a download's files, which can take a moment.
    pub fn delete_download(&mut self, info_hash: &str) {
        let (library, info_hash) = (self.library.clone(), info_hash.to_string());
        let (problem, waker) = (self.not_deleted.clone(), self.waker.clone());
        self.settings_problem = None;
        std::thread::spawn(move || {
            *problem.lock().unwrap() = library.delete(&info_hash).err();
            if let Some(waker) = waker {
                waker();
            }
        });
    }

    pub fn check_for_updates(&mut self) {
        self.update_asked = true;
        self.updates.check_now();
    }

    /// Closes BackRow, which installs the update that's ready, and opens it again.
    pub fn update_now(&mut self, tx: &mut Tx) {
        self.reopen = true;
        // Not `quit`, which skips `close`.
        tx.close_window();
    }

    // ---- questions ----

    pub fn ask(&mut self, question: Question) {
        self.question = Some(question);
    }

    pub fn answer_yes(&mut self) {
        match self.question.take() {
            None => {}
            Some(Question::Leave) => self.send(Command::LeaveRoom),
            Some(Question::EndParty) => self.send(Command::EndRoom),
            Some(Question::Remove { id, .. }) => self.send(Command::Remove(id)),
            Some(Question::ForgetParty(code)) => {
                parties::remove(&code);
                self.parties.retain(|party| party.code != code);
                self.past = None;
            }
            Some(Question::DeleteDownload { info_hash, .. }) => self.delete_download(&info_hash),
            Some(Question::DeleteOne { key, .. }) => self.delete_one(&key),
            Some(Question::JoinOther(link)) => self.join_by_link(link),
        }
    }

    // ---- the movie and its room ----

    /// Someone else is here, or may be on their way.
    pub fn has_company(&self) -> bool {
        self.s.room.as_ref().is_some_and(|room| {
            !room.is_host || self.invited || room.members.len() > 1 || !room.chat.is_empty()
        })
    }

    /// Back to browsing. With friends here, it asks first.
    pub fn leave(&mut self) {
        if self.has_company() {
            self.ask(Question::Leave);
        } else if self.s.room.is_some() {
            self.send(Command::LeaveRoom);
        } else {
            self.send(Command::Close);
        }
    }

    /// What's playing, when this PC chose it from a title's page and may choose something else.
    pub fn playing_title(&self) -> Option<&PlayingTitle> {
        if self.s.room.as_ref().is_some_and(|room| !room.is_host) {
            return None;
        }
        self.browse.remembered.titles.of(self.s.source.as_ref()?)
    }

    pub fn toggle_episodes(&mut self) {
        if self.browse.panel.take().is_none()
            && let Some(title) = self.playing_title().cloned()
        {
            (self.tracks_open, self.download_open) = (false, false);
            self.browse.open_panel(&title);
        }
    }

    /// Looks for sources of another episode of the show, one like the last chosen to begin with.
    pub fn change_to(&mut self, watch: Watch) {
        let like = self.playing_title().and_then(|title| title.from.clone());
        self.browse.find_sources(watch, like, None);
    }

    /// Goes to the episode before or after this one, for everyone, from a source like this one's. The person
    /// chooses when there's none, or when they haven't confirmed the rights to the show.
    pub fn play_beside(&mut self, watch: Watch) {
        (self.tracks_open, self.download_open) = (false, false);
        self.browse.panel = None;
        if self.play_download(&watch) {
            return;
        }
        self.change_to(watch);
        self.browse.play_at_once();
    }

    /// Plays the source that was looked for to play at once, when it's found.
    fn play_found(&mut self) {
        let sources = self.browse.sources.as_mut();
        if let Some(sources) = sources.filter(|s| s.at_once && s.chosen.is_some()) {
            sources.at_once = false;
            self.play_source();
        }
    }

    /// Keeps the episodes before and after in step with what's playing.
    fn look_beside(&mut self) {
        let playing = self.playing_title().filter(|title| title.show.is_some());
        let known = self.browse.beside.as_ref().map(|b| &b.playing);
        if playing.and_then(|title| title.id.as_ref()) != known {
            let playing = playing.cloned();
            self.browse.look_beside(playing);
        }
    }

    /// Looks for other sources of what's playing, to carry on from the same spot.
    pub fn change_source(&mut self) {
        let watch = self.playing_title().and_then(PlayingTitle::watch);
        if let Some(watch) = watch {
            (self.tracks_open, self.download_open) = (false, false);
            self.browse.panel = None;
            self.browse.find_sources(watch, None, self.s.source.clone());
        }
    }

    /// A movie that's opened while browsing gets a room of its own.
    fn own_room(&mut self) -> Playing {
        Playing {
            party: Some(self.take_name()),
            ..Playing::default()
        }
    }

    fn open_path(&mut self, path: PathBuf, title: Option<PlayingTitle>) {
        let mut playing = self.own_room();
        if let Some(title) = &title {
            playing.title = title.id.is_some().then(|| title.title.clone());
            playing.about = title.id.clone().map(|id| TitleRef {
                kind: title.kind.clone(),
                id,
            });
        }
        self.file_title = title;
        self.send(Command::Open(path, playing));
    }

    pub fn open_file(&mut self, tx: &mut Tx) {
        self.pick_file(None, tx);
    }

    /// Opens a file of the person's own for the title whose page is open.
    pub fn open_for_title(&mut self, tx: &mut Tx) {
        self.pick_file(self.browse.own_title(), tx);
    }

    /// A sheet or a question has the keys.
    pub fn is_asking(&self) -> bool {
        self.question.is_some()
            || self.host_tools
            || self.browse.sources.is_some()
            || self.s.finding.is_some()
    }

    pub fn join_party(&mut self, tx: &mut Tx) {
        if let Some(name) = self.name_for_party(tx) {
            self.admits = true;
            let typed = &self.invite.text;
            let invite = match &self.ticket_link {
                Some(link) => link.way_in(typed),
                None => typed.trim().to_string(),
            };
            self.send(Command::JoinRoom { name, invite });
        }
    }

    /// The code field may have been given an invite link. When it was, that goes on the ticket.
    pub fn read_link(&mut self) -> bool {
        let typed = self.invite.text.clone();
        let is_whole = matches!(Invited::parse(&typed),
            Ok(Invited::Link(invite)) if invite.invite_token.len() >= TOKEN_LENGTH);
        if is_whole {
            self.invite.amend_text(String::new());
            self.put_on_ticket(&typed);
        }
        is_whole
    }

    /// Puts an invite link on the ticket: friends know its code, so that's what it shows.
    fn put_on_ticket(&mut self, link: &str) {
        let Ok(Invited::Link(invite)) = Invited::parse(link) else {
            return;
        };
        self.ticket_link = Some(TicketLink {
            link: link.trim().into(),
            ..TicketLink::default()
        });
        let (answer, waker) = (self.link_code.clone(), self.waker.clone());
        let link = link.trim().to_string();
        std::thread::spawn(move || {
            let code = room::invite_code(&server::address(), &invite);
            *answer.lock().unwrap() = Some((link, code));
            if let Some(waker) = waker {
                waker();
            }
        });
    }

    /// Whether the code came of the link that's on the ticket.
    fn take_in_link_code(&mut self) -> bool {
        let Some((link, code)) = self.link_code.lock().unwrap().take() else {
            return false;
        };
        let Some(on_ticket) = self.ticket_link.as_mut().filter(|l| l.link == link) else {
            return false;
        };
        if let Some(code) = &code {
            self.invite.replace_text(spaced(code));
        }
        (on_ticket.has_no_code, on_ticket.code) = (code.is_none(), code);
        true
    }

    /// An invite link opened outside the app, from the website. With friends here, it asks first.
    fn open_invite(&mut self, link: String) {
        if self.engine.is_none() {
            self.first_link = Some(link);
            return;
        }
        let here = self.s.room.as_ref().map(|room| room.code.as_str());
        if let Ok(Invited::Link(invite)) = Invited::parse(&link)
            && here == Some(invite.code.as_str())
        {
            return;
        }
        if self.settings_open {
            self.close_settings();
        }
        if self.has_company() {
            self.ask(Question::JoinOther(link));
        } else {
            self.join_by_link(link);
        }
    }

    fn join_by_link(&mut self, link: String) {
        if self.browse.remembered.name.trim().is_empty() {
            // Friends see the name, so someone new to BackRow has to write it first.
            self.show_joining();
            self.invite.replace_text("");
            self.put_on_ticket(&link);
            return;
        }
        let name = self.take_name();
        self.send(Command::JoinRoom { name, invite: link });
    }

    /// Opens what was pasted: a torrent's magnet link, or a link to a video.
    pub fn find_address(&mut self) {
        let address = self.address.text.trim().to_string();
        if !address.is_empty() {
            (self.picked, self.rights, self.own_copy) = (None, false, None);
            let playing = self.own_room();
            self.send(Command::Find(address, playing));
        }
    }

    // ---- subtitles, copies and chat ----

    pub fn toggle_tracks(&mut self) {
        self.tracks_open = !self.tracks_open;
        (self.download_open, self.browse.panel) = (false, None);
        if self.lines.is_some() {
            self.list_lines(false);
        }
        if self.tracks_open {
            self.tab = first_tab(self);
            self.send(Command::FindSubtitles);
        }
    }

    /// Opens the list of lines to press as they're heard, or goes back to the subtitle menu.
    pub fn list_lines(&mut self, open: bool) {
        self.lines = open.then(Lines::default);
        self.send(Command::ListLines(open));
    }

    pub fn show_chat(&mut self, open: bool, tx: &mut Tx) {
        (self.chat_open, self.browse.panel) = (open, None);
        if open {
            (self.tracks_open, self.download_open) = (false, false);
            tx.focus_when_shown("draft", false);
        } else {
            tx.blur();
        }
    }

    /// Closes the chat and the people when the window fills the screen, and puts them back as they
    /// were after it. Whether that just happened.
    fn follow_window(&mut self, tx: &mut Tx) -> bool {
        match (self.fills_screen.get(), self.before_full) {
            (true, None) => {
                self.before_full = Some((self.chat_open, self.people_open));
                tx.blur();
                (self.chat_open, self.people_open) = (false, false);
                true
            }
            (false, Some(before)) => {
                self.before_full = None;
                (self.chat_open, self.people_open) = before;
                // The chat comes back without taking the keys.
                tx.blur();
                true
            }
            _ => false,
        }
    }

    /// Whether the list of people is on screen. A small window has room for it or the chat.
    pub fn shows_people(&self) -> bool {
        self.people_open && (!self.chat_open || fits_both(self.height))
    }

    pub fn show_people(&mut self, open: bool) {
        (self.people_open, self.browse.panel) = (open, None);
        if open {
            (self.tracks_open, self.download_open) = (false, false);
            self.chat_open &= fits_both(self.height);
        }
    }

    pub fn copy_code(&mut self, tx: &mut Tx) {
        let code = self.s.room.as_ref().and_then(|r| r.invite_code.clone());
        if let Some(code) = code {
            self.copied(Copied::Code, spaced(&code), tx);
        }
    }

    pub fn copy_link(&mut self, tx: &mut Tx) {
        let Some(room) = &self.s.room else { return };
        let server = crate::server::address();
        let link = format!("{server}/r/{}#t={}", room.code, room.invite_token);
        self.copied(Copied::Link, link, tx);
    }

    fn copied(&mut self, what: Copied, text: String, tx: &mut Tx) {
        tx.copy(text);
        (self.copied, self.invited) = (Some((what, Instant::now())), true);
        tx.wake_after(COPIED_SHOWS + Duration::from_millis(20));
    }

    /// What was copied just now.
    pub fn just_copied(&self) -> Option<Copied> {
        let (what, at) = self.copied?;
        (at.elapsed() < COPIED_SHOWS).then_some(what)
    }

    fn show_flash(&mut self, flash: Flash, tx: &mut Tx) {
        self.flash = Some((flash, Instant::now()));
        tx.wake_after(FLASH_SHOWS + Duration::from_millis(20));
    }

    fn change_volume(&mut self, by: f64, tx: &mut Tx) {
        let sound = self.s.sound;
        let now = if sound.muted { 0.0 } else { sound.volume };
        let volume = (now + by).clamp(0.0, 100.0);
        // Known at once, so holding the key adds up.
        self.s.sound = Sound {
            volume,
            muted: false,
        };
        self.send(Command::Volume(volume));
        self.show_flash(Flash::new(format!("Volume {volume:.0}%")), tx);
    }

    /// Asks for one file.
    fn choose_file(
        title: &str,
        kinds: &[(&str, &[&str])],
        tx: &mut Tx,
        then: impl FnOnce(&mut Ui, PathBuf) + 'static,
    ) {
        let filters = kinds.iter().map(|(name, endings)| {
            let endings = endings.iter().map(|end| end.to_string());
            (name.to_string(), endings.collect())
        });
        let options = FileDialogOptions {
            title: title.into(),
            filters: filters.collect(),
            ..FileDialogOptions::default()
        };
        tx.open_file(options, |ui: &mut Ui, picked, tx| match picked {
            Ok(Some(path)) => then(ui, path),
            Ok(None) => {}
            Err(_) => ui.show_flash(Flash::new("The file picker didn't open"), tx),
        });
    }

    pub fn pick_subtitles(&self, tx: &mut Tx) {
        let kinds: [(&str, &[&str]); 1] = [("Subtitles", &subtitles::EXTENSIONS)];
        Ui::choose_file("Add subtitles", &kinds, tx, |ui, path| {
            ui.send(Command::AddSubtitles(path));
        });
    }

    /// Asks for a file on this PC to watch instead of what the room plays.
    pub fn pick_copy(&self, tx: &mut Tx) {
        let kinds: [(&str, &[&str]); 1] = [("Movies", &VIDEO_EXTENSIONS)];
        Ui::choose_file("Pick your copy of the movie", &kinds, tx, |ui, path| {
            ui.send(Command::UseCopy(path));
        });
    }

    /// The same, for the torrent that's being opened.
    fn pick_copy_for_torrent(&self, tx: &mut Tx) {
        let kinds: [(&str, &[&str]); 1] = [("Movies", &VIDEO_EXTENSIONS)];
        Ui::choose_file("Pick your copy of the movie", &kinds, tx, |ui, path| {
            ui.own_copy = Some(path);
        });
    }

    // ---- choosing a source for a title ----

    /// Stops looking for people when that's still going on.
    fn stop_trying(&mut self) {
        let sources = self.browse.sources.as_mut();
        if sources.is_some_and(|sources| sources.trying.take().is_some()) {
            self.send(Command::CancelTorrent);
        }
    }

    pub fn close_sources(&mut self) {
        self.stop_trying();
        if self.browse.sources.take().is_some() {
            self.pass_over_press();
        }
    }

    /// A press beside the sources closes them, unless it's the second of a double-click on what
    /// opened them.
    pub fn press_beside_sources(&mut self) {
        let sources = self.browse.sources.as_ref();
        if sources.is_some_and(|s| s.opened.elapsed() >= SECOND_PRESS) {
            self.close_sources();
        }
    }

    pub fn choose_source(&mut self, at: (usize, usize)) {
        self.stop_trying();
        if let Some(sources) = &mut self.browse.sources {
            (sources.chosen, sources.problem) = (Some(at), None);
            sources.at_once = false;
        }
    }

    pub fn play_source(&mut self) {
        if let Some(download) = self.browse.download_chosen() {
            return self.send(download);
        }
        let Some(sources) = &self.browse.sources else {
            return;
        };
        let Some(from) = sources.chosen_source().cloned() else {
            return;
        };
        if !sources.rights || sources.trying.is_some() || sources.download.is_some() {
            return;
        }
        let watch = sources.watch.clone();
        let carries_on = sources.playing.is_some();
        self.tries += 1;
        let number = self.tries;
        if let Some(sources) = &mut self.browse.sources {
            (sources.trying, sources.problem) = (Some(number), None);
        }
        self.browse.keep_rights();
        let playing = self.playing(&watch, carries_on);
        self.send(Command::PlayTitle {
            number,
            from,
            playing,
        });
    }

    /// A title to play, in a room of its own.
    fn playing(&mut self, watch: &Watch, carries_on: bool) -> Playing {
        Playing {
            party: Some(self.take_name()),
            title: Some(watch.title.clone()),
            about: Some(TitleRef {
                kind: watch.kind.clone(),
                id: watch.id.clone(),
            }),
            carries_on,
            own_copy: None,
        }
    }

    /// One step back: out of a sheet, a title, the search or the movie. Whether there was one.
    pub fn step_back(&mut self) -> bool {
        let at_start = self.at_start();
        let browse = &mut self.browse;
        if self.question.is_some() {
            self.question = None;
        } else if self.s.closed.is_some() {
            self.send(Command::ForgetClosed);
        } else if self.s.finding.is_some() {
            self.send(Command::CancelTorrent);
        } else if self.past.is_some() {
            self.past = None;
        } else if self.joining {
            self.joining = false;
        } else if browse.managing.is_some() {
            browse.managing = None;
        } else if browse.sources.is_some() {
            self.close_sources();
        } else if self.host_tools {
            self.host_tools = false;
        } else if browse.panel.is_some() {
            browse.panel = None;
        } else if self.tracks_open && self.lines.is_some() {
            self.list_lines(false);
        } else if self.download_open || self.tracks_open {
            (self.download_open, self.tracks_open) = (false, false);
        } else if !at_start {
            self.leave();
        } else if self.settings_open {
            self.close_settings();
        } else if self.downloads_open {
            self.downloads_open = false;
        } else if browse.open.is_some() {
            browse.open = None;
        } else if !browse.search.text.is_empty() {
            browse.clear_search();
        } else if browse.category != Category::Home {
            browse.show(Category::Home);
        } else {
            return false;
        }
        true
    }

    /// Which of what's open is in front of the rest.
    fn front(&self) -> Option<Front> {
        let (browse, at_start) = (&self.browse, self.at_start());
        let picks_source = browse.sources.is_some();
        let mut open = [
            (
                Front::Asking,
                self.s.finding.is_some() || self.question.is_some(),
            ),
            (Front::HostTools, !at_start && self.host_tools),
            (Front::Sources, !at_start && picks_source),
            (Front::Closed, at_start && self.s.closed.is_some()),
            (Front::Sources, self.downloads_open && picks_source),
            (Front::Downloads, self.downloads_open),
            (Front::Settings, self.settings_open),
            (Front::PastParty, self.past.is_some()),
            (Front::Addons, browse.managing.is_some()),
            (Front::Sources, picks_source),
            (Front::Title, browse.open.is_some()),
        ]
        .into_iter();
        open.find(|(_, is_open)| *is_open).map(|(front, _)| front)
    }

    pub fn is_front(&self, front: Front) -> bool {
        self.front() == Some(front)
    }

    /// Whether there's a picture to show. Before a movie opens, mpv still has the last one's.
    fn movie_on_screen(&self) -> bool {
        self.s.title.is_some() && self.s.fetching.is_none()
    }

    /// Browsing: nothing is open and there's no room.
    fn at_start(&self) -> bool {
        self.s.room.is_none() && self.s.title.is_none()
    }

    fn pick_file(&self, title: Option<PlayingTitle>, tx: &mut Tx) {
        let movies = [&VIDEO_EXTENSIONS[..], &["torrent"]].concat();
        let kinds: [(&str, &[&str]); 2] = [
            ("Movies and torrents", &movies),
            ("Subtitles", &subtitles::EXTENSIONS),
        ];
        Ui::choose_file("Open a movie or subtitles", &kinds, tx, |ui, path| {
            ui.open_path(path, title);
        });
    }
}

pub fn setup(ui: &mut Ui, waker: Waker) {
    ui.waker = Some(waker.clone());
    ui.browse.start(waker.clone());
    ui.skips.start(waker.clone());
    ui.updates.start(waker.clone());
    let library = ui.library.clone();
    std::thread::spawn(move || {
        loop {
            library.sweep();
            std::thread::sleep(SWEEP_EVERY);
        }
    });
    match crate::start(ui.library.clone(), ui.browse.addons(), waker) {
        Ok((mpv, video, engine)) => {
            (ui.mpv, ui.video, ui.engine) = (Some(mpv), Some(video), Some(engine));
            ui.lift_subtitles();
            if ui.first_room {
                ui.start_room();
            }
            if let Some(invite) = ui.first_invite.take() {
                let name = ui.name.text.clone();
                ui.send(Command::JoinRoom { name, invite });
            }
            if let Some(file) = ui.first_file.take() {
                ui.send(Command::Open(file, Playing::default()));
            }
            if let Some(magnet) = ui.first_magnet.take() {
                ui.send(Command::Find(magnet, Playing::default()));
            }
            if let Some(link) = ui.first_link.take() {
                ui.open_invite(link);
            }
        }
        Err(e) => ui.broken = Some(e),
    }
}

/// Windows opened a `backrow://` link with the app.
pub fn open_link(ui: &mut Ui, link: &str, _: &mut Tx) {
    ui.open_invite(link.into());
}

pub fn close(ui: &mut Ui, _: &mut Tx) {
    if std::env::var_os("BACKROW_LOG").is_some() {
        log_start(ui);
    }
    ui.note_watching();
    // The picture stops before the player it comes from.
    ui.video = None;
    if let Some(engine) = ui.engine.take() {
        engine.quit();
    }
    ui.mpv = None;
    // Windows gives a closing program no time for it when the PC goes off.
    if !rune::session_ending() {
        ui.updates.install(ui.reopen);
    }
}

/// How the window came up, for finding out why a PC shows no picture.
fn log_start(ui: &Ui) {
    let marks = rune::marks::marks();
    if let Some((_, first)) = marks.first() {
        for (name, at) in &marks {
            eprintln!("backrow: {:>6} ms {name}", (*at - *first).as_millis());
        }
    }
    for (name, note) in rune::marks::notes() {
        eprintln!("backrow: {name}: {note}");
    }
    let state = ui.video.as_ref().map(Video::state).unwrap_or_default();
    eprintln!("backrow: {state}, swap chain {:#x}", ui.s.swapchain);
}

pub fn poll(ui: &mut Ui, _: f64, tx: &mut Tx) -> bool {
    let changes = ui.library.changes();
    let library_changed = std::mem::replace(&mut ui.library_seen, changes) != changes;
    let not_deleted = ui.not_deleted.lock().unwrap().take();
    let update = ui.updates.status();
    let update_changed = update != ui.update;
    if update_changed {
        // What it says comes in by itself.
        tx.animated();
        ui.update = update;
    }
    let link_code = ui.take_in_link_code();
    let news = take_in_browsing(ui, tx)
        || library_changed
        || not_deleted.is_some()
        || update_changed
        || link_code;
    ui.settings_problem = not_deleted.or(ui.settings_problem.take());
    place_episodes(ui, tx);
    ui.take_press(tx);
    if std::mem::take(&mut ui.ticket_waits) {
        ui.opening.play();
    }
    let Some(engine) = &ui.engine else {
        return news;
    };
    let before = std::mem::replace(&mut ui.s, engine.snapshot());
    ui.sought = ui.sought.filter(|(to, at)| {
        // The engine's own answer may still name the old place, and the playhead would jump back.
        (ui.s.time - to).abs() > SAME_PLACE_SEC && at.elapsed() < ENGINE_HEARS
    });
    if let Some((to, _)) = ui.sought {
        ui.s.time = to;
    }
    if let Some(look) = ui.look {
        ui.s.subtitles.look = look;
    }
    let on_screen = ui.movie_on_screen();
    if let Some(video) = &mut ui.video {
        video.attach(ui.s.swapchain);
        if on_screen
            && video.layer_missing()
            && let (Some(mpv), Some(waker)) = (&ui.mpv, &ui.waker)
            && let Err(e) = video.replace_layer(mpv, waker.clone(), ui.size)
        {
            ui.broken = Some(e);
        }
    }
    follow_player(ui, &before, tx);
    follow_lines(ui, tx);
    ui.follow_watching();
    let offered = skips_view::follow(ui, tx);
    let newest = |s: &Snapshot| s.room.as_ref().and_then(|r| r.chat.last()).map(|m| m.id);
    let heard = newest(&ui.s);
    if heard != newest(&before) {
        tx.wake_after(MESSAGE_SHOWS + Duration::from_millis(20));
        let had_room = before.room.as_ref().is_some_and(|r| r.online);
        let newest =
            ui.s.room
                .as_ref()
                .and_then(|r| Some((r.chat.last()?, &r.member_id)));
        let mine = newest.is_some_and(|(message, me)| message.member_id == *me);
        let shows = had_room && !mine;
        ui.heard = heard.filter(|_| shows).map(|id| (id, Instant::now()));
    }
    if before.playing != ui.s.playing {
        tx.set_keep_awake(ui.s.playing);
        ui.moved = Instant::now();
    }
    let busy = ui.scrub.is_some()
        || ui.tracks_open
        || !ui.s.playing
        || ui.at_start()
        || ui.browse.panel.is_some()
        || ui.download_open
        || !ui.draft.text.is_empty()
        || ui.is_asking();
    let quiet = ui.moved.elapsed();
    ui.set_controls(busy || quiet < HIDE_AFTER);
    if ui.controls && !busy {
        tx.wake_after(HIDE_AFTER.saturating_sub(quiet) + Duration::from_millis(20));
    }
    let lately = |at: Option<Instant>, shows| at.is_some_and(|at| at.elapsed() < shows);
    let passing = [
        ui.controls,
        ui.noticed.elapsed() < NOTICE_SHOWS,
        lately(ui.heard.map(|(_, at)| at), MESSAGE_SHOWS),
        lately(ui.copied.map(|(_, at)| at), COPIED_SHOWS),
        lately(ui.ended, ENDED_SHOWS),
        lately(ui.done, DONE_SHOWS),
        lately(ui.flash.as_ref().map(|(_, at)| *at), FLASH_SHOWS),
        lately(ui.torn, TORN_FOR),
    ];
    if !passing[7] {
        ui.torn = None;
    }
    let passed = std::mem::replace(&mut ui.passing, passing) != passing;
    if passed {
        // What shows for a moment fades, though it goes by itself.
        tx.animated();
    }
    if lately(ui.asked.get(), ANSWER_SHOWS) && ui.scrub.is_none() {
        // The player's answer to a press moves as the press itself does.
        tx.animated();
    }
    let resized = ui.follow_window(tx);
    news || passed || resized || offered || ui.s.number != before.number
}

/// Whether there was anything new to show.
fn take_in_browsing(ui: &mut Ui, tx: &mut Tx) -> bool {
    ui.browse.scale = tx.scale();
    let has_details = |ui: &Ui| ui.browse.open.as_ref().is_some_and(|o| o.details.is_some());
    let had_details = has_details(ui);
    let has_sources = |ui: &Ui| {
        ui.browse
            .sources
            .as_ref()
            .is_some_and(|s| s.addons.is_some())
    };
    let had_sources = has_sources(ui);
    let shows = |ui: &Ui| ui.browse.results().map(|(query, _)| query.to_string());
    let showed = shows(ui);
    let arrived = ui.browse.take_in();
    // After that, which hands over those that came.
    let left = TOGETHER.saturating_sub(ui.pictured.elapsed());
    let pictures = left.is_zero() && ui.browse.pictures_came();
    if pictures {
        ui.pictured = Instant::now();
    } else if !left.is_zero() {
        tx.wake_after(left + Duration::from_millis(5));
    }
    ui.play_found();
    if pictures || has_details(ui) != had_details || has_sources(ui) != had_sources {
        // Pictures and the list of sources fade in, and details ease in under the title's name.
        tx.animated();
    }
    if shows(ui) != showed {
        // The last search's titles were there until now, scrolled to anywhere.
        tx.scroll_to_instant(format!("page-{SEARCH}"), 0.0, 0.0);
    }
    let searched = ui.browse.found.0.clone();
    if let Some(wait) = ui.browse.search_when_rested() {
        tx.wake_after(wait + Duration::from_millis(5));
    }
    arrived || pictures || searched != ui.browse.found.0
}

/// Moves between browsing and the movie as the player says.
fn follow_player(ui: &mut Ui, before: &Snapshot, tx: &mut Tx) {
    let trying = ui.browse.sources.as_ref().and_then(|s| s.trying);
    if let Some((number, answer)) = ui.s.answer.clone()
        && trying == Some(number)
    {
        match (answer, &mut ui.browse.sources) {
            (Err(problem), Some(sources)) => {
                (sources.trying, sources.problem) = (None, Some(problem));
            }
            (Ok(source), _) => {
                ui.browse.plays(&source);
                ui.settings_open = false;
            }
            (Err(_), None) => {}
        }
    }
    if let Some((number, answer)) = ui.s.answer.clone()
        && let Some((_, item)) = ui.opening_download.take_if(|(own, _)| *own == number)
    {
        match answer {
            Ok(source) => ui.browse.plays_from(&source, item.watch, item.picked),
            Err(problem) => {
                // Another source may work.
                ui.browse.find_sources(item.watch, None, None);
                if let Some(sources) = &mut ui.browse.sources {
                    sources.problem = Some(problem);
                }
            }
        }
    }
    // A file of their own for a title: the player can offer the title's other sources.
    if ui.s.source != before.source
        && let Some(source @ crate::protocol::Source::File { .. }) = &ui.s.source
        && let Some(title) = ui.file_title.take()
    {
        ui.browse.remembered.titles.add(source, title);
        ui.browse.remember();
    }
    ui.look_beside();
    follow_party(ui, before, tx);
    let flashed = |s: &Snapshot| s.flash.as_ref().map(|(number, _)| *number);
    if flashed(&ui.s) != flashed(before)
        && let Some((_, flash)) = ui.s.flash.clone()
    {
        ui.show_flash(flash, tx);
    }
    let chosen = |s: &Snapshot| s.subtitles.movie.choice.clone();
    if ui.tracks_open && chosen(&ui.s) != chosen(before) && chosen(&ui.s) != Choice::Off {
        // An added file, or the host's pick, can be in another language.
        ui.tab = first_tab(ui);
    }
    if ui.s.source != before.source {
        // The host's next movie is on.
        ui.host_tools = false;
        ui.address.replace_text("");
    }
    if ui.s.finding.is_none() {
        ui.own_copy = None;
    }
    if ui.s.notice != before.notice {
        ui.noticed = Instant::now();
        tx.wake_after(NOTICE_SHOWS + Duration::from_millis(20));
    }
    if ui.s.notice.is_some() {
        ui.admits = false;
    }
    let was_browsing = before.room.is_none() && before.title.is_none();
    if ui.s.room.is_some() && std::mem::take(&mut ui.admits) && ui.joining {
        ui.torn = Some(Instant::now());
        tx.wake_after(TORN_FOR + Duration::from_millis(20));
    }
    if !ui.at_start() || ui.s.finding.is_some() {
        (ui.joining, ui.past) = (false, None);
    } else if !was_browsing {
        (ui.tracks_open, ui.download_open, ui.host_tools) = (false, false, false);
        (ui.browse.panel, ui.question) = (None, None);
        ui.close_sources();
        ui.fill_screen(false, tx);
        return_to_place(&ui.browse, tx);
    }
}

/// What the room's news means for the screen: friends arriving, and who did what to the movie.
fn follow_party(ui: &mut Ui, before: &Snapshot, tx: &mut Tx) {
    let code = |s: &Snapshot| s.room.as_ref().map(|room| room.code.clone());
    let is_new = code(&ui.s) != code(before);
    if is_new {
        (ui.invited, ui.done) = (false, None);
        let expects = std::mem::take(&mut ui.expects_friends) && ui.s.room.is_some();
        (ui.chat_open, ui.people_open) = (false, expects);
        ui.before_full = ui.before_full.map(|_| (false, expects));
    }
    let company = |s: &Snapshot| s.room.as_ref().is_some_and(|room| room.here() > 1);
    if company(&ui.s) && (is_new || !company(before)) {
        match &mut ui.before_full {
            // Not over a movie that fills the screen.
            Some(before) => *before = (true, true),
            None => (ui.chat_open, ui.people_open) = (true, true),
        }
    }
    let version = |s: &Snapshot| Some(s.room.as_ref()?.playback.as_ref()?.version);
    let (now, last) = (version(&ui.s), version(before));
    let did = |s: &Snapshot| {
        let playback = s.room.as_ref()?.playback.as_ref()?;
        Some(playback.last_action.as_ref()?.kind.clone())
    };
    // The first copy that's ready starts a new movie. Nobody pressed play.
    let by_itself =
        did(before).as_deref() == Some("source") && did(&ui.s).as_deref() == Some("play");
    if !is_new && last.is_some() && now != last && company(&ui.s) {
        ui.done = (!by_itself).then(Instant::now);
        tx.wake_after(DONE_SHOWS + Duration::from_millis(20));
    }
    let number = |s: &Snapshot| s.ended.as_ref().map(|(number, _)| *number);
    if number(&ui.s) != number(before) {
        ui.ended = Some(Instant::now());
        tx.wake_after(ENDED_SHOWS + Duration::from_millis(20));
        // Nobody pressed anything for this, and it still slides in.
        tx.animated();
    }
}

/// Keys taken before a text field sees them: Escape while writing in the chat closes it.
pub fn on_key_first(ui: &mut Ui, e: &KeyEvent, tx: &mut Tx) -> bool {
    let is_writing = ui.chat_open && !ui.at_start() && !ui.is_asking() && tx.text_focused();
    if e.key == Key::Escape && is_writing {
        ui.show_chat(false, tx);
        return true;
    }
    false
}

pub fn on_key(ui: &mut Ui, e: &KeyEvent, tx: &mut Tx) -> bool {
    let back = e.key == Key::Left && e.mods.alt;
    let opened = ui.browse.panel.is_some() || ui.download_open || ui.tracks_open;
    if back || (e.key == Key::Escape && (ui.at_start() || ui.is_asking() || opened)) {
        return ui.step_back();
    }
    if ui.at_start() || ui.is_asking() {
        return false;
    }
    let subtitles = &ui.s.subtitles.movie;
    let (shown, had) = (subtitles.choice != Choice::Off, subtitles.last.is_some());
    match &e.key {
        Key::Text(t) if t == " " || t == "k" => ui.send(Command::TogglePlay),
        Key::Text(t) if t == "j" => ui.send(Command::Jump(-JUMP_SEC)),
        Key::Text(t) if t == "l" => ui.send(Command::Jump(JUMP_SEC)),
        Key::Left => ui.send(Command::Jump(-JUMP_SEC)),
        Key::Right => ui.send(Command::Jump(JUMP_SEC)),
        Key::Up => ui.change_volume(5.0, tx),
        Key::Down => ui.change_volume(-5.0, tx),
        Key::Text(t) if t == "m" => {
            let line = if ui.s.sound.muted {
                format!("Volume {:.0}%", ui.s.sound.volume)
            } else {
                "Muted".into()
            };
            ui.send(Command::ToggleMute);
            ui.show_flash(Flash::new(line), tx);
        }
        Key::Text(t) if t == "s" => return ui.skip_part(),
        Key::Text(t) if t == "f" => ui.toggle_full_screen(tx),
        Key::Text(t) if t == "t" && ui.s.room.is_some() => ui.show_chat(true, tx),
        Key::Text(t) if t == "c" => {
            if shown || had {
                ui.send(Command::ToggleSubtitles);
            } else {
                ui.toggle_tracks();
            }
        }
        Key::Text(t) if (t == "[" || t == "]") && shown => {
            let way = if t == "]" { 1.0 } else { -1.0 };
            ui.send(Command::ShiftSubtitles(way * OFFSET_STEP_SEC));
        }
        Key::Escape => ui.fill_screen(false, tx),
        _ => return false,
    }
    ui.moved = Instant::now();
    true
}

// ---- the window ----

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let (width, height) = cx.window_size();
    cx.focus_ring(2.0, 2.0, ink::pink());
    // Things move even where Windows' "Animation effects" is off. Rune would only fade them then,
    // so a selector's highlight would jump instead of sliding.
    cx.reduced_motion(false);
    let root = el()
        .key("root")
        .w_full()
        .h_full()
        .on_pointer_move_local(|ui: &mut Ui, _: PointerEvent, _| {
            ui.moved = Instant::now();
            ui.set_controls(true);
        })
        .on_drop_files(|ui: &mut Ui, files, _| {
            for file in files {
                ui.open_path(file.clone(), None);
            }
        });
    let root = steps_back(root);
    if let Some(why) = &ui.broken {
        return root.fill(ink::page()).center().child(notice(
            "The player couldn't start",
            why,
            None,
        ));
    }

    ui.fills_screen.set(cx.is_full_screen());
    let mut screen = el()
        .key("screen")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(Color::srgb(0x000000))
        .label("Movie")
        .on_layout_tx(size_changed);
    if !ui.at_start() {
        screen = screen.on_press(|ui: &mut Ui, tx: &mut Tx| ui.press_movie(tx));
    }
    if !ui.controls {
        screen = screen.cursor(Cursor::Hidden);
    }
    if let Some(video) = ui.video.as_ref().filter(|_| ui.movie_on_screen()) {
        screen = video.show(screen);
    }
    let mut root = root.child(screen);

    if ui.at_start() {
        root = root.child(browsing(ui, cx));
        let fresh = ui.noticed.elapsed() < NOTICE_SHOWS;
        let covered = ui.settings_open || ui.downloads_open;
        if ui.settings_open {
            root = root.child(settings_page(ui, width, height));
        }
        if ui.downloads_open {
            root = root.child(downloads_page(ui, width, height));
            // Another source for one of them.
            root = root.child(sources_drawer(ui, width, height));
        }
        if let Some(line) = ui.s.notice.as_ref().filter(|_| fresh && !ui.joining) {
            root = root.child(toast(line, width));
        }
        if let Some(closed) = &ui.s.closed {
            root = root.child(closed_sheet(ui, closed, width, height));
        } else if ui.ended.is_some_and(|at| at.elapsed() < ENDED_SHOWS) && !covered {
            root = root.children(ended_card(ui, width));
        } else if !covered && !ui.joining {
            root = root.children(update_card(ui, width));
        }
    }
    if let Some(finding) = &ui.s.finding {
        let cancel = |ui: &mut Ui| ui.send(Command::CancelTorrent);
        let card = finding_card(ui, finding, height);
        let whole = (width, height);
        return root.child(over("finding".into(), whole, false, true, cancel, card));
    }
    let question = ui.question.as_ref().map(|question| {
        let close = |ui: &mut Ui| ui.question = None;
        let card = question_card(ui, question);
        over("asking".into(), (width, height), true, true, close, card)
    });
    if ui.at_start() {
        return root.children(question);
    }
    let flashes = |(_, at): &&(Flash, Instant)| at.elapsed() < FLASH_SHOWS;
    if ui.flash.as_ref().filter(flashes).is_some() {
        root = root.children(flash_line(ui, width));
    } else {
        let lately = ui.done.is_some_and(|at| at.elapsed() < DONE_SHOWS);
        root = root.children(done_by(ui, lately, free_width(ui, width)));
    }
    if let Some(message) = middle(ui) {
        root = root.child(
            el().key("middle")
                .absolute(0.0, 0.0)
                .size(free_width(ui, width), height)
                .px(16.0)
                .center()
                .child(message),
        );
    }
    if ui.browse.panel.is_none() {
        // The episodes open in the same place.
        if let Some(room) = &ui.s.room {
            root = root.child(side(ui, room, width, height));
        }
    }
    let opened = ui.tracks_open || ui.download_open;
    root = root.children(skips_view::corner(ui, width));
    if ui.controls {
        root = root
            .child(top_bar(ui, width))
            .child(bottom_bar(ui, width, height));
        // While lines are pressed, the movie can still be paused.
        let lists_lines = ui.tracks_open && ui.lines.is_some();
        let closes = opened && !lists_lines;
        root = root.children(closes.then(|| beside("beside-menu", Ui::close_menus)));
        if let Some(lines) = ui.lines.as_ref().filter(|_| ui.tracks_open) {
            root = root.child(lines_menu(ui, lines, height));
        } else if ui.tracks_open {
            root = root.child(track_menu(ui, height));
        } else if ui.download_open {
            root = root.children(copy_card(ui));
        }
    }
    if let Some(panel) = &ui.browse.panel {
        root = root.child(episodes_panel(panel, width, height));
    }
    root = root.child(sources_drawer(ui, width, height));
    if ui.host_tools {
        root = root.child(host_sheet(ui, width, height));
    }
    if ui.torn.is_some() {
        // The page is still there, torn. The whole one would fade away over it.
        root = root.child_exit_motion(Anim::INSTANT);
    }
    root.children(ui.torn.map(|_| torn_page(ui, cx)))
        .children(question)
}

/// A problem, shown for a moment over the browsing screens.
fn toast(line: &str, width: f32) -> El {
    el().key("toast")
        .pin(Some(0.0), None, Some(0.0), Some(28.0))
        .px(22.0)
        .center()
        .child(
            text(line.to_string())
                .key("toast-line")
                .font(style(14.0, 500.0))
                .color(ink::text())
                .max_w((width - 44.0).min(560.0))
                .px(18.0)
                .py(10.0)
                .radius(12.0)
                .fill(ink::raised())
                .dir_by_paragraph()
                .wrap(),
        )
}

fn size_changed(ui: &mut Ui, rect: [f32; 4], tx: &mut Tx) {
    ui.follow_window(tx);
    if ui.height != rect[3] {
        ui.height = rect[3];
        ui.lift_subtitles();
    }
    let scale = tx.scale();
    let size = (
        (rect[2] * scale).round().max(1.0) as u32,
        (rect[3] * scale).round().max(1.0) as u32,
    );
    if size != ui.size
        && let (Some(video), Some(mpv)) = (&ui.video, &ui.mpv)
    {
        ui.size = size;
        video.resize(mpv, size.0, size.1);
    }
}

/// Opening a torrent: waiting for its file list, then picking a movie from it.
fn finding_card(ui: &Ui, finding: &Finding, height: f32) -> El {
    let title = |label: &str| loud(label, 34.0);
    let name = text(finding.name.clone())
        .key("torrent-name")
        .font(style(14.0, 400.0))
        .color(ink::muted())
        .dir_by_paragraph()
        .truncate();
    let cancel = pill("Cancel", false, |ui: &mut Ui| {
        ui.send(Command::CancelTorrent)
    });
    let card = col()
        .key("torrent")
        .w(560.0)
        .padding(28.0)
        .gap(18.0)
        .radius(12.0)
        .fill(ink::page())
        .transition(rises(48.0));
    let Some(videos) = &finding.videos else {
        return card
            .child(
                col()
                    .gap(4.0)
                    .child(title(looking(finding.since)))
                    .child(name)
                    .child(
                        text("Someone sharing it has to send its list of files first.")
                            .font(style(14.0, 400.0))
                            .color(ink::muted())
                            .wrap(),
                    ),
            )
            .child(row().child(cancel));
    };
    let picked = ui
        .picked
        .filter(|index| videos.iter().any(|video| video.index == *index))
        .or_else(|| {
            // The first episode, or the movie rather than its extras.
            let largest = videos.iter().map(|video| video.size).max()?;
            let first = videos.iter().find(|video| video.size >= largest / 2)?;
            Some(first.index)
        });
    let choice = |video: &TorrentFile| {
        let index = video.index;
        let on = picked == Some(index);
        let (strong, soft) = if on {
            (ink::page(), ink::deep())
        } else {
            (ink::text(), ink::muted())
        };
        let line = row()
            .key(format!("video-{index}"))
            .role("radio")
            .h(44.0)
            .px(16.0)
            .gap(12.0)
            .center_y()
            .radius(ROUND)
            .fill(ink::waiting());
        slot(line, on.then(|| chosen("video", ROUND, ink::pink())))
            .child(
                text(video.name.clone())
                    .font(style(14.5, if on { 700.0 } else { 500.0 }))
                    .color(strong)
                    .dir_by_paragraph()
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(text(size(video.size)).font(style(13.0, 400.0)).color(soft))
            .on_press(move |ui: &mut Ui| ui.picked = Some(index))
    };
    let rights = check_box(
        "I have the rights to share and watch this",
        ui.rights,
        |ui: &mut Ui| ui.rights = !ui.rights,
    );
    let ready = ui.rights;
    let play = pill("Play", true, move |ui: &mut Ui| {
        if let Some(index) = picked.filter(|_| ui.rights) {
            (ui.picked, ui.rights) = (None, false);
            let mut playing = ui.own_room();
            playing.own_copy = ui.own_copy.take();
            ui.send(Command::PlayTorrent(index, playing));
        }
    })
    .opacity(if ready { 1.0 } else { 0.5 });
    card.child(
        col()
            .gap(4.0)
            .child(title(if videos.len() == 1 {
                "Play this torrent"
            } else {
                "Pick what to play"
            }))
            .child(name),
    )
    .child(
        col()
            .key("videos")
            .gap(4.0)
            .children(videos.iter().map(choice))
            .scroll(ScrollSpec::default())
            .max_h((height - 300.0).clamp(80.0, 360.0))
            .min_h(0.0),
    )
    .child(
        text(match &ui.own_copy {
            Some(path) => format!(
                "You'll watch {}. Friends download the torrent.",
                path.file_name().unwrap_or_default().to_string_lossy()
            ),
            None => "It downloads while you watch, and stops when you leave.".into(),
        })
        .key("which-copy")
        .font(style(13.0, 400.0))
        .color(ink::muted())
        .wrap(),
    )
    .child(row().child(match &ui.own_copy {
        Some(_) => pill("Download it instead", false, |ui: &mut Ui| {
            ui.own_copy = None;
        }),
        None => pill(
            "Already on your PC? Pick a file",
            false,
            |ui: &mut Ui, tx: &mut Tx| ui.pick_copy_for_torrent(tx),
        ),
    }))
    .child(rights)
    .child(row().gap(8.0).child(play).child(cancel))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_links_code_on_the_ticket_is_as_good_as_the_link() {
        let mut link = TicketLink {
            link: "backrow://r/ABC234#t=token".into(),
            code: Some("48217390".into()),
            has_no_code: false,
        };
        assert_eq!(link.way_in("4821 7390"), link.link);
        assert_eq!(link.way_in(" 1111 2222"), "1111 2222");
        // The code hasn't come yet, or there is none.
        link.code = None;
        assert_eq!(link.way_in(" "), link.link);
        assert_eq!(link.way_in("nonsense"), "nonsense");
    }
}
