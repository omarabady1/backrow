//! Subtitles for the movie that's open: which ones this person chose, getting them, showing them
//! in mpv, and keeping up with the host's.

use super::{Input, Track, Worker};
use crate::addons::at_once;
use crate::align::{Alignment, HeardLine};
use crate::copies::Timing;
use crate::mpv::ByteStream;
use crate::others::Other;
use crate::own_files;
use crate::protocol::{
    ClientMessage, HostPick, HostShift, MAX_SUBTITLE_CHARS, SharedSubtitle, Source, SubtitlePick,
};
use crate::show_picks::{ForShow, LikeSubtitles, LikeTrack};
use crate::subtitle_search::{
    Fingerprint, Found, Listed, Results, SubtitleSearch, fingerprint, id_of, in_turn,
};
use crate::subtitles::{
    self, Background, Choice, ForMovie, Language, Look, MAX_OFFSET_SEC, Position, Pressed,
    Remembered, Size, Timed, offset_name, tidy_offset,
};
use crate::timekeeper::{Chosen, Loaded, Movie, Outcome, Parts, Timekeeper};
use crate::watching::show_of;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

/// How long the room gets to send subtitles before this PC downloads them itself.
const ROOM_ANSWERS: Duration = Duration::from_secs(10);
/// Fingerprinting a movie that's still arriving may wait for its last part. The search does
/// without it after this long.
const FINGERPRINT_TAKES: Duration = Duration::from_secs(15);
/// The room waits this long for subtitles to be timed before it gets them as they are.
const TIMING_TAKES: Duration = Duration::from_secs(6);
/// Files next to a movie to read at most.
const MOST_BESIDE: usize = 8;
/// So many other subtitles are downloaded together to time the chosen ones through them, and so
/// many in all. Each is as big as a small picture.
const OTHERS_AT_ONCE: usize = 8;
const MOST_OTHERS: usize = 24;
/// People press a line this long after they hear it begin.
const REACTION_SEC: f64 = 0.3;

/// The subtitles, as the menu shows them.
#[derive(Clone, Debug, Default)]
pub struct SubtitleView {
    pub movie: ForMovie,
    pub look: Look,
    pub showing: Showing,
    pub search: Search,
    /// Files that someone in the room has for this movie.
    pub shared: Vec<SharedSubtitle>,
    /// Files next to the movie on this PC, and ones the person added.
    pub here: Vec<Choice>,
    /// Why the file the person added can't be used.
    pub not_added: Option<String>,
    /// Whether BackRow times subtitles to the movie, and how that went for these.
    pub times: bool,
    pub timed: TimedState,
    /// What the room got of this PC's timed subtitles, which are on the list as they came.
    pub given: Vec<String>,
    /// What can be pressed as it's heard, while the list of that is open.
    pub lines: Arc<Vec<Line>>,
}

/// Something said in the chosen subtitles.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// When it starts in the subtitles, as they came. This tells it from the others.
    pub own: f64,
    /// When it comes up in the movie, before the person's own timing.
    pub at: f64,
    pub text: String,
}

/// How timing the chosen ones to the movie is going.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TimedState {
    /// Nothing to time: they're the movie's own, or the host's.
    #[default]
    No,
    Working,
    /// More of the movie has to arrive first.
    Waiting,
    Timed,
    /// They were right already.
    Fits,
    NotFound,
    /// The movie doesn't tell more than the line the person pressed.
    Pressed,
}

/// How showing the chosen ones is going.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Showing {
    #[default]
    Off,
    Loading,
    Ready,
    Failed(String),
}

#[derive(Clone, Debug, Default)]
pub enum Search {
    #[default]
    Idle,
    Searching,
    Done(Vec<Found>),
    Failed(String),
}

/// A line that shows for a moment: whose name it starts with, if anyone's, and the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flash {
    pub name: String,
    pub rest: String,
}

impl Flash {
    pub fn new(line: impl Into<String>) -> Flash {
        Flash {
            name: String::new(),
            rest: line.into(),
        }
    }
}

pub struct Captions {
    pub search: Arc<SubtitleSearch>,
    remembered: Remembered,
    /// The movie `view.subtitles` is about, by its source's key.
    movie: Option<String>,
    /// Nothing was ever chosen for it, so BackRow picks.
    automatic: bool,
    /// Ones like these are being looked for online, to show the best of them.
    wanted: Option<LikeSubtitles>,
    /// Goes up with every choice, so what an earlier one downloaded is told apart.
    choices: u32,
    /// The same for movies and searches.
    searches: u32,
    /// mpv's number of the track made from a file here.
    track: Option<String>,
    /// The chosen ones as they came.
    original: Option<String>,
    /// The text that's showing and its id, to share.
    text: Option<(String, String)>,
    /// Times subtitles to the open movie. Made when the first ones need it.
    timekeeper: Option<Timekeeper>,
    /// Every file there is for the movie, in the order to time the chosen ones through them.
    others: Vec<Listed>,
    /// How many of those the timekeeper has.
    others_given: usize,
    /// The timekeeper waits for some of those, once they're found.
    others_wanted: bool,
    /// Those that couldn't be timed, so BackRow changed to others. Chosen again, they stay.
    unfit: Vec<String>,
    /// These are the others, which the person was just told.
    changed: bool,
    /// The list of lines to press is open.
    lists_lines: bool,
    /// A line was pressed, and what it leads to isn't known yet.
    pressed: bool,
    /// When the last choice was made.
    chosen: Instant,
    /// The room hasn't heard the host's choice yet.
    untold: bool,
    /// They're the host's pick, which has the host's timing.
    is_hosts: bool,
    /// The room was asked for these, then.
    asked: Option<(String, Instant)>,
    /// What this PC gave the room for this movie already.
    given: Option<String>,
    host_pick: Option<HostPick>,
    host_shift: Option<HostShift>,
    /// The last of each that was followed.
    followed_pick: Option<u64>,
    followed_shift: Option<u64>,
    /// A friend chose their own over the host's in this language, and keeps them in the next
    /// episodes.
    declined: Option<String>,
    /// How far up the controls push lines, as a part of the picture's height.
    lift: f64,
}

impl Captions {
    pub fn new(search: Arc<SubtitleSearch>) -> Captions {
        Captions {
            search,
            remembered: Remembered::open(),
            movie: None,
            automatic: false,
            wanted: None,
            choices: 0,
            searches: 0,
            track: None,
            original: None,
            text: None,
            timekeeper: None,
            others: Vec::new(),
            others_given: 0,
            others_wanted: false,
            unfit: Vec::new(),
            changed: false,
            lists_lines: false,
            pressed: false,
            chosen: Instant::now(),
            untold: false,
            is_hosts: false,
            asked: None,
            given: None,
            host_pick: None,
            host_shift: None,
            followed_pick: None,
            followed_shift: None,
            declined: None,
            lift: 0.0,
        }
    }

    pub fn look(&self) -> Look {
        self.remembered.look
    }

    /// What the room says on joining, to follow once its movie is known.
    pub fn host_has(&mut self, pick: Option<HostPick>, shift: Option<HostShift>) {
        (self.host_pick, self.host_shift) = (pick, shift);
    }
}

/// What to call a choice.
pub fn choice_name(choice: &Choice, tracks: &[Track]) -> String {
    match choice {
        Choice::Off => "Off".into(),
        Choice::Online { release, .. } => release.clone(),
        Choice::File { stream } => {
            let track = tracks.iter().find(|track| track.is_stream(*stream));
            track.map_or("the ones in the file".into(), Track::name)
        }
    }
}

/// The language of a choice, as far as that's known.
fn spoken(choice: &Choice, tracks: &[Track]) -> String {
    match choice {
        Choice::Online { language, .. } => language.name().into(),
        Choice::File { stream } => {
            let track = tracks.iter().find(|track| track.is_stream(*stream));
            let language = track.and_then(Track::language).map(Into::into);
            language.unwrap_or_else(|| choice_name(choice, tracks))
        }
        Choice::Off => choice_name(choice, tracks),
    }
}

/// Whether both show the same lines: a file's name may differ.
pub fn is_same(a: &Choice, b: &Choice) -> bool {
    match (a, b) {
        (Choice::Online { id: a, .. }, Choice::Online { id: b, .. }) => a == b,
        _ => a == b,
    }
}

/// Whether they're the same subtitles with other times.
fn is_retimed(a: &Choice, b: &Choice) -> bool {
    let name = |choice: &Choice| match choice {
        Choice::Online {
            language, release, ..
        } => Some((*language, release.clone())),
        _ => None,
    };
    name(a).is_some() && name(a) == name(b)
}

fn timed_state(alignment: &Alignment) -> TimedState {
    if alignment.changes_nothing() {
        TimedState::Fits
    } else {
        TimedState::Timed
    }
}

struct OwnFile(std::fs::File, u64);

impl ByteStream for OwnFile {
    fn read(&mut self, buffer: &mut [u8]) -> Option<usize> {
        std::io::Read::read(&mut self.0, buffer).ok()
    }
    fn seek(&mut self, to: u64) -> bool {
        std::io::Seek::seek(&mut self.0, std::io::SeekFrom::Start(to)).is_ok()
    }
    fn size(&self) -> u64 {
        self.1
    }
}

/// The fingerprint of a movie that may still be arriving, or None when it takes too long.
fn fingerprint_in_time(open: impl FnOnce() -> Option<crate::mpv::Opened>) -> Option<Fingerprint> {
    let (mut movie, cancel) = open()?;
    let (done, result) = channel();
    std::thread::spawn(move || done.send(fingerprint(&mut *movie)));
    let print = result.recv_timeout(FINGERPRINT_TAKES).ok().flatten();
    cancel();
    print
}

impl Worker {
    pub(super) fn flash(&mut self, flash: Flash) {
        let number = self.view.flash.as_ref().map_or(0, |(number, _)| *number);
        self.view.flash = Some((number + 1, flash));
    }

    /// A movie is on its way: what was chosen for it before counts again.
    pub(super) fn subtitles_for_movie(&mut self) {
        let media = &self.media;
        let known = media.stands_for.as_ref().or(media.offer.as_ref());
        let movie = known.or(media.source.as_ref());
        let movie = movie.map(Source::key);
        let captions = &mut self.captions;
        captions.choices += 1;
        // mpv drops a movie's extra tracks with the movie.
        (captions.track, captions.text, captions.asked) = (None, None, None);
        (captions.original, captions.timekeeper) = (None, None);
        captions.pressed = false;
        self.view.subtitles.lines = Arc::default();
        (captions.others_wanted, captions.others_given) = (false, 0);
        self.view.subtitles.showing = Showing::Off;
        self.view.subtitles.timed = TimedState::No;
        if captions.movie == movie {
            return;
        }
        captions.searches += 1;
        captions.given = None;
        captions.others.clear();
        captions.unfit.clear();
        (captions.untold, captions.is_hosts, captions.wanted) = (false, false, None);
        let known = movie.as_ref().and_then(|m| captions.remembered.of(m));
        captions.automatic = known.is_none_or(|known| known.carried);
        self.view.subtitles = SubtitleView {
            movie: known.cloned().unwrap_or_default(),
            look: captions.look(),
            times: !captions.remembered.as_they_are,
            shared: std::mem::take(&mut self.view.subtitles.shared),
            ..SubtitleView::default()
        };
        captions.movie = movie;
    }

    /// Whether the subtitles will likely be the movie's own, as far as can be told before it's open.
    pub(super) fn has_subtitles_inside(&self) -> bool {
        let beside = || {
            let movie = self.media.own_file.as_deref();
            movie.is_some_and(|movie| !subtitles::beside(movie).is_empty())
        };
        match self.view.subtitles.movie.choice {
            Choice::File { .. } if !self.captions.automatic => true,
            _ if !self.captions.automatic => false,
            Choice::Online { .. } => false,
            _ => match self.picks_for_show() {
                Some(picks) if picks.subtitles_off => false,
                Some(picks) if picks.subtitles.is_some() => {
                    matches!(picks.subtitles, Some(LikeSubtitles::File(_)))
                }
                _ => !beside(),
            },
        }
    }

    /// The movie is open, so its own tracks are known.
    pub(super) fn start_subtitles(&mut self) {
        let json = self.mpv.text("track-list").unwrap_or_default();
        self.view.tracks = serde_json::from_str(&json).unwrap_or_default();
        self.start_sound();
        self.read_beside();
        if self.captions.automatic {
            if !self.carry_on() {
                self.view.subtitles.movie.choice = self.usual_choice();
            }
        } else if !self.view.subtitles.movie.carried {
            self.keep_for_show();
            self.captions.remembered.save();
        }
        self.follow_host();
        self.show_subtitles();
        self.apply_look();
    }

    /// Takes in the subtitle files next to a movie on this PC.
    fn read_beside(&mut self) {
        let Some(movie) = self.media.own_file.as_deref() else {
            return;
        };
        for path in subtitles::beside(movie).iter().take(MOST_BESIDE) {
            if let Ok((id, language, release)) = self.captions.search.add(path) {
                self.add_here(Choice::Online {
                    id,
                    language,
                    release,
                });
            }
        }
    }

    fn add_here(&mut self, choice: Choice) {
        let here = &mut self.view.subtitles.here;
        if !here.iter().any(|known| is_same(known, &choice)) {
            here.push(choice);
        }
    }

    /// Arabic first, then English, from next to the movie or inside it.
    fn usual_choice(&self) -> Choice {
        let find = |wanted| self.beside(wanted).or_else(|| self.inside(wanted));
        find(Language::Arabic)
            .or_else(|| find(Language::English))
            .unwrap_or_default()
    }

    fn beside(&self, wanted: Language) -> Option<Choice> {
        let mut here = self.view.subtitles.here.iter();
        let is_it =
            |c: &&Choice| matches!(c, Choice::Online { language, .. } if *language == wanted);
        here.find(is_it).cloned()
    }

    fn inside(&self, wanted: Language) -> Option<Choice> {
        let mut tracks = self.view.tracks.iter().filter(|t| t.is_in_file("sub"));
        let track = tracks.find(|track| track.language() == Some(wanted.name()))?;
        track.stream.map(|stream| Choice::File { stream })
    }

    // ---- going on with what was picked in another episode ----

    /// The show that the open movie is an episode of.
    fn show(&self) -> Option<String> {
        let media = &self.media;
        let mut sources = [&media.stands_for, &media.offer, &media.source].into_iter();
        let about = sources.find_map(|source| source.as_ref()?.about())?;
        (about.kind != "movie").then(|| show_of(&about.id).unwrap_or(&about.id).into())
    }

    /// The subtitles to go on with. A friend gets the host's, except one who chose their own.
    fn picks_for_show(&self) -> Option<&ForShow> {
        let is_friend = self.view.room.as_ref().is_some_and(|room| !room.is_host);
        if is_friend && self.captions.declined.is_none() {
            return None;
        }
        self.captions.remembered.of_show(&self.show()?)
    }

    /// Picks what's most like the choice in another episode. False when there was none, or
    /// nothing is like it.
    fn carry_on(&mut self) -> bool {
        let Some(picks) = self.picks_for_show().cloned() else {
            return false;
        };
        let here = (picks.subtitles.as_ref()).and_then(|like| self.here_like(like));
        if picks.subtitles_off {
            let last = Some(here.unwrap_or_else(|| self.usual_choice()));
            self.view.subtitles.movie.last = last.filter(|last| *last != Choice::Off);
            self.carry(Choice::Off);
            return true;
        }
        let Some(like) = picks.subtitles else {
            return false;
        };
        if let Some(choice) = here {
            self.carry(choice);
            return true;
        }
        let Some(wanted) = like.language() else {
            return false;
        };
        // They were found when it was opened before.
        let before = self.view.subtitles.movie.choice.clone();
        if matches!(&before, Choice::Online { id, language, .. }
            if *language == wanted && self.captions.search.kept(id).is_some())
        {
            self.carry(before);
            return true;
        }
        self.view.subtitles.movie.choice = Choice::Off;
        self.captions.wanted = Some(like);
        self.find_subtitles();
        self.pick_found()
    }

    /// Inside the movie or next to it, whichever they were, or else next to it.
    fn here_like(&self, like: &LikeSubtitles) -> Option<Choice> {
        let inside = match like {
            LikeSubtitles::File(like) => {
                like.closest(self.view.tracks.iter().filter(|t| t.is_in_file("sub")))
            }
            LikeSubtitles::Online { .. } => None,
        };
        let inside = inside.and_then(|track| track.stream);
        inside
            .map(|stream| Choice::File { stream })
            .or_else(|| self.beside(like.language()?))
    }

    /// Shows the best of what was found online, if BackRow was looking for that. True when
    /// that's settled or still to come.
    fn pick_found(&mut self) -> bool {
        let Some(like) = &self.captions.wanted else {
            return false;
        };
        let found = match &self.view.subtitles.search {
            Search::Done(found) => like.best(found),
            Search::Failed(_) => None,
            Search::Idle | Search::Searching => return true,
        };
        let choice = found.map(|found| Choice::Online {
            id: found.id.clone(),
            language: found.language,
            release: found.release.clone(),
        });
        let language = like.language();
        self.captions.wanted = None;
        if let Some(choice) = choice {
            self.carry(choice);
        } else if let Some(language) = language {
            let instead = self.inside(language);
            self.view.subtitles.movie.choice = instead.unwrap_or_else(|| self.usual_choice());
            let language = language.name();
            self.flash(Flash::new(format!(
                "No {language} subtitles found online for this episode"
            )));
        }
        true
    }

    /// Chosen for the person, as they would. The room hears of it once it has the movie.
    fn carry(&mut self, choice: Choice) {
        self.captions.is_hosts = false;
        self.take_choice(choice);
        self.view.subtitles.movie.carried = true;
        self.remember_subtitles();
        self.captions.untold = true;
    }

    /// What's chosen here is what the show's other episodes go on with.
    fn keep_for_show(&mut self) {
        let Some(show) = self.show() else { return };
        let remembered = &mut self.captions.remembered;
        let mut picks = remembered.of_show(&show).cloned().unwrap_or_default();
        picks.take_subtitles(&self.view.subtitles.movie.choice, &self.view.tracks);
        remembered.set_show(&show, picks);
    }

    /// The person chose this soundtrack.
    pub(super) fn keep_sound(&mut self, id: i64) {
        let mut tracks = self.view.tracks.iter().filter(|t| t.is_in_file("audio"));
        let track = tracks.find(|track| track.id == id).map(LikeTrack::of);
        if let (Some(show), Some(track)) = (self.show(), track) {
            let remembered = &mut self.captions.remembered;
            let mut picks = remembered.of_show(&show).cloned().unwrap_or_default();
            picks.sound = Some(track);
            remembered.set_show(&show, picks);
            remembered.save();
        }
    }

    /// The soundtrack most like the one chosen in another episode.
    fn start_sound(&mut self) {
        let picks = self.show();
        let picks = picks.and_then(|show| self.captions.remembered.of_show(&show));
        let Some(like) = picks.and_then(|picks| picks.sound.as_ref()) else {
            return;
        };
        let tracks = self.view.tracks.iter().filter(|t| t.is_in_file("audio"));
        if let Some(track) = like.closest(tracks).filter(|track| !track.selected) {
            self.mpv.set("aid", &track.id.to_string()).ok();
        }
    }

    // ---- choosing ----

    /// The person's own choice. The host's goes to everyone.
    pub(super) fn choose_subtitles(&mut self, choice: Choice) {
        self.view.subtitles.not_added = None;
        self.captions.is_hosts = false;
        self.take_choice(choice);
        self.keep_for_show();
        self.remember_subtitles();
        if self.view.room.as_ref().is_some_and(|room| !room.is_host) {
            let hosts = self.captions.host_pick.as_ref();
            let hosts = hosts.and_then(|h| h.pick.choice(&self.view.subtitles.shared));
            let hosts = hosts.map(|choice| spoken(&choice, &self.view.tracks));
            self.captions.declined = Some(hosts.unwrap_or_default());
        }
        self.captions.untold = true;
        self.show_subtitles();
        self.tell_host_pick();
    }

    fn take_choice(&mut self, choice: Choice) {
        (self.captions.automatic, self.captions.wanted) = (false, None);
        self.captions.changed = false;
        self.view.subtitles.movie.carried = false;
        self.view.subtitles.movie.choose(choice);
    }

    fn remember_subtitles(&mut self) {
        let captions = &mut self.captions;
        if let Some(movie) = &captions.movie {
            let subtitles = self.view.subtitles.movie.clone();
            captions.remembered.set(movie, subtitles);
            captions.remembered.save();
        }
    }

    fn is_hosting(&self) -> bool {
        self.view.room.as_ref().is_some_and(|room| room.is_host) && self.follows_room()
    }

    /// Tells the room what the host shows, once that's settled.
    fn tell_host_pick(&mut self) {
        if !self.captions.untold || self.may_change_soon() {
            return;
        }
        // A pick for a movie that the room doesn't have yet would go to the one before.
        let is_coming = match &self.view.room {
            Some(room) => room.is_host && !self.follows_room(),
            None => self.view.opening_room,
        };
        if is_coming {
            return;
        }
        self.captions.untold = false;
        if self.is_hosting() {
            let pick = match &self.captions.text {
                Some((id, _)) => SubtitlePick::Shared { id: id.clone() },
                None => SubtitlePick::of(&self.view.subtitles.movie.choice),
            };
            self.send(ClientMessage::PickSubtitle { pick });
        }
    }

    /// Whether the chosen subtitles are likely to be timed in a moment, so the room is better off
    /// getting those.
    fn may_change_soon(&self) -> bool {
        let subtitles = &self.view.subtitles;
        let is_coming = subtitles.showing == Showing::Loading && self.is_to_be_timed();
        (is_coming || subtitles.timed == TimedState::Working)
            && self.captions.chosen.elapsed() < TIMING_TAKES
    }

    /// Off, or back to the last ones.
    pub(super) fn toggle_subtitles(&mut self) {
        let movie = &self.view.subtitles.movie;
        let choice = match (&movie.choice, &movie.last) {
            (Choice::Off, Some(last)) => last.clone(),
            (Choice::Off, None) => return,
            _ => Choice::Off,
        };
        let line = match &choice {
            Choice::Off => "Subtitles off".into(),
            shown => format!("Subtitles: {}", choice_name(shown, &self.view.tracks)),
        };
        self.choose_subtitles(choice);
        self.flash(Flash::new(line));
    }

    pub(super) fn add_subtitles(&mut self, path: &Path) {
        if self.captions.movie.is_none() {
            return;
        }
        match self.captions.search.add(path) {
            Ok((id, language, release)) => {
                self.flash(Flash::new(format!("Subtitles: {release}")));
                let choice = Choice::Online {
                    id,
                    language,
                    release,
                };
                self.add_here(choice.clone());
                self.choose_subtitles(choice);
            }
            Err(problem) => {
                self.flash(Flash::new(problem.clone()));
                self.view.subtitles.not_added = Some(problem);
            }
        }
    }

    /// Makes mpv show what's chosen.
    fn show_subtitles(&mut self) {
        let captions = &mut self.captions;
        captions.choices += 1;
        captions.chosen = Instant::now();
        (captions.original, captions.text, captions.asked) = (None, None, None);
        captions.pressed = false;
        self.view.subtitles.timed = TimedState::No;
        self.view.subtitles.lines = Arc::default();
        if !self.media.loaded {
            return;
        }
        self.apply_offset();
        let captions = &mut self.captions;
        if let Some(track) = captions.track.take() {
            self.mpv.command(&["sub-remove", &track]).ok();
        }
        let mut sid = "no".to_string();
        self.view.subtitles.showing = match self.view.subtitles.movie.choice.clone() {
            Choice::Off => Showing::Off,
            Choice::File { stream } => {
                let mut tracks = self.view.tracks.iter();
                match tracks.find(|track| track.is_stream(stream)) {
                    Some(track) => {
                        sid = track.id.to_string();
                        Showing::Ready
                    }
                    None => Showing::Failed("This copy of the movie doesn't have them.".into()),
                }
            }
            Choice::Online { id, .. } => {
                self.mpv.set("sid", "no").ok();
                self.view.subtitles.showing = Showing::Loading;
                return self.get_subtitles(id);
            }
        };
        self.mpv.set("sid", &sid).ok();
    }

    /// From this PC, or the room, or else the internet.
    fn get_subtitles(&mut self, id: String) {
        if let Some(text) = self.captions.search.kept(&id) {
            return self.show_text(&text);
        }
        let shared = &self.view.subtitles.shared;
        let online = self.view.room.as_ref().is_some_and(|room| room.online);
        if online && shared.iter().any(|s| s.id == id) {
            self.captions.asked = Some((id.clone(), Instant::now()));
            return self.send(ClientMessage::GetSubtitle { id });
        }
        self.download_subtitles(id);
    }

    fn download_subtitles(&mut self, id: String) {
        self.captions.asked = None;
        let (number, input) = (self.captions.choices, self.input.clone());
        let search = self.captions.search.clone();
        std::thread::spawn(move || {
            let text = search.download(&id);
            input.send(Input::SubtitleText(number, text)).ok();
        });
    }

    pub(super) fn subtitle_text(&mut self, number: u32, text: Result<String, String>) {
        if number != self.captions.choices {
            return;
        }
        match text {
            Ok(text) => self.show_text(&text),
            Err(_) if self.pick_another() => self.show_subtitles(),
            Err(problem) => self.view.subtitles.showing = Showing::Failed(problem),
        }
    }

    /// Goes on with the next best when BackRow picked these for the episode and they can't be
    /// had. False when there are no more, or the person picked them.
    fn pick_another(&mut self) -> bool {
        let subtitles = &mut self.view.subtitles;
        let (true, Choice::Online { id, .. }) = (subtitles.movie.carried, &subtitles.movie.choice)
        else {
            return false;
        };
        let id = id.clone();
        // Without internet, the others wouldn't come either.
        let Search::Done(found) = &mut subtitles.search else {
            return false;
        };
        if !self.captions.search.is_unusable(&id) {
            return false;
        }
        let before = found.len();
        found.retain(|found| found.id != id);
        if found.len() == before {
            return false;
        }
        let like = self
            .picks_for_show()
            .and_then(|picks| picks.subtitles.clone());
        self.captions.wanted = like;
        self.pick_found()
    }

    /// The room's answer to `GetSubtitle`.
    pub(super) fn subtitle_from_room(&mut self, id: String, text: Option<String>) {
        if self.captions.asked.as_ref().map(|(asked, _)| asked) != Some(&id) {
            return;
        }
        let text = text.filter(|text| !subtitles::parse(text).is_empty());
        let Some(text) = text else {
            return self.download_subtitles(id);
        };
        self.captions.asked = None;
        // Best effort: without it, the room is asked again the next time.
        self.captions.search.keep(&id, &text).ok();
        self.show_text(&text);
    }

    fn show_text(&mut self, text: &str) {
        self.captions.original = Some(text.into());
        self.view.subtitles.timed = match self.alignment() {
            _ if !self.is_to_be_timed() => TimedState::No,
            // The press moved them away from there, and nothing better was found.
            Some(_) if self.pressed_line().is_some() && self.is_shifted() => TimedState::Pressed,
            Some(known) => timed_state(known),
            None => TimedState::Working,
        };
        let timed = self.view.subtitles.movie.timed.as_ref();
        let is_final = self.alignment().is_some() && timed.is_some_and(|timed| timed.is_final);
        if self.is_to_be_timed() && !is_final {
            self.time_subtitles(text);
        }
        self.draw_subtitles();
    }

    /// Has mpv draw the chosen ones, at the times that go with the movie if those are known.
    fn draw_subtitles(&mut self) {
        let (Some(original), Choice::Online { id, .. }) =
            (&self.captions.original, &self.view.subtitles.movie.choice)
        else {
            return;
        };
        let mut cues = subtitles::parse(original);
        let timing = self.media.timing;
        let alignment = self.alignment().filter(|_| self.is_to_be_timed());
        let alignment =
            alignment.filter(|found| !found.changes_nothing() || timing != Timing::default());
        let (id, text) = if let Some(alignment) = alignment {
            cues = alignment.apply(&cues);
            // The movie was timed by this file's clock. The room may go by another.
            for cue in &mut cues {
                cue.start = timing.to_room(cue.start).max(0.0);
                cue.end = timing.to_room(cue.end).max(0.0);
            }
            let text = subtitles::write(&cues);
            let id = id_of(&text);
            self.view.subtitles.given.push(id.clone());
            (id, text)
        } else {
            (id.clone(), original.clone())
        };
        if let Some(track) = self.captions.track.take() {
            self.mpv.command(&["sub-remove", &track]).ok();
        }
        self.apply_offset();
        let lines = subtitles::write_for_player(&cues);
        let file = self.captions.search.file_for_player();
        let shown = crate::addons::write_whole(&file, lines.as_bytes())
            .map_err(|e| e.to_string())
            .and_then(|()| {
                let file = file.to_string_lossy();
                self.mpv.command(&["sub-add", &file, "select"])
            });
        self.view.subtitles.showing = match shown {
            Ok(()) => {
                self.captions.track = self.mpv.text("sid").filter(|sid| sid != "no");
                self.captions.text = Some((id, text));
                self.tell_host_pick();
                self.share_subtitles();
                Showing::Ready
            }
            Err(e) => Showing::Failed(format!("Couldn't show those subtitles: {e}")),
        };
        self.fill_lines();
    }

    // ---- timing them to the movie ----

    /// Everything but the movie's own subtitles, which fit, and the host's, which are timed there.
    fn is_to_be_timed(&self) -> bool {
        let subtitles = &self.view.subtitles;
        subtitles.times
            && !self.captions.is_hosts
            && matches!(subtitles.movie.choice, Choice::Online { .. })
    }

    /// How the chosen subtitles go with this file, if that was found out.
    fn alignment(&self) -> Option<&Alignment> {
        let movie = &self.view.subtitles.movie;
        let timed = movie.timed.as_ref()?;
        let is_it = matches!(&movie.choice, Choice::Online { id, .. } if *id == timed.id)
            && timed.size == self.file_size();
        is_it.then_some(&timed.alignment)
    }

    fn is_shifted(&self) -> bool {
        self.view.subtitles.movie.offset_sec != 0.0
    }

    fn file_size(&self) -> u64 {
        match self.media.source {
            Some(Source::Torrent { file_size, .. } | Source::File { file_size, .. }) => file_size,
            _ => 0,
        }
    }

    fn time_subtitles(&mut self, text: &str) {
        let Choice::Online { id, language, .. } = &self.view.subtitles.movie.choice else {
            return;
        };
        let chosen = Chosen {
            number: self.captions.choices,
            id: id.clone(),
            language: *language,
            lines: subtitles::when_said(&subtitles::parse(text)),
            heard: self.pressed_line(),
        };
        if self.captions.timekeeper.is_none() {
            let input = self.input.clone();
            self.captions.timekeeper = Some(Timekeeper::start(
                self.movie_beside_mpv(),
                move |number, outcome| {
                    input.send(Input::SubtitlesTimed(number, outcome)).ok();
                },
            ));
        }
        if let Some(timekeeper) = &self.captions.timekeeper {
            timekeeper.time(chosen);
        }
    }

    fn movie_beside_mpv(&self) -> Movie {
        let own_file = self.media.on_disk();
        let parts: Arc<dyn Fn() -> Option<Parts> + Send + Sync> = match &own_file {
            Some(path) => {
                let path = path.clone();
                Arc::new(move || {
                    let size = own_files::about(&path).ok()?.len();
                    Some(Parts {
                        path: path.clone(),
                        size,
                        from: Box::new(move |at| size.saturating_sub(at)),
                    })
                })
            }
            None => match (&self.media.source, &self.torrents) {
                (Some(Source::Torrent { .. }), Some(torrents)) => Arc::new(torrents.parts()),
                // Reading a link again would download the movie a second time.
                _ => Arc::new(|| None),
            },
        };
        let is_link = matches!(self.media.source, Some(Source::Url { .. })) && own_file.is_none();
        Movie {
            loaded: is_link.then(|| Loaded::by(&self.mpv)),
            length: self.media.length,
            has_lines: self.view.tracks.iter().any(|t| t.is_in_file("sub")),
            open: self.open_again(own_file),
            parts,
            scratch: self.captions.search.scratch(),
        }
    }

    pub(super) fn subtitles_timed(&mut self, number: u32, outcome: Outcome) {
        if number != self.captions.choices || !self.is_to_be_timed() {
            return;
        }
        let (alignment, is_final) = match outcome {
            Outcome::Found(alignment, is_final) => (alignment, is_final),
            Outcome::WantsOthers => return self.find_others(),
            // What the rest of the movie says later still counts.
            Outcome::NotFound(_) | Outcome::Waiting if self.pressed_line().is_some() => {
                self.view.subtitles.timed = TimedState::Pressed;
                return self.tell_host_pick();
            }
            // What an earlier time found still counts.
            _ if self.alignment().is_some() => return self.tell_host_pick(),
            Outcome::NotFound(Some(instead)) if self.change_to(&instead) => return,
            outcome => {
                self.view.subtitles.timed = match outcome {
                    Outcome::Waiting => TimedState::Waiting,
                    Outcome::NotFound(_) => TimedState::NotFound,
                    _ => TimedState::Working,
                };
                return self.tell_host_pick();
            }
        };
        let is_news = self.alignment() != Some(&alignment);
        let is_moved = self.alignment().is_some_and(|a| !a.changes_nothing());
        let Choice::Online { id, .. } = &self.view.subtitles.movie.choice else {
            return;
        };
        let was_pressed = std::mem::take(&mut self.captions.pressed);
        let (id, is_first) = (id.clone(), was_pressed || self.alignment().is_none());
        self.view.subtitles.timed = timed_state(&alignment);
        self.view.subtitles.movie.timed = Some(Timed {
            id,
            size: self.file_size(),
            alignment,
            is_final,
        });
        // The person's timing was for the subtitles as they were.
        if is_first && self.is_shifted() {
            self.shift_subtitles(0.0, false);
        }
        self.remember_subtitles();
        if is_news && (is_moved || self.view.subtitles.timed == TimedState::Timed) {
            self.captions.untold = true;
            self.draw_subtitles();
            if is_first && !self.captions.changed {
                self.flash(Flash::new("Subtitles timed to the movie"));
            }
        } else {
            if was_pressed {
                self.flash(Flash::new("These were in time with the movie"));
            }
            self.fill_lines();
            self.tell_host_pick();
        }
    }

    /// Shows others in the same language that fit the movie, as the chosen ones don't. False when
    /// the person wants those: it's a file of theirs, or they chose it again.
    fn change_to(&mut self, instead: &str) -> bool {
        let Choice::Online { id, .. } = &self.view.subtitles.movie.choice else {
            return false;
        };
        let id = id.clone();
        let Search::Done(found) = &self.view.subtitles.search else {
            return false;
        };
        let is_listed = found.iter().any(|found| found.id == id);
        let Some(found) = found.iter().find(|found| found.id == instead) else {
            return false;
        };
        if !is_listed || self.captions.unfit.contains(&id) {
            return false;
        }
        let choice = Choice::Online {
            id: found.id.clone(),
            language: found.language,
            release: found.release.clone(),
        };
        self.captions.unfit.push(id);
        let carried = self.view.subtitles.movie.carried;
        self.take_choice(choice);
        self.captions.changed = true;
        self.view.subtitles.movie.carried = carried;
        self.remember_subtitles();
        self.captions.untold = true;
        self.show_subtitles();
        self.tell_host_pick();
        self.flash(Flash::new(
            "Those subtitles didn't fit this movie. Changed to ones that do.",
        ));
        true
    }

    // ---- others to time them through ----

    /// The timekeeper can't time the chosen ones by the movie alone.
    fn find_others(&mut self) {
        self.captions.others_wanted = true;
        if matches!(self.view.subtitles.search, Search::Idle) {
            self.find_subtitles();
        }
        self.give_others();
    }

    /// Gets a few of them, once the search is done. They're small files.
    fn give_others(&mut self) {
        match self.view.subtitles.search {
            Search::Searching => return,
            Search::Failed(_) => self.captions.others.clear(),
            Search::Idle | Search::Done(_) => {}
        }
        if !std::mem::take(&mut self.captions.others_wanted) {
            return;
        }
        let captions = &mut self.captions;
        let left = captions.others.iter().skip(captions.others_given);
        let some: Vec<Listed> = left.take(OTHERS_AT_ONCE).cloned().collect();
        captions.others_given += some.len();
        let more = captions.others_given < captions.others.len();
        let (number, input) = (self.captions.searches, self.input.clone());
        let search = self.captions.search.clone();
        std::thread::spawn(move || {
            let others = at_once(&some, |listed| {
                let text = search.download(&listed.id).ok()?;
                Some(Other {
                    id: listed.id.clone(),
                    language: listed.to_choose(),
                    lines: subtitles::when_said(&subtitles::parse(&text)),
                })
            });
            let others = others.into_iter().flatten().collect();
            input.send(Input::OtherSubtitles(number, others, more)).ok();
        });
    }

    pub(super) fn others_came(&mut self, number: u32, others: Vec<Other>, more: bool) {
        if number == self.captions.searches
            && let Some(timekeeper) = &self.captions.timekeeper
        {
            timekeeper.others(others, more);
        }
    }

    /// Whether to time subtitles to the movie, from now on.
    pub(super) fn set_times(&mut self, times: bool) {
        self.view.subtitles.times = times;
        self.captions.remembered.as_they_are = !times;
        self.captions.remembered.save();
        if matches!(self.view.subtitles.movie.choice, Choice::Online { .. }) {
            self.captions.untold = true;
            self.show_subtitles();
        }
    }

    /// The movie's own clock goes with the room's in another way now.
    pub(super) fn retime_subtitles(&mut self) {
        if self.alignment().is_some() && self.is_to_be_timed() {
            self.draw_subtitles();
        } else {
            self.apply_offset();
        }
    }

    /// Gives the room what's showing, so friends needn't download it.
    fn share_subtitles(&mut self) {
        let online = self.view.room.as_ref().is_some_and(|room| room.online);
        let Choice::Online {
            language, release, ..
        } = &self.view.subtitles.movie.choice
        else {
            return;
        };
        let Some((id, text)) = &self.captions.text else {
            return;
        };
        let has_it = self.view.subtitles.shared.iter().any(|s| s.id == *id);
        if !online
            || !self.follows_room()
            || self.may_change_soon()
            || has_it
            || self.captions.given.as_ref() == Some(id)
            || text.encode_utf16().count() > MAX_SUBTITLE_CHARS
        {
            return;
        }
        self.send(ClientMessage::ShareSubtitle {
            id: id.clone(),
            language: *language,
            release: release.clone(),
            text: text.clone(),
        });
        self.captions.given = Some(id.clone());
    }

    // ---- the host's ----

    pub(super) fn forget_host_subtitles(&mut self) {
        let captions = &mut self.captions;
        (captions.host_pick, captions.host_shift) = (None, None);
        (captions.followed_pick, captions.followed_shift) = (None, None);
        captions.declined = None;
        captions.given = None;
        self.view.subtitles.shared.clear();
    }

    pub(super) fn shared_subtitles(&mut self, shared: Vec<SharedSubtitle>) {
        if shared.is_empty() {
            // A new movie, or a room that started anew.
            self.captions.given = None;
        }
        self.view.subtitles.shared = shared;
        self.follow_host();
    }

    pub(super) fn host_picked(&mut self, pick: Option<HostPick>) {
        self.captions.host_pick = pick;
        self.follow_host();
    }

    pub(super) fn host_shifted(&mut self, shift: Option<HostShift>) {
        self.captions.host_shift = shift;
        self.follow_host();
    }

    /// What the host picks, everyone gets. Each friend can still change their own afterwards.
    pub(super) fn follow_host(&mut self) {
        let Some(room) = &self.view.room else { return };
        if room.is_host || !self.follows_room() {
            return;
        }
        let host = room.members.iter().find(|member| member.is_host);
        let host = host.map_or("The host".to_string(), |host| host.name.clone());
        if let Some(HostPick { pick, n }) = &self.captions.host_pick
            && self.captions.followed_pick != Some(*n)
            // A file waits until the host's copy of it reaches the room.
            && let Some(choice) = pick.choice(&self.view.subtitles.shared)
            // What a friend chose over the host's tells by the movie's tracks.
            && (self.captions.declined.is_none() || self.media.loaded)
        {
            self.captions.followed_pick = Some(*n);
            let goes_on = self.captions.automatic || self.view.subtitles.movie.carried;
            let language = spoken(&choice, &self.view.tracks);
            let keeps_own = goes_on && self.captions.declined == Some(language);
            if !keeps_own {
                self.captions.declined = None;
            }
            let mine = &self.view.subtitles.movie.choice;
            let is_new = !is_same(&choice, mine);
            // This PC may have timed the same ones in its own way.
            let was_timed = self.alignment().is_some() && self.is_to_be_timed();
            if !is_new {
                self.captions.is_hosts = true;
            }
            if !keeps_own && (is_new || was_timed) {
                let rest = match &choice {
                    Choice::Off => " turned subtitles off".into(),
                    shown if is_retimed(mine, shown) => " timed the subtitles to the movie".into(),
                    shown => format!(" turned on {}", choice_name(shown, &self.view.tracks)),
                };
                self.captions.is_hosts = true;
                self.take_choice(choice);
                self.keep_for_show();
                self.remember_subtitles();
                self.show_subtitles();
                self.flash(Flash {
                    name: host.clone(),
                    rest,
                });
            }
        }
        if let Some(HostShift { offset_sec, n }) = self.captions.host_shift
            && self.captions.followed_shift != Some(n)
        {
            self.captions.followed_shift = Some(n);
            // Subtitles that were timed here don't need what the host's do.
            let was_timed = self.alignment().is_some() && self.is_to_be_timed();
            if !was_timed && self.view.subtitles.movie.offset_sec != offset_sec {
                self.take_offset(offset_sec);
                let when = offset_name(offset_sec).to_lowercase();
                self.flash(Flash {
                    name: host,
                    rest: format!(" set subtitles {when}"),
                });
            }
        }
    }

    pub(super) fn tick_subtitles(&mut self) {
        if let Some((id, at)) = &self.captions.asked
            && at.elapsed() > ROOM_ANSWERS
        {
            self.download_subtitles(id.clone());
        }
        self.tell_host_pick();
        self.share_subtitles();
    }

    // ---- pressing a line as it's heard ----

    pub(super) fn list_lines(&mut self, open: bool) {
        self.captions.lists_lines = open;
        self.fill_lines();
    }

    fn fill_lines(&mut self) {
        let original = self.captions.original.as_ref();
        let said = original.filter(|_| self.captions.lists_lines);
        let said = said.map(|text| subtitles::to_press(&subtitles::parse(text)));
        let lines = said.into_iter().flatten().map(|(own, text)| Line {
            own,
            at: self.place_of(own),
            text,
        });
        self.view.subtitles.lines = Arc::new(lines.collect());
    }

    /// When something in the chosen subtitles comes up, in the room's time and before the person's
    /// own timing.
    fn place_of(&self, own: f64) -> f64 {
        let alignment = self.alignment().filter(|_| self.is_to_be_timed());
        alignment.map_or(own, |found| self.media.timing.to_room(found.at(own)))
    }

    /// The pressed line, if it's one of the chosen subtitles and of this file.
    fn pressed_line(&self) -> Option<HeardLine> {
        let movie = &self.view.subtitles.movie;
        let pressed = movie.heard.as_ref()?;
        let is_it = matches!(&movie.choice, Choice::Online { id, .. } if *id == pressed.id)
            && pressed.size == self.file_size();
        is_it.then_some(pressed.line)
    }

    /// Moves the subtitles so that this line is said where the movie is. Then what's said around it
    /// tells the rest: exactly when it began, and whether they get further off with time.
    pub(super) fn hear_line(&mut self, own: f64) {
        let Choice::Online { id, .. } = &self.view.subtitles.movie.choice else {
            return;
        };
        let (id, Some(original)) = (id.clone(), self.captions.original.clone()) else {
            return;
        };
        let at = (self.place() - REACTION_SEC).max(0.0);
        let to = at - self.place_of(own);
        if to.abs() > MAX_OFFSET_SEC {
            return self.flash(Flash::new(
                "That line is over 10 minutes away. Try other subtitles.",
            ));
        }
        // From here on, they aren't as the host has them.
        self.captions.is_hosts = false;
        self.view.subtitles.movie.heard = Some(Pressed {
            id,
            size: self.file_size(),
            line: HeardLine {
                line: own,
                at: self.media.timing.to_file(at),
            },
        });
        self.shift_subtitles(to, false);
        self.view.subtitles.timed = TimedState::Pressed;
        if self.is_to_be_timed() {
            self.captions.pressed = true;
            // What was found before the press doesn't count anymore.
            self.captions.choices += 1;
            self.captions.chosen = Instant::now();
            self.view.subtitles.timed = TimedState::Working;
            self.time_subtitles(&original);
        }
        self.fill_lines();
    }

    /// The person set the timing with the buttons. Back on time, a pressed line is forgotten.
    pub(super) fn set_offset(&mut self, to: f64) {
        if to == 0.0 {
            self.view.subtitles.movie.heard = None;
        }
        self.shift_subtitles(to, false);
    }

    // ---- timing and look ----

    /// `says` flashes the new timing, for when the menu that shows it is closed.
    pub(super) fn shift_subtitles(&mut self, to: f64, says: bool) {
        let to = tidy_offset(to);
        self.take_offset(to);
        if self.is_hosting() {
            self.send(ClientMessage::ShiftSubtitles { offset_sec: to });
        }
        if says {
            let when = offset_name(to).to_lowercase();
            self.flash(Flash::new(format!("Subtitles {when}")));
        }
    }

    fn take_offset(&mut self, to: f64) {
        self.view.subtitles.movie.offset_sec = to;
        self.remember_subtitles();
        self.apply_offset();
    }

    pub(super) fn apply_offset(&mut self) {
        let subtitles = &self.view.subtitles.movie;
        let offset = subtitles.offset_sec;
        // Tracks in the file go by its own clock. Others go by the room's.
        let timing = self.media.timing;
        let (speed, delay) = if matches!(subtitles.choice, Choice::File { .. }) {
            (1.0, offset * timing.scale)
        } else {
            (timing.scale, offset * timing.scale - timing.delay_sec)
        };
        self.mpv.set("sub-speed", &speed.to_string()).ok();
        self.mpv.set("sub-delay", &format!("{delay:.3}")).ok();
    }

    pub(super) fn set_look(&mut self, look: Look) {
        self.view.subtitles.look = look;
        self.captions.remembered.look = look;
        self.captions.remembered.save();
        self.apply_look();
    }

    pub(super) fn lift_subtitles(&mut self, part: f64) {
        self.captions.lift = part;
        self.apply_look();
    }

    pub(super) fn apply_look(&self) {
        let look = self.captions.look();
        let scale = match look.size {
            Size::Small => "0.78",
            Size::Medium => "1",
            Size::Large => "1.32",
        };
        let place: f64 = if look.position == Position::High {
            88.0
        } else {
            100.0
        };
        let place = self.place_filled(place.min(100.0 - self.captions.lift * 100.0));
        let margins = if look.position == Position::Bottom || self.filled.is_some() {
            "yes"
        } else {
            "no"
        };
        let (behind, style, room) = match look.background {
            Background::None => ("#00000000", "outline-and-shadow", "0"),
            Background::Box => ("#99000000", "background-box", "4"),
        };
        for (name, value) in [
            ("sub-scale", scale),
            ("sub-pos", &format!("{place:.1}")),
            ("sub-use-margins", margins),
            ("sub-back-color", behind),
            // Older versions of mpv draw the box without being told.
            ("sub-border-style", style),
            ("sub-shadow-offset", room),
        ] {
            self.mpv.send(&["set", name, value]);
        }
    }

    // ---- finding them online ----

    /// The menu has opened. A movie is searched for once, unless it failed.
    pub(super) fn find_subtitles(&mut self) {
        let is_new = matches!(self.view.subtitles.search, Search::Idle | Search::Failed(_));
        let Some(source) = self.media.source.clone().filter(|_| is_new) else {
            return;
        };
        self.view.subtitles.search = Search::Searching;
        self.captions.searches += 1;
        let own_file = self.media.own_file.clone();
        let (name, about) = (self.movie_file_name(own_file.as_deref()), source.about());
        let room_name = self.media.stands_for.as_ref().unwrap_or(&source);
        let room_name = own_file.is_some().then(|| room_name.title().to_string());
        let about = about
            .or(self.media.stands_for.as_ref().and_then(Source::about))
            .cloned();
        let open = self.open_again(self.media.on_disk());
        let (number, input) = (self.captions.searches, self.input.clone());
        let search = self.captions.search.clone();
        std::thread::spawn(move || {
            let print = || fingerprint_in_time(open);
            let found = search.search(&name, room_name.as_deref(), about.as_ref(), print);
            input.send(Input::SubtitlesFound(number, found)).ok();
        });
    }

    /// The name that says most about the open movie.
    fn movie_file_name(&self, own_file: Option<&Path>) -> String {
        if let Some(own) = own_file {
            return own_files::name(own);
        }
        let link = self.link.lock().unwrap();
        let link = link.as_ref().and_then(|link| link.name.clone());
        let source = self.media.source.as_ref();
        match source {
            Some(Source::Url { .. }) if link.is_some() => link.unwrap_or_default(),
            _ => source.map(Source::title).unwrap_or_default().to_string(),
        }
    }

    /// Reads the open movie beside mpv.
    fn open_again(
        &self,
        own_file: Option<PathBuf>,
    ) -> Box<dyn FnOnce() -> Option<crate::mpv::Opened> + Send> {
        if let Some(path) = own_file {
            return Box::new(move || {
                let file = own_files::open(&path).ok()?;
                let size = file.metadata().ok()?.len();
                let stream: Box<dyn ByteStream> = Box::new(OwnFile(file, size));
                Some((stream, Box::new(|| ())))
            });
        }
        match (&self.media.source, &self.torrents) {
            (Some(Source::Torrent { .. }), Some(torrents)) => Box::new(torrents.opener()),
            (Some(Source::Url { .. }), _) => {
                let link = self.link.lock().unwrap().clone();
                Box::new(move || Some(link?.stream()))
            }
            _ => Box::new(|| None),
        }
    }

    pub(super) fn subtitles_found(&mut self, number: u32, found: Result<Results, String>) {
        if number == self.captions.searches {
            self.view.subtitles.search = match found {
                Ok(Results { found, others }) => {
                    let language = match self.view.subtitles.movie.choice {
                        Choice::Online { language, .. } => language,
                        _ => Language::Arabic,
                    };
                    let mut others = in_turn(others, language);
                    others.truncate(MOST_OTHERS);
                    self.captions.others = others;
                    Search::Done(found)
                }
                Err(problem) => Search::Failed(problem),
            };
            self.give_others();
            if self.captions.wanted.is_some() {
                self.pick_found();
                self.show_subtitles();
            }
        }
    }
}
