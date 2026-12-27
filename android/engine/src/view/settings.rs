//! The person's name, where movies go and how much of the internet they take: `Settings.kt`.

use super::movie::{Limit, limits};
use crate::app::Glue;
use crate::library::{Download, State};
use crate::sync::now_ms;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize)]
pub struct Page {
    name: String,
    always_keep: bool,
    /// Where new downloads go.
    folder: PathBuf,
    /// Whether the person picked it.
    folder_picked: bool,
    limits: Vec<Limit>,
    /// In KB/s.
    upload_limit: u32,
    next_by_itself: bool,
    skip_buttons: bool,
    problem: Option<String>,
    /// The one that has just been watched, and waits for an answer.
    ended: Option<Kept>,
}

#[derive(Serialize)]
pub struct Kept {
    id: String,
    name: String,
    /// "1.4 GB, 45% downloaded · Deleted in 5 days unless you keep it"
    line: String,
    in_use: bool,
    /// It's deleted unless the person says to keep it.
    asks: bool,
}

/// "in 5 days", for something this long away.
fn days_left(at: u64) -> String {
    let hours = (at as f64 - now_ms()).max(0.0) / 3_600_000.0;
    match (hours / 24.0).round() as u64 {
        0 => "today".into(),
        1 => "in a day".into(),
        n => format!("in {n} days"),
    }
}

pub fn kept(download: &Download) -> Kept {
    let state = match (download.state, download.delete_at) {
        (State::Active, _) => "In use".to_string(),
        (State::Pending, Some(at)) => format!("Deleted {} unless you keep it", days_left(at)),
        (State::Pending, None) => "Keep or delete?".into(),
        (State::Kept, _) => "Kept".into(),
    };
    Kept {
        id: download.info_hash.clone(),
        name: download.name.clone(),
        line: format!("{} · {state}", download.how_much()),
        in_use: download.state == State::Active,
        asks: download.state == State::Pending,
    }
}

pub fn shows(app: &Glue) -> Page {
    let settings = app.library.settings();
    Page {
        name: app.name(),
        always_keep: settings.always_keep,
        folder: app.library.folder(),
        folder_picked: settings.folder.is_some(),
        limits: limits(app),
        upload_limit: settings.upload_limit,
        next_by_itself: settings.next_by_itself,
        skip_buttons: settings.skip_buttons,
        problem: app.settings_problem.clone(),
        ended: app.ended.as_ref().map(kept),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    Name {
        name: String,
    },
    AlwaysKeep {
        on: bool,
    },
    /// The folder for new downloads. None when what was picked isn't on the phone.
    Folder {
        path: Option<PathBuf>,
    },
    /// Back to the one from before any was picked.
    UsualFolder,
    DownloadLimit {
        kilobytes: u32,
    },
    UploadLimit {
        kilobytes: u32,
    },
    NextByItself {
        on: bool,
    },
    SkipButtons {
        on: bool,
    },
    Keep {
        id: String,
    },
    Delete {
        id: String,
    },
    /// The question about a movie was closed. It can be answered later.
    ForgetEnded,
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Name { name } => app.set_name(&name),
        Command::AlwaysKeep { on } => app.change_settings(|settings| settings.always_keep = on),
        Command::Folder { path } => app.set_folder(path),
        Command::UsualFolder => app.change_settings(|settings| settings.folder = None),
        Command::DownloadLimit { kilobytes } => {
            app.change_settings(|settings| settings.download_limit = kilobytes);
        }
        Command::UploadLimit { kilobytes } => {
            app.change_settings(|settings| settings.upload_limit = kilobytes);
        }
        Command::NextByItself { on } => {
            app.change_settings(|settings| settings.next_by_itself = on);
        }
        Command::SkipButtons { on } => {
            app.change_settings(|settings| settings.skip_buttons = on);
        }
        Command::Keep { id } => app.keep_download(&id),
        Command::Delete { id } => app.delete_download(&id),
        Command::ForgetEnded => app.ended = None,
    }
}
