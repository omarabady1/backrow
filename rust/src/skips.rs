//! Skipping an episode's opening, recap and credits, and going on to the next episode by itself.
//!
//! Where those parts are comes from TheIntroDB, which people fill in together and anyone may read.
//! It's asked by the title's IMDb id and the movie's length, so it finds the times of this version.
//! Many titles aren't in it, and then there's no button. Everyone in a room looks for themselves,
//! and skipping is an ordinary jump, which takes everyone along.

use crate::disk_cache::DiskCache;
use crate::engine::Snapshot;
use crate::protocol::{Source, Status, TitleRef};
use crate::shell::Waker;
use crate::web::{self, Ask, Fetch};
use serde::Deserialize;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SERVICE: &str = "https://api.theintrodb.org/v4/media";
const TIMEOUT: Duration = Duration::from_secs(15);
const MOST_BYTES: usize = 256 * 1024;
const CACHE_BYTES: u64 = 4 * 1024 * 1024;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Times get corrected now and then, and new episodes get theirs within days.
const KNOWN_STAYS: Duration = Duration::from_secs(14 * 24 * 60 * 60);
const UNKNOWN_STAYS: Duration = DAY;
/// Asked again this long after the service couldn't be reached.
const TRY_AGAIN: [Duration; 2] = [Duration::from_secs(30), Duration::from_secs(180)];

/// Times for a version this much longer or shorter are for another cut.
const OTHER_CUT_SEC: f64 = 90.0;
/// Nobody needs a button for less than this.
const SHORTEST_SEC: f64 = 4.0;
/// A part with no more than this after it reaches to the end.
const REST_SEC: f64 = 15.0;
/// The button goes this long before the part ends by itself.
const NEARLY_OVER_SEC: f64 = 1.0;
/// Without the controls, the button to skip shows this long.
const FRESH: Duration = Duration::from_secs(10);
/// The next episode starts after this long, unless someone says otherwise.
pub const COUNTS: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Intro,
    Recap,
    Credits,
    /// Scenes from the next episode.
    Preview,
}

impl Kind {
    pub fn button(self) -> &'static str {
        match self {
            Kind::Intro => "Skip intro",
            Kind::Recap => "Skip recap",
            Kind::Credits => "Skip credits",
            Kind::Preview => "Skip preview",
        }
    }
}

/// A part to skip, in seconds from the start.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    kind: Kind,
    from: f64,
    /// None for the end of the movie.
    to: Option<f64>,
}

/// What there is to press over the movie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    Skip {
        kind: Kind,
        /// It has only just come up, so it shows without the controls too.
        fresh: bool,
    },
    /// The next episode, and in how many seconds it starts. None if it doesn't by itself.
    Next(Option<u32>),
}

/// What the screen knows that the player doesn't.
#[derive(Clone, Copy, Debug)]
pub struct Around {
    /// The person wants the buttons to skip, so the service may be asked.
    pub skips: bool,
    /// There's a next episode, and this person may choose it.
    pub has_next: bool,
    /// It starts without being asked to.
    pub by_itself: bool,
    /// Something is open that the person is busy with, so nothing changes under their hands.
    pub busy: bool,
}

/// How far going on to the next episode is.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Going {
    NotYet,
    In(Duration),
    /// It's on its way, or the person wants to stay.
    Settled,
}

/// The parts of the title with this address, once they're known.
type Came = Arc<Mutex<Option<(String, Vec<Part>)>>>;

pub struct Skips {
    finder: Arc<Finder>,
    waker: Option<Waker>,
    /// What's playing, by `Source::key`.
    playing: Option<String>,
    /// Where its times were asked for.
    asked: Option<String>,
    came: Came,
    parts: Vec<Part>,
    /// The part the movie is in, by where it starts, and since when.
    inside: Option<(f64, Instant)>,
    going: Going,
    followed: Option<Instant>,
    pub offer: Option<Offer>,
}

impl Skips {
    /// `folder` is where the app keeps what it can find again.
    pub fn new(folder: &Path, fetch: Fetch) -> Skips {
        // Another service named in BACKROW_SKIPS, for testing.
        let other = std::env::var("BACKROW_SKIPS").ok();
        Skips {
            finder: Arc::new(Finder {
                allow_private: other.is_some(),
                service: other.unwrap_or_else(|| SERVICE.into()),
                cache: DiskCache::open(&folder.join("cache/skips"), CACHE_BYTES),
                fetch,
                asked: AtomicU32::new(0),
            }),
            waker: None,
            playing: None,
            asked: None,
            came: Came::default(),
            parts: Vec::new(),
            inside: None,
            going: Going::NotYet,
            followed: None,
            offer: None,
        }
    }

    /// `waker` is called when the times of a title have come.
    pub fn start(&mut self, waker: Waker) {
        self.waker = Some(waker);
    }

    /// Goes along with the movie. True when it's time for the next episode.
    pub fn follow(&mut self, s: &Snapshot, around: Around, now: Instant) -> bool {
        let passed = self.followed.replace(now).map(|last| now - last);
        let playing = s.source.as_ref().map(Source::key);
        if playing != self.playing {
            self.playing = playing;
            (self.asked, self.inside, self.going) = (None, None, Going::NotYet);
            self.parts.clear();
        }
        self.offer = None;
        if self.playing.is_none() || !s.loaded || s.duration <= 0.0 {
            return false;
        }
        if around.skips {
            self.look_up(s);
        } else {
            // Turned on again, it's asked anew.
            self.asked = None;
            self.parts.clear();
        }
        let came = self.came.lock().unwrap().take();
        if let Some((address, parts)) = came
            && self.asked.as_ref() == Some(&address)
        {
            self.parts = parts;
        }

        let is_over = s.at_end || tail(&self.parts, s.duration).is_some_and(|tail| s.time >= tail);
        if !(is_over && around.has_next) {
            // They went back into the episode, or there's nothing to go on to.
            if self.going != Going::Settled {
                self.going = Going::NotYet;
            }
        } else if self.going != Going::Settled {
            let left = match self.going {
                Going::In(left) if around.by_itself && goes_on(s) && !around.busy => {
                    left.saturating_sub(passed.unwrap_or_default())
                }
                Going::In(left) => left,
                _ => COUNTS,
            };
            if left.is_zero() {
                self.going = Going::Settled;
                return true;
            }
            self.going = Going::In(left);
            let seconds = left.as_secs_f64().ceil() as u32;
            self.inside = None;
            self.offer = Some(Offer::Next(around.by_itself.then_some(seconds)));
            return false;
        }

        let part = self.part(s.time, s.duration);
        self.inside = part.map(|part| match self.inside {
            Some((from, since)) if from == part.from => (from, since),
            _ => (part.from, now),
        });
        self.offer = part.zip(self.inside).map(|(part, (_, since))| Offer::Skip {
            kind: part.kind,
            fresh: now - since < FRESH,
        });
        false
    }

    /// Where a press on the button to skip goes.
    pub fn end_of_part(&self, s: &Snapshot) -> Option<f64> {
        self.part(s.time, s.duration)?.to
    }

    /// The person chose: the next episode at once, or to stay with this one.
    pub fn settle(&mut self) {
        self.going = Going::Settled;
        self.offer = None;
    }

    /// When to follow again, if the player has no news before that.
    pub fn next_look(&self) -> Option<Duration> {
        let (Some(followed), Some(offer)) = (self.followed, self.offer) else {
            return None;
        };
        let wait = match (offer, self.going, self.inside) {
            // To where the next number shows.
            (Offer::Next(Some(shown)), Going::In(left), _) => {
                left.saturating_sub(Duration::from_secs(u64::from(shown).saturating_sub(1)))
            }
            (Offer::Skip { fresh: true, .. }, _, Some((_, since))) => {
                FRESH.saturating_sub(followed - since)
            }
            _ => return None,
        };
        Some(wait + Duration::from_millis(5))
    }

    /// The part the movie is in, if skipping it leads anywhere.
    fn part(&self, time: f64, length: f64) -> Option<Part> {
        let holds = |part: &&Part| {
            let ends = part.to.filter(|to| *to < length - REST_SEC);
            ends.is_some_and(|to| (part.from..to - NEARLY_OVER_SEC).contains(&time))
        };
        self.parts.iter().find(holds).copied()
    }

    /// Asks for the times of what's playing, once.
    fn look_up(&mut self, s: &Snapshot) {
        let about = s.source.as_ref().and_then(Source::about);
        let (None, Some(about), Some(waker)) = (&self.asked, about, &self.waker) else {
            return;
        };
        let Some(address) = address(&self.finder.service, about, s.duration) else {
            return;
        };
        self.asked = Some(address.clone());
        let (finder, came, waker) = (self.finder.clone(), self.came.clone(), waker.clone());
        let number = finder.asked.fetch_add(1, Ordering::Relaxed) + 1;
        let length = s.duration;
        std::thread::spawn(move || {
            let Some(json) = finder.find(&address, number) else {
                return;
            };
            *came.lock().unwrap() = Some((address, read(&json, length)));
            waker();
        });
    }
}

/// Whether the movie is running. At its end mpv stands still, and the room still says it plays.
fn goes_on(s: &Snapshot) -> bool {
    let room = s.room.as_ref();
    let status = room.and_then(|room| Some(room.playback.as_ref()?.status));
    if s.at_end {
        // Without the room's word there's nobody who could have paused it.
        return s.playing || room.is_none_or(|room| !room.online);
    }
    s.playing && !s.buffering && status != Some(Status::Waiting)
}

/// Where the last credits and scenes from the next episode start, if nothing comes after them.
fn tail(parts: &[Part], length: f64) -> Option<f64> {
    let mut start = length;
    let ends = |part: &&Part, start: f64| {
        matches!(part.kind, Kind::Credits | Kind::Preview)
            && part.from < start
            && part.to.is_none_or(|to| to >= start - REST_SEC)
    };
    while let Some(part) = parts.iter().find(|part| ends(part, start)) {
        start = part.from;
    }
    // Credits that take half the episode are a mistake.
    (length / 2.0..length).contains(&start).then_some(start)
}

// ---- asking the service ----

struct Finder {
    service: String,
    allow_private: bool,
    cache: DiskCache,
    fetch: Fetch,
    /// Counts what was asked for. Only the last is still wanted.
    asked: AtomicU32,
}

impl Finder {
    /// What the service says, or said lately. None when it can't be had.
    fn find(&self, address: &str, number: u32) -> Option<Vec<u8>> {
        let kept = self.cache.get(address);
        if let Some((json, age)) = &kept {
            let is_empty = read(json, 0.0).is_empty();
            let stays = if is_empty { UNKNOWN_STAYS } else { KNOWN_STAYS };
            if *age < stays {
                return kept.map(|(json, _)| json);
            }
        }
        let mut waits = TRY_AGAIN.iter();
        loop {
            if let Some(json) = self.ask(address) {
                self.cache.set(address, &json);
                return Some(json);
            }
            if kept.is_some() {
                return kept.map(|(json, _)| json);
            }
            std::thread::sleep(*waits.next()?);
            if self.asked.load(Ordering::Relaxed) != number {
                return None;
            }
        }
    }

    fn ask(&self, address: &str) -> Option<Vec<u8>> {
        let ask = Ask {
            timeout: TIMEOUT,
            range: None,
        };
        let answer = web::request(address, ask, self.allow_private, &self.fetch).ok()?;
        match answer.status {
            200..300 => {}
            // It doesn't have this one.
            400 | 404 | 422 => return Some(b"{}".to_vec()),
            _ => return None,
        }
        let mut json = Vec::new();
        let mut body = answer.body.take(MOST_BYTES as u64);
        body.read_to_end(&mut json).ok()?;
        // Something else than an answer, such as a hotel's sign-in page.
        serde_json::from_slice::<Answer>(&json).ok()?;
        Some(json)
    }
}

/// Where to ask for a title's times. None when it isn't known by an IMDb id.
fn address(service: &str, about: &TitleRef, length: f64) -> Option<String> {
    let mut parts = about.id.split(':');
    let id = parts.next()?;
    let digits = id.strip_prefix("tt")?;
    if !(5..=10).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = |part: &str| part.parse::<u32>().ok();
    let episode = match (parts.next(), parts.next(), parts.next()) {
        (None, ..) if about.kind == "movie" => String::new(),
        (Some(season), Some(episode), None) => {
            format!("&season={}&episode={}", number(season)?, number(episode)?)
        }
        _ => return None,
    };
    // To the second, so the same file has the same address.
    let length = length.round() as u64 * 1000;
    Some(format!(
        "{service}?imdb_id={id}{episode}&duration_ms={length}&details=true"
    ))
}

#[derive(Deserialize)]
struct Answer {
    intro: Option<Vec<Span>>,
    recap: Option<Vec<Span>>,
    credits: Option<Vec<Span>>,
    preview: Option<Vec<Span>>,
    /// How long the version is that these are for.
    group_duration_ms: Option<f64>,
}

#[derive(Deserialize)]
struct Span {
    /// None for the start of the movie.
    start_ms: Option<f64>,
    /// None for its end.
    end_ms: Option<f64>,
}

/// The parts of a movie this long, by where they start. No length means any.
fn read(json: &[u8], length: f64) -> Vec<Part> {
    let Ok(answer) = serde_json::from_slice::<Answer>(json) else {
        return Vec::new();
    };
    let theirs = answer.group_duration_ms.map(|ms| ms / 1000.0);
    let is_other_cut = theirs.is_some_and(|theirs| (theirs - length).abs() > OTHER_CUT_SEC);
    if length > 0.0 && is_other_cut {
        return Vec::new();
    }
    let kinds = [
        (Kind::Recap, answer.recap),
        (Kind::Intro, answer.intro),
        (Kind::Credits, answer.credits),
        (Kind::Preview, answer.preview),
    ];
    let mut parts: Vec<Part> = Vec::new();
    for (kind, spans) in kinds {
        for span in spans.into_iter().flatten() {
            let from = span.start_ms.unwrap_or(0.0) / 1000.0;
            let to = span.end_ms.map(|ms| ms / 1000.0);
            let is_whole = match to {
                Some(to) => from >= 0.0 && to - from >= SHORTEST_SEC,
                // An opening doesn't last till the end.
                None => from > 0.0 && matches!(kind, Kind::Credits | Kind::Preview),
            };
            if is_whole && (length <= 0.0 || from < length) {
                parts.push(Part { kind, from, to });
            }
        }
    }
    parts.sort_by(|a, b| a.from.total_cmp(&b.from));
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::Answer as Page;
    use std::sync::atomic::AtomicU16;

    const LENGTH: f64 = 1400.0;
    const TIMES: &str = r#"{
        "tvdb_id": 81189, "type": "tv", "season": 5, "episode": 16, "group_duration_ms": 1401000,
        "recap": [{"start_ms": null, "end_ms": 40000}],
        "intro": [{"start_ms": 60000, "end_ms": 90000, "confidence": 0.9}],
        "credits": [{"start_ms": 1300000, "end_ms": 1370000}],
        "preview": [{"start_ms": 1370000, "end_ms": null}]
    }"#;

    fn episode(id: &str) -> Source {
        Source::Url {
            url: format!("https://films.test/{id}.mkv"),
            title: None,
            about: Some(TitleRef {
                kind: "series".into(),
                id: id.into(),
            }),
        }
    }

    fn at(time: f64) -> Snapshot {
        Snapshot {
            source: Some(episode("tt0903747:5:16")),
            loaded: true,
            playing: true,
            duration: LENGTH,
            time,
            ..Snapshot::default()
        }
    }

    const AROUND: Around = Around {
        skips: true,
        has_next: true,
        by_itself: true,
        busy: false,
    };

    fn skips(json: &str) -> (Skips, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let fetch: Fetch = Arc::new(|_, _| Err("Nobody asks here".into()));
        let mut skips = Skips::new(folder.path(), fetch);
        // As after the answer came.
        skips.follow(&at(0.0), AROUND, Instant::now());
        skips.parts = read(json.as_bytes(), LENGTH);
        (skips, folder)
    }

    fn page(status: u16, body: &str) -> Page {
        Page {
            status,
            location: None,
            kind: "application/json".into(),
            name: None,
            whole: None,
            body: Box::new(std::io::Cursor::new(body.as_bytes().to_vec())),
        }
    }

    fn shown(skips: &mut Skips, s: &Snapshot, now: Instant) -> Option<&'static str> {
        assert!(!skips.follow(s, AROUND, now));
        match skips.offer {
            Some(Offer::Skip { kind, .. }) => Some(kind.button()),
            Some(Offer::Next(_)) => Some("Next"),
            None => None,
        }
    }

    #[test]
    fn asks_by_imdb_id_and_length() {
        let about = |kind: &str, id: &str| TitleRef {
            kind: kind.into(),
            id: id.into(),
        };
        let ask = |kind, id| address("https://times.test/media", &about(kind, id), 1400.4);
        assert_eq!(
            ask("series", "tt0903747:5:16").as_deref(),
            Some(
                "https://times.test/media?imdb_id=tt0903747&season=5&episode=16\
                 &duration_ms=1400000&details=true"
            )
        );
        assert_eq!(
            ask("movie", "tt0056923").as_deref(),
            Some("https://times.test/media?imdb_id=tt0056923&duration_ms=1400000&details=true")
        );
        for (kind, id) in [
            ("series", "tt0903747"),
            ("series", "kitsu:1:2"),
            ("series", "tt0903747:5:x"),
            ("series", "tt0903747&x=1:5:16"),
            ("movie", "check:1"),
        ] {
            assert_eq!(ask(kind, id), None, "{id}");
        }
    }

    #[test]
    fn reads_only_what_makes_sense() {
        let kinds = |json: &str| -> Vec<Kind> {
            let parts = read(json.as_bytes(), LENGTH);
            parts.iter().map(|part| part.kind).collect()
        };
        assert_eq!(
            kinds(TIMES),
            [Kind::Recap, Kind::Intro, Kind::Credits, Kind::Preview]
        );
        // Too short, backwards, to the very end, and after the end.
        let odd = r#"{"intro": [
            {"start_ms": 1000, "end_ms": 2000}, {"start_ms": 9000, "end_ms": 1000},
            {"start_ms": 1000, "end_ms": null}, {"start_ms": 1500000, "end_ms": 1600000}
        ], "recap": null}"#;
        assert_eq!(kinds(odd), []);
        assert_eq!(kinds("Sign in to the hotel's Wi-Fi"), []);
        let other_cut = TIMES.replace("1401000", "1560000");
        assert_eq!(kinds(&other_cut), []);
    }

    #[test]
    fn reads_the_services_own_answer() {
        // Shaped as for Attack on Titan, season 1, episode 5, in December 2026.
        let json = r#"{"tvdb_id":267440,"type":"tv","season":1,"episode":5,
            "group_duration_ms":1447000,
            "intro":[{"start_ms":52000,"end_ms":144000,"confidence":0.85,"submission_count":9}],
            "recap":[{"start_ms":0,"end_ms":0,"confidence":0.6,"submission_count":1}],
            "credits":[{"start_ms":1341000,"end_ms":1431000,"confidence":0.9,"submission_count":9}],
            "preview":[{"start_ms":1431000,"end_ms":null,"confidence":0.9,"submission_count":4}]}"#;
        let parts = read(json.as_bytes(), 1447.0);
        let kinds: Vec<Kind> = parts.iter().map(|part| part.kind).collect();
        assert_eq!(kinds, [Kind::Intro, Kind::Credits, Kind::Preview]);
        assert_eq!(tail(&parts, 1447.0), Some(1341.0));
    }

    #[test]
    fn offers_to_skip_while_a_part_plays() {
        let (mut skips, _folder) = skips(TIMES);
        let now = Instant::now();
        assert_eq!(shown(&mut skips, &at(10.0), now), Some("Skip recap"));
        assert_eq!(skips.end_of_part(&at(10.0)), Some(40.0));
        assert_eq!(shown(&mut skips, &at(39.5), now), None);
        assert_eq!(shown(&mut skips, &at(50.0), now), None);
        assert_eq!(shown(&mut skips, &at(60.0), now), Some("Skip intro"));
        assert_eq!(skips.end_of_part(&at(60.0)), Some(90.0));
        assert_eq!(shown(&mut skips, &at(90.0), now), None);
    }

    #[test]
    fn the_button_is_only_fresh_at_first() {
        let (mut skips, _folder) = skips(TIMES);
        let start = Instant::now();
        let fresh = |skips: &Skips| matches!(skips.offer, Some(Offer::Skip { fresh: true, .. }));
        skips.follow(&at(60.0), AROUND, start);
        assert!(fresh(&skips));
        let wait = skips.next_look().unwrap();
        skips.follow(&at(70.0), AROUND, start + wait);
        assert!(skips.offer.is_some() && !fresh(&skips));
        assert_eq!(skips.next_look(), None);
        // They went back to before it.
        skips.follow(&at(50.0), AROUND, start + wait);
        skips.follow(&at(60.0), AROUND, start + wait);
        assert!(fresh(&skips));
    }

    #[test]
    fn goes_on_to_the_next_episode_in_the_credits() {
        let (mut skips, _folder) = skips(TIMES);
        let start = Instant::now();
        let after = |sec| start + Duration::from_secs(sec);
        assert_eq!(shown(&mut skips, &at(1299.0), start), None);
        assert!(!skips.follow(&at(1300.0), AROUND, start));
        assert_eq!(skips.offer, Some(Offer::Next(Some(10))));
        assert!(!skips.follow(&at(1304.0), AROUND, after(4)));
        assert_eq!(skips.offer, Some(Offer::Next(Some(6))));
        assert_eq!(skips.next_look(), Some(Duration::from_millis(1005)));
        assert!(skips.follow(&at(1310.0), AROUND, after(10)));
        assert_eq!(skips.offer, None);
        // Only once, whatever becomes of it.
        assert!(!skips.follow(&at(1330.0), AROUND, after(30)));
        assert_eq!(
            skips.offer,
            Some(Offer::Skip {
                kind: Kind::Credits,
                fresh: true
            })
        );
    }

    #[test]
    fn doesnt_count_while_the_movie_stands_still_or_the_person_is_busy() {
        let (mut skips, _folder) = skips(TIMES);
        let start = Instant::now();
        let after = |sec| start + Duration::from_secs(sec);
        skips.follow(&at(1300.0), AROUND, start);
        let paused = Snapshot {
            playing: false,
            ..at(1302.0)
        };
        skips.follow(&at(1302.0), AROUND, after(2));
        assert!(!skips.follow(&paused, AROUND, after(60)));
        assert_eq!(skips.offer, Some(Offer::Next(Some(8))));
        let busy = Around {
            busy: true,
            ..AROUND
        };
        assert!(!skips.follow(&at(1310.0), busy, after(120)));
        assert_eq!(skips.offer, Some(Offer::Next(Some(8))));
        // Back into the episode, and there again: it starts over.
        assert_eq!(shown(&mut skips, &at(1000.0), after(121)), None);
        assert!(!skips.follow(&at(1300.0), AROUND, after(300)));
        assert_eq!(skips.offer, Some(Offer::Next(Some(10))));
    }

    #[test]
    fn staying_lasts_until_something_else_plays() {
        let (mut skips, _folder) = skips(TIMES);
        let start = Instant::now();
        let after = |sec| start + Duration::from_secs(sec);
        skips.follow(&at(1300.0), AROUND, start);
        skips.settle();
        let ended = Snapshot {
            at_end: true,
            ..at(LENGTH)
        };
        assert!(!skips.follow(&ended, AROUND, after(100)));
        assert_eq!(skips.offer, None);
        let next = Snapshot {
            source: Some(episode("tt0903747:5:17")),
            ..ended
        };
        assert!(!skips.follow(&next, AROUND, after(101)));
        assert_eq!(skips.offer, Some(Offer::Next(Some(10))));
    }

    #[test]
    fn without_times_the_next_episode_comes_at_the_end() {
        let (mut skips, _folder) = skips("{}");
        let start = Instant::now();
        assert_eq!(shown(&mut skips, &at(1390.0), start), None);
        let ended = Snapshot {
            at_end: true,
            ..at(LENGTH)
        };
        assert_eq!(shown(&mut skips, &ended, start), Some("Next"));
        assert!(skips.follow(&ended, AROUND, start + COUNTS));
    }

    #[test]
    fn asked_not_to_it_waits_for_a_press() {
        let (mut skips, _folder) = skips(TIMES);
        let start = Instant::now();
        let asks = Around {
            by_itself: false,
            ..AROUND
        };
        skips.follow(&at(1300.0), asks, start);
        assert!(!skips.follow(&at(1360.0), asks, start + Duration::from_secs(60)));
        assert_eq!(skips.offer, Some(Offer::Next(None)));
        assert_eq!(skips.next_look(), None);
    }

    #[test]
    fn a_friend_skips_the_credits_but_not_to_the_very_end() {
        let (mut skips, _folder) = skips(TIMES);
        let friend = Around {
            has_next: false,
            ..AROUND
        };
        skips.follow(&at(1300.0), friend, Instant::now());
        assert_eq!(skips.end_of_part(&at(1300.0)), Some(1370.0));
        assert!(skips.offer.is_some());
        skips.follow(&at(1375.0), friend, Instant::now());
        assert_eq!(skips.offer, None);
    }

    #[test]
    fn a_scene_after_the_credits_isnt_passed_over() {
        let parts = |json: &str| read(json.as_bytes(), LENGTH);
        let scene = r#"{"credits": [{"start_ms": 1200000, "end_ms": 1300000}]}"#;
        assert_eq!(tail(&parts(scene), LENGTH), None);
        assert_eq!(tail(&parts(TIMES), LENGTH), Some(1300.0));
        let two = r#"{"credits": [{"start_ms": 1200000, "end_ms": 1300000},
            {"start_ms": 1350000, "end_ms": 1392000}]}"#;
        assert_eq!(tail(&parts(two), LENGTH), Some(1350.0));
        let mistake = r#"{"credits": [{"start_ms": 60000, "end_ms": null}]}"#;
        assert_eq!(tail(&parts(mistake), LENGTH), None);
    }

    #[test]
    fn asks_once_and_keeps_the_answer() {
        let folder = tempfile::tempdir().unwrap();
        let (status, times) = (Arc::new(AtomicU16::new(200)), Arc::new(AtomicU32::new(0)));
        let (says, counts) = (status.clone(), times.clone());
        let fetch: Fetch = Arc::new(move |_, _| {
            counts.fetch_add(1, Ordering::Relaxed);
            Ok(page(says.load(Ordering::Relaxed), TIMES))
        });
        let mut skips = Skips::new(folder.path(), fetch.clone());
        let (heard, news) = std::sync::mpsc::channel();
        let heard = Mutex::new(heard);
        skips.start(Arc::new(move || heard.lock().unwrap().send(()).unwrap()));
        let now = Instant::now();
        skips.follow(&at(60.0), AROUND, now);
        news.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!(shown(&mut skips, &at(60.0), now), Some("Skip intro"));
        skips.follow(&at(61.0), AROUND, now);
        assert_eq!(times.load(Ordering::Relaxed), 1);
        let without = Around {
            skips: false,
            ..AROUND
        };
        skips.follow(&at(61.0), without, now);
        assert_eq!((skips.offer, &skips.asked), (None, &None));
        skips.follow(&at(61.0), AROUND, now);

        // Kept for the next time, also what it doesn't have.
        let address = skips.asked.clone().unwrap();
        assert!(skips.finder.find(&address, 1).is_some());
        assert_eq!(times.load(Ordering::Relaxed), 1);
        status.store(404, Ordering::Relaxed);
        for _ in 0..2 {
            assert_eq!(
                skips.finder.find("https://times.test/none", 1).unwrap(),
                b"{}"
            );
        }
        assert_eq!(times.load(Ordering::Relaxed), 2);
        // Too much asked, which says nothing about the title.
        status.store(429, Ordering::Relaxed);
        assert_eq!(skips.finder.ask("https://times.test/busy"), None);
        assert!(skips.finder.cache.get("https://times.test/busy").is_none());
    }
}
