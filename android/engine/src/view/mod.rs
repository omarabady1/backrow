//! What the screens show and what they can ask for, by area. Each area has a file here that turns
//! what the app knows into JSON, and takes the area's commands: `{"do": "seek", "to": 12.5}`.
//! Kotlin has a file of the same name for each.
//!
//! An area is told to Kotlin only when its JSON changed, so what changes all the time, like the
//! clock, is an area of its own.

mod addons;
mod browse;
mod chat;
mod downloads;
mod movie;
mod party;
mod settings;
mod skips;
mod sources;
mod subtitles;

use crate::app::{Glue, Said};

/// Tells the screens what changed of the movie and its room.
pub(crate) fn say_playing(app: &Glue, told: &Said) {
    told.say("movie", &movie::shows(app));
    told.say("clock", &movie::clock(app));
    told.say("skips", &skips::shows(app));
    told.say("download", &movie::download(app));
    told.say("downloads", &downloads::shows(app));
    told.say("party", &party::shows(app));
    told.say("chat", &chat::shows(app));
    told.say("subtitles", &subtitles::shows(app));
    told.say("lines", &subtitles::lines(app));
    told.say("saidNow", &subtitles::said_now(app));
    told.say("flash", &subtitles::flash(app));
}

/// The same of everything else, which only changes when an addon answers or the person does
/// something.
pub(crate) fn say_browsing(app: &Glue, told: &Said) {
    told.say("home", &browse::home(app));
    for (area, row) in browse::rows(app) {
        told.say(&area, &row);
    }
    told.say("my_list", &browse::my_list(app));
    told.say("search", &browse::search(app));
    told.say("title", &browse::title(app));
    told.say("episodes", &browse::episodes(app));
    told.say("sources", &sources::shows(app));
    told.say("addons", &addons::shows(app));
    told.say("settings", &settings::shows(app));
}

/// The person did something in an area.
pub(crate) fn take(app: &mut Glue, area: &str, command: &str) -> serde_json::Result<()> {
    match area {
        "movie" => movie::take(app, serde_json::from_str(command)?),
        "skips" => skips::take(app, serde_json::from_str(command)?),
        "party" => party::take(app, serde_json::from_str(command)?),
        "chat" => chat::take(app, serde_json::from_str(command)?),
        "subtitles" => subtitles::take(app, serde_json::from_str(command)?),
        "browse" => browse::take(app, serde_json::from_str(command)?),
        "downloads" => downloads::take(app, serde_json::from_str(command)?),
        "sources" => sources::take(app, serde_json::from_str(command)?),
        "addons" => addons::take(app, serde_json::from_str(command)?),
        "settings" => settings::take(app, serde_json::from_str(command)?),
        _ => eprintln!("There's no area {area}"),
    }
    Ok(())
}
