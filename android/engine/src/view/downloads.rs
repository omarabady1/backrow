//! What the person asked to download, and what parties did: `Downloads.kt`.

use super::settings::{Kept, kept};
use crate::app::Glue;
use crate::downloads::{Doing, Shown, from_parties};
use crate::engine::Command as Do;
use crate::library::size;
use serde::{Deserialize, Serialize};

#[derive(Serialize)]
pub struct Page {
    asked: Vec<One>,
    parties: Vec<Kept>,
    /// How much room they take together.
    total: String,
}

#[derive(Serialize)]
struct One {
    /// The title's or episode's kind and id: "movie/tt0056923".
    key: String,
    name: String,
    poster: Option<String>,
    /// How much of it is here, 0 to 1.
    part: f64,
    /// "43% · 1.8 GB of 4.1 GB", or "4.1 GB" once it's whole.
    amount: String,
    /// "27.2 Mbps, 12 min left"
    line: String,
    /// All of it is here.
    done: bool,
    /// Something arrives.
    moves: bool,
    /// It only goes on when the person says so: it's paused, or it stopped.
    rests: bool,
    /// Why it stopped is in `line`.
    failed: bool,
    can_play: bool,
    /// It would use the phone's mobile data, and the person hasn't said that's fine.
    waits_for_wifi: bool,
    /// It's about to play.
    opening: bool,
}

fn one(app: &Glue, shown: &Shown) -> One {
    let item = &shown.item;
    let percent = (item.part() * 100.0).floor();
    let waits_for_wifi = shown.doing == Doing::Offline && app.are_downloads_waiting_for_wifi();
    One {
        key: item.key(),
        name: item.watch.title.clone(),
        poster: item.poster.clone(),
        part: (item.part() * 1000.0).floor() / 1000.0,
        amount: match (item.done, shown.amount()) {
            (true, amount) => amount,
            (false, amount) if amount.is_empty() => format!("{percent:.0}%"),
            (false, amount) => format!("{percent:.0}% · {amount}"),
        },
        line: if waits_for_wifi {
            "Waits for Wi-Fi".into()
        } else {
            shown.line()
        },
        done: item.done,
        moves: matches!(shown.doing, Doing::Arriving { .. }),
        rests: matches!(shown.doing, Doing::Paused | Doing::Stopped(_)),
        failed: matches!(shown.doing, Doing::Stopped(_) | Doing::Gone),
        can_play: shown.can_play(),
        waits_for_wifi,
        opening: app.is_opening(&item.key()),
    }
}

pub fn shows(app: &Glue) -> Page {
    let asked = &app.s.downloads;
    let parties = from_parties(app.library.downloads(), asked);
    let here = asked.iter().map(|shown| shown.item.here);
    let bytes = here.sum::<u64>() + parties.iter().map(|d| d.size_bytes).sum::<u64>();
    Page {
        asked: asked.iter().map(|shown| one(app, shown)).collect(),
        parties: parties.iter().map(kept).collect(),
        total: size(bytes),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    /// These are for one of them, by its key.
    Play {
        key: String,
    },
    Pause {
        key: String,
        paused: bool,
    },
    /// Cancels it, or takes it off the phone.
    Delete {
        key: String,
    },
    /// Looks for another source to download it from.
    Another {
        key: String,
    },
    PauseAll,
    /// They needn't wait for Wi-Fi.
    UseMobileData,
}

pub fn take(app: &mut Glue, command: Command) {
    let watch = |app: &Glue, key: &str| {
        let mut all = app.s.downloads.iter();
        let shown = all.find(|shown| shown.item.key() == key);
        shown.map(|shown| shown.item.watch.clone())
    };
    match command {
        Command::Play { key } => {
            if let Some(watch) = watch(app, &key) {
                app.play_download(&watch);
            }
        }
        Command::Pause { key, paused } => app.send(Do::PauseOne(key, paused)),
        Command::Delete { key } => app.send(Do::DeleteOne(key)),
        Command::Another { key } => {
            if let Some(watch) = watch(app, &key) {
                app.choose_download(watch);
            }
        }
        Command::PauseAll => {
            for shown in app.s.downloads.iter().filter(|shown| !shown.item.done) {
                app.send(Do::PauseOne(shown.item.key(), true));
            }
        }
        Command::UseMobileData => app.allow_downloads(),
    }
}
