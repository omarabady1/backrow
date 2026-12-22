//! What's over the movie: its title and room, the controls, tracks and chat.

use crate::engine::{Command, Track};
use crate::protocol::{Member, Status};
use crate::sync::format_time;
use crate::torrents::Progress;
use crate::ui::{JUMP_SEC, Ui, selected};
use crate::video::Video;
use crate::widgets::*;
use rune::{Color, Cursor, El, Phase, ScrollSpec, Transition, Tx, col, el, row, text};
use std::time::{Duration, Instant};

/// With the chat closed, a new message shows over the movie this long.
pub const MESSAGE_SHOWS: Duration = Duration::from_secs(7);
/// "Copied" shows this long.
pub const COPIED_SHOWS: Duration = Duration::from_secs(2);
const CHAT_WIDTH: f32 = 340.0;
const BAR_HEIGHT: f32 = 112.0;
/// How long finding people for a torrent is nothing unusual.
const STILL_LOOKING: Duration = Duration::from_secs(90);

/// What the person should know or do, in the middle of the picture.
pub fn middle(ui: &Ui) -> Option<El> {
    let s = &ui.s;
    if let Some(file) = &s.needs_file {
        return Some(notice(
            "Open your copy of the movie",
            &format!("The room is watching {file}. Pick the same file on this PC."),
            Some(pill("Open my copy", true, |_: &mut Ui, tx: &mut Tx| {
                Ui::open(tx)
            })),
        ));
    }
    if let Some(since) = s.fetching {
        let (title, body) = match &s.download {
            Some(download) if download.checking => (
                "Checking what's already here".to_string(),
                "It carries on from what this PC downloaded before.".to_string(),
            ),
            Some(download) if download.people > 0 => (
                "Getting the start of the movie".to_string(),
                speed(download),
            ),
            _ => (
                looking(since).to_string(),
                "On a torrent with few people sharing it, this can take a few minutes.".to_string(),
            ),
        };
        let guest = s.room.as_ref().is_some_and(|room| !room.is_host);
        return Some(notice(
            &title,
            &body,
            guest.then(|| {
                pill("Use my own copy", false, |_: &mut Ui, tx: &mut Tx| {
                    Ui::open(tx)
                })
            }),
        ));
    }
    if s.title.is_none() {
        let host = s.room.as_ref().is_some_and(|r| r.is_host);
        return Some(if host {
            notice(
                "Pick a movie for the room",
                "Drop a movie or a .torrent file here, choose one, or paste a magnet link.",
                Some(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            row()
                                .w(220.0)
                                .h(36.0)
                                .px(16.0)
                                .center_y()
                                .radius(18.0)
                                .fill(ink::raised())
                                .child(
                                    field(&ui.magnet, "Magnet link", |ui| &mut ui.magnet)
                                        .key("magnet")
                                        .label("Magnet link")
                                        .on_submit(|ui: &mut Ui, _: &mut Tx| {
                                            ui.find_magnet();
                                        })
                                        .grow(1.0),
                                ),
                        )
                        .child(pill("Open a movie", true, |_: &mut Ui, tx: &mut Tx| {
                            Ui::open(tx)
                        })),
                ),
            )
        } else {
            // The room's own line at the top says it's connecting.
            if !s.room.as_ref().is_some_and(|room| room.online) {
                return None;
            }
            notice(
                "Waiting for the host",
                "The host hasn't picked a movie yet.",
                None,
            )
        });
    }
    let room = s.room.as_ref();
    let waiting = room
        .filter(|r| {
            r.playback
                .as_ref()
                .is_some_and(|p| p.status == Status::Waiting)
        })
        .map(|r| {
            let names: Vec<&str> = r
                .members
                .iter()
                .filter(|m| m.connected && m.buffering)
                .map(|m| {
                    if m.id == r.member_id {
                        "you"
                    } else {
                        m.name.as_str()
                    }
                })
                .collect();
            format!(
                "Waiting for {}",
                if names.is_empty() {
                    "everyone".into()
                } else {
                    names.join(", ")
                }
            )
        });
    if let Some(waiting) = waiting {
        return Some(notice(
            &waiting,
            "The movie carries on by itself once everyone is ready.",
            Some(pill("Carry on without them", false, |ui: &mut Ui| {
                ui.send(Command::SkipWaiting)
            })),
        ));
    }
    (s.loading || s.buffering).then(|| {
        let how = s.download.as_ref().filter(|download| download.part < 1.0);
        text(how.map_or("Loading…".into(), |how| {
            format!("Loading… {}", speed(how))
        }))
        .key("loading")
        .font(style(14.0, 500.0))
        .color(ink::text())
        .px(16.0)
        .py(8.0)
        .radius(18.0)
        .fill(ink::glass())
        .enter_delay(0.4)
    })
}

pub fn looking(since: Instant) -> &'static str {
    if since.elapsed() < STILL_LOOKING {
        "Finding people sharing it"
    } else {
        "Still looking for people sharing it"
    }
}

/// "1.2 MB/s from 5 people"
fn speed(download: &Progress) -> String {
    let people = match download.people {
        1 => "1 person".to_string(),
        n => format!("{n} people"),
    };
    let megabytes = download.bytes_per_sec as f64 / 1_000_000.0;
    format!("{megabytes:.1} MB/s from {people}")
}

pub fn top_bar(ui: &Ui, width: f32) -> El {
    let s = &ui.s;
    let mut left = col().gap(2.0).min_w(0.0).shrink();
    if let Some(title) = &s.title {
        left = left.child(
            text(title.clone())
                .key("title")
                .font(style(15.0, 600.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        );
    }
    let mut bar = row()
        .key("top")
        .absolute(0.0, 0.0)
        .size(width, 84.0)
        .px(22.0)
        .pt(16.0)
        .gap(12.0)
        .items_start()
        .gradient(Color::srgb(0x000000).alpha(0.7), ink::clear())
        .transition(Transition::opacity());
    if let Some(room) = &s.room {
        let sync = match (
            room.online,
            s.drift,
            room.playback.as_ref().map(|p| p.status),
        ) {
            (false, _, _) => "Connecting…".to_string(),
            (true, Some(drift), Some(Status::Playing)) => {
                let ms = (drift * 1000.0).round();
                format!(
                    "{} · {ms:+.0} ms",
                    if drift.abs() < 0.3 {
                        "In sync"
                    } else {
                        "Catching up"
                    }
                )
            }
            _ => "Connected".to_string(),
        };
        left = left.child(
            row()
                .gap(8.0)
                .center_y()
                .child(el().size(7.0, 7.0).radius(3.5).fill(if room.online {
                    ink::accent()
                } else {
                    ink::faint()
                }))
                .child(
                    text(format!("Room {} · {sync}", room.code))
                        .key("sync")
                        .font(style(13.0, 400.0))
                        .color(ink::muted()),
                ),
        );
        let link = format!(
            "{}/r/{}#t={}",
            crate::server(),
            room.code,
            room.invite_token
        );
        let copied = ui.copied.is_some_and(|at| at.elapsed() < COPIED_SHOWS);
        let label = if copied { "Copied" } else { "Copy invite" };
        bar = bar
            .child(left)
            .child(el().grow(1.0))
            .child(
                pill(label, false, move |ui: &mut Ui, tx: &mut Tx| {
                    tx.copy(link.clone());
                    ui.copied = Some(Instant::now());
                    tx.wake_after(COPIED_SHOWS + Duration::from_millis(20));
                })
                .key("copy-invite"),
            )
            .child(pill("Leave", false, |ui: &mut Ui| {
                ui.send(Command::LeaveRoom)
            }));
    } else {
        let back = icon_button(icon::LEFT, "Back to browsing", false, |ui: &mut Ui| {
            ui.send(Command::Close);
        });
        bar = bar
            .child(back)
            .child(left.pt(6.0))
            .child(el().grow(1.0))
            .child(pill(
                if s.opening_room {
                    "Opening a room…"
                } else {
                    "Watch with friends"
                },
                false,
                |ui: &mut Ui| {
                    ui.start_room();
                },
            ));
    }
    match &s.notice {
        Some(notice) => el()
            .key("top-with-notice")
            .absolute(0.0, 0.0)
            .size(width, 130.0)
            .child(bar)
            .child(
                text(notice.clone())
                    .key("notice-line")
                    .absolute(22.0, 84.0)
                    .font(style(13.0, 500.0))
                    .color(ink::warning())
                    .px(14.0)
                    .py(7.0)
                    .radius(17.0)
                    .fill(ink::glass()),
            ),
        None => bar,
    }
}

pub fn bottom_bar(ui: &Ui, width: f32, height: f32) -> El {
    let s = &ui.s;
    let shown = ui.scrub.unwrap_or(s.time);
    let playing = s.playing;
    let play = el()
        .key("play")
        .size(44.0, 44.0)
        .center()
        .radius(22.0)
        .fill(ink::text())
        .hover_fill(Color::srgb(0xe2e2e2))
        .label(if playing { "Pause" } else { "Play" })
        .child(draw(
            if playing { icon::PAUSE } else { icon::PLAY },
            22.0,
            true,
            Color::srgb(0x000000),
        ))
        .on_press(|ui: &mut Ui| ui.send(Command::TogglePlay));
    let clock = row()
        .child(
            text(format_time(shown))
                .key("time")
                .font(digits(14.0, 600.0))
                .color(ink::text()),
        )
        .child(
            text(format!(" / {}", format_time(s.duration)))
                .font(digits(14.0, 400.0))
                .color(ink::muted()),
        );
    let volume = if s.muted {
        0.0
    } else {
        (s.volume / 100.0).clamp(0.0, 1.0) as f32
    };
    let how = ui.video.as_ref().map_or("", Video::describe);
    let decoder = s.decoder.as_deref().unwrap_or("processor");
    let controls = row()
        .gap(6.0)
        .center_y()
        .child(play)
        .child(el().w(4.0))
        .child(icon_button(
            icon::BACK,
            "Back 10 seconds",
            false,
            |ui: &mut Ui| {
                ui.send(Command::Jump(-JUMP_SEC));
            },
        ))
        .child(icon_button(
            icon::FORWARD,
            "Forward 10 seconds",
            false,
            |ui: &mut Ui| {
                ui.send(Command::Jump(JUMP_SEC));
            },
        ))
        .child(icon_button(
            if s.muted { icon::MUTED } else { icon::LOUD },
            "Mute",
            false,
            |ui: &mut Ui| ui.send(Command::ToggleMute),
        ))
        .child(slider("volume", "Volume", 84.0, volume, |ui, part, _| {
            ui.send(Command::Volume(f64::from(part) * 100.0));
        }))
        .child(el().w(8.0))
        .child(clock)
        .child(el().grow(1.0))
        .child(
            text(match &s.download {
                Some(download) if download.part >= 1.0 => "Downloaded".into(),
                Some(download) => {
                    format!(
                        "{:.0}% here · {}",
                        (download.part * 100.0).floor(),
                        speed(download)
                    )
                }
                None => format!("Decoded by {decoder}, shown by {how}"),
            })
            .key("how")
            .font(style(12.0, 400.0))
            .color(ink::faint())
            .shrink()
            .truncate(),
        )
        .child(icon_button(
            icon::OPEN,
            "Open a movie or subtitles",
            false,
            |_: &mut Ui, tx: &mut Tx| {
                Ui::open(tx);
            },
        ))
        .child(icon_button(
            icon::TRACKS,
            "Subtitles and sound",
            ui.tracks_open,
            |ui: &mut Ui| {
                ui.tracks_open = !ui.tracks_open;
            },
        ))
        .children(s.room.is_some().then(|| {
            icon_button(icon::CHAT, "Chat", ui.chat_open, |ui: &mut Ui| {
                ui.chat_open = !ui.chat_open
            })
        }))
        .child(icon_button(
            icon::FULL,
            "Full screen",
            false,
            |_: &mut Ui, tx: &mut Tx| {
                tx.toggle_full_screen();
            },
        ));
    let part = if s.duration > 0.0 {
        (shown / s.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    col()
        .key("bottom")
        .absolute(0.0, height - BAR_HEIGHT)
        .size(width, BAR_HEIGHT)
        .px(22.0)
        .pt(26.0)
        .gap(6.0)
        .gradient(ink::clear(), Color::srgb(0x000000).alpha(0.85))
        .transition(Transition::opacity())
        .child(slider(
            "seek",
            "Playback position",
            width - 44.0,
            part,
            |ui, part, phase| {
                let to = f64::from(part) * ui.s.duration;
                if phase == Phase::Up {
                    ui.scrub = None;
                    ui.s.time = to;
                    ui.send(Command::Seek(to));
                } else {
                    ui.scrub = Some(to);
                }
            },
        ))
        .child(controls)
}

fn language(code: &str) -> &str {
    match code {
        "ar" | "ara" => "Arabic",
        "en" | "eng" => "English",
        "fr" | "fre" | "fra" => "French",
        "es" | "spa" => "Spanish",
        "de" | "ger" | "deu" => "German",
        "it" | "ita" => "Italian",
        "tr" | "tur" => "Turkish",
        "ja" | "jpn" => "Japanese",
        "ko" | "kor" => "Korean",
        other => other,
    }
}

pub fn track_menu(ui: &Ui) -> El {
    let choice = |key: String, label: String, on: bool, command: Box<dyn Fn() -> Command>| {
        row()
            .key(key)
            .h(34.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .radius(10.0)
            .hover_fill(ink::raised())
            .child(el().size(7.0, 7.0).radius(3.5).fill(if on {
                ink::accent()
            } else {
                ink::clear()
            }))
            .child(
                text(label)
                    .font(style(14.0, if on { 600.0 } else { 400.0 }))
                    .color(if on { ink::text() } else { ink::muted() })
                    .dir_by_paragraph()
                    .shrink()
                    .truncate(),
            )
            .on_press(move |ui: &mut Ui| {
                ui.send(command());
                ui.tracks_open = false;
            })
    };
    let heading = |label: &str| {
        text(label.to_string())
            .font(style(12.0, 600.0))
            .color(ink::faint())
            .px(12.0)
            .pt(8.0)
    };
    let name = |t: &Track| {
        let mut parts: Vec<&str> = Vec::new();
        parts.extend(t.lang.as_deref().map(language));
        parts.extend(t.title.as_deref());
        let codec = t
            .codec
            .as_deref()
            .filter(|_| t.kind == "audio")
            .map(str::to_uppercase);
        parts.extend(codec.as_deref());
        if parts.is_empty() {
            format!("Track {}", t.id)
        } else {
            parts.join(" · ")
        }
    };
    let tracks = |kind: &'static str| ui.s.tracks.iter().filter(move |t| t.kind == kind);
    let none = selected(&ui.s.tracks, "sub").is_none();
    let mut list = col()
        .key("tracks")
        .child(heading("Subtitles"))
        .child(choice(
            "sub-off".into(),
            "Off".into(),
            none,
            Box::new(|| Command::Subtitles(None)),
        ));
    for t in tracks("sub") {
        let id = t.id;
        list = list.child(choice(
            format!("sub-{id}"),
            name(t),
            t.selected,
            Box::new(move || Command::Subtitles(Some(id))),
        ));
    }
    list = list.child(heading("Sound"));
    for t in tracks("audio") {
        let id = t.id;
        list = list.child(choice(
            format!("audio-{id}"),
            name(t),
            t.selected,
            Box::new(move || Command::Audio(id)),
        ));
    }
    col()
        .key("track-menu")
        .pin(None, None, Some(22.0), Some(72.0))
        .w(300.0)
        .max_h(380.0)
        .padding(8.0)
        .radius(16.0)
        .fill(Color::srgb(0x111111))
        .child(list.scroll(ScrollSpec::default()).shrink().min_h(0.0))
}

fn message(m: &crate::protocol::ChatMessage) -> El {
    let to = m.movie_time_sec;
    col()
        .key(format!("m{}", m.id))
        .gap(2.0)
        .child(
            row()
                .gap(8.0)
                .items_baseline()
                .child(
                    text(m.name.clone())
                        .font(style(13.0, 600.0))
                        .color(name_color(&m.member_id)),
                )
                .child(
                    text(format_time(to))
                        .key("at")
                        .font(digits(12.0, 500.0))
                        .color(ink::accent_text())
                        .cursor(Cursor::Pointer)
                        .on_press(move |ui: &mut Ui| ui.send(Command::Seek(to))),
                ),
        )
        .child(
            text(m.text.clone())
                .font(style(14.0, 400.0))
                .color(ink::text())
                .dir_by_paragraph()
                .wrap(),
        )
}

pub fn chat_panel(ui: &Ui, width: f32, height: f32) -> El {
    let Some(room) = &ui.s.room else { return el() };
    let top = 76.0;
    let here = |m: &&Member| m.connected;
    let people = room.members.iter().filter(here).map(|m| {
        let state = if m.failed {
            Some("can't play it")
        } else if m.buffering {
            Some("not ready")
        } else {
            None
        };
        let me = if m.id == room.member_id { " (you)" } else { "" };
        row()
            .key(format!("p-{}", m.id))
            .gap(6.0)
            .child(
                text(format!("{}{me}", m.name))
                    .font(style(13.0, 600.0))
                    .color(name_color(&m.id)),
            )
            .children(state.map(|s| text(s).font(style(12.0, 400.0)).color(ink::warning())))
    });
    let send = |ui: &mut Ui, _: &mut Tx| {
        ui.send(Command::Chat(ui.draft.text.clone()));
        ui.draft.replace_text("");
    };
    col()
        .key("chat")
        .absolute(width - CHAT_WIDTH - 22.0, top)
        // Ends above the subtitles, so it never covers them.
        .size(CHAT_WIDTH, (height * 0.86 - top - BAR_HEIGHT).max(200.0))
        .padding(16.0)
        .gap(12.0)
        .radius(20.0)
        .fill(ink::glass())
        .child(
            row()
                .key("people")
                .flex_wrap()
                .gaps(4.0, 14.0)
                .children(people),
        )
        .child(
            col()
                .key("messages")
                .gap(12.0)
                .children(room.chat.iter().map(message))
                .scroll(ScrollSpec::stick_bottom())
                .grow(1.0)
                .min_h(0.0),
        )
        .child(
            row()
                .h(40.0)
                .pl(16.0)
                .center_y()
                .radius(20.0)
                .fill(ink::raised())
                .child(
                    field(
                        &ui.draft,
                        &format!("Message at {}", format_time(ui.s.time)),
                        |ui| &mut ui.draft,
                    )
                    .key("draft")
                    .label("Message")
                    .dir_by_paragraph()
                    .on_submit(send)
                    .grow(1.0),
                )
                .child(el().padding(3.0).child(pill("Send", true, send).h(34.0))),
        )
}

/// With the chat closed, a new message shows for a moment.
pub fn heard(ui: &Ui) -> Option<El> {
    let (id, at) = ui.heard?;
    if at.elapsed() > MESSAGE_SHOWS {
        return None;
    }
    let found = ui.s.room.as_ref()?.chat.iter().rev().find(|m| m.id == id)?;
    Some(
        el().key("heard")
            .pin(None, Some(76.0), Some(22.0), None)
            .max_w(CHAT_WIDTH)
            .px(16.0)
            .py(12.0)
            .radius(16.0)
            .fill(ink::glass())
            .transition(Transition::opacity())
            .child(message(found)),
    )
}
