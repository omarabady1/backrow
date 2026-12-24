//! Subtitle files: reading them whatever their form, writing them the way mpv shows them right,
//! and what this PC remembers of them: how they look, and which ones each movie had.

use crate::addons::write_whole;
use crate::align::Alignment;
use crate::own_files;
use crate::show_picks::ForShow;
use regex::Regex;
use serde::{Deserialize, Serialize};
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
    TIMING = r"((?:\d+:)?\d{1,2}:\d{2}[.,]\d{1,3})\s*-->\s*((?:\d+:)?\d{1,2}:\d{2}[.,]\d{1,3})";
    AT_TOP = r"\{[^}]*\\an[789][^}]*\}";
    OVERRIDE = r"\{\\[^}]*\}";
    ITALIC = r"(?i)<(/?)i>";
    TAG = r"<[^>]*>";
    PUNCTUATION_FIRST = "^[\\s.!?,،؟:;\"'…-]+([\u{0600}-\u{06ff}\u{0750}-\u{077f}\u{fb50}-\u{fdff}\u{fe70}-\u{fefc}])";
}

/// Reads SRT, WebVTT or ASS. Styling other than italics is dropped; cues come back sorted by start.
pub fn parse(text: &str) -> Vec<Cue> {
    let text = text.trim_start_matches('\u{feff}');
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = if text.contains("\n[Events]") {
        ass_cues(&text)
    } else {
        plain_cues(&text)
    };
    cues.sort_by(|a, b| a.start.total_cmp(&b.start));
    cues
}

fn plain_cues(text: &str) -> Vec<Cue> {
    let cue = |block: &str| {
        let mut lines = block.split('\n').skip_while(|line| !TIMING.is_match(line));
        let times = TIMING.captures(lines.next()?)?;
        make_cue(
            seconds(&times[1]),
            seconds(&times[2]),
            lines.map(clean_line).collect(),
            AT_TOP.is_match(block),
        )
    };
    let mut cues = Vec::new();
    let mut block = String::new();
    // An empty line, or the end, closes a block.
    for line in text.split('\n').chain([""]) {
        if line.is_empty() {
            cues.extend(cue(&block));
            block.clear();
        } else {
            block.push_str(line);
            block.push('\n');
        }
    }
    cues
}

fn make_cue(start: f64, end: f64, mut lines: Vec<Vec<Run>>, top: bool) -> Option<Cue> {
    lines.retain(|runs| runs.iter().any(|run| !run.text.trim().is_empty()));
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

/// One line as runs, keeping italics and dropping other tags ({\an8}, <font>, <b>).
fn clean_line(line: &str) -> Vec<Run> {
    let line = OVERRIDE.replace_all(line, "");
    let mut runs = Vec::new();
    let (mut italic, mut from) = (false, 0);
    let mut add = |piece: &str, italic: bool| {
        let text = decode_entities(&TAG.replace_all(piece, ""));
        if !text.is_empty() {
            runs.push(Run { text, italic });
        }
    };
    for tag in ITALIC.captures_iter(&line) {
        let whole = tag.get_match();
        add(&line[from..whole.start()], italic);
        italic = tag[1].is_empty();
        from = whole.end();
    }
    add(&line[from..], italic);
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
        let lines = said
            .replace("{\\i1}", "<i>")
            .replace("{\\i0}", "</i>")
            .replace("\\h", " ")
            .replace("\\n", "\\N");
        // Notes for the people making the file are in braces without a backslash.
        let lines = lines.split("\\N").map(clean_line).collect();
        cues.extend(make_cue(
            seconds(start),
            seconds(end),
            lines,
            AT_TOP.is_match(said),
        ));
    }
    cues
}

/// The cues as a plain SRT file, which every BackRow reads.
pub fn write(cues: &[Cue]) -> String {
    srt(cues, |_| "")
}

/// The same for mpv to draw. Many Arabic files put the closing punctuation first
/// (".سجل الإمبراطورية"), written for players that lay every line out left to right. Those lines
/// only look right that way, so a mark in front keeps them so.
pub fn write_for_player(cues: &[Cue]) -> String {
    srt(cues, |line| {
        if PUNCTUATION_FIRST.is_match(line) {
            "\u{200e}"
        } else {
            ""
        }
    })
}

fn srt(cues: &[Cue], before_line: impl Fn(&str) -> &'static str) -> String {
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
            let said: String = line.iter().map(|run| run.text.as_str()).collect();
            out += before_line(&said);
            for run in line {
                if run.italic {
                    out += &format!("<i>{}</i>", run.text);
                } else {
                    out += &run.text;
                }
            }
            out.push('\n');
        }
        out.push('\n');
    }
    out
}

/// Arabic or English, by which script most of the text is in (a file from a PC doesn't say).
pub fn guess_language(cues: &[Cue]) -> Language {
    let (mut arabic, mut latin) = (0, 0);
    let runs = cues.iter().flat_map(|cue| cue.lines.iter().flatten());
    for letter in runs.flat_map(|run| run.text.chars()) {
        match letter {
            '\u{0600}'..='\u{06ff}' => arabic += 1,
            'a'..='z' | 'A'..='Z' => latin += 1,
            _ => {}
        }
    }
    if arabic > latin {
        Language::Arabic
    } else {
        Language::English
    }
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
    encoding.decode(bytes).0.into_owned()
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
            write_for_player(&parse(&text)).contains('\u{200e}')
        };
        assert!(shown(".سجل الإمبراطورية"));
        assert!(shown("- !مرحبا"));
        assert!(!shown("سجل الإمبراطورية."));
        assert!(!shown("...and then"));
        assert!(!shown("Hello"));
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
