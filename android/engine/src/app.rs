//! Ties browsing, the player and the room together, as the Windows app's `ui.rs` does, on a thread
//! of its own. The screens send it what the person does and hear back what to show, each as JSON
//! and under the name of its area: see `view`.

use crate::addons::Addons;
use crate::browse::Browse;
use crate::catalog::Category;
use crate::downloads::{Item, find};
use crate::engine::{Command, Engine, Playing, Snapshot};
use crate::library::{Download, Library, Settings};
use crate::mpv::Mpv;
use crate::parties::{self, Party};
use crate::player;
use crate::playing::{PlayingTitle, Watch};
use crate::protocol::{self, Source, TitleRef};
use crate::shell::Waker;
use crate::skips::{Around, Skips};
use crate::view;
use crate::watching::{Offer, Watched};
use crate::{folders, own_files, room, server, web};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Movies whose time is up are deleted at the start, and again this often.
const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);
/// How far the movie got is saved this often, and when it's left.
const NOTE_EVERY: Duration = Duration::from_secs(15);

/// What the app is started with.
pub struct Start {
    /// Settings, and what can be downloaded again.
    pub data: PathBuf,
    /// Where torrents download to.
    pub movies: PathBuf,
    /// Another room server, for testing.
    pub server: Option<String>,
    /// How Android opens the files a person picks.
    pub picked: Option<Box<dyn own_files::Picked>>,
    /// What mpv needs to show its picture here.
    pub player: Vec<(String, String)>,
}

enum Input {
    /// The person did something in an area.
    Do(String, String),
    News,
    /// A download couldn't be deleted, or could.
    Deleted(Result<(), String>),
    /// The code that stands for an invite link, if the room server had one.
    Code(String, Option<String>),
}

/// Hears what an area shows now.
type Tell = Box<dyn Fn(&str, &str) + Send>;

/// The running app, as the screens reach it.
pub struct App {
    input: Mutex<Sender<Input>>,
    said: Arc<Mutex<HashMap<String, String>>>,
    addons: Arc<Addons>,
    mpv: Mpv,
}

impl App {
    /// `tell` hears each area's JSON whenever it changed, on a thread of the app's.
    pub fn start(start: Start, tell: impl Fn(&str, &str) + Send + 'static) -> Result<App, String> {
        folders::set(start.data, start.movies);
        if let Some(picked) = start.picked {
            own_files::set(picked);
        }
        match start.server {
            // SAFETY: nothing else in the app has started yet.
            Some(server) => unsafe { std::env::set_var("BACKROW_SERVER", server) },
            None => server::look_up(&folders::data(), web::fetcher()),
        }
        let mut options: Vec<(String, String)> = player::OPTIONS
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()))
            .collect();
        options.extend(start.player);
        let mpv = Mpv::new(&options)?;
        let (input, inputs) = channel();
        let news = input.clone();
        let waker: Waker = Arc::new(move || {
            news.send(Input::News).ok();
        });
        let mut browse = Browse::new();
        let addons = browse.addons();
        browse.start(waker.clone());
        let mut skips = Skips::new(&folders::data(), web::fetcher());
        skips.start(waker.clone());
        let library = Arc::new(Library::open(&folders::data(), folders::movies()));
        let sweeps = library.clone();
        std::thread::spawn(move || {
            loop {
                sweeps.sweep();
                std::thread::sleep(SWEEP_EVERY);
            }
        });
        let engine = Engine::start(mpv.clone(), library.clone(), addons.clone(), waker);
        let said = Arc::new(Mutex::new(HashMap::new()));
        let glue = Glue {
            engine,
            s: Snapshot::default(),
            browse,
            skips,
            holds_next: false,
            library,
            library_seen: 0,
            input: input.clone(),
            question: None,
            settings_problem: None,
            invited: None,
            ended: None,
            file_title: None,
            tries: 0,
            opening_download: None,
            watched: None,
            noted: Instant::now(),
            connection: Connection::default(),
        };
        let told = Said {
            said: Arc::clone(&said),
            tell: Box::new(tell),
        };
        std::thread::Builder::new()
            .name("backrow-app".into())
            .spawn(move || glue.run(&inputs, &told))
            .map_err(|e| e.to_string())?;
        Ok(App {
            input: Mutex::new(input),
            said,
            addons,
            mpv,
        })
    }

    /// The person did something: what `view` takes for this area.
    pub fn send(&self, area: &str, command: &str) {
        let input = self.input.lock().unwrap();
        input.send(Input::Do(area.into(), command.into())).ok();
    }

    /// What every area shows now, by name.
    pub fn all(&self) -> Vec<(String, String)> {
        let said = self.said.lock().unwrap();
        said.iter().map(|(a, b)| (a.clone(), b.clone())).collect()
    }

    /// A poster or another picture of an addon's. Waits for it.
    pub fn picture(&self, address: &str) -> Option<Vec<u8>> {
        self.addons.image(address).ok()
    }

    /// Sets one of mpv's properties, before returning.
    pub fn set(&self, name: &str, value: &str) {
        if let Err(e) = self.mpv.set(name, value) {
            eprintln!("mpv: {name}={value}: {e}");
        }
    }
}

/// What the screens were told last, so that they only hear of what changed.
pub(crate) struct Said {
    said: Arc<Mutex<HashMap<String, String>>>,
    tell: Tell,
}

impl Said {
    pub fn say(&self, area: &str, shows: &impl serde::Serialize) {
        let json = serde_json::to_string(shows).expect("what's shown is plain data");
        let mut said = self.said.lock().unwrap();
        if said.get(area) != Some(&json) {
            said.insert(area.into(), json.clone());
            drop(said);
            (self.tell)(area, &json);
        }
    }
}

/// Something to be sure about first.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Question {
    /// Whether they have the rights to an earlier party's movie, to start it again.
    StartAgain { code: String, title: String },
}

/// An invite link, which waits for an answer or for the person's name.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub(crate) struct Invited {
    pub link: String,
    /// It would leave the friends who are here, so the person is asked first. Without that, it
    /// goes on the ticket, for someone new to say what friends call them.
    pub asks: bool,
    /// What the ticket shows for it: the 8 digits that stand for the same party.
    pub code: Option<String>,
    /// There's no code to be had for it, but the link still works.
    pub has_no_code: bool,
}

/// What the phone is on, and what that means for a download.
#[derive(Default)]
pub(crate) struct Connection {
    /// Its internet is paid by how much is used, as a SIM card's often is.
    metered: bool,
    /// The app isn't on screen.
    hidden: bool,
    /// The movie the person allowed to download even so.
    allowed: Option<String>,
    /// And that everything they asked to download may, until there's Wi-Fi again.
    allows_all: bool,
    /// The download was paused for one of these, not by the person.
    held: bool,
    /// Whether what they asked to download may use the connection, as the player was told last.
    /// None until it's known what the phone is on.
    told: Option<bool>,
}

pub(crate) struct Glue {
    engine: Engine,
    pub s: Snapshot,
    pub browse: Browse,
    /// The parts of what's playing to skip, and when the next episode comes.
    pub skips: Skips,
    /// The person has a menu open over the movie, and the next episode waits for that.
    pub holds_next: bool,
    pub library: Arc<Library>,
    library_seen: u64,
    input: Sender<Input>,
    pub question: Option<Question>,
    pub settings_problem: Option<String>,
    /// An invite link that was opened outside the app, until it's used.
    pub invited: Option<Invited>,
    /// A download that waits for an answer, as long as nobody has given one.
    pub ended: Option<Download>,
    /// The title a file of the person's own is being opened for.
    file_title: Option<PlayingTitle>,
    /// Counts the tries to play a title.
    tries: u32,
    /// The download that's about to play, with the number of the try.
    opening_download: Option<(u32, Item)>,
    /// How far the open movie got, as last seen, and when that was last saved.
    watched: Option<Watched>,
    noted: Instant,
    connection: Connection,
}

impl Glue {
    fn run(mut self, inputs: &Receiver<Input>, told: &Said) {
        view::say_playing(&self, told);
        view::say_browsing(&self, told);
        loop {
            // Search waits until typing rests, and the next episode counts down. Otherwise nothing
            // changes by itself.
            let rests = self.browse.search_when_rested();
            let rests = rests.map(|wait| wait + Duration::from_millis(5));
            let first = match rests.into_iter().chain(self.skips.next_look()).min() {
                Some(wait) => inputs.recv_timeout(wait),
                None => inputs.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            let first = match first {
                Ok(first) => Some(first),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            };
            // Until something says otherwise, only the player has news.
            let mut browsed = first.is_none();
            // Together, news that came at once is told once.
            for input in first.into_iter().chain(inputs.try_iter()) {
                match input {
                    Input::Do(area, command) => {
                        browsed = true;
                        if let Err(e) = view::take(&mut self, &area, &command) {
                            eprintln!("The screen sent {area} {command}: {e}");
                        }
                    }
                    Input::Deleted(done) => {
                        browsed = true;
                        self.settings_problem = done.err();
                    }
                    Input::Code(link, code) => {
                        browsed = true;
                        if let Some(invited) = self.invited.as_mut().filter(|i| i.link == link) {
                            (invited.has_no_code, invited.code) = (code.is_none(), code);
                        }
                    }
                    Input::News => {}
                }
            }
            browsed |= self.take_in();
            view::say_playing(&self, told);
            if browsed {
                view::say_browsing(&self, told);
            }
        }
    }

    /// Takes in what the addons and the player have to say. Whether it changes more than what's
    /// playing.
    fn take_in(&mut self) -> bool {
        let mut browsed = self.browse.take_in();
        self.play_found();
        let now = self.engine.snapshot();
        if now.number != self.s.number {
            let before = std::mem::replace(&mut self.s, now);
            let ended = |s: &Snapshot| s.ended.as_ref().map(|(number, _)| *number);
            let answered = |s: &Snapshot| s.answer.as_ref().map(|(number, a)| (*number, a.is_ok()));
            browsed |= self.s.source != before.source
                || self.s.opening_room != before.opening_room
                || self.s.room.is_some() != before.room.is_some()
                || ended(&self.s) != ended(&before)
                || answered(&self.s) != answered(&before)
                || self.s.downloads.len() != before.downloads.len();
            self.follow_player(&before);
            let me = |s: &Snapshot| s.room.as_ref().and_then(|room| room.me()?.ready);
            if self.s.playing != before.playing || me(&self.s) != me(&before) {
                self.mind_hidden();
            }
            self.follow_watching();
        }
        browsed |= self.follow_skips();
        self.mind_connection();
        let changes = self.library.changes();
        if std::mem::replace(&mut self.library_seen, changes) != changes {
            browsed = true;
            // It may have been answered elsewhere.
            let hash = self.ended.as_ref().map(|ended| ended.info_hash.clone());
            self.ended = hash
                .and_then(|hash| self.library.download(&hash))
                .filter(|download| download.state == crate::library::State::Pending);
        }
        browsed
    }

    pub fn send(&self, command: Command) {
        self.engine.send(command);
    }

    /// The person's name for friends.
    pub fn name(&self) -> String {
        self.browse.remembered.name.clone()
    }

    /// Once there's a name it can be changed, but not taken away.
    pub fn set_name(&mut self, name: &str) {
        let name = name.trim();
        if !name.is_empty() && self.browse.remembered.name != name {
            self.browse.remembered.name = name.into();
            self.browse.remember();
        }
    }

    // ---- moving between browsing and the movie ----

    fn follow_player(&mut self, before: &Snapshot) {
        let trying = self.browse.sources.as_ref().and_then(|s| s.trying);
        if let Some((number, answer)) = self.s.answer.clone()
            && trying == Some(number)
        {
            match (answer, &mut self.browse.sources) {
                (Err(problem), Some(sources)) => {
                    (sources.trying, sources.problem) = (None, Some(problem));
                }
                (Ok(source), _) => self.browse.plays(&source),
                (Err(_), None) => {}
            }
        }
        if let Some((number, answer)) = self.s.answer.clone()
            && let Some((_, item)) = self.opening_download.take_if(|(own, _)| *own == number)
        {
            match answer {
                Ok(source) => self.browse.plays_from(&source, item.watch, item.picked),
                Err(problem) => {
                    // Another source may work.
                    self.browse.find_sources(item.watch, None, None);
                    if let Some(sources) = &mut self.browse.sources {
                        sources.problem = Some(problem);
                    }
                }
            }
        }
        // A file of their own for a title: the player can offer the title's other sources.
        if self.s.source != before.source
            && let Some(source @ Source::File { .. }) = &self.s.source
            && let Some(title) = self.file_title.take()
        {
            self.browse.remembered.titles.add(source, title);
            self.browse.remember();
        }
        self.look_beside();
        let number = |s: &Snapshot| s.ended.as_ref().map(|(number, _)| *number);
        if number(&self.s) != number(before) {
            self.ended = self.s.ended.clone().map(|(_, download)| download);
        }
        if self.at_start() && (before.room.is_some() || before.title.is_some()) {
            (self.browse.panel, self.question) = (None, None);
            self.close_sources();
        }
    }

    /// Browsing: nothing is open and there's no room.
    pub fn at_start(&self) -> bool {
        self.s.room.is_none() && self.s.title.is_none()
    }

    /// Back to browsing.
    pub fn leave(&mut self) {
        if self.s.room.is_some() {
            self.send(Command::LeaveRoom);
        } else {
            self.send(Command::Close);
        }
    }

    /// A download of the open movie waits while the phone's internet costs by the megabyte, until
    /// the person says it's fine, and while the app isn't on screen. What they asked to download
    /// only minds the first.
    fn mind_connection(&mut self) {
        let allows = self
            .connection
            .told
            .map(|_| !self.are_downloads_waiting_for_wifi());
        if allows != self.connection.told {
            self.connection.told = allows;
            self.send(Command::AllowDownloads(allows == Some(true)));
        }
        let Some(download) = self.s.download else {
            self.connection.held = false;
            return;
        };
        let hidden = self.connection.hidden && !self.is_playing_a_download();
        let holds = self.is_waiting_for_wifi() || hidden;
        if holds && !download.paused {
            self.connection.held = true;
            self.send(Command::HoldDownload(true));
        } else if !holds && std::mem::take(&mut self.connection.held) && download.paused {
            self.send(Command::HoldDownload(false));
        }
    }

    /// The open movie would download over a connection that costs by the megabyte, and the person
    /// hasn't said that's fine.
    pub fn is_waiting_for_wifi(&self) -> bool {
        let playing = self.s.source.as_ref();
        let whole = self.s.download.is_some_and(|download| download.part >= 1.0);
        self.connection.metered
            && !(self.connection.allows_all && self.is_playing_a_download())
            && self.s.download.is_some()
            && !whole
            && self.connection.allowed != playing.map(Source::key)
    }

    /// The movie that's open is one the person asked to download, so it goes on by itself too.
    fn is_playing_a_download(&self) -> bool {
        self.s.source.as_ref().is_some_and(|playing| {
            let mut all = self.s.downloads.iter();
            all.any(|shown| {
                shown
                    .item
                    .source
                    .as_ref()
                    .is_some_and(|own| own.same(playing))
            })
        })
    }

    pub fn allow_download(&mut self) {
        self.connection.allowed = self.s.source.as_ref().map(Source::key);
        self.send(Command::PauseDownload(false));
    }

    pub fn set_metered(&mut self, metered: bool) {
        self.connection.metered = metered;
        self.connection.allows_all &= metered;
        self.connection.told.get_or_insert(false);
    }

    /// What the person asked to download waits for a connection that doesn't cost by the megabyte.
    pub fn are_downloads_waiting_for_wifi(&self) -> bool {
        self.connection.metered && !self.connection.allows_all
    }

    /// Until there's Wi-Fi again, all of it may use the connection there is.
    pub fn allow_downloads(&mut self) {
        self.connection.allows_all = true;
    }

    /// Nobody watches without the others, so the movie stops for all while the app is hidden.
    pub fn set_hidden(&mut self, hidden: bool) {
        self.connection.hidden = hidden;
        if hidden {
            self.note_watching();
            self.mind_hidden();
        } else {
            self.send(Command::CheckRoom);
        }
    }

    /// Plays or pauses it, if it doesn't already.
    pub fn play(&mut self, on: bool) {
        if !on {
            self.send(Command::Pause);
        } else if !self.s.playing {
            self.send(Command::TogglePlay);
        }
    }

    /// The movie may also begin by itself while the app is hidden: a friend it waited for is back,
    /// or was the last to press play.
    fn mind_hidden(&self) {
        let me = self.s.room.as_ref().and_then(|room| room.me());
        let is_ready = me.is_some_and(|me| me.ready == Some(true));
        if self.connection.hidden && (self.s.playing || is_ready) {
            self.send(Command::Pause);
        }
    }

    /// The phone has another network than before, or one again.
    pub fn check_room(&self) {
        self.send(Command::CheckRoom);
    }

    // ---- the title that's playing, and its other episodes and sources ----

    /// What's playing, when this phone chose it from a title's page and may choose something else.
    pub fn playing_title(&self) -> Option<&PlayingTitle> {
        if self.s.room.as_ref().is_some_and(|room| !room.is_host) {
            return None;
        }
        self.browse.remembered.titles.of(self.s.source.as_ref()?)
    }

    pub fn open_episodes(&mut self) {
        if let Some(title) = self.playing_title().cloned() {
            self.browse.open_panel(&title);
        }
    }

    /// Looks for sources of another episode of the show, one like the last chosen to begin with.
    pub fn change_to(&mut self, watch: Watch) {
        let like = self.playing_title().and_then(|title| title.from.clone());
        self.browse.find_sources(watch, like, None);
    }

    /// Goes to the episode before or after this one, for everyone, from a source like this one's.
    /// The person chooses when there's none, or when they haven't confirmed the rights to the show.
    pub fn play_beside(&mut self, after: bool) {
        let beside = self.browse.beside.as_ref();
        let watch = beside.and_then(|beside| {
            if after {
                beside.after.clone()
            } else {
                beside.before.clone()
            }
        });
        if let Some(watch) = watch {
            self.browse.panel = None;
            if !self.play_download(&watch) {
                self.change_to(watch);
                self.browse.play_at_once();
            }
        }
    }

    /// Goes along with the movie, and on to the next episode when it's time. Whether it did.
    fn follow_skips(&mut self) -> bool {
        let beside = self.browse.beside.as_ref();
        let settings = self.library.settings();
        let around = Around {
            skips: settings.skip_buttons,
            has_next: beside.is_some_and(|beside| beside.after.is_some()),
            by_itself: settings.next_by_itself,
            busy: self.holds_next
                || self.browse.panel.is_some()
                || self.browse.sources.is_some()
                || self.question.is_some()
                || self.s.finding.is_some(),
        };
        let goes_on = self.skips.follow(&self.s, around, Instant::now());
        if goes_on {
            self.play_next();
        }
        goes_on
    }

    pub fn play_next(&mut self) {
        self.skips.settle();
        self.play_beside(true);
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
            self.browse.panel = None;
            self.browse.find_sources(watch, None, self.s.source.clone());
        }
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
        self.browse.sources = None;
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
        self.send(Command::PlayTitle {
            number,
            from,
            playing: self.playing(&watch, carries_on),
        });
    }

    /// A title to play, in a room of its own.
    fn playing(&self, watch: &Watch, carries_on: bool) -> Playing {
        Playing {
            party: Some(self.name()),
            title: Some(watch.title.clone()),
            about: Some(TitleRef {
                kind: watch.kind.clone(),
                id: watch.id.clone(),
            }),
            carries_on,
            own_copy: None,
        }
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

    /// Whether this one is about to play.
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

    /// Looks for a source to download this from.
    pub fn choose_download(&mut self, watch: Watch) {
        let known = find(&self.s.downloads, &watch);
        let poster = known.and_then(|shown| shown.item.poster.clone());
        self.browse.find_to_download(watch, poster);
    }

    // ---- files and links ----

    /// A movie that's opened while browsing gets a room of its own.
    fn own_room(&self) -> Playing {
        Playing {
            party: Some(self.name()),
            ..Playing::default()
        }
    }

    /// Opens a file of the person's own, for the title whose page is open if they say so.
    pub fn open_file(&mut self, path: PathBuf, for_title: bool) {
        let title = self.browse.own_title().filter(|_| for_title);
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

    /// Opens what was pasted: a torrent's magnet link, or a link to a video.
    pub fn find_address(&mut self, address: &str) {
        let address = address.trim();
        if !address.is_empty() {
            self.send(Command::Find(address.into(), self.own_room()));
        }
    }

    pub fn play_torrent(&mut self, index: usize) {
        self.send(Command::PlayTorrent(index, self.own_room()));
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
                (Some(party), _) if party.needs_rights() => {
                    self.question = Some(Question::StartAgain {
                        code: party.code.clone(),
                        title: watched.name(),
                    });
                }
                (Some(party), _) => self.start_again(party.code.clone()),
                (None, Some(watch)) => self.browse.find_sources(watch, None, None),
                (None, None) => {}
            }
            return;
        }
        let code = open.map(|party| party.code.clone());
        self.send(Command::CarryOn {
            name: self.name(),
            source: watched.source,
            position: watched.position_sec,
            code,
        });
    }

    fn start_again(&self, code: String) {
        self.send(Command::StartAgain {
            name: self.name(),
            code,
        });
    }

    pub fn answer(&mut self, yes: bool) {
        match self.question.take() {
            Some(Question::StartAgain { code, .. }) if yes => self.start_again(code),
            _ => {}
        }
    }

    // ---- browsing ----

    pub fn show(&mut self, category: Category) {
        self.browse.open = None;
        self.browse.show(category);
    }

    pub fn search(&mut self, words: &str) {
        self.browse.search.replace_text(words);
        self.browse.typed();
    }

    // ---- downloads and settings ----

    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        self.settings_problem = self.library.change_settings(change).err();
        self.send(Command::ApplyLimits);
    }

    pub fn set_folder(&mut self, folder: Option<PathBuf>) {
        let set = folder
            .ok_or_else(|| "Pick a folder on this phone or on the card in it.".into())
            .and_then(|folder| self.library.set_folder(folder));
        self.settings_problem = set.err();
    }

    /// Keeps an invite link for the ticket, and asks which code it has.
    pub fn put_on_ticket(&mut self, link: String) {
        let Ok(protocol::Invited::Link(invite)) = protocol::Invited::parse(&link) else {
            return;
        };
        self.invited = Some(Invited {
            link: link.clone(),
            asks: false,
            code: None,
            has_no_code: false,
        });
        let input = self.input.clone();
        std::thread::spawn(move || {
            let code = room::invite_code(&server::address(), &invite);
            input.send(Input::Code(link, code)).ok();
        });
    }

    pub fn keep_download(&mut self, info_hash: &str) {
        self.settings_problem = self.library.keep(info_hash).err();
    }

    /// Deletes a download's files, which can take a moment.
    pub fn delete_download(&mut self, info_hash: &str) {
        let (library, info_hash) = (self.library.clone(), info_hash.to_string());
        let input = self.input.clone();
        self.settings_problem = None;
        std::thread::spawn(move || {
            let done = library.delete(&info_hash);
            input.send(Input::Deleted(done)).ok();
        });
    }
}
