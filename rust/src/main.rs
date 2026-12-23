//! BackRow in Rust: browse, and play a movie with subtitles and chat on top,
//! in step with a BackRow room. See `README.md`.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod addon_parse;
mod addons;
mod browse;
mod browse_view;
mod captions_view;
mod catalog;
mod copies;
mod disk_cache;
mod engine;
mod folders;
mod full_screen;
mod join_view;
mod library;
mod links;
mod mpv;
mod parties;
mod people_view;
mod pictures;
mod player;
mod player_panels;
mod playing;
mod protocol;
mod release;
mod room;
mod seats;
mod settings_view;
mod subtitle_search;
mod subtitles;
mod sync;
mod torrents;
mod ui;
mod video;
mod web;
mod widgets;

use addons::Addons;
use engine::Engine;
use library::Library;
use mpv::Mpv;
use rune::{App, AppSpec, Waker};
use std::path::PathBuf;
use std::sync::Arc;
use ui::{Launch, Ui};
use video::Video;

const SERVER: &str = "https://backrow.abadyapps.workers.dev";

/// The room server, or another one named in BACKROW_SERVER (for testing).
pub fn server() -> String {
    std::env::var("BACKROW_SERVER").map_or_else(
        |_| SERVER.to_string(),
        |s| s.trim_end_matches('/').to_string(),
    )
}

/// How mpv should behave whatever shows its picture.
fn player_options() -> Vec<(String, String)> {
    let mut options: Vec<(String, String)> = [
        // Only this program decides what mpv does: no settings files, scripts or keys of its own.
        ("config", "no"),
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("input-default-bindings", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        ("terminal", "no"),
        ("idle", "yes"),
        ("pause", "yes"),
        ("keep-open", "yes"),
        ("hr-seek", "yes"),
        // The engine picks the subtitles.
        ("sub-auto", "no"),
        // The engine turns subtitles on. When mpv may pick, it picks as the engine would.
        ("sid", "no"),
        ("slang", "ara,ar,eng,en"),
        ("subs-fallback", "no"),
        // After a jump, the line that's being said shows too.
        ("demuxer-mkv-subtitle-preroll", "yes"),
        ("sub-font-size", "38"),
        ("sub-border-size", "2.5"),
        ("audio-client-name", "BackRow (Rust test)"),
    ]
    .iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    // For testing: BACKROW_MPV="ao=null,mute=yes".
    if let Ok(more) = std::env::var("BACKROW_MPV") {
        options.extend(more.split(',').filter_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            Some((name.to_string(), value.to_string()))
        }));
    }
    options
}

/// Starts mpv, its picture, and the thread that runs them.
pub fn start(
    library: Arc<Library>,
    addons: Arc<Addons>,
    waker: Waker,
) -> Result<(Mpv, Video, Engine), String> {
    let mut problem = String::new();
    for (layer, extra) in Video::candidates() {
        let options = [player_options(), extra].concat();
        let started =
            Mpv::new(&options).and_then(|mpv| Ok((Video::new(layer, &mpv, waker.clone())?, mpv)));
        match started {
            Ok((video, mpv)) => {
                let engine = Engine::start(mpv.clone(), server(), library, addons, waker);
                return Ok((mpv, video, engine));
            }
            Err(e) => {
                eprintln!("{e}");
                problem = e;
            }
        }
    }
    Err(problem)
}

/// `backrow-player [movie, .torrent file or magnet link] [--room] [--join LINK] [--name NAME]`
fn launch() -> Launch {
    let mut launch = Launch {
        name: None,
        file: None,
        magnet: None,
        invite: None,
        start_room: false,
    };
    let mut args = rune::extra_args().iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--room" => launch.start_room = true,
            "--join" => launch.invite = args.next().cloned(),
            "--name" => launch.name = args.next().cloned(),
            _ if arg.starts_with("magnet:") => launch.magnet = Some(arg.clone()),
            _ => launch.file = Some(PathBuf::from(arg)),
        }
    }
    launch
}

fn main() {
    let spec = AppSpec {
        setup: Some(ui::setup),
        poll: Some(ui::poll),
        on_key: Some(ui::on_key),
        min_size: Some((720.0, 480.0)),
        fonts: widgets::FONTS,
        families: ("Schibsted Grotesk", "ui-monospace"),
        ..AppSpec::new(
            "BackRow (Rust test)",
            (1200.0, 720.0),
            || Ui::new(launch()),
            ui::view,
        )
    };
    App::new(spec)
        .on_key_capture(ui::on_key_first)
        .on_close(ui::close)
        .run();
}
