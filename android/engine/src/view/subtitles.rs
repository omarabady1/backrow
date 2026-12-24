//! The subtitles: `Subtitles.kt`.

use crate::app::Glue;
use crate::engine::Command as Do;
use crate::subtitles::Choice;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct Subtitles {
    /// The movie's own.
    tracks: Vec<Track>,
}

#[derive(Serialize)]
struct Track {
    /// Its number among the file's streams.
    stream: u32,
    name: String,
    on: bool,
}

pub fn shows(app: &Glue) -> Subtitles {
    let choice = &app.s.subtitles.movie.choice;
    let tracks = app.s.tracks.iter().filter(|track| track.is_in_file("sub"));
    Subtitles {
        tracks: tracks
            .filter_map(|track| {
                let stream = track.stream?;
                Some(Track {
                    stream,
                    name: track.name(),
                    on: *choice == Choice::File { stream },
                })
            })
            .collect(),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// One of the movie's own, or none.
    Choose { stream: Option<u32> },
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Choose { stream } => app.send(Do::Subtitles(match stream {
            Some(stream) => Choice::File { stream },
            None => Choice::Off,
        })),
    }
}
