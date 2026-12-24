//! Times subtitles to the open movie, on a thread of its own: by the movie's own subtitles when
//! it has some, and else by the speech in its sound. A movie that's still arriving is listened to
//! as far as it's here. Nothing is downloaded for it but the movie's index, which mpv needs too.

use crate::align::{Alignment, Kind, Reference, Span, align};
use crate::listen::listen;
use crate::movie_index::own_lines;
use crate::mpv::{ByteStream, Opened};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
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
    pub scratch: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// Comparing or listening.
    Working,
    /// More of the movie has to arrive first.
    Waiting,
    /// How they go with the movie, and whether all that's needed of it was compared.
    Found(Alignment, bool),
    /// There's nothing to go by, or the subtitles go with nothing in it.
    NotFound,
}

type Cancel = Box<dyn Fn() + Send + Sync>;

pub struct Timekeeper {
    asks: Sender<(u32, Vec<Span>)>,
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
    pub fn time(&self, number: u32, lines: Vec<Span>) {
        self.asks.send((number, lines)).ok();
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
    scratch: PathBuf,
    stop: Arc<AtomicBool>,
    tell: Box<dyn Fn(u32, Outcome) + Send>,
}

impl Work {
    fn run(
        mut self,
        open: Box<dyn FnOnce() -> Option<Opened> + Send>,
        has_lines: bool,
        reading: &Mutex<Option<Cancel>>,
        asked: &Receiver<(u32, Vec<Span>)>,
    ) {
        let Ok(mut ask) = asked.recv() else { return };
        (self.tell)(ask.0, Outcome::Working);
        let own = if has_lines {
            self.read_index(open, reading)
        } else {
            Vec::new()
        };
        loop {
            // The newest one counts.
            while let Ok(newer) = asked.try_recv() {
                ask = newer;
            }
            let next = self.time(&ask, &own, asked);
            match next.or_else(|| asked.recv().ok()) {
                Some(next) => ask = next,
                None => return,
            }
        }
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
        (number, lines): &(u32, Vec<Span>),
        own: &[Reference],
        asked: &Receiver<(u32, Vec<Span>)>,
    ) -> Option<(u32, Vec<Span>)> {
        let tell = |outcome| (self.tell)(*number, outcome);
        tell(Outcome::Working);
        for track in own.iter().take(MOST_TRACKS) {
            let found = align(lines, track).filter(Alignment::is_certain);
            if let Some(found) = found {
                tell(Outcome::Found(found, true));
                return None;
            }
        }
        let mut last: Option<Alignment> = None;
        let mut told_waiting = false;
        let mut look = true;
        loop {
            if look && !self.heard.spans.is_empty() {
                let reference = self.heard.reference();
                let found = align(lines, &reference).filter(Alignment::is_certain);
                if let Some(found) = found
                    && last.as_ref().is_none_or(|last| found.differs(last, lines))
                {
                    (self.tell)(*number, Outcome::Found(found.clone(), false));
                    last = Some(found);
                }
            }
            let settled = last.as_ref().is_some_and(|last| last.spread() < SAME_SEC);
            if self.heard.is_enough(settled) {
                break;
            }
            let Some(parts) = (self.parts)() else { break };
            // A few at a time, as comparing takes a moment too.
            look = false;
            for _ in 0..if last.is_none() { 2 } else { 4 } {
                let Some(part) = self.heard.next(settled, &parts) else {
                    break;
                };
                look |= self
                    .heard
                    .hear(part, &self.parts, &self.scratch, &self.stop);
                if self.stop.load(Ordering::Relaxed) {
                    return None;
                }
                // Others were picked: what's been heard may tell about those already.
                if let Ok(next) = asked.try_recv() {
                    return Some(next);
                }
            }
            if !look && !told_waiting && last.is_none() {
                (self.tell)(*number, Outcome::Waiting);
                told_waiting = true;
            }
            let wait = if look { Duration::ZERO } else { LOOK_AGAIN };
            match asked.recv_timeout(wait) {
                Ok(next) => return Some(next),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        }
        let outcome = last.map_or(Outcome::NotFound, |last| Outcome::Found(last, true));
        (self.tell)(*number, outcome);
        None
    }
}

/// The speech in the movie, as far as it's been listened to.
struct Heard {
    length: f64,
    spans: Vec<Span>,
    covers: Vec<Span>,
    /// For each part, how much of the movie was here when it was last tried, and whether that's
    /// done.
    tried: Vec<(u64, bool)>,
}

impl Heard {
    fn new(length: f64) -> Heard {
        Heard {
            length,
            spans: Vec::new(),
            covers: Vec::new(),
            tried: vec![(0, false); (length / PART_SEC).ceil() as usize],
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
        let is_done = |part: usize| self.tried[part].1;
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
        samples.chain(rest).find(|part| {
            let (size, done) = self.tried[*part];
            !done && {
                let here = self.bytes_here(*part, parts);
                here > size
            }
        })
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

    /// Whether there's something new to compare with.
    fn hear(
        &mut self,
        part: usize,
        parts: &Arc<dyn Fn() -> Option<Parts> + Send + Sync>,
        scratch: &std::path::Path,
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
}
