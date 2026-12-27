//! Subtitle files: reading them whatever their form, writing them the way mpv shows them right,
//! and what this PC remembers of them: how they look, and which ones each movie had.

use crate::addons::write_whole;
use crate::align::{Alignment, HeardLine};
use crate::own_files;
use crate::show_picks::ForShow;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Subtitle files a person may add. The last two are turned into plain lines.
pub const EXTENSIONS: [&str; 4] = ["srt", "vtt", "ass", "ssa"];
/// A subtitle file is well under this; anything bigger is something else.
pub const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
/// Timing moves at most this far either way.
pub const MAX_OFFSET_SEC: f64 = 600.0;
/// Each press of the timing buttons (or [ and ]) moves subtitles this far.
pub const OFFSET_STEP_SEC: f64 = 0.05;
/// The latest movies whose subtitles are remembered, and the latest shows.
const MOST: usize = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "ar")]
    Arabic,
    #[serde(rename = "en")]
    English,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Arabic, Language::English];

    pub fn name(self) -> &'static str {
        match self {
            Language::Arabic => "Arabic",
            Language::English => "English",
        }
    }
}

// ---- reading and writing ----

#[derive(Clone, Debug, PartialEq)]
pub struct Cue {
    pub start: f64,
    pub end: f64,
    pub lines: Vec<Vec<Run>>,
    /// Placed at the top of the picture, usually so it doesn't cover words in it.
    pub top: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub italic: bool,
}

macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("a valid pattern"));)*
    };
}

patterns! {
    TIMING = r"((?:\d+:)?\d{1,2}:\d{1,2}[.,]\d{1,3})\s*-->\s*((?:\d+:)?\d{1,2}:\d{1,2}[.,]\d{1,3})";
    AT_TOP = r"\{[^}]*\\(?:an[789]|a[567]\b)[^}]*\}";
    // The second kind is MicroDVD's: "{Y:i}".
    OVERRIDE = r"\{(?:\\|[YyCcSsFfPp]:)[^}]*\}";
    ITALIC = r"(?i)<\s*(/?)\s*i\s*>";
    TAG = r"<[^>]*>";
    PLACED = r"\\(?:pos|move)\(\s*(\d+)[^,)]*,\s*(\d+)";
    // Of a sentence, but not "...", which can be at both ends of a line.
    ENDS_FIRST = "^[\\s\\-–]*(?:[!?,،:;]|\\.(?:[^.]|$))[^\\w.…]*[\u{0600}-\u{06ff}\u{fb50}-\u{fdff}\u{fe70}-\u{fefc}]";
    ENDS_LAST = "[\u{0600}-\u{06ff}\u{fb50}-\u{fdff}\u{fe70}-\u{fefc}][\"'»)\\]\\s]*[.!?,،:;]\\s*$";
    DASH_FIRST = r"^\s*[-–]\s*[^\s\-–]";
    DASH_LAST = r"\s[-–]\s*$";
}

/// Reads SRT, WebVTT or ASS. Styling other than italics is dropped; cues come back sorted by start.
pub fn parse(text: &str) -> Vec<Cue> {
    let text = mended(text.trim_start_matches('\u{feff}'));
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = if text.contains("\n[Events]") {
        ass_cues(&text)
    } else {
        plain_cues(&text)
    };
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    // Signs were drawn many times over for a glow. Without that, they'd fill the screen.
    let mut from = 0;
    let mut kept: Vec<Cue> = Vec::with_capacity(cues.len());
    for cue in cues {
        if kept.get(from).is_some_and(|first| first.start < cue.start) {
            from = kept.len();
        }
        if !kept[from..].contains(&cue) {
            kept.push(cue);
        }
    }
    kept
}

fn plain_cues(text: &str) -> Vec<Cue> {
    let is_vtt = text.trim_start().starts_with("WEBVTT");
    let mut cues: Vec<Cue> = Vec::new();
    // Which of them are signs from an ASS file: only there are there places this far out.
    let mut signs = Vec::new();
    let mut block = String::new();
    // An empty line, or the end, closes a block.
    for line in text.split('\n').chain([""]) {
        if !line.is_empty() {
            block.push_str(line);
            block.push('\n');
            continue;
        }
        let mut lines = block.split('\n').skip_while(|line| !TIMING.is_match(line));
        if let Some(times) = lines.next().and_then(|line| TIMING.captures(line)) {
            let said = lines.collect::<Vec<_>>().join("\n");
            let (start, end) = (seconds(&times[1]), seconds(&times[2]));
            let top = AT_TOP.is_match(&block);
            if let Some(cue) = make_cue(start, end, clean_lines(&said), top) {
                cues.push(cue);
                signs.push(is_sign(&said));
            }
        } else if let Some(cue) = cues.last_mut().filter(|_| !is_vtt)
            && !block.trim().bytes().all(|b| b.is_ascii_digit())
        {
            // Some files have an empty line within what's said.
            cue.lines.extend(with_words(clean_lines(&block)));
        }
        block.clear();
    }
    if signs.iter().filter(|sign| **sign).count() * 2 < cues.len() {
        let mut signs = signs.into_iter();
        cues.retain(|_| signs.next() != Some(true));
    }
    cues
}

/// Whether it's placed on the picture by the size of a video: SRT files go by 384 by 288.
fn is_sign(said: &str) -> bool {
    PLACED.captures(said).is_some_and(|place| {
        let far = |i: usize, most: u32| place[i].parse().is_ok_and(|at: u32| at > most);
        far(1, 384) || far(2, 288)
    })
}

fn with_words(mut lines: Vec<Vec<Run>>) -> Vec<Vec<Run>> {
    lines.retain(|runs| runs.iter().any(|run| !run.text.trim().is_empty()));
    lines
}

fn make_cue(start: f64, end: f64, lines: Vec<Vec<Run>>, top: bool) -> Option<Cue> {
    let lines = with_words(lines);
    (!lines.is_empty() && end > start).then_some(Cue {
        start,
        end,
        lines,
        top,
    })
}

/// "1:02:03.5" and "02:03,500"
fn seconds(stamp: &str) -> f64 {
    let stamp = stamp.replace(',', ".");
    let parts = stamp.split(':').map(|part| part.parse().unwrap_or(0.0));
    parts.fold(0.0, |total, part: f64| total * 60.0 + part)
}

/// What's said as lines of runs, keeping italics and dropping other tags ({\an8}, <font>, <b>).
fn clean_lines(said: &str) -> Vec<Vec<Run>> {
    let said = said
        .replace("{\\i1}", "<i>")
        .replace("{\\i0}", "</i>")
        .replace("\\h", " ")
        .replace("\\n", "\n")
        .replace("\\N", "\n");
    // Italics go on over the end of a line.
    let mut italic = false;
    let lines = said.split('\n');
    lines.map(|line| clean_line(line, &mut italic)).collect()
}

fn clean_line(line: &str, italic: &mut bool) -> Vec<Run> {
    let line = OVERRIDE.replace_all(line, "");
    let mut runs = Vec::new();
    let mut from = 0;
    let mut add = |piece: &str, italic: bool| {
        let text = decode_entities(&TAG.replace_all(piece, ""));
        if !text.is_empty() {
            runs.push(Run { text, italic });
        }
    };
    for tag in ITALIC.captures_iter(&line) {
        let whole = tag.get_match();
        add(&line[from..whole.start()], *italic);
        *italic = tag[1].is_empty();
        from = whole.end();
    }
    add(&line[from..], *italic);
    runs
}

fn decode_entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

/// The dialogue of an ASS or SSA file. Signs placed or drawn on the picture are left out: without
/// their styling they'd only be in the way.
fn ass_cues(text: &str) -> Vec<Cue> {
    let events = text
        .split_once("\n[Events]")
        .map_or("", |(_, events)| events);
    let mut columns: Vec<String> = Vec::new();
    let mut cues = Vec::new();
    for line in events.lines() {
        if let Some(names) = line.strip_prefix("Format:") {
            columns = names.split(',').map(|n| n.trim().to_lowercase()).collect();
            continue;
        }
        let Some(values) = line.strip_prefix("Dialogue:") else {
            continue;
        };
        let values: Vec<&str> = values.splitn(columns.len().max(1), ',').collect();
        let value = |name: &str| {
            let at = columns.iter().position(|column| column == name)?;
            values.get(at).map(|value| value.trim())
        };
        let (Some(start), Some(end), Some(said)) = (value("start"), value("end"), value("text"))
        else {
            continue;
        };
        if ["\\p1", "\\pos(", "\\move("]
            .iter()
            .any(|sign| said.contains(sign))
        {
            continue;
        }
        cues.extend(make_cue(
            seconds(start),
            seconds(end),
            clean_lines(said),
            AT_TOP.is_match(said),
        ));
    }
    cues
}

/// When lines are said, to compare with others. Titles that are typed out letter by letter come as
/// many short lines, which aren't said at all.
pub fn when_said(cues: &[Cue]) -> Vec<(f64, f64)> {
    let lines = cues.iter().map(|cue| (cue.start, cue.end));
    lines.filter(|(from, to)| to - from >= 0.2).collect()
}

/// The cues as a plain SRT file, which every BackRow reads.
pub fn write(cues: &[Cue]) -> String {
    srt(cues, |_| ("", ""))
}

/// The same for mpv to draw, with each Arabic line saying from which side it's laid out: what draws
/// them goes left to right otherwise.
pub fn write_for_player(cues: &[Cue]) -> String {
    let usually = are_backwards(cues);
    srt(cues, |line| sides(line, usually))
}

/// Whether most lines have the end of a sentence first (".سجل الإمبراطورية") and the dash of who
/// speaks last. Many files were written for players that lay out every line left to right, and those
/// only look right that way. Others are written as they're said.
fn are_backwards(cues: &[Cue]) -> bool {
    let (mut backwards, mut as_said) = (0, 0);
    for line in cues.iter().flat_map(|cue| &cue.lines) {
        match is_backwards(&plain(line)) {
            Some(true) => backwards += 1,
            Some(false) => as_said += 1,
            None => {}
        }
    }
    backwards > as_said
}

/// What goes around a line so that it's laid out from the right side. `usually`: most lines of its
/// file are backwards.
fn sides(line: &str, usually: bool) -> (&'static str, &'static str) {
    let says_itself = ['\u{202a}', '\u{202b}', '\u{202d}', '\u{202e}'];
    if !line.chars().any(is_arabic_letter) || line.trim_start().starts_with(says_itself) {
        ("", "")
    } else if is_backwards(line).unwrap_or(usually) {
        ("\u{202a}", "\u{202c}")
    } else {
        ("\u{202b}", "\u{202c}")
    }
}

/// When something is said, by the subtitles' own time, and what, for a list to press it in. What
/// comes up together is one of them.
pub fn to_press(cues: &[Cue]) -> Vec<(f64, String)> {
    let usually = are_backwards(cues);
    let mut all: Vec<(f64, String)> = Vec::new();
    for cue in cues {
        let lines = cue.lines.iter().map(|line| {
            let line = plain(line);
            let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
            let (before, after) = sides(&line, usually);
            format!("{before}{line}{after}")
        });
        let said = lines.collect::<Vec<_>>().join("\n");
        match all.last_mut() {
            Some((start, before)) if *start == cue.start => {
                before.push('\n');
                before.push_str(&said);
            }
            _ => all.push((cue.start, said)),
        }
    }
    all
}

fn plain(line: &[Run]) -> String {
    line.iter().map(|run| run.text.as_str()).collect()
}

fn is_arabic_letter(letter: char) -> bool {
    matches!(letter, '\u{0620}'..='\u{06ff}' | '\u{fb50}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}')
}

/// Whether an Arabic line is written for laying out left to right, when it tells.
fn is_backwards(line: &str) -> Option<bool> {
    let line = line.trim();
    if line.starts_with(['\u{200f}', '\u{202b}']) || !line.chars().any(is_arabic_letter) {
        return None;
    }
    let line = line.trim_matches(['\u{200e}', '\u{200f}', '\u{202a}', '\u{202c}']);
    if ENDS_FIRST.is_match(line) {
        Some(true)
    } else if DASH_FIRST.is_match(line) || ENDS_LAST.is_match(line) {
        Some(false)
    } else {
        DASH_LAST.is_match(line).then_some(true)
    }
}

fn srt(cues: &[Cue], around: impl Fn(&str) -> (&'static str, &'static str)) -> String {
    let stamp = |seconds: f64| {
        let ms = (seconds * 1000.0).round() as u64;
        let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
        format!("{h:02}:{m:02}:{s:02},{:03}", ms % 1000)
    };
    let mut out = String::new();
    for (i, cue) in cues.iter().enumerate() {
        let (start, end) = (stamp(cue.start), stamp(cue.end));
        out += &format!("{}\n{start} --> {end}\n", i + 1);
        if cue.top {
            out += "{\\an8}";
        }
        for line in &cue.lines {
            let (before, after) = around(&plain(line));
            out += before;
            for run in line {
                if run.italic {
                    out += &format!("<i>{}</i>", run.text);
                } else {
                    out += &run.text;
                }
            }
            out += after;
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

/// How many letters are Arabic, and how many Latin.
fn letters(cues: &[Cue]) -> (usize, usize) {
    let runs = cues.iter().flat_map(|cue| cue.lines.iter().flatten());
    let (mut arabic, mut latin) = (0, 0);
    for letter in runs.flat_map(|run| run.text.chars()) {
        arabic += usize::from(is_arabic_letter(letter));
        latin += usize::from(letter.is_ascii_alphabetic());
    }
    (arabic, latin)
}

/// Arabic or English, by which script most of the text is in (a file from a PC doesn't say).
pub fn guess_language(cues: &[Cue]) -> Language {
    let (arabic, latin) = letters(cues);
    if arabic > latin {
        Language::Arabic
    } else {
        Language::English
    }
}

/// Whether there's enough in this language: some files have two.
pub fn has_language(cues: &[Cue], language: Language) -> bool {
    let (arabic, latin) = letters(cues);
    let of_it = match language {
        Language::Arabic => arabic,
        Language::English => latin,
    };
    of_it * 10 > arabic + latin
}

/// Subtitle files are usually UTF-8; older Arabic ones are often Windows-1256, and some are UTF-16.
pub fn decode(bytes: &[u8]) -> String {
    let marked = encoding_rs::Encoding::for_bom(bytes).map(|(encoding, _)| encoding);
    let encoding = marked.unwrap_or_else(|| {
        if std::str::from_utf8(bytes).is_ok() {
            encoding_rs::UTF_8
        } else {
            // It matches ASCII, so English text without accents reads right too.
            encoding_rs::WINDOWS_1256
        }
    });
    mended(&encoding.decode(bytes).0).into_owned()
}

/// Some Arabic files were once read as if they were in a Western encoding, and saved like that:
/// "Ù…Ø±Ø­Ø¨Ø§" and "ãÑÍÈÇ" for "مرحبا". This turns them back.
fn mended(text: &str) -> Cow<'_, str> {
    let (mut arabic, mut accented, mut latin) = (0, 0, 0);
    for letter in text.chars() {
        match letter {
            'a'..='z' | 'A'..='Z' => latin += 1,
            '\u{00c0}'..='\u{00ff}' => accented += 1,
            _ if is_arabic_letter(letter) => arabic += 1,
            _ => {}
        }
    }
    // Languages that have accents don't have this many.
    if arabic > accented || accented < 50 || accented < latin / 2 {
        return text.into();
    }
    let western = |line: &str| encoding_rs::WINDOWS_1252.encode(line).0.into_owned();
    let as_utf8 = |line: &str| String::from_utf8(western(line)).ok();
    let as_old = |line: &str| {
        encoding_rs::WINDOWS_1256
            .decode(&western(line))
            .0
            .into_owned()
    };
    let lines = || text.split('\n').filter(|line| !line.is_ascii());
    let is_utf8 = lines().filter(|line| as_utf8(line).is_some()).count() * 2 > lines().count();
    let mend = |line: &str| {
        let mended = if is_utf8 {
            as_utf8(line)
        } else {
            Some(as_old(line))
        };
        mended.unwrap_or_else(|| line.into())
    };
    let mended: Vec<String> = text.split('\n').map(mend).collect();
    mended.join("\n").into()
}

/// Reads a subtitle file from this PC: what the room's other apps can read, and its language.
pub fn read_file(path: &Path) -> Result<(String, Language), String> {
    let size = own_files::about(path).map_or(0, |file| file.len());
    if size > MAX_FILE_BYTES as u64 {
        return Err("That file is too big to be subtitles".into());
    }
    let mut bytes = Vec::new();
    own_files::open(path)
        .and_then(|mut file| file.read_to_end(&mut bytes))
        .map_err(|e| format!("Couldn't open that file: {e}"))?;
    let text = decode(&bytes);
    let cues = parse(&text);
    if cues.is_empty() {
        return Err("BackRow can't read subtitles in that file. Use an .srt or .vtt file.".into());
    }
    let is_ass = ending(path).is_some_and(|end| end == "ass" || end == "ssa");
    let text = if is_ass { write(&cues) } else { text };
    Ok((text, guess_language(&cues)))
}

fn ending(path: &Path) -> Option<String> {
    Some(own_files::name(path).rsplit_once('.')?.1.to_lowercase())
}

pub fn is_subtitle_file(path: &Path) -> bool {
    ending(path).is_some_and(|end| EXTENSIONS.contains(&end.as_str()))
}

/// Subtitle files kept next to a movie under its name: "Movie.mkv" has "Movie.srt" and
/// "Movie.ar.srt".
pub fn beside(movie: &Path) -> Vec<PathBuf> {
    let (Some(folder), Some(name)) = (movie.parent(), movie.file_stem()) else {
        return Vec::new();
    };
    let name = name.to_string_lossy().to_lowercase();
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<PathBuf> = files
        .map(|file| file.path())
        .filter(|path| is_subtitle_file(path))
        .filter(|path| {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            let stem = stem.to_lowercase();
            let rest = stem.strip_prefix(&name);
            rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '_', '-']))
        })
        .collect();
    found.sort();
    found
}

// ---- what's remembered ----

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

/// Where lines sit: near the bottom of the screen (in the black bar of a wide movie), on the
/// picture, or higher up it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Position {
    #[default]
    Bottom,
    Picture,
    High,
}

/// Outlined text on its own, or on a see-through dark box.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Background {
    #[default]
    None,
    Box,
}

/// How this person's subtitles look. Each person picks their own; the room never sees it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub size: Size,
    pub position: Position,
    pub background: Background,
}

/// Which subtitles this person shows for a movie.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Choice {
    #[default]
    Off,
    /// A track inside the file, by its number among all the file's streams.
    File { stream: u32 },
    /// Found online, or added from a PC.
    Online {
        id: String,
        language: Language,
        release: String,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ForMovie {
    pub choice: Choice,
    /// The last subtitles shown, so C can turn them back on.
    pub last: Option<Choice>,
    /// Positive shows each line later, negative earlier.
    pub offset_sec: f64,
    /// How the last ones that BackRow timed go with the movie.
    #[serde(default)]
    pub timed: Option<Timed>,
    /// The line that the person pressed as they heard it.
    #[serde(default)]
    pub heard: Option<Pressed>,
    /// Nobody picked them for this episode: they're like the ones of another.
    #[serde(default)]
    pub carried: bool,
}

/// How some subtitles go with one file of a movie.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Timed {
    pub id: String,
    /// The file's, to tell it from another copy of the movie.
    pub size: u64,
    pub alignment: Alignment,
    /// Enough of the movie was compared. Else it may still turn out differently further on.
    pub is_final: bool,
}

/// A line of some subtitles that was pressed while one file of a movie played.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pressed {
    pub id: String,
    /// The file's, as in `Timed`.
    pub size: u64,
    pub line: HeardLine,
}

impl ForMovie {
    pub fn choose(&mut self, choice: Choice) {
        let before = std::mem::replace(&mut self.choice, choice);
        if self.choice != Choice::Off {
            self.last = Some(self.choice.clone());
        } else if before != Choice::Off {
            self.last = Some(before);
        }
    }
}

/// Kept in subtitles.json, the movie watched last first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remembered {
    pub look: Look,
    /// Subtitles are shown as they come, instead of timed to the movie.
    pub as_they_are: bool,
    movies: Vec<(String, ForMovie)>,
    /// What to go on with in the other episodes of a show, by its id.
    shows: Vec<(String, ForShow)>,
}

fn file(folder: &Path) -> PathBuf {
    folder.join("subtitles.json")
}

impl Remembered {
    pub fn open() -> Remembered {
        Remembered::open_in(&crate::folders::data())
    }

    pub fn open_in(folder: &Path) -> Remembered {
        let json = std::fs::read(file(folder)).ok();
        json.and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        self.save_in(&crate::folders::data());
    }

    /// Best effort: without it the choice lasts until the app closes.
    pub fn save_in(&self, folder: &Path) {
        if let Ok(json) = serde_json::to_vec(self) {
            write_whole(&file(folder), &json).ok();
        }
    }

    /// Adds what was chosen for a movie in the released app, unless it was chosen here since.
    pub fn add_older(&mut self, movie: &str, subtitles: ForMovie) {
        if self.of(movie).is_none() && self.movies.len() < MOST {
            self.movies.push((movie.into(), subtitles));
        }
    }

    /// None when this movie's subtitles were never chosen.
    pub fn of(&self, movie: &str) -> Option<&ForMovie> {
        let found = self.movies.iter().find(|(known, _)| known == movie);
        found.map(|(_, subtitles)| subtitles)
    }

    pub fn set(&mut self, movie: &str, subtitles: ForMovie) {
        self.movies.retain(|(known, _)| known != movie);
        self.movies.insert(0, (movie.into(), subtitles));
        self.movies.truncate(MOST);
    }

    pub fn of_show(&self, show: &str) -> Option<&ForShow> {
        let found = self.shows.iter().find(|(known, _)| known == show);
        found.map(|(_, picks)| picks)
    }

    pub fn set_show(&mut self, show: &str, picks: ForShow) {
        self.shows.retain(|(known, _)| known != show);
        self.shows.insert(0, (show.into(), picks));
        self.shows.truncate(MOST);
    }
}

/// "On time", "0.25 s later"
pub fn offset_name(seconds: f64) -> String {
    if seconds.abs() < 0.005 {
        return "On time".into();
    }
    let way = if seconds > 0.0 { "later" } else { "earlier" };
    format!("{:.2} s {way}", seconds.abs())
}

/// Within what the room allows, to the millisecond.
pub fn tidy_offset(seconds: f64) -> f64 {
    (seconds.clamp(-MAX_OFFSET_SEC, MAX_OFFSET_SEC) * 1000.0).round() / 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "\u{feff}1
00:00:01,000 --> 00:00:03,500
Hello <b>there</b>.
<i>Off screen</i> and on.

2
00:00:05,000 --> 00:00:06,000
{\\an8}Top line &amp; more

3
00:00:02,000 --> 00:00:04,000
Overlap
";

    const VTT: &str = "WEBVTT

intro
00:01.250 --> 00:02.000 align:start
مرحبا

01:00:00.000 --> 01:00:01.000
<c.yellow>Late</c>
";

    const ASS: &str = "[Script Info]
Title: x

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:05.00,0:00:06.50,Default,,0,0,0,,{\\i1}Well, yes{\\i0},\\Nsaid he
Dialogue: 0,0:00:01.00,0:00:02.00,Top,,0,0,0,,{\\fad(1,1)\\an8}Up here
Dialogue: 0,0:00:03.00,0:00:04.00,Sign,,0,0,0,,{\\pos(10,20)}EXIT
Comment: 0,0:00:07.00,0:00:08.00,Default,,0,0,0,,not shown
";

    #[test]
    fn lists_what_can_be_pressed() {
        let all = to_press(&parse(SRT));
        let said: Vec<&str> = all.iter().map(|(_, said)| said.as_str()).collect();
        assert_eq!(
            said,
            [
                "Hello there.\nOff screen and on.",
                "Overlap",
                "Top line & more"
            ]
        );
        // Two that come up at once are pressed together, and Arabic is laid out as on the movie.
        let both =
            "1\n00:00:01,000 --> 00:00:02,000\nنعم.\n\n2\n00:00:01,000 --> 00:00:03,000\nYes\n";
        let all = to_press(&parse(both));
        assert_eq!(all, [(1.0, "\u{202b}نعم.\u{202c}\nYes".to_string())]);
    }

    fn said(cue: &Cue) -> String {
        let line = |line: &Vec<Run>| line.iter().map(|run| run.text.clone()).collect::<String>();
        cue.lines.iter().map(line).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn reads_srt() {
        for text in [SRT.to_string(), SRT.replace('\n', "\r\n")] {
            let cues = parse(&text);
            let starts: Vec<f64> = cues.iter().map(|cue| cue.start).collect();
            assert_eq!(starts, [1.0, 2.0, 5.0]);
            assert_eq!(said(&cues[0]), "Hello there.|Off screen and on.");
            assert!(cues[0].lines[1][0].italic && !cues[0].lines[1][1].italic);
            assert_eq!(said(&cues[2]), "Top line & more");
            assert_eq!([cues[0].top, cues[2].top], [false, true]);
        }
    }

    #[test]
    fn reads_webvtt() {
        let cues = parse(VTT);
        assert_eq!((cues[0].start, cues[0].end), (1.25, 2.0));
        assert_eq!(said(&cues[0]), "مرحبا");
        assert_eq!((cues[1].start, said(&cues[1]).as_str()), (3600.0, "Late"));
    }

    #[test]
    fn reads_the_dialogue_of_ass() {
        let cues = parse(ASS);
        assert_eq!(cues.len(), 2);
        assert_eq!(said(&cues[0]), "Up here");
        assert!(cues[0].top);
        assert_eq!(said(&cues[1]), "Well, yes,|said he");
        assert!(cues[1].lines[0][0].italic);
    }

    #[test]
    fn writes_what_it_reads() {
        for text in [SRT, VTT, ASS] {
            let cues = parse(text);
            assert_eq!(parse(&write(&cues)), cues);
        }
    }

    #[test]
    fn keeps_arabic_that_starts_with_its_punctuation_left_to_right() {
        let shown = |line: &str| {
            let text = format!("1\n00:00:01,000 --> 00:00:02,000\n{line}\n");
            write_for_player(&parse(&text)).contains('\u{202a}')
        };
        assert!(shown(".سجل الإمبراطورية"));
        assert!(shown(".\"سجل\" الإمبراطورية"));
        assert!(shown("- !مرحبا"));
        assert!(shown("أين هو ؟ -"));
        assert!(!shown("سجل الإمبراطورية."));
        assert!(!shown("- سجل الإمبراطورية."));
        assert!(!shown("...ثم رحل"));
        assert!(!shown("\u{202b}.سجل"));
        assert!(!shown("...and then"));
        assert!(!shown("Hello"));
    }

    fn srt_of(lines: &[&str]) -> String {
        let cue = |(i, line): (usize, &&str)| {
            format!("{i}\n00:00:{i:02},000 --> 00:00:{i:02},900\n{line}\n\n")
        };
        lines.iter().enumerate().map(cue).collect()
    }

    #[test]
    fn lines_that_do_not_tell_go_as_the_file_does() {
        let sides = |lines: &[&str]| -> String {
            let text = write_for_player(&parse(&srt_of(lines)));
            let marks = text.chars().filter_map(|c| match c {
                '\u{202a}' => Some('L'),
                '\u{202b}' => Some('R'),
                _ => None,
            });
            marks.collect()
        };
        assert_eq!(sides(&[".مرحبا", "!هيا", "(هذا (بول", "...ثم رحل"]), "LLLL");
        assert_eq!(sides(&["مرحبا.", "- هيا", "Paul قال", "...ثم رحل"]), "RRRR");
        // One that tells goes its own way.
        assert_eq!(sides(&["مرحبا.", "هيا!", "،لذا"]), "RRL");
        assert_eq!(sides(&["Hello.", "\u{202b}مرحبا"]), "R");
        assert_eq!(sides(&["\u{200f}.مرحبا"]), "R");
    }

    #[test]
    fn mends_text_that_was_read_in_the_wrong_encoding() {
        let good = srt_of(&["- مرحبا يا (بول)، كيف حالك اليوم؟"; 5]);
        for encoding in [encoding_rs::UTF_8, encoding_rs::WINDOWS_1256] {
            let bytes = encoding.encode(&good).0;
            let bad = encoding_rs::WINDOWS_1252.decode(&bytes).0.into_owned();
            assert_ne!(bad, good);
            assert_eq!(decode(bad.as_bytes()), good);
            assert_eq!(parse(&bad), parse(&good));
        }
        for fine in ["¿Qué pasó? Está allí, señor.", "Ça, où êtes-vous né?"] {
            let fine = srt_of(&[fine; 40]);
            assert_eq!(decode(fine.as_bytes()), fine);
        }
    }

    #[test]
    fn reads_untidy_files() {
        let cues = parse(
            "1\n00:00:0,500 --> 00:00:2,00\n<i>One\ntwo</ i> three\n\nfour\n\n2\n\
             00:00:03,000 --> 00:00:04,000\n{\\a6}{\\i1}Up{\\i0} here\\Nand on\n\n\
             3\n00:00:05,000 --> 00:00:06,000\n{\\pos(1091.9,135.6)}A sign\n",
        );
        let shown: Vec<_> = cues.iter().map(said).collect();
        assert_eq!(shown, ["One|two three|four", "Up here|and on"]);
        assert!(cues[0].lines[1][0].italic && !cues[0].lines[1][1].italic);
        assert_eq!(
            (cues[0].start, cues[0].top, cues[1].top),
            (0.5, false, true)
        );
        assert!(cues[1].lines[0][0].italic && !cues[1].lines[1][0].italic);
        let twice = srt_of(&["Glow"]).repeat(3) + &srt_of(&["Other", "Glow"]);
        assert_eq!(parse(&twice).len(), 3);
        // One in the usual place is said.
        let cues = parse(&srt_of(&["{\\pos(190,230)}Said", "Too", "And this"]));
        assert_eq!(cues.len(), 3);
    }

    #[test]
    fn knows_a_file_in_another_language() {
        let of = |line: &str| {
            let cues = parse(&srt_of(&[line]));
            Language::ALL.map(|language| has_language(&cues, language))
        };
        assert_eq!(of("Hello there"), [false, true]);
        assert_eq!(of("مرحبا بك"), [true, false]);
        assert_eq!(of("مرحبا بك\nHello there"), [true, true]);
    }

    #[test]
    fn goes_by_the_script_most_of_the_text_is_in() {
        let of = |line: &str| {
            guess_language(&parse(&format!(
                "1\n00:00:01,000 --> 00:00:02,000\n{line}\n"
            )))
        };
        assert_eq!(of("مرحبا بك يا Paul"), Language::Arabic);
        assert_eq!(of("Hello there, مرحبا"), Language::English);
        assert_eq!(guess_language(&[]), Language::English);
    }

    #[test]
    fn decodes_old_arabic_files() {
        assert_eq!(decode("مرحبا".as_bytes()), "مرحبا");
        assert_eq!(decode(&[0xe3, 0xd1, 0xcd, 0xc8, 0xc7]), "مرحبا");
        assert_eq!(decode(&[0xff, 0xfe, 0x45, 0x06]), "م");
    }

    #[test]
    fn finds_the_files_beside_a_movie() {
        let folder = tempfile::tempdir().unwrap();
        for name in [
            "Movie.srt",
            "movie.ar.srt",
            "Movie 2.srt",
            "Movies.srt",
            "Other.srt",
            "Movie.txt",
        ] {
            std::fs::write(folder.path().join(name), "x").unwrap();
        }
        let found = beside(&folder.path().join("Movie.mkv"));
        let mut names: Vec<_> = found
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().to_lowercase())
            .collect();
        names.sort();
        assert_eq!(names, ["movie.ar.srt", "movie.srt"]);
    }

    #[test]
    fn remembers_what_was_on() {
        let online = Choice::Online {
            id: "s0".into(),
            language: Language::Arabic,
            release: "x".into(),
        };
        let mut movie = ForMovie::default();
        movie.choose(Choice::File { stream: 2 });
        movie.choose(online.clone());
        movie.choose(Choice::Off);
        movie.choose(Choice::Off);
        assert_eq!(movie.last, Some(online));
        let mut all = Remembered::default();
        for i in 0..MOST + 5 {
            all.set(&i.to_string(), movie.clone());
        }
        assert_eq!(all.of("0"), None);
        assert_eq!(all.of(&(MOST + 4).to_string()), Some(&movie));
        let json = serde_json::to_string(&all).unwrap();
        assert_eq!(serde_json::from_str::<Remembered>(&json).unwrap(), all);
    }

    #[test]
    fn names_the_timing() {
        assert_eq!(offset_name(0.0), "On time");
        assert_eq!(offset_name(0.25), "0.25 s later");
        assert_eq!(offset_name(-1.5), "1.50 s earlier");
        assert_eq!(tidy_offset(0.1 + 0.2), 0.3);
        assert_eq!(tidy_offset(-1e9), -600.0);
    }
}
