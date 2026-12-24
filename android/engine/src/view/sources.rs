//! Choosing where to watch a title from: `Sources.kt`.

use crate::addon_parse::{Stream, StreamSource};
use crate::app::Glue;
use crate::browse::{SourceAddon, Sources};
use crate::playing::is_playing;
use crate::release::sharpness;
use serde::{Deserialize, Serialize};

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
    Source {
        name: name.join(" "),
        about: stream.description.clone(),
        sharp: sharpness(&stream.name).or_else(|| sharpness(about)),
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
