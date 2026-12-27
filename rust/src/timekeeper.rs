//! Times subtitles to the open movie, on a thread of its own: by the movie's own subtitles when
//! it has some, and else by the speech in its sound. A movie that's still arriving is listened to
//! as far as it's here, and one that's played from a link as far as mpv has it in memory. When
//! that's too little to go by, other subtitles for the movie help. Nothing else is downloaded for
//! it but the movie's index, which mpv needs too.

use crate::align::{Alignment, HeardLine, Kind, Reference, Span, align};
use crate::listen::listen;
use crate::movie_index::own_lines;
use crate::mpv::{ByteStream, Mpv, OpenStream, Opened};
use crate::others::{Other, Others, SURE, Verdict};
use crate::subtitles::Language;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Movies are listened to in parts this long.
const PART_SEC: f64 = 180.0;
/// So many parts from all over the movie are enough, unless they disagree.
const SAMPLES: usize = 8;
/// Parts that disagree by less are the same cut.
const SAME_SEC: f64 = 0.3;
/// Less sound than this isn't worth anything.
const LEAST_SEC: f64 = 30.0;
/// How soon a movie that's still arriving is looked at again.
const LOOK_AGAIN: Duration = Duration::from_secs(10);
/// So much more has to be heard before more of the other subtitles are worth getting.
const MORE_SEC: f64 = 90.0;
/// How far from the end of what's in memory is safe to read.
const EDGE_SEC: f64 = 1.0;
/// Whole pictures are at most this far apart.
const MOST_BEFORE_SEC: f64 = 60.0;
/// The movie's own subtitle tracks to compare with at most.
const MOST_TRACKS: usize = 6;

/// The movie's file on this PC, as far as it's here.
pub struct Parts {
    pub path: PathBuf,
    pub size: u64,
    /// How many bytes there are from this place on, as far as it's worth knowing.
    pub from: Box<dyn Fn(u64) -> u64 + Send>,
}

/// The movie, for reading beside mpv.
pub struct Movie {
    pub length: f64,
    /// It has subtitles of its own.
    pub has_lines: bool,
    /// Reads any of it, and may wait for a part to arrive.
    pub open: Box<dyn FnOnce() -> Option<Opened> + Send>,
    /// None for one that isn't on this PC.
    pub parts: Arc<dyn Fn() -> Option<Parts> + Send + Sync>,
    /// For one that's played from a link.
    pub loaded: Option<Loaded>,
    pub scratch: PathBuf,
}

type SaveStretch = Box<dyn Fn(Span, &Path) -> bool + Send>;

/// What mpv has in memory of a movie that isn't on this PC.
pub struct Loaded {
    /// From when to when.
    pub ranges: Box<dyn Fn() -> Vec<Span> + Send>,
    /// Writes a stretch of that to a file, which ends where the stretch does but may start earlier.
    pub save: SaveStretch,
}

impl Loaded {
    /// What this player has read of its movie, ahead and behind.
    pub fn by(mpv: &Mpv) -> Loaded {
        let (player, saver) = (mpv.clone(), mpv.clone());
        Loaded {
            ranges: Box::new(move || {
                let state = player.text("demuxer-cache-state").unwrap_or_default();
                let state: serde_json::Value = serde_json::from_str(&state).unwrap_or_default();
                let ranges = state["seekable-ranges"].as_array().into_iter().flatten();
                ranges
                    .filter_map(|range| Some((range["start"].as_f64()?, range["end"].as_f64()?)))
                    .collect()
            }),
            save: Box::new(move |(from, to), file| {
                let (from, to) = (format!("{from:.3}"), format!("{to:.3}"));
                let file = file.to_string_lossy();
                saver.command(&["dump-cache", &from, &to, &file]).is_ok()
            }),
        }
    }
}

/// Subtitles to time.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    /// To tell the answers apart.
    pub number: u32,
    pub id: String,
    pub language: Language,
    pub lines: Vec<Span>,
    /// The line that the person pressed as they heard it. They go by that, whatever else fits.
    pub heard: Option<HeardLine>,
}

impl Chosen {
    /// Whether this goes with the line that was heard, if one was. `near` is what the sound around
    /// it says.
    fn allows(&self, found: &Alignment, near: Option<&Alignment>) -> bool {
        let Some(heard) = &self.heard else {
            return true;
        };
        heard.allows(found)
            && near.is_none_or(|near| (found.at(heard.line) - near.at(heard.line)).abs() < SAME_SEC)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Comparing or listening.
    Working,
    /// More of the movie has to arrive first.
    Waiting,
    /// How they go with the movie, and whether all that's needed of it was compared.
    Found(Alignment, bool),
    /// Other subtitles for the movie would help: `Timekeeper::others` waits for some.
    WantsOthers,
    /// There's nothing to go by, or the subtitles go with nothing in it. These in the same language
    /// do, if there are any.
    NotFound(Option<String>),
}

enum Ask {
    Time(Chosen),
    /// Some of the others, and whether there are more.
    Others(Vec<Other>, bool),
}

type Cancel = Box<dyn Fn() + Send + Sync>;

pub struct Timekeeper {
    asks: Sender<Ask>,
    stop: Arc<AtomicBool>,
    reading: Arc<Mutex<Option<Cancel>>>,
}

impl Timekeeper {
    /// `tell` hears how it goes for the subtitles with a number, maybe more than once.
    pub fn start(movie: Movie, tell: impl Fn(u32, Outcome) + Send + 'static) -> Timekeeper {
        let (asks, asked) = channel();
        let (stop, reading) = (Arc::new(AtomicBool::new(false)), Arc::default());
        let work = Work {
            heard: Heard::new(movie.length),
            movie_length: movie.length,
            parts: movie.parts,
            loaded: movie.loaded,
            others: Others::default(),
            asks_for: AsksFor::More,
            heard_then: None,
            scratch: movie.scratch,
            stop: stop.clone(),
            tell: Box::new(tell),
        };
        let (open, has_lines) = (movie.open, movie.has_lines);
        let cancel = Arc::clone(&reading);
        std::thread::spawn(move || work.run(open, has_lines, &cancel, &asked));
        Timekeeper {
            asks,
            stop,
            reading,
        }
    }

    /// Times these lines, instead of what was asked before.
    pub fn time(&self, chosen: Chosen) {
        self.asks.send(Ask::Time(chosen)).ok();
    }

    /// What `Outcome::WantsOthers` asked for. `more` says whether there are more to ask for.
    pub fn others(&self, others: Vec<Other>, more: bool) {
        self.asks.send(Ask::Others(others, more)).ok();
    }
}

impl Drop for Timekeeper {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(cancel) = &*self.reading.lock().unwrap() {
            cancel();
        }
    }
}

struct Work {
    heard: Heard,
    movie_length: f64,
    parts: Arc<dyn Fn() -> Option<Parts> + Send + Sync>,
    loaded: Option<Loaded>,
    others: Others,
    asks_for: AsksFor,
    /// How much had been listened to when others were asked for last.
    heard_then: Option<f64>,
    scratch: PathBuf,
    stop: Arc<AtomicBool>,
    tell: Box<dyn Fn(u32, Outcome) + Send>,
}

/// Where getting other subtitles stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum AsksFor {
    More,
    /// They're on their way.
    Asked,
    /// There are no more.
    Nothing,
}

/// What came in while working.
enum News {
    /// Something else is to be timed.
    Next(Chosen),
    /// More others to compare with.
    Others,
    None,
    /// Nobody listens anymore.
    Gone,
}

impl Work {
    fn run(
        mut self,
        open: Box<dyn FnOnce() -> Option<Opened> + Send>,
        has_lines: bool,
        reading: &Mutex<Option<Cancel>>,
        asked: &Receiver<Ask>,
    ) {
        let Some(mut chosen) = self.wait_for_next(asked) else {
            return;
        };
        (self.tell)(chosen.number, Outcome::Working);
        let own = if has_lines {
            self.read_index(open, reading)
        } else {
            Vec::new()
        };
        loop {
            // The newest one counts.
            while let News::Next(newer) = self.news(asked, Duration::ZERO) {
                chosen = newer;
            }
            let next = self.time(&chosen, &own, asked);
            match next.or_else(|| self.wait_for_next(asked)) {
                Some(next) => chosen = next,
                None => return,
            }
        }
    }

    fn wait_for_next(&mut self, asked: &Receiver<Ask>) -> Option<Chosen> {
        loop {
            match asked.recv().ok()? {
                Ask::Time(chosen) => return Some(chosen),
                Ask::Others(others, more) => self.take_in(others, more),
            }
        }
    }

    fn news(&mut self, asked: &Receiver<Ask>, wait: Duration) -> News {
        match asked.recv_timeout(wait) {
            Ok(Ask::Time(chosen)) => News::Next(chosen),
            Ok(Ask::Others(others, more)) => {
                self.take_in(others, more);
                News::Others
            }
            Err(RecvTimeoutError::Timeout) => News::None,
            Err(RecvTimeoutError::Disconnected) => News::Gone,
        }
    }

    fn take_in(&mut self, others: Vec<Other>, more: bool) {
        self.others.add(others);
        self.asks_for = if more {
            AsksFor::More
        } else {
            AsksFor::Nothing
        };
    }

    fn read_index(
        &self,
        open: Box<dyn FnOnce() -> Option<Opened> + Send>,
        reading: &Mutex<Option<Cancel>>,
    ) -> Vec<Reference> {
        let Some((mut movie, cancel)) = open() else {
            return Vec::new();
        };
        *reading.lock().unwrap() = Some(cancel);
        if self.stop.load(Ordering::Relaxed) {
            return Vec::new();
        }
        let own = own_lines(&mut *movie, self.movie_length);
        *reading.lock().unwrap() = None;
        own.unwrap_or_default()
    }

    /// Returns what's asked next, if that comes before this is done.
    fn time(
        &mut self,
        chosen: &Chosen,
        own: &[Reference],
        asked: &Receiver<Ask>,
    ) -> Option<Chosen> {
        let (number, lines) = (chosen.number, &chosen.lines);
        (self.tell)(number, Outcome::Working);
        for track in own.iter().take(MOST_TRACKS) {
            let found = align(lines, track).filter(Alignment::is_certain);
            if let Some(found) = found.filter(|found| chosen.allows(found, None)) {
                (self.tell)(number, Outcome::Found(found, true));
                return None;
            }
        }
        let mut last: Option<Alignment> = None;
        // What's said around the line that was heard, once that's clear.
        let mut near: Option<Alignment> = None;
        let mut told_waiting = false;
        // Whether there's something new to compare with.
        let mut look = true;
        let mut fits_not = false;
        loop {
            if look && !self.heard.spans.is_empty() {
                if let (Some(heard), None) = (&chosen.heard, &near) {
                    near = heard.align(lines, &self.heard.reference());
                    if let Some(found) = &near {
                        (self.tell)(number, Outcome::Found(found.clone(), false));
                        last = near.clone();
                    } else if !told_waiting && !self.has_more_around(heard.at) {
                        // Where the press put them has to do, unless the rest of the movie helps.
                        (self.tell)(number, Outcome::Waiting);
                        told_waiting = true;
                    }
                }
                match self.compare(chosen) {
                    Verdict::Fits(found) if !chosen.allows(&found, near.as_ref()) => {}
                    Verdict::Fits(found) => {
                        fits_not = false;
                        if last.as_ref().is_none_or(|last| found.differs(last, lines)) {
                            (self.tell)(number, Outcome::Found(found.clone(), false));
                            last = Some(found);
                        }
                    }
                    // The person says that they do.
                    Verdict::FitsNot => fits_not = chosen.heard.is_none(),
                    Verdict::Unsure => {}
                }
                if fits_not && last.is_none() {
                    let covers = &self.heard.covers;
                    let instead = self.others.instead_of(&chosen.id, chosen.language, covers);
                    if instead.is_some() || self.asks_for == AsksFor::Nothing {
                        (self.tell)(number, Outcome::NotFound(instead));
                        return None;
                    }
                }
            }
            let settled = last.as_ref().is_some_and(|last| last.spread() < SAME_SEC);
            let is_done =
                self.heard.is_enough(settled) || self.loaded.is_none() && (self.parts)().is_none();
            let others_help = !self.heard.spans.is_empty() && self.asks_for != AsksFor::Nothing;
            if is_done && (last.is_some() || !others_help) {
                break;
            }
            look = false;
            if !is_done {
                // A few at a time, as comparing takes a moment too.
                for _ in 0..if last.is_none() { 2 } else { 4 } {
                    let Some(is_new) = self.hear_more(settled, chosen.heard) else {
                        break;
                    };
                    look |= is_new;
                    if self.stop.load(Ordering::Relaxed) {
                        return None;
                    }
                    // Others were picked: what's been heard may tell about those already.
                    match self.news(asked, Duration::ZERO) {
                        News::Next(next) => return Some(next),
                        News::Others => look = true,
                        News::None | News::Gone => {}
                    }
                }
            }
            if !look {
                self.ask_for_others(number, last.as_ref(), is_done || fits_not);
                if !told_waiting && last.is_none() && !is_done {
                    (self.tell)(number, Outcome::Waiting);
                    told_waiting = true;
                }
            }
            let wait = if look { Duration::ZERO } else { LOOK_AGAIN };
            match self.news(asked, wait) {
                News::Next(next) => return Some(next),
                News::Others => look = true,
                News::None => {}
                News::Gone => return None,
            }
        }
        let outcome = match last {
            Some(last) => Outcome::Found(last, true),
            None if chosen.heard.is_some() => Outcome::NotFound(None),
            None => {
                let covers = &self.heard.covers;
                Outcome::NotFound(self.others.instead_of(&chosen.id, chosen.language, covers))
            }
        };
        (self.tell)(number, outcome);
        None
    }

    /// How the chosen ones go with what was heard so far: by themselves if that's clear, or else
    /// through others.
    fn compare(&mut self, chosen: &Chosen) -> Verdict {
        let speech = self.heard.reference();
        let by_sound = align(&chosen.lines, &speech);
        let certain = by_sound.clone().filter(Alignment::is_certain);
        let is_clear = |found: &Alignment| found.certainty >= SURE || self.heard.is_enough(false);
        if self.others.is_empty() || certain.as_ref().is_some_and(is_clear) {
            return certain.map_or(Verdict::Unsure, Verdict::Fits);
        }
        self.others.listen(&speech);
        let covers = &self.heard.covers;
        let through = (self.others).judge(&chosen.id, &chosen.lines, by_sound.as_ref(), covers);
        match (through, certain) {
            (Verdict::Fits(found), _) | (_, Some(found)) => Verdict::Fits(found),
            (verdict, None) => verdict,
        }
    }

    /// Asks for other subtitles, when they'd help and more was heard since the last time. `at_once`
    /// says that hearing more doesn't matter.
    fn ask_for_others(&mut self, number: u32, last: Option<&Alignment>, at_once: bool) {
        let heard: f64 = self.heard.covers.iter().map(|part| part.1 - part.0).sum();
        let is_time = (self.heard_then).is_none_or(|then| at_once || heard - then >= MORE_SEC);
        let is_clear = last.is_some_and(|last| last.certainty >= SURE);
        if self.asks_for == AsksFor::More && heard > 0.0 && is_time && !is_clear {
            self.asks_for = AsksFor::Asked;
            self.heard_then = Some(heard);
            (self.tell)(number, Outcome::WantsOthers);
        }
    }

    /// Whether some of what's said around this moment is here and wasn't listened to yet.
    fn has_more_around(&self, at: f64) -> bool {
        if let Some(loaded) = &self.loaded {
            let ranges = around(&(loaded.ranges)(), at);
            return self.heard.next_loaded(&ranges).is_some();
        }
        (self.parts)().is_some_and(|parts| self.heard.next_around(at, &parts).is_some())
    }

    /// Listens to one more part, around the line that was heard first. Gives whether that brought
    /// something new, or None when there's nothing to listen to right now.
    fn hear_more(&mut self, settled: bool, line: Option<HeardLine>) -> Option<bool> {
        let at = line.map(|line| line.at);
        if let Some(loaded) = &self.loaded {
            let ranges = (loaded.ranges)();
            let around = at.and_then(|at| self.heard.next_loaded(&around(&ranges, at)));
            let part = around.or_else(|| self.heard.next_loaded(&ranges))?;
            let is_new = self
                .heard
                .hear_loaded(part, loaded, &self.scratch, &self.stop);
            return Some(is_new);
        }
        let parts = (self.parts)()?;
        let around = at.and_then(|at| self.heard.next_around(at, &parts));
        let part = around.or_else(|| self.heard.next(settled, &parts))?;
        let heard = self
            .heard
            .hear(part, &self.parts, &self.scratch, &self.stop);
        Some(heard)
    }
}

/// What there is of these from a part before this moment to a little after it.
fn around(ranges: &[Span], at: f64) -> Vec<Span> {
    let (from, to) = (at - PART_SEC, at + LEAST_SEC);
    let near = ranges.iter().filter(|range| range.0 < to && range.1 > from);
    near.map(|range| (range.0.max(from), range.1.min(to)))
        .collect()
}

/// The speech in the movie, as far as it's been listened to.
struct Heard {
    length: f64,
    spans: Vec<Span>,
    covers: Vec<Span>,
    /// For each part, how much of the movie was here when it was last tried, and whether that's
    /// done.
    tried: Vec<(u64, bool)>,
    /// Stretches without sound in what mpv had in memory.
    silent: Vec<Span>,
}

impl Heard {
    fn new(length: f64) -> Heard {
        Heard {
            length,
            spans: Vec::new(),
            covers: Vec::new(),
            tried: vec![(0, false); (length / PART_SEC).ceil() as usize],
            silent: Vec::new(),
        }
    }

    fn reference(&self) -> Reference {
        Reference {
            kind: Kind::Speech,
            spans: self.spans.clone(),
            covers: self.covers.clone(),
        }
    }

    /// The parts to listen to first, spread over the movie.
    fn samples(&self) -> impl Iterator<Item = usize> {
        let count = self.tried.len();
        // Every other one, then those between, so that the first few are far apart too.
        let order = (0..SAMPLES).step_by(2).chain((1..SAMPLES).step_by(2));
        let samples = order.map(move |i| (2 * i + 1) * count / (2 * SAMPLES));
        samples.filter(move |part| *part < count)
    }

    fn is_enough(&self, settled: bool) -> bool {
        // What was in memory counts for the parts it's of.
        let covers = |at: f64| {
            self.covers
                .iter()
                .any(|(from, to)| (*from..=*to).contains(&at))
        };
        let is_done = |part: usize| {
            let from = part as f64 * PART_SEC;
            let middle = from + PART_SEC.min(self.length - from) / 2.0;
            self.tried[part].1 || covers(middle)
        };
        if settled {
            self.samples().all(is_done)
        } else {
            (0..self.tried.len()).all(is_done)
        }
    }

    /// The next part to listen to that's likely here.
    fn next(&self, settled: bool, parts: &Parts) -> Option<usize> {
        let samples = self.samples();
        let rest = (0..self.tried.len()).filter(|_| !settled);
        samples
            .chain(rest)
            .find(|part| self.is_worth_it(*part, parts))
    }

    /// The part with this moment, or the one before it, which was just played.
    fn next_around(&self, at: f64, parts: &Parts) -> Option<usize> {
        let part = (at.max(0.0) / PART_SEC) as usize;
        let both = [Some(part), part.checked_sub(1)].into_iter().flatten();
        both.filter(|part| *part < self.tried.len())
            .find(|part| self.is_worth_it(*part, parts))
    }

    /// Whether more of it is here than when it was last tried.
    fn is_worth_it(&self, part: usize, parts: &Parts) -> bool {
        let (size, done) = self.tried[part];
        !done && self.bytes_here(part, parts) > size
    }

    /// How many bytes around a part are here, or 0 when some aren't. Where a part is in the file
    /// is a guess: some scenes take more room than others.
    fn bytes_here(&self, part: usize, parts: &Parts) -> u64 {
        let place = |sec: f64| (sec / self.length).clamp(0.0, 1.0) * parts.size as f64;
        let from = place(part as f64 * PART_SEC);
        let to = place((part + 1) as f64 * PART_SEC);
        let mut at = (from - 0.005 * parts.size as f64).max(0.0) as u64;
        let to = (to + 0.005 * parts.size as f64).min(parts.size as f64) as u64;
        let first = at;
        while at < to {
            match (parts.from)(at) {
                0 => return 0,
                here => at += here,
            }
        }
        // A part that failed is tried again once more came in after it.
        while at < parts.size && at - first < parts.size / 5 {
            match (parts.from)(at) {
                0 => break,
                here => at += here,
            }
        }
        at - first
    }

    /// The longest stretch in mpv's memory that wasn't listened to, if it's worth it.
    fn next_loaded(&self, ranges: &[Span]) -> Option<Span> {
        let mut known: Vec<Span> = self.covers.iter().chain(&self.silent).copied().collect();
        known.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut new: Vec<Span> = Vec::new();
        for (from, to) in ranges {
            let (mut from, to) = (from.max(0.0), to - EDGE_SEC);
            for (start, end) in &known {
                if *end > from && *start < to {
                    new.push((from, *start));
                    from = *end;
                }
            }
            new.push((from, to));
        }
        let longest = new
            .into_iter()
            .max_by(|a, b| (a.1 - a.0).total_cmp(&(b.1 - b.0)));
        let (from, to) = longest.filter(|(from, to)| to - from >= LEAST_SEC)?;
        Some((from, to.min(from + PART_SEC)))
    }

    /// Whether there's something new to compare with.
    fn hear_loaded(
        &mut self,
        (from, to): Span,
        loaded: &Loaded,
        scratch: &Path,
        stop: &AtomicBool,
    ) -> bool {
        let saved = scratch.with_extension("mkv");
        let heard = (loaded.save)((from, to), &saved)
            .then(|| {
                let movie = saved.clone();
                let open: OpenStream = Box::new(move || {
                    let stream = PartStream::open(whole_file(&movie)?)?;
                    Some((
                        Box::new(stream) as Box<dyn ByteStream>,
                        Box::new(|| ()) as Cancel,
                    ))
                });
                listen(open, 0.0, to - from + MOST_BEFORE_SEC, scratch, stop)
            })
            .flatten();
        std::fs::remove_file(&saved).ok();
        let Some((spans, length)) = heard.filter(|(_, length)| *length >= (to - from) * 0.9) else {
            self.silent.push((from, to));
            return false;
        };
        // It starts at a whole picture before the stretch, and ends with it.
        let start = to - length;
        let spans = spans.into_iter().map(|(a, b)| (a + start, b + start));
        self.spans.extend(spans.filter(|span| span.0 >= from));
        self.covers.push((from, to));
        self.spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        true
    }

    /// Whether there's something new to compare with.
    fn hear(
        &mut self,
        part: usize,
        parts: &Arc<dyn Fn() -> Option<Parts> + Send + Sync>,
        scratch: &Path,
        stop: &AtomicBool,
    ) -> bool {
        let Some(now) = parts() else { return false };
        let here = self.bytes_here(part, &now);
        let whole = (now.from)(0) >= now.size;
        let from = part as f64 * PART_SEC;
        let length = PART_SEC.min(self.length - from);
        let open = Arc::clone(parts);
        let open = Box::new(move || {
            let stream = PartStream::open(open()?)?;
            Some((
                Box::new(stream) as Box<dyn ByteStream>,
                Box::new(|| ()) as Cancel,
            ))
        });
        let heard = listen(open, from, length, scratch, stop);
        let until = heard.as_ref().map_or(from, |(_, until)| *until);
        let enough = until - from >= length.min(LEAST_SEC);
        // Some movies have less sound than picture.
        self.tried[part] = (here, whole || until - from > length - 1.0);
        if !enough || !(self.tried[part].1 || until - from > length / 2.0) {
            return false;
        }
        self.tried[part].1 = true;
        let (spans, until) = heard.unwrap_or_default();
        self.spans.extend(spans);
        self.covers.push((from, until));
        self.spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        true
    }
}

fn whole_file(path: &Path) -> Option<Parts> {
    let size = std::fs::metadata(path).ok()?.len();
    Some(Parts {
        path: path.into(),
        size,
        from: Box::new(move |at| size.saturating_sub(at)),
    })
}

/// Reads the movie's file, and stops where the rest hasn't arrived yet.
struct PartStream {
    file: std::fs::File,
    parts: Parts,
    at: u64,
}

impl PartStream {
    fn open(parts: Parts) -> Option<PartStream> {
        Some(PartStream {
            file: crate::own_files::open(&parts.path).ok()?,
            parts,
            at: 0,
        })
    }
}

impl ByteStream for PartStream {
    fn read(&mut self, buffer: &mut [u8]) -> Option<usize> {
        if self.at >= self.parts.size {
            return Some(0);
        }
        let here = (self.parts.from)(self.at).min(buffer.len() as u64) as usize;
        let read = self.file.read(&mut buffer[..here]).ok()?;
        self.at += read as u64;
        Some(read)
    }

    fn seek(&mut self, to: u64) -> bool {
        self.at = to;
        self.file.seek(SeekFrom::Start(to)).is_ok()
    }

    fn size(&self) -> u64 {
        self.parts.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file of which only these bytes are here.
    fn parts(size: u64, here: &'static [(u64, u64)]) -> Parts {
        Parts {
            path: PathBuf::new(),
            size,
            from: Box::new(move |at| {
                let run = here.iter().find(|(from, to)| (*from..*to).contains(&at));
                run.map_or(0, |(_, to)| to - at)
            }),
        }
    }

    /// What comes of timing these lines by this much of the movie, which is all there is.
    fn outcomes(chosen: &Chosen, spans: Vec<Span>, covers: Vec<Span>) -> Vec<Outcome> {
        let (tell, told) = channel();
        let mut work = Work {
            heard: Heard {
                spans,
                covers,
                ..Heard::new(7200.0)
            },
            movie_length: 7200.0,
            parts: Arc::new(|| None),
            loaded: None,
            others: Others::default(),
            asks_for: AsksFor::Nothing,
            heard_then: None,
            scratch: PathBuf::new(),
            stop: Arc::default(),
            tell: Box::new(move |_, outcome| tell.send(outcome).unwrap()),
        };
        let (_asks, asked) = channel();
        assert_eq!(work.time(chosen, &[], &asked), None);
        drop(work);
        told.iter().skip(1).collect()
    }

    #[test]
    fn goes_by_the_line_that_was_heard() {
        let lines = crate::align::tests::movie(8, 900);
        let real = crate::align::tests::moved(&lines, 1.0, 12.0);
        let part = |from: f64, to: f64| -> Vec<Span> {
            let within = |span: &&Span| span.0 >= from && span.1 <= to;
            real.iter().filter(within).copied().collect()
        };
        let line = lines.iter().find(|line| line.0 > 800.0).unwrap().0;
        let mut chosen = Chosen {
            number: 1,
            id: "1".into(),
            language: Language::English,
            lines: lines.clone(),
            heard: Some(HeardLine {
                line,
                at: line + 13.0,
            }),
        };
        // Said again at the end, as that's all there is.
        let told = outcomes(&chosen, part(720.0, 900.0), vec![(720.0, 900.0)]);
        let [Outcome::Found(first, false), .., Outcome::Found(last, true)] = &told[..] else {
            panic!("{told:?}");
        };
        for found in [first, last] {
            assert!((found.at(line) - line - 12.0).abs() < 0.05, "{found:?}");
        }
        // The movie would say otherwise, and the person heard it.
        let everything = (part(0.0, 7200.0), vec![(0.0, 7200.0)]);
        chosen.heard = Some(HeardLine {
            line,
            at: line + 50.0,
        });
        let told = outcomes(&chosen, everything.0.clone(), everything.1.clone());
        assert_eq!(told, [Outcome::Waiting, Outcome::NotFound(None)]);
        chosen.heard = None;
        let told = outcomes(&chosen, everything.0, everything.1);
        assert!(matches!(told.last(), Some(Outcome::Found(..))), "{told:?}");
    }

    #[test]
    fn listens_around_the_line_that_was_heard_first() {
        let mut heard = Heard::new(7200.0);
        let all = parts(1000, &[(0, 1000)]);
        assert_eq!(heard.next_around(1000.0, &all), Some(5));
        heard.tried[5].1 = true;
        assert_eq!(heard.next_around(1000.0, &all), Some(4));
        heard.tried[4].1 = true;
        assert_eq!(heard.next_around(1000.0, &all), None);
        assert_eq!(heard.next_around(10.0, &parts(1000, &[])), None);
        // Past the end, where the credits still have sound.
        assert_eq!(heard.next_around(7300.0, &all), Some(39));
        assert_eq!(
            around(&[(0.0, 500.0), (900.0, 2000.0)], 1000.0),
            [(900.0, 1030.0)]
        );
    }

    #[test]
    fn listens_all_over_the_movie_first() {
        let heard = Heard::new(7200.0);
        assert_eq!(heard.tried.len(), 40);
        let samples: Vec<usize> = heard.samples().collect();
        assert_eq!(samples, [2, 12, 22, 32, 7, 17, 27, 37]);
        assert_eq!(heard.next(false, &parts(1000, &[(0, 1000)])), Some(2));
        // Short movies have fewer parts than samples.
        let heard = Heard::new(400.0);
        assert!(heard.samples().all(|part| part < 3));
        assert!(!heard.is_enough(true));
        assert!(Heard::new(0.0).is_enough(false));
    }

    #[test]
    fn listens_to_what_is_here() {
        let mut heard = Heard::new(7200.0);
        assert_eq!(heard.next(false, &parts(1000, &[])), None);
        // The first tenth and the end: parts 0 to 3, of which part 2 is a sample.
        let some = parts(1000, &[(0, 100), (990, 1000)]);
        assert_eq!(heard.next(false, &some), Some(2));
        heard.tried[2].1 = true;
        assert_eq!(heard.next(true, &some), None);
        assert_eq!(heard.next(false, &some), Some(0));
        // One that couldn't be listened to waits for more.
        heard.tried[0].0 = heard.bytes_here(0, &some);
        assert_eq!(heard.next(false, &some), Some(1));
        assert_eq!(heard.next(false, &parts(1000, &[(0, 150)])), Some(0));
    }

    #[test]
    fn stops_reading_where_the_movie_does() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), [7; 100]).unwrap();
        let mut stream = PartStream::open(Parts {
            path: file.path().into(),
            ..parts(100, &[(0, 30), (60, 100)])
        })
        .unwrap();
        let mut buffer = [0; 50];
        assert_eq!(stream.read(&mut buffer), Some(30));
        assert_eq!(stream.read(&mut buffer), Some(0));
        assert!(stream.seek(60));
        assert_eq!(stream.read(&mut buffer), Some(40));
        assert_eq!((stream.read(&mut buffer), stream.size()), (Some(0), 100));
    }

    #[test]
    fn listens_to_what_is_in_memory() {
        let mut heard = Heard::new(1000.0);
        let next = |heard: &Heard, ranges: &[Span]| heard.next_loaded(ranges);
        assert_eq!(next(&heard, &[]), None);
        assert_eq!(next(&heard, &[(-0.04, 25.0)]), None);
        assert_eq!(next(&heard, &[(-0.04, 61.0)]), Some((0.0, 60.0)));
        heard.covers.push((0.0, 60.0));
        // Not the same again, and not too much at once.
        assert_eq!(next(&heard, &[(10.0, 80.0)]), None);
        assert_eq!(next(&heard, &[(10.0, 500.0)]), Some((60.0, 240.0)));
        // After a jump there's another place, and the part between two that are known.
        heard.covers.push((400.0, 580.0));
        let ranges = [(10.0, 95.0), (300.0, 620.0)];
        assert_eq!(next(&heard, &ranges), Some((300.0, 400.0)));
        heard.silent.push((300.0, 400.0));
        assert_eq!(next(&heard, &ranges), Some((580.0, 619.0)));
        assert!(!heard.is_enough(false));
        heard.covers.push((60.0, 1000.0));
        assert!(heard.is_enough(false));
    }

    #[test]
    #[ignore = "needs libmpv, and the recording check-timing.ps1 makes in BACKROW_FOLDER"]
    fn times_a_link_by_what_is_in_memory() {
        let folder = PathBuf::from(std::env::var_os("BACKROW_FOLDER").unwrap());
        let movie = folder.join("Spoken.mkv");
        let options = [
            ("config", "no"),
            ("vo", "null"),
            ("ao", "null"),
            ("cache", "yes"),
            ("idle", "yes"),
        ];
        let options = options.map(|(name, value)| (name.to_string(), value.to_string()));
        let mpv = Mpv::new(&options).unwrap();
        let open: OpenStream = Box::new(move || {
            let stream = PartStream::open(whole_file(&movie)?)?;
            Some((Box::new(stream), Box::new(|| ())))
        });
        mpv.serve("spoken", open).unwrap();
        mpv.command(&["loadfile", "spoken://movie"]).unwrap();

        let (tell, told) = channel();
        let movie = Movie {
            length: 600.0,
            has_lines: false,
            open: Box::new(|| None),
            parts: Arc::new(|| None),
            loaded: Some(Loaded::by(&mpv)),
            scratch: folder.join("link.pcm"),
        };
        let timekeeper = Timekeeper::start(movie, move |_, outcome| {
            tell.send(outcome).ok();
        });
        let text = std::fs::read_to_string(folder.join("Spoken.en.srt")).unwrap();
        timekeeper.time(Chosen {
            number: 1,
            id: "1".into(),
            language: Language::English,
            lines: crate::subtitles::when_said(&crate::subtitles::parse(&text)),
            heard: None,
        });
        let found = loop {
            match told.recv_timeout(Duration::from_secs(60)).unwrap() {
                Outcome::Found(found, _) => break found,
                Outcome::NotFound(_) => panic!("The subtitles weren't timed"),
                _ => {}
            }
        };
        println!("{found:?}");
        assert!((found.speed - 25.0 / (24000.0 / 1001.0)).abs() < 0.0005);
        assert!(found.pieces.len() == 1 && (found.pieces[0].offset - 8.0).abs() < 0.3);
        assert!(!folder.join("link.mkv").exists());
    }
}
