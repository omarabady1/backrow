//! Direct video links, read through the app rather than by mpv: every address on the way is
//! checked, and a dropped connection picks up where it was. A room's host chooses the link, so it
//! may not point into this PC's own network, unless that's where the person's own addon runs.
//!
//! One that the person asked to download is also saved, from its start to its end. What's saved
//! already is played from there.

use crate::addon_parse::is_playlist;
use crate::mpv::{ByteStream, OpenStream};
use crate::torrents::VIDEO_EXTENSIONS;
use crate::web::{self, Answer, Ask, Fetch};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use url::Url;

/// What mpv opens to play the current link.
pub const ADDRESS: &str = "backrowlink://link";
pub const PROTOCOL: &str = "backrowlink";

/// How long a server may take to start answering, or to send the next bytes while they're needed.
const QUIET: Duration = Duration::from_secs(30);
/// Tries in a row that bring no bytes before giving up.
const MAX_TRIES: u32 = 5;
const PIECE: usize = 64 * 1024;
/// How many pieces wait to be read.
const AHEAD: usize = 32;
/// A place this close ahead is read up to rather than asked for anew.
const NEAR: u64 = 1024 * 1024;
/// A download gets to a place this close ahead soon, so it's waited for, this long at most.
const SOON: u64 = 4 * 1024 * 1024;
const SOON_WAIT: Duration = Duration::from_secs(3);

/// A link that was tried and works.
#[derive(Clone)]
pub struct Link {
    pub url: String,
    pub size: u64,
    /// The file's name, as the server gives it or the address ends in.
    pub name: Option<String>,
    /// Where it's being saved, if it is.
    pub saved: Option<Arc<OnceLock<Saved>>>,
    allow_private: bool,
    fetch: Fetch,
}

/// A link's video on this PC, as far as it's here.
#[derive(Debug)]
pub struct Saved {
    pub path: PathBuf,
    /// How much of it is here, from its start.
    pub here: AtomicU64,
    /// More is arriving.
    pub grows: AtomicBool,
}

impl Saved {
    pub fn new(path: PathBuf) -> Saved {
        let here = std::fs::metadata(&path).map_or(0, |file| file.len());
        Saved {
            path,
            here: AtomicU64::new(here),
            grows: AtomicBool::new(false),
        }
    }

    pub fn here(&self) -> u64 {
        self.here.load(Ordering::Acquire)
    }

    /// Forgets what's here, because the link is another file now.
    pub fn start_over(&self) -> std::io::Result<()> {
        std::fs::File::create(&self.path)?;
        self.here.store(0, Ordering::Release);
        Ok(())
    }

    fn arrives_soon(&self, at: u64) -> bool {
        self.grows.load(Ordering::Relaxed) && at < self.here() + SOON
    }

    /// Reads what's here at a place. None if it isn't.
    fn read(&self, at: u64, buffer: &mut [u8]) -> Option<usize> {
        let here = self.here().saturating_sub(at).min(buffer.len() as u64) as usize;
        if here == 0 {
            return None;
        }
        let mut file = std::fs::File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read(&mut buffer[..here]).ok().filter(|read| *read > 0)
    }
}

/// Why a link couldn't be opened.
pub enum NotOpened {
    /// Another try may work: the server is busy, or there's no internet.
    ForNow(String),
    /// It won't work.
    ForGood(String),
}

impl NotOpened {
    pub fn why(self) -> String {
        match self {
            NotOpened::ForNow(why) | NotOpened::ForGood(why) => why,
        }
    }
}

/// Asks the link for its first byte, to learn whether it can be played. `is_own` says whether
/// an address is where the person's own addon runs.
pub fn open(url: &str, is_own: impl Fn(&Url) -> bool, fetch: &Fetch) -> Result<Link, String> {
    try_open(url, is_own, fetch).map_err(NotOpened::why)
}

/// The same, and says whether another try could work.
pub fn try_open(
    url: &str,
    is_own: impl Fn(&Url) -> bool,
    fetch: &Fetch,
) -> Result<Link, NotOpened> {
    let for_good = |why: &str| NotOpened::ForGood(why.into());
    const PLAYLIST: &str = "BackRow can't play this kind of stream (HLS or DASH)";
    let parsed = Url::parse(url).map_err(|_| for_good("That isn't a web address"))?;
    if is_playlist(&parsed) {
        return Err(for_good(PLAYLIST));
    }
    let is_private = web::is_private(&parsed);
    let allow_private = is_private && is_own(&parsed);
    if is_private && !allow_private {
        let why = "This video is on the host's own PC or home network, so it can't play here";
        return Err(for_good(why));
    }
    let ask = Ask {
        timeout: QUIET,
        range: Some((0, 0)),
    };
    let answer = web::request(url, ask, allow_private, fetch).map_err(NotOpened::ForNow)?;
    if !(200..300).contains(&answer.status) {
        let status = answer.status;
        let why = format!("The link didn't work (error {status}). It may have expired.");
        return Err(match status {
            429 | 500.. => NotOpened::ForNow(why),
            _ => NotOpened::ForGood(why),
        });
    }
    let kind = answer.kind.split(';').next().unwrap_or_default();
    let kind = kind.trim().to_lowercase();
    if kind.contains("mpegurl") || kind.contains("dash+xml") {
        return Err(for_good(PLAYLIST));
    }
    if kind.starts_with("text/") {
        return Err(for_good("That link is a web page, not a video"));
    }
    let (206, Some(size)) = (answer.status, answer.whole) else {
        let why = "That server doesn't allow skipping around in the video";
        return Err(for_good(why));
    };
    Ok(Link {
        url: url.into(),
        size,
        name: answer.name.or_else(|| name_in(&parsed)),
        saved: None,
        allow_private,
        fetch: fetch.clone(),
    })
}

/// "film.mkv", when the address ends in a file's name.
fn name_in(url: &Url) -> Option<String> {
    let last = url.path_segments()?.next_back()?;
    let name = percent_decode(last);
    let ending = name.rsplit_once('.')?.1.to_lowercase();
    VIDEO_EXTENSIONS.contains(&ending.as_str()).then_some(name)
}

fn percent_decode(text: &str) -> String {
    // As in a form's answers, where only "+" means something else.
    let text = text.replace('+', "%2B");
    let mut pairs = url::form_urlencoded::parse(text.as_bytes());
    pairs
        .next()
        .map_or(String::new(), |(name, _)| name.into_owned())
}

/// Lets mpv read whichever link is current.
pub fn opener(current: Arc<Mutex<Option<Link>>>) -> OpenStream {
    Box::new(move || {
        let link = current.lock().unwrap().clone()?;
        Some(link.stream())
    })
}

impl Link {
    /// The video, and a way to end a read that's waiting.
    pub fn stream(&self) -> crate::mpv::Opened {
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let stream = LinkStream {
            link: self.clone(),
            at: 0,
            open: None,
            stopped,
        };
        (
            Box::new(stream),
            Box::new(move || stop.store(true, Ordering::Relaxed)),
        )
    }
}

/// How saving a link ended.
pub enum Ended {
    Whole,
    Stopped,
    /// Another try may work.
    Dropped,
    /// The link is gone, or has become another file.
    Gone,
    /// It can't be saved here.
    NotSaved(std::io::Error),
}

/// Saves the rest of a link's video, until `stopped`. `waits` has it take a break, and `limit` is
/// how many bytes a second it may take, or 0.
pub fn save(
    link: &Link,
    saved: &Saved,
    stopped: &AtomicBool,
    waits: &AtomicBool,
    limit: impl Fn() -> u64,
) -> Ended {
    let from = saved.here();
    if from >= link.size {
        return Ended::Whole;
    }
    let mut options = std::fs::OpenOptions::new();
    let mut file = match options.create(true).append(true).open(&saved.path) {
        Ok(file) => file,
        Err(e) => return Ended::NotSaved(e),
    };
    let mut open = Connection::open(link, from);
    saved.grows.store(true, Ordering::Relaxed);
    let ended = loop {
        if stopped.load(Ordering::Relaxed) {
            break Ended::Stopped;
        }
        if waits.load(Ordering::Relaxed) {
            saved.grows.store(false, Ordering::Relaxed);
            // The server would end a connection that nothing is read from.
            break Ended::Dropped;
        }
        let began = Instant::now();
        match open.fill(stopped) {
            Ok(false) => break Ended::Stopped,
            Ok(true) => {}
            Err(Problem::Dropped) => break Ended::Dropped,
            Err(Problem::Gone) => break Ended::Gone,
        }
        let piece = open.take(PIECE);
        if let Err(e) = file.write_all(piece) {
            break Ended::NotSaved(e);
        }
        let size = piece.len() as u64;
        let here = saved.here.fetch_add(size, Ordering::Release) + size;
        if here >= link.size {
            break Ended::Whole;
        }
        let limit = limit();
        if limit > 0 {
            let takes = Duration::from_secs_f64(size as f64 / limit as f64);
            std::thread::sleep(takes.saturating_sub(began.elapsed()));
        }
    };
    saved.grows.store(false, Ordering::Relaxed);
    ended
}

struct LinkStream {
    link: Link,
    /// Where the next read is from.
    at: u64,
    open: Option<Connection>,
    stopped: Arc<AtomicBool>,
}

/// An answer that's being read on a thread of its own, so that waiting for it can end.
struct Connection {
    pieces: Receiver<Result<Vec<u8>, Problem>>,
    piece: Vec<u8>,
    /// How much of `piece` has been read, and where in the video that is.
    used: usize,
    at: u64,
}

enum Problem {
    /// Another try may work.
    Dropped,
    /// The link is gone, or has become another file.
    Gone,
}

impl Connection {
    fn open(link: &Link, from: u64) -> Connection {
        let (sender, pieces) = sync_channel(AHEAD);
        let link = link.clone();
        std::thread::spawn(move || send_pieces(&link, from, &sender));
        Connection {
            pieces,
            piece: Vec::new(),
            used: 0,
            at: from,
        }
    }

    /// Waits until there's something to read. False when it was stopped.
    fn fill(&mut self, stopped: &AtomicBool) -> Result<bool, Problem> {
        let since = Instant::now();
        while self.used == self.piece.len() {
            if stopped.load(Ordering::Relaxed) {
                return Ok(false);
            }
            match self.pieces.recv_timeout(Duration::from_millis(50)) {
                Ok(piece) => (self.piece, self.used) = (piece?, 0),
                Err(RecvTimeoutError::Timeout) if since.elapsed() < QUIET => {}
                Err(_) => return Err(Problem::Dropped),
            }
        }
        Ok(true)
    }

    fn take(&mut self, most: usize) -> &[u8] {
        let from = self.used;
        self.used = self.piece.len().min(from + most);
        self.at += (self.used - from) as u64;
        &self.piece[from..self.used]
    }
}

/// Ends when nobody listens any more.
fn send_pieces(link: &Link, from: u64, sender: &SyncSender<Result<Vec<u8>, Problem>>) {
    let mut body = match ask(link, from) {
        Ok(answer) => answer.body,
        Err(problem) => {
            sender.send(Err(problem)).ok();
            return;
        }
    };
    let mut left = link.size - from;
    while left > 0 {
        let mut piece = vec![0; PIECE.min(left as usize)];
        let read = body.read(&mut piece).unwrap_or(0);
        if read == 0 {
            sender.send(Err(Problem::Dropped)).ok();
            return;
        }
        piece.truncate(read);
        left -= read as u64;
        if sender.send(Ok(piece)).is_err() {
            return;
        }
    }
}

fn ask(link: &Link, from: u64) -> Result<Answer, Problem> {
    let ask = Ask {
        timeout: QUIET,
        range: Some((from, link.size - 1)),
    };
    let answer = web::request(&link.url, ask, link.allow_private, &link.fetch)
        .map_err(|_| Problem::Dropped)?;
    match answer.status {
        206 if answer.whole == Some(link.size) => Ok(answer),
        // A busy server may recover.
        429 | 500.. => Err(Problem::Dropped),
        _ => Err(Problem::Gone),
    }
}

impl ByteStream for LinkStream {
    fn read(&mut self, buffer: &mut [u8]) -> Option<usize> {
        if self.at >= self.link.size {
            return Some(0);
        }
        let place = self.link.saved.clone();
        if let Some(saved) = place.as_ref().and_then(|place| place.get()) {
            let since = Instant::now();
            loop {
                if let Some(read) = saved.read(self.at, buffer) {
                    self.open = None;
                    self.at += read as u64;
                    return Some(read);
                }
                if self.open.is_some()
                    || !saved.arrives_soon(self.at)
                    || since.elapsed() > SOON_WAIT
                {
                    break;
                }
                if !rest(Duration::from_millis(50), &self.stopped) {
                    return None;
                }
            }
        }
        let mut tries = 0;
        loop {
            // Another place, unless it's just ahead.
            let fits = |open: &Connection| (open.at..=open.at + NEAR).contains(&self.at);
            if !self.open.as_ref().is_some_and(fits) {
                self.open = None;
            }
            let link = &self.link;
            let open = self
                .open
                .get_or_insert_with(|| Connection::open(link, self.at));
            match open.fill(&self.stopped) {
                Ok(false) => return None,
                Ok(true) if open.at < self.at => {
                    open.take((self.at - open.at) as usize);
                }
                Ok(true) => {
                    let bytes = open.take(buffer.len());
                    buffer[..bytes.len()].copy_from_slice(bytes);
                    self.at += bytes.len() as u64;
                    return Some(bytes.len());
                }
                Err(problem) => {
                    self.open = None;
                    tries += 1;
                    if matches!(problem, Problem::Gone) || tries >= MAX_TRIES {
                        return None;
                    }
                    if !rest(Duration::from_millis(500) * tries, &self.stopped) {
                        return None;
                    }
                }
            }
        }
    }

    fn seek(&mut self, to: u64) -> bool {
        self.at = to;
        to <= self.link.size
    }

    fn size(&self) -> u64 {
        self.link.size
    }
}

/// Waits a while. False when it was stopped.
fn rest(time: Duration, stopped: &AtomicBool) -> bool {
    let until = Instant::now() + if cfg!(test) { Duration::ZERO } else { time };
    while Instant::now() < until {
        if stopped.load(Ordering::Relaxed) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::tests::answer;
    use std::sync::atomic::AtomicUsize;

    const URL: &str = "https://films.test/a/film.mkv?x=1";

    fn movie() -> Vec<u8> {
        (0..200_000u32).map(|i| (i % 251) as u8).collect()
    }

    /// Serves the movie, at most `most` bytes at a time, and counts what was asked.
    fn server(most: usize) -> (Fetch, Arc<AtomicUsize>) {
        let asked = Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        let fetch: Fetch = Arc::new(move |url, ask| {
            count.fetch_add(1, Ordering::Relaxed);
            if url.path() == "/moved" {
                return Ok(answer(302, Some(URL), ""));
            }
            let movie = movie();
            let (first, last) = ask.range.expect("a part");
            let end = (last as usize + 1).min((first as usize).saturating_add(most.max(1)));
            let part = if most == 0 && last > 0 {
                Vec::new()
            } else {
                movie[first as usize..end].to_vec()
            };
            let mut answer = answer(206, None, part);
            answer.whole = Some(movie.len() as u64);
            Ok(answer)
        });
        (fetch, asked)
    }

    fn all(stream: &mut dyn ByteStream) -> Vec<u8> {
        let (mut all, mut buffer) = (Vec::new(), [0; 7000]);
        while let Some(read) = stream.read(&mut buffer).filter(|read| *read > 0) {
            all.extend_from_slice(&buffer[..read]);
        }
        all
    }

    fn opened(fetch: &Fetch) -> Box<dyn ByteStream> {
        open(URL, |_| false, fetch).unwrap().stream().0
    }

    #[test]
    fn reads_any_part_of_a_link() {
        let (fetch, asked) = server(usize::MAX);
        let mut stream = opened(&fetch);
        assert_eq!(stream.size(), 200_000);
        let link = open(
            "https://films.test/A%20film%281963%29.mkv",
            |_| false,
            &fetch,
        );
        assert_eq!(link.unwrap().name.as_deref(), Some("A film(1963).mkv"));
        assert!(all(&mut *stream) == movie());
        assert_eq!(asked.load(Ordering::Relaxed), 3);
        assert!(stream.seek(150_000));
        assert!(all(&mut *stream) == movie()[150_000..]);
    }

    #[test]
    fn skips_a_little_ahead_without_asking_again() {
        let (fetch, asked) = server(usize::MAX);
        let mut stream = opened(&fetch);
        let mut buffer = [0; 10];
        stream.read(&mut buffer).unwrap();
        stream.seek(100_000);
        assert_eq!(stream.read(&mut buffer), Some(10));
        assert_eq!(buffer, movie()[100_000..100_010]);
        assert_eq!(asked.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn carries_on_after_a_dropped_connection() {
        let (fetch, asked) = server(90_000);
        assert!(all(&mut *opened(&fetch)) == movie());
        assert_eq!(asked.load(Ordering::Relaxed), 1 + 3);
    }

    #[test]
    fn gives_up_on_a_link_that_stops_sending() {
        let (fetch, asked) = server(0);
        assert_eq!(opened(&fetch).read(&mut [0; 10]), None);
        assert_eq!(asked.load(Ordering::Relaxed), 1 + MAX_TRIES as usize);
    }

    #[test]
    fn checks_where_a_link_leads() {
        let (fetch, _) = server(usize::MAX);
        assert!(open("https://films.test/moved", |_| false, &fetch).is_ok());
        let home: Fetch = Arc::new(|url, _| {
            assert_eq!(
                url.host_str(),
                Some("films.test"),
                "asked a private address"
            );
            Ok(answer(302, Some("http://192.168.1.1/admin"), ""))
        });
        let problem = |url: &str, fetch: &Fetch| open(url, |_| false, fetch).err().unwrap();
        assert!(problem(URL, &home).contains("private"));
        assert!(problem("http://192.168.1.4/a.mkv", &home).contains("host's own PC"));
        assert!(problem("https://films.test/a.m3u8", &home).contains("HLS"));
        let gone: Fetch = Arc::new(|_, _| Ok(answer(404, None, "")));
        assert!(problem(URL, &gone).contains("404"));
        let page: Fetch = Arc::new(|_, _| {
            let mut page = answer(200, None, "<html>");
            page.kind = "text/html; charset=utf-8".into();
            Ok(page)
        });
        assert!(problem(URL, &page).contains("web page"));
        let whole: Fetch = Arc::new(|_, _| Ok(answer(200, None, "x")));
        assert!(problem(URL, &whole).contains("skipping"));
    }

    #[test]
    fn an_own_addon_may_be_at_home() {
        let (fetch, _) = server(usize::MAX);
        assert!(open("http://192.168.1.4:7000/film.mkv", |_| true, &fetch).is_ok());
    }
}
