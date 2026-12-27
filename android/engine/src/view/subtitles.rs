//! The subtitle menu, in words that only have to be drawn: `Subtitles.kt`. The sound tracks are
//! here too.

use crate::app::Glue;
use crate::engine::{self, Search, Showing, Snapshot, Track, is_same};
use crate::subtitle_menu::{self as menu, Line};
use crate::subtitles::{Choice, Language, Look, OFFSET_STEP_SEC, offset_name};
use crate::sync::format_time;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// What the person did. A row carries the one that picks it, and Kotlin sends it back as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// The menu has opened: what's online is looked for once.
    Find,
    Pick {
        choice: Choice,
    },
    Sound {
        id: i64,
    },
    /// A subtitle file, copied to where the app can read it.
    Add {
        path: PathBuf,
    },
    /// This many steps later, or earlier.
    Shift {
        steps: i32,
    },
    OnTime,
    /// The lines to press are on screen, or not anymore.
    List {
        open: bool,
    },
    /// This one is said right now.
    Hear {
        line: f64,
    },
    Look {
        look: Look,
    },
    /// Whether they're timed to the movie by themselves.
    Match {
        on: bool,
    },
    /// Off the controls, by this part of the screen's height.
    Lift {
        part: f64,
    },
}

impl From<Command> for engine::Command {
    fn from(command: Command) -> engine::Command {
        match command {
            Command::Find => engine::Command::FindSubtitles,
            Command::Pick { choice } => engine::Command::Subtitles(choice),
            Command::Sound { id } => engine::Command::Audio(id),
            Command::Add { path } => engine::Command::AddSubtitles(path),
            // By how much, not to where: quick presses add up, whatever the screen shows yet.
            Command::Shift { steps } => {
                engine::Command::ShiftSubtitles(f64::from(steps) * OFFSET_STEP_SEC)
            }
            Command::OnTime => engine::Command::SetSubtitleOffset(0.0),
            Command::List { open } => engine::Command::ListLines(open),
            Command::Hear { line } => engine::Command::HearLine(line),
            Command::Look { look } => engine::Command::SubtitleLook(look),
            Command::Match { on } => engine::Command::TimeSubtitles(on),
            Command::Lift { part } => engine::Command::LiftSubtitles(part),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct View {
    /// Some are chosen, so they can be turned off.
    on: bool,
    /// Where the menu opens: at the chosen ones.
    first: &'static str,
    tabs: Vec<Tab>,
    problem: Option<String>,
    offset: String,
    on_time: bool,
    /// They're timed to the movie by themselves, and how that went for these.
    matches: bool,
    timed: Option<&'static str>,
    /// Its lines can be pressed as they're heard.
    can_press: bool,
    look: Look,
}

/// The lines to press, while they're on screen.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Lines {
    all: Vec<Said>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Said {
    /// Tells it from the others, and comes back when it's pressed.
    own: f64,
    at: String,
    text: String,
}

/// Which of them the movie is at. It's apart, since the lines are many and this changes often.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SaidNow {
    line: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Tab {
    id: &'static str,
    name: &'static str,
    count: Option<usize>,
    rows: Vec<Row>,
    /// Said below the rows, or instead of them.
    note: Option<String>,
    /// The note says that something went wrong.
    failed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
struct Row {
    name: String,
    about: String,
    on: bool,
    loading: bool,
    pick: Command,
}

/// A line that shows for a moment, such as the host's pick. A new one has another number.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Flash {
    number: u32,
    text: String,
}

fn id(language: Language) -> &'static str {
    match language {
        Language::Arabic => "arabic",
        Language::English => "english",
    }
}

fn rows(s: &Snapshot, lines: Vec<Line>) -> Vec<Row> {
    let subtitles = &s.subtitles;
    let row = |line: Line| {
        let on = is_same(&line.choice, &subtitles.movie.choice);
        Row {
            name: line.name,
            about: line.meta.join(" · "),
            on,
            loading: on && subtitles.showing == Showing::Loading,
            pick: Command::Pick {
                choice: line.choice,
            },
        }
    };
    lines.into_iter().map(row).collect()
}

fn in_file(s: &Snapshot) -> Tab {
    let rows = rows(s, menu::in_file(&s.tracks));
    Tab {
        id: "file",
        name: "In the file",
        count: Some(rows.len()),
        note: rows.is_empty().then(|| menu::NONE_IN_FILE.into()),
        failed: false,
        rows,
    }
}

fn online(s: &Snapshot, language: Language, title: Option<&str>) -> Tab {
    let search = &s.subtitles.search;
    let rows = rows(s, menu::online(s, language));
    let friends = s.room.as_ref().is_some_and(|room| room.here() > 1);
    let note = match search {
        Search::Idle | Search::Searching => Some(menu::SEARCHING.into()),
        Search::Failed(problem) => Some(problem.clone()),
        Search::Done(_) if menu::has_found(search, language) => {
            Some(menu::where_from(friends).into())
        }
        Search::Done(_) if rows.is_empty() => Some(menu::none_online(s, language, title)),
        Search::Done(_) => None,
    };
    let has_searched = matches!(search, Search::Done(_));
    Tab {
        id: id(language),
        name: language.name(),
        count: (has_searched || !rows.is_empty()).then_some(rows.len()),
        rows,
        note,
        failed: matches!(search, Search::Failed(_)),
    }
}

/// Nothing to choose with only one.
fn sound(tracks: &[Track]) -> Option<Tab> {
    let tracks = tracks.iter().filter(|track| track.is_in_file("audio"));
    let rows: Vec<Row> = tracks
        .map(|track| Row {
            name: track.name(),
            about: track.codec.as_deref().unwrap_or_default().to_uppercase(),
            on: track.selected,
            loading: false,
            pick: Command::Sound { id: track.id },
        })
        .collect();
    (rows.len() > 1).then_some(Tab {
        id: "sound",
        name: "Sound",
        count: Some(rows.len()),
        rows,
        note: None,
        failed: false,
    })
}

pub fn shows(app: &Glue) -> View {
    let title = app.playing_title().map(|title| title.title.as_str());
    view(&app.s, title)
}

pub fn flash(app: &Glue) -> Option<Flash> {
    app.s.flash.as_ref().map(|(number, flash)| Flash {
        number: *number,
        text: format!("{}{}", flash.name, flash.rest),
    })
}

pub fn lines(app: &Glue) -> Option<Lines> {
    let subtitles = &app.s.subtitles;
    let offset = subtitles.movie.offset_sec;
    let all = subtitles.lines.iter().map(|line| Said {
        own: line.own,
        at: format_time(line.at + offset),
        text: line.text.clone(),
    });
    let all: Vec<Said> = all.collect();
    (!all.is_empty()).then_some(Lines { all })
}

pub fn said_now(app: &Glue) -> Option<SaidNow> {
    menu::line_now(&app.s).map(|line| SaidNow { line })
}

pub fn take(app: &mut Glue, command: Command) {
    app.send(command.into());
}

/// `title` is what the person knows the movie by, if it was opened by its title.
fn view(s: &Snapshot, title: Option<&str>) -> View {
    let subtitles = &s.subtitles;
    let file = in_file(s);
    let first = match &subtitles.movie.choice {
        Choice::Online { language, .. } => id(*language),
        Choice::Off if file.rows.is_empty() => id(Language::Arabic),
        Choice::File { .. } | Choice::Off => file.id,
    };
    let languages = Language::ALL.map(|language| online(s, language, title));
    let offset = subtitles.movie.offset_sec;
    View {
        on: subtitles.movie.choice != Choice::Off,
        first,
        tabs: [file]
            .into_iter()
            .chain(languages)
            .chain(sound(&s.tracks))
            .collect(),
        problem: match &subtitles.showing {
            Showing::Failed(problem) => Some(problem.clone()),
            _ => subtitles.not_added.clone(),
        },
        offset: offset_name(offset),
        on_time: offset == 0.0,
        matches: subtitles.times,
        timed: menu::how_timed(subtitles.timed),
        can_press: menu::has_lines(s),
        look: subtitles.look,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn track(id: i64, kind: &str, lang: &str) -> Track {
        serde_json::from_value(json!({
            "id": id, "type": kind, "lang": lang, "ff-index": id + 10, "codec": "ac3",
        }))
        .unwrap()
    }

    #[test]
    fn a_row_sends_back_what_picks_it() {
        let s = Snapshot {
            tracks: vec![track(1, "sub", "ara"), track(1, "audio", "eng")],
            ..Snapshot::default()
        };
        let menu = serde_json::to_value(view(&s, None)).unwrap();
        assert_eq!(menu["first"], "file");
        let row = &menu["tabs"][0]["rows"][0];
        assert_eq!(row["name"], "Arabic");
        let pick: Command = serde_json::from_value(row["pick"].clone()).unwrap();
        let choice = Choice::File { stream: 11 };
        assert_eq!(pick, Command::Pick { choice });
        // One soundtrack is nothing to choose from.
        assert_eq!(menu["tabs"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn opens_at_what_can_be_found_when_the_file_has_none() {
        let mut s = Snapshot::default();
        let menu = view(&s, None);
        assert_eq!(menu.first, "arabic");
        assert_eq!(menu.tabs[1].note.as_deref(), Some(menu::SEARCHING));
        assert_eq!(menu.tabs[1].count, None);
        s.subtitles.search = Search::Done(Vec::new());
        let menu = view(&s, Some("Charade"));
        let none = "No Arabic subtitles found for Charade.";
        assert_eq!(menu.tabs[1].note.as_deref(), Some(none));
        assert_eq!(menu.tabs[1].count, Some(0));
    }

    #[test]
    fn reads_what_kotlin_sends() {
        let look = r#"{"do":"look","look":{"size":"large","position":"high","background":"box"}}"#;
        for command in [
            r#"{"do":"find"}"#,
            r#"{"do":"pick","choice":{"kind":"off"}}"#,
            r#"{"do":"shift","steps":-2}"#,
            r#"{"do":"onTime"}"#,
            r#"{"do":"list","open":true}"#,
            r#"{"do":"hear","line":1101.881}"#,
            r#"{"do":"match","on":false}"#,
            r#"{"do":"lift","part":0.25}"#,
            look,
        ] {
            serde_json::from_str::<Command>(command).expect(command);
        }
    }
}
