//! The button to skip a part of the movie, and the next episode: `Skips.kt`.

use crate::app::Glue;
use crate::engine::Command as Do;
use crate::skips::Offer;
use serde::{Deserialize, Serialize};

/// None while there's nothing to press.
#[derive(Serialize)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum Shows {
    Skip {
        /// "Skip intro"
        label: &'static str,
        /// It has only just come up, so it shows without the controls too.
        fresh: bool,
    },
    Next {
        title: String,
        /// How soon it starts. None if it doesn't by itself.
        seconds: Option<u32>,
    },
}

pub fn shows(app: &Glue) -> Option<Shows> {
    Some(match app.skips.offer? {
        Offer::Skip { kind, fresh } => Shows::Skip {
            label: kind.button(),
            fresh,
        },
        Offer::Next(seconds) => Shows::Next {
            title: app.browse.beside.as_ref()?.after.as_ref()?.title.clone(),
            seconds,
        },
    })
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// To the end of the part, for everyone.
    Skip,
    PlayNext,
    Stay,
    /// The person has a menu open over the movie, or doesn't anymore.
    Hold {
        on: bool,
    },
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Skip => {
            if let Some(to) = app.skips.end_of_part(&app.s) {
                app.send(Do::Seek(to));
            }
        }
        Command::PlayNext => app.play_next(),
        Command::Stay => app.skips.settle(),
        Command::Hold { on } => app.holds_next = on,
    }
}
