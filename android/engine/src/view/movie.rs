//! The movie that's open: `Movie.kt`.

use crate::app::Glue;
use crate::engine::Command as Do;
use crate::library::{DOWNLOAD_LIMITS, size};
use crate::protocol::Source;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The download names are asked for this long before BackRow says it's still looking.
const STILL_LOOKING_SEC: u64 = 20;

#[derive(Serialize)]
pub struct Movie {
    /// None when nothing is open.
    title: Option<String>,
    /// It can be played.
    loaded: bool,
    loading: bool,
    failed: bool,
    playing: bool,
    buffering: bool,
    /// Its torrent waits for people who share it. This is what to say meanwhile.
    finding: Option<&'static str>,
    /// The room plays this one, and this phone needs a copy of its own.
    needs_file: Option<String>,
    notice: Option<String>,
    /// "1920×1080 HEVC · decoded by the phone's chip"
    how: String,
    /// It was chosen from a show's page, so its other episodes are a press away.
    has_episodes: bool,
    has_before: bool,
    has_after: bool,
    /// It was chosen from a title's page, so another source can be.
    has_sources: bool,
    /// The picture's width by its height, once it's known.
    shape: Option<f64>,
    /// The movies in a torrent whose link was pasted.
    torrent: Option<Torrent>,
    trying_link: bool,
}

#[derive(Serialize)]
struct Torrent {
    name: String,
    /// None until someone has sent the list.
    videos: Option<Vec<Video>>,
}

#[derive(Serialize)]
struct Video {
    index: usize,
    name: String,
    size: String,
}

pub fn shows(app: &Glue) -> Movie {
    let s = &app.s;
    // This phone knows a better name than the file's for what it chose.
    let known = app.playing_title().filter(|title| title.id.is_some());
    let beside = app.browse.beside.as_ref();
    Movie {
        title: known
            .map(|title| title.title.clone())
            .or_else(|| s.source.as_ref().map(Source::movie_name))
            .or_else(|| s.title.clone()),
        loaded: s.loaded,
        loading: s.loading,
        failed: s.failed,
        playing: s.playing,
        buffering: s.buffering,
        finding: s.fetching.filter(|_| s.download.is_none()).map(|since| {
            if since.elapsed().as_secs() < STILL_LOOKING_SEC {
                "Finding people sharing it…"
            } else {
                "Still looking for people sharing it…"
            }
        }),
        needs_file: s.needs_file.clone(),
        notice: s.notice.clone(),
        how: how(app),
        has_episodes: app
            .playing_title()
            .is_some_and(|title| title.show.is_some()),
        has_before: beside.is_some_and(|beside| beside.before.is_some()),
        has_after: beside.is_some_and(|beside| beside.after.is_some()),
        has_sources: known.is_some(),
        shape: s.shape,
        torrent: s.finding.as_ref().map(|finding| Torrent {
            name: finding.name.clone(),
            videos: finding.videos.as_ref().map(|videos| {
                let video = |video: &crate::torrents::TorrentFile| Video {
                    index: video.index,
                    name: video.name.clone(),
                    size: size(video.size),
                };
                videos.iter().map(video).collect()
            }),
        }),
        trying_link: s.trying_link,
    }
}

fn how(app: &Glue) -> String {
    let s = &app.s;
    let video = s.tracks.iter().find(|t| t.kind == "video" && t.selected);
    let codec = video.and_then(|video| video.codec.as_deref());
    let by = match &s.decoder {
        Some(_) => "decoded by the phone's chip",
        None => "decoded by the processor",
    };
    codec.map_or(String::new(), |codec| {
        format!("{} · {by}", codec.to_uppercase())
    })
}

#[derive(Serialize)]
pub struct Clock {
    time: f64,
    duration: f64,
}

pub fn clock(app: &Glue) -> Clock {
    Clock {
        // Often enough for the eye, and the same while nothing moves.
        time: (app.s.time * 10.0).round() / 10.0,
        duration: app.s.duration,
    }
}

#[derive(Serialize)]
pub struct Download {
    /// How much of the movie is here, 0 to 1.
    part: f64,
    done: bool,
    /// "9.6 Mbps from 5 people"
    line: String,
    paused: bool,
    /// It would use the phone's mobile data, and the person hasn't said that's fine. This is how
    /// much there's left.
    waits_for_wifi: Option<String>,
    /// The speeds to pick from.
    limits: Vec<Limit>,
}

#[derive(Serialize)]
pub struct Limit {
    kilobytes: u32,
    name: String,
    on: bool,
}

pub fn limits(app: &Glue) -> Vec<Limit> {
    let now = app.library.settings().download_limit;
    let mut all = DOWNLOAD_LIMITS.to_vec();
    if !all.contains(&now) {
        all.push(now);
    }
    let limit = |kilobytes| Limit {
        kilobytes,
        name: if kilobytes == 0 {
            "No limit".into()
        } else {
            let megabits = (f64::from(kilobytes) * 8.0 / 100.0).round() / 10.0;
            format!("{megabits} Mbps")
        },
        on: kilobytes == now,
    };
    all.into_iter().map(limit).collect()
}

/// None unless a torrent is open.
pub fn download(app: &Glue) -> Option<Download> {
    let now = app.s.download?;
    let whole = match &app.s.source {
        Some(Source::Torrent { file_size, .. }) => *file_size,
        _ => 0,
    };
    let done = now.part >= 1.0;
    let people = match now.people {
        1 => "1 person".to_string(),
        n => format!("{n} people"),
    };
    let speed = now.bytes_per_sec as f64 * 8.0 / 1e6;
    Some(Download {
        part: (now.part * 1000.0).round() / 1000.0,
        done,
        line: match (done, now.checking, now.paused) {
            (true, ..) => "Downloaded".into(),
            (_, true, _) => "Checking what's already here".into(),
            (.., true) => format!("Paused at {:.0}%", (now.part * 100.0).floor()),
            _ => format!(
                "{:.0}% · {speed:.1} Mbps from {people}",
                (now.part * 100.0).floor()
            ),
        },
        paused: now.paused,
        waits_for_wifi: app
            .is_waiting_for_wifi()
            .then(|| size((whole as f64 * (1.0 - now.part)) as u64)),
        limits: limits(app),
    })
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Command {
    /// A file on this phone, by the address Android gives it or its path.
    Open {
        address: PathBuf,
        /// It's the title whose page is open.
        #[serde(default)]
        for_title: bool,
    },
    /// A magnet link, or a link to a video.
    Find {
        address: String,
    },
    /// One of the movies in the torrent that was found.
    PlayTorrent {
        index: usize,
    },
    ForgetTorrent,
    TogglePlay,
    /// From the phone itself: a call that comes in, or a button on the headphones.
    Play,
    Pause,
    Seek {
        to: f64,
    },
    Jump {
        by: f64,
    },
    Leave,
    /// The episode before or after this one.
    Before,
    After,
    ChangeSource,
    Episodes,
    PauseDownload {
        paused: bool,
    },
    /// Downloads over mobile data after all.
    AllowDownload,
    ForgetNotice,
    /// Fills the screen, which cuts off this part of the picture at the bottom and as much at the
    /// top. Without it, the whole picture shows.
    Fill {
        below: Option<f64>,
    },
    /// What the phone is on, said when it changes.
    Connection {
        metered: bool,
    },
    /// The phone is on another network.
    NewNetwork,
    /// The app left the screen, or came back to it.
    Screen {
        shown: bool,
    },
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Open { address, for_title } => app.open_file(address, for_title),
        Command::Find { address } => app.find_address(&address),
        Command::PlayTorrent { index } => app.play_torrent(index),
        Command::ForgetTorrent => app.send(Do::CancelTorrent),
        Command::TogglePlay => app.send(Do::TogglePlay),
        Command::Play => app.play(true),
        Command::Pause => app.play(false),
        Command::Seek { to } => app.send(Do::Seek(to)),
        Command::Jump { by } => app.send(Do::Jump(by)),
        Command::Leave => app.leave(),
        Command::Before => app.play_beside(false),
        Command::After => app.play_beside(true),
        Command::ChangeSource => app.change_source(),
        Command::Episodes => app.open_episodes(),
        Command::PauseDownload { paused } => app.send(Do::PauseDownload(paused)),
        Command::AllowDownload => app.allow_download(),
        Command::ForgetNotice => app.send(Do::ForgetNotice),
        Command::Fill { below } => app.send(Do::Fill(below)),
        Command::Connection { metered } => app.set_metered(metered),
        Command::NewNetwork => app.check_room(),
        Command::Screen { shown } => app.set_hidden(!shown),
    }
}
