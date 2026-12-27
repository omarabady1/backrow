//! What the subtitle menu lists and says, whatever draws it: the Windows app's `captions_view.rs`
//! and the phone's screens both take it from here.

use crate::engine::{Search, Showing, Snapshot, TimedState, Track, is_same};
use crate::protocol::SharedSubtitle;
use crate::release;
use crate::subtitle_search::Found;
use crate::subtitles::{Choice, Language};

const FROM_HERE: &str = if cfg!(target_os = "android") {
    "From this phone"
} else {
    "From this PC"
};
pub const NONE_IN_FILE: &str = "This file has no subtitles of its own. Try Arabic or English.";
pub const SEARCHING: &str = "Searching OpenSubtitles…";

/// One row: what choosing it does, its name and what's worth knowing about it.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub choice: Choice,
    pub name: String,
    pub meta: Vec<String>,
}

/// The movie's own.
pub fn in_file(tracks: &[Track]) -> Vec<Line> {
    let tracks = tracks.iter().filter(|track| track.is_in_file("sub"));
    tracks
        .filter_map(|track| {
            let choice = Choice::File {
                stream: track.stream?,
            };
            let codec = track.codec.as_deref().unwrap_or_default();
            let pictures = codec.contains("pgs") || codec.contains("dvd") || codec.contains("dvb");
            let meta = [
                track.forced.then(|| "Only foreign lines".to_string()),
                track.hearing_impaired.then(|| "Hearing impaired".into()),
                pictures.then(|| "Pictures, so size and background stay as they are".into()),
            ];
            Some(Line {
                choice,
                name: track.name(),
                meta: meta.into_iter().flatten().collect(),
            })
        })
        .collect()
}

/// What there is in a language: files here and in the room first, as those are free, then online.
pub fn online(s: &Snapshot, wanted: Language) -> Vec<Line> {
    let subtitles = &s.subtitles;
    let found: &[Found] = match &subtitles.search {
        Search::Done(found) => found,
        _ => &[],
    };
    let about = |id: &str| {
        let found = found.iter().find(|found| found.id == id);
        found.map(facts).unwrap_or_default()
    };
    let me = s.room.as_ref().map(|room| {
        let me = room.members.iter().find(|m| m.id == room.member_id);
        me.map_or(String::new(), |me| me.name.clone())
    });
    let mut lines: Vec<Line> = Vec::new();
    let mut add = |line: Line| {
        let is_it = matches!(&line.choice, Choice::Online { language, .. } if *language == wanted);
        if is_it
            && !lines
                .iter()
                .any(|known| is_same(&known.choice, &line.choice))
        {
            lines.push(line);
        }
    };
    for choice in &subtitles.here {
        if let Choice::Online { release, .. } = choice {
            add(Line {
                choice: choice.clone(),
                name: release.clone(),
                meta: vec![FROM_HERE.into()],
            });
        }
    }
    // What this device gave the room keeps its place among the ones found.
    let listed = |shared: &SharedSubtitle| {
        me.as_ref() == Some(&shared.shared_by) && found.iter().any(|found| found.id == shared.id)
    };
    let chosen = &subtitles.movie.choice;
    let is_chosen =
        |shared: &SharedSubtitle| matches!(chosen, Choice::Online { id, .. } if *id == shared.id);
    // The room's own copies with the timing found here, already on the list as the ones they came
    // from.
    let retimed =
        |shared: &SharedSubtitle| subtitles.given.contains(&shared.id) && !is_chosen(shared);
    let shared = subtitles.shared.iter();
    for shared in shared.filter(|shared| !listed(shared) && !retimed(shared)) {
        let is_mine = me.as_ref() == Some(&shared.shared_by);
        let from = match (is_mine, shared.id.starts_with('u')) {
            (true, true) => Some("You added it".into()),
            // Found online in an episode that was open before.
            (true, false) => None,
            (false, true) => Some(format!("Added by {}", shared.shared_by)),
            (false, false) => Some(format!("{} has it", shared.shared_by)),
        };
        add(Line {
            choice: Choice::Online {
                id: shared.id.clone(),
                language: shared.language,
                release: shared.release.clone(),
            },
            name: shared.release.clone(),
            meta: from.into_iter().chain(about(&shared.id)).collect(),
        });
    }
    for found in found {
        add(Line {
            choice: Choice::Online {
                id: found.id.clone(),
                language: found.language,
                release: found.release.clone(),
            },
            name: found.release.clone(),
            meta: facts(found),
        });
    }
    // One chosen before stays on the list, whatever the search says now.
    if let Choice::Online { release, .. } = chosen {
        add(Line {
            choice: chosen.clone(),
            name: release.clone(),
            meta: Vec::new(),
        });
    }
    lines
}

fn facts(found: &Found) -> Vec<String> {
    let filed_as = found.filed_as.as_ref();
    [
        found.matches_file.then(|| "Made for this file".into()),
        filed_as.map(|episode| format!("Listed as {episode}")),
        found.hearing_impaired.then(|| "Hearing impaired".into()),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Whether the search found any in this language.
pub fn has_found(search: &Search, language: Language) -> bool {
    matches!(search, Search::Done(found) if found.iter().any(|found| found.language == language))
}

/// `title` is what the person knows the movie by, if BackRow opened it by its title.
pub fn none_online(s: &Snapshot, language: Language, title: Option<&str>) -> String {
    let file = s.title.as_deref().unwrap_or_default();
    let name = title.map_or_else(|| release::parse(file).label(), str::to_string);
    let name = if name.is_empty() {
        "this movie".into()
    } else {
        name
    };
    format!("No {} subtitles found for {name}.", language.name())
}

/// Whether the chosen subtitles have lines to press. Those in the movie's file are in time.
pub fn has_lines(s: &Snapshot) -> bool {
    let subtitles = &s.subtitles;
    matches!(subtitles.movie.choice, Choice::Online { .. }) && subtitles.showing == Showing::Ready
}

/// Which of the lines to press the movie is at, or was at last.
pub fn line_now(s: &Snapshot) -> Option<usize> {
    let time = s.time - s.subtitles.movie.offset_sec;
    s.subtitles.lines.iter().rposition(|line| line.at <= time)
}

/// Below what was found. `friends`: someone else is in the room.
pub fn where_from(friends: bool) -> &'static str {
    if friends {
        "From OpenSubtitles, closest to your file first. Your pick is shared with the room."
    } else {
        "From OpenSubtitles, closest to your file first."
    }
}

pub fn how_timed(timed: TimedState) -> Option<&'static str> {
    Some(match timed {
        TimedState::No => return None,
        TimedState::Working => "Timing these to the movie…",
        TimedState::Waiting => "These get timed once more of the movie is here.",
        TimedState::Timed => "Timed to this movie.",
        TimedState::Fits => "These already fit this movie.",
        TimedState::NotFound => {
            "BackRow couldn't time these. Press the line you hear, or try others."
        }
        TimedState::Pressed => "Timed by the line you pressed.",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(id: &str, language: Language, matches_file: bool) -> Found {
        Found {
            id: id.into(),
            language,
            release: format!("Movie.{id}"),
            hearing_impaired: false,
            matches_file,
            filed_as: None,
        }
    }

    fn shared(id: &str, by: &str) -> SharedSubtitle {
        serde_json::from_value(serde_json::json!({
            "id": id, "language": "ar", "release": format!("Movie.{id}"), "sharedBy": by,
        }))
        .unwrap()
    }

    fn names(lines: &[Line]) -> Vec<(&str, String)> {
        lines
            .iter()
            .map(|line| (line.name.as_str(), line.meta.join(" · ")))
            .collect()
    }

    #[test]
    fn lists_the_rooms_before_what_was_found() {
        let mut s = Snapshot::default();
        s.subtitles.search = Search::Done(vec![
            found("1", Language::Arabic, true),
            found("2", Language::English, false),
            found("3", Language::Arabic, false),
        ]);
        s.subtitles.shared = vec![shared("3", "Sara"), shared("u4", "Sara")];
        assert_eq!(
            names(&online(&s, Language::Arabic)),
            [
                ("Movie.3", "Sara has it".to_string()),
                ("Movie.u4", "Added by Sara".into()),
                ("Movie.1", "Made for this file".into()),
            ]
        );
        assert_eq!(online(&s, Language::English).len(), 1);
    }

    #[test]
    fn keeps_the_chosen_ones_on_the_list() {
        let mut s = Snapshot::default();
        s.subtitles.movie.choice = Choice::Online {
            id: "9".into(),
            language: Language::Arabic,
            release: "Old".into(),
        };
        assert_eq!(
            names(&online(&s, Language::Arabic)),
            [("Old", String::new())]
        );
        assert!(online(&s, Language::English).is_empty());
    }

    #[test]
    fn knows_the_line_that_is_said_now() {
        let mut s = Snapshot::default();
        assert_eq!(line_now(&s), None);
        let line = |at: f64| crate::engine::Line {
            own: at,
            at,
            text: String::new(),
        };
        s.subtitles.lines = std::sync::Arc::new([5.0, 9.0, 20.0].map(line).into());
        for (time, offset, now) in [
            (4.0, 0.0, None),
            (9.0, 0.0, Some(1)),
            (15.0, 0.0, Some(1)),
            (15.0, 7.0, Some(0)),
            (15.0, -7.0, Some(2)),
        ] {
            (s.time, s.subtitles.movie.offset_sec) = (time, offset);
            assert_eq!(line_now(&s), now, "{time} {offset}");
        }
    }

    #[test]
    fn hides_the_copies_timed_here() {
        let mut s = Snapshot::default();
        s.subtitles.shared = vec![shared("uaa", "Omar")];
        s.subtitles.given = vec!["uaa".into()];
        assert!(online(&s, Language::Arabic).is_empty());
    }
}
