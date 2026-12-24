//! Choosing where to watch a title from: `Sources.kt`.

use crate::addon_parse::{Stream, StreamSource};
use crate::app::Glue;
use crate::browse::{SourceAddon, Sources};
use crate::library::size;
use crate::playing::is_playing;
use crate::release::sharpness;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Serialize)]
pub struct Sheet {
    title: String,
    /// Another source of what's playing.
    is_playing: bool,
    /// None until it's known which addons to ask.
    addons: Option<Vec<Addon>>,
    rights: bool,
    /// The box is for all of a show's episodes.
    is_show: bool,
    /// The try to play that's going on is a torrent's, which can take a while.
    is_slow: bool,
    /// It's a link's.
    is_asking: bool,
    problem: Option<String>,
    button: &'static str,
    ready: bool,
}

#[derive(Serialize)]
struct Addon {
    name: String,
    streams: Vec<Source>,
    /// What there is to say about its answer.
    note: Option<String>,
}

#[derive(Serialize)]
struct Source {
    name: String,
    about: Option<String>,
    /// "1080p"
    sharp: Option<&'static str>,
    /// "2.3 GB"
    size: Option<String>,
    /// What the video was made from: "BluRay"
    made_from: Option<&'static str>,
    is_torrent: bool,
    on: bool,
    /// "Playing now"
    mark: Option<&'static str>,
}

/// None unless one is being chosen.
pub fn shows(app: &Glue) -> Option<Sheet> {
    let sources = app.browse.sources.as_ref()?;
    let chosen = sources.chosen_source();
    let torrent = matches!(chosen, Some(StreamSource::Torrent { .. }));
    let addons = sources.addons.as_ref();
    Some(Sheet {
        title: sources.watch.title.clone(),
        is_playing: sources.playing.is_some(),
        addons: addons.map(|addons| {
            let addons = addons.iter().enumerate();
            addons.map(|(at, one)| addon(sources, at, one)).collect()
        }),
        rights: sources.rights,
        is_show: sources.watch.show.is_some(),
        is_slow: sources.trying.is_some() && torrent,
        is_asking: sources.trying.is_some() && !torrent && chosen.is_some(),
        problem: sources.problem.clone(),
        button: match (chosen, sources.trying, torrent) {
            (None, ..) if sources.at_once => "Looking for a similar source…",
            (None, ..) if sources.playing.is_some() => "Choose another source",
            (None, ..) => "Choose a source to play",
            (_, None, _) => "Play",
            (_, Some(_), true) => "Finding people sharing it…",
            (_, Some(_), false) => "Opening it…",
        },
        ready: chosen.is_some() && sources.rights && sources.trying.is_none(),
    })
}

fn addon(sources: &Sources, at: usize, addon: &SourceAddon) -> Addon {
    let (streams, note) = match &addon.answer {
        None => (&[][..], Some("Looking…".into())),
        Some(Err(problem)) => (&[][..], Some(problem.clone())),
        Some(Ok(answer)) => (
            &answer.streams[..],
            match (answer.unplayable, answer.streams.is_empty()) {
                (0, true) => Some("Nothing for this one.".into()),
                (0, false) => None,
                (count, none) => {
                    let more = if none { "" } else { "more " };
                    let what = if count == 1 {
                        "source isn't"
                    } else {
                        "sources aren't"
                    };
                    Some(format!("{count} {more}{what} in a form BackRow can play."))
                }
            },
        ),
    };
    let streams = streams.iter().enumerate();
    Addon {
        name: addon.name.clone(),
        streams: streams
            .map(|(i, stream)| source(sources, (at, i), stream))
            .collect(),
        note,
    }
}

/// The size that an addon writes in its words.
fn size_in(words: &str) -> Option<String> {
    static SIZE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(\d+(?:[.,]\d+)?) ?([GM])i?B\b(/s)?").expect("a valid pattern")
    });
    // Not how fast it is.
    let found = SIZE.captures_iter(words).find(|c| c.get(3).is_none())?;
    let number = found[1].replace(',', ".");
    Some(format!("{number} {}B", found[2].to_uppercase()))
}

/// What the video was made from, as such files are named.
fn made_from(words: &str) -> Option<&'static str> {
    static KINDS: LazyLock<[(Regex, &str); 5]> = LazyLock::new(|| {
        [
            (r"remux", "Remux"),
            (r"blu[-_. ]?ray|b[dr][-_. ]?rip", "BluRay"),
            (r"web[-_. ]?(?:dl|rip)|web", "Web"),
            (r"hdtv|pdtv", "TV"),
            (r"dvd(?:[-_. ]?rip)?", "DVD"),
        ]
        .map(|(kind, name)| {
            let whole = format!(r"(?i)(?:^|[^a-z0-9])(?:{kind})(?:$|[^a-z0-9])");
            (Regex::new(&whole).expect("a valid pattern"), name)
        })
    });
    let found = KINDS.iter().find(|(kind, _)| kind.is_match(words));
    found.map(|(_, name)| *name)
}

fn source(sources: &Sources, at: (usize, usize), stream: &Stream) -> Source {
    // Until another is chosen, the one that's playing stands out as the chosen one does.
    let is_now = sources.chosen.is_none() && sources.playing.is_some();
    let playing = sources
        .playing
        .as_ref()
        .is_some_and(|source| is_playing(&stream.from, source));
    let about = stream.description.as_deref().unwrap_or_default();
    // Addons break names over lines to fit a narrow list.
    let name: Vec<&str> = stream.name.lines().map(str::trim).collect();
    let file = match &stream.from {
        StreamSource::Torrent { file_name, .. } => file_name.as_deref().unwrap_or_default(),
        StreamSource::Url(_) => "",
    };
    Source {
        name: name.join(" "),
        about: stream.description.clone(),
        sharp: sharpness(&stream.name).or_else(|| sharpness(about)),
        size: (stream.size.map(size))
            .or_else(|| size_in(&stream.name))
            .or_else(|| size_in(about)),
        made_from: [&stream.name, about, file].into_iter().find_map(made_from),
        is_torrent: matches!(stream.from, StreamSource::Torrent { .. }),
        on: sources.chosen == Some(at) || (is_now && sources.used_at() == Some(at)),
        mark: (playing || sources.is_used(at)).then_some(if sources.playing.is_some() {
            "Playing now"
        } else {
            "Used last time"
        }),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    Choose { addon: usize, stream: usize },
    ToggleRights,
    Play,
    Close,
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Choose { addon, stream } => app.choose_source((addon, stream)),
        Command::ToggleRights => app.browse.toggle_rights(),
        Command::Play => app.play_source(),
        Command::Close => app.close_sources(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_size_and_what_it_was_made_from() {
        let size = |words| size_in(words).unwrap_or_default();
        assert_eq!(size("Charade 1080p, 2.31 GB"), "2.31 GB");
        assert_eq!(size("up to 3 MB/s, 700MiB in all"), "700 MB");
        assert_eq!(size("1080p"), "");
        assert_eq!(made_from("Charade.1963.1080p.BluRay.x264"), Some("BluRay"));
        assert_eq!(made_from("Charade 2160p BluRay REMUX"), Some("Remux"));
        assert_eq!(made_from("Charade.720p.WEB-DL"), Some("Web"));
        assert_eq!(made_from("Charlotte's Webcam"), None);
    }
}
