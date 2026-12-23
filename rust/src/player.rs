//! What's over the movie: its title and room, the controls, tracks and chat.

use crate::engine::{Command, RoomView, Track};
use crate::protocol::{Member, Source, Status};
use crate::sync::format_time;
use crate::torrents::Progress;
use crate::ui::{JUMP_SEC, Question, Ui, selected};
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
            Some(pill("Open my copy", true, |ui: &mut Ui, tx: &mut Tx| {
                ui.open_file(tx)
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
                pill("Use my own copy", false, |ui: &mut Ui, tx: &mut Tx| {
                    ui.open_file(tx)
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
                        .child(pill("Open a movie", true, |ui: &mut Ui, tx: &mut Tx| {
                            ui.open_file(tx)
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
    if s.failed {
        let another = ui.playing_title().is_some_and(|title| title.id.is_some());
        return Some(notice(
            "The movie didn't start",
            s.notice.as_deref().unwrap_or("This PC couldn't open it."),
            another.then(|| {
                pill("Choose another source", true, |ui: &mut Ui| {
                    ui.change_source();
                })
            }),
        ));
    }
    let paused = s.download.as_ref().is_some_and(|download| download.paused);
    if paused && (s.loading || s.buffering) {
        return Some(notice(
            "Your download is paused",
            "This part of the movie isn't on this PC yet.",
            Some(pill("Resume", true, |ui: &mut Ui| {
                ui.send(Command::PauseDownload(false));
            })),
        ));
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

/// "9.6 Mbps from 5 people"
fn speed(download: &Progress) -> String {
    if download.paused {
        return "paused".into();
    }
    let people = match download.people {
        1 => "1 person".to_string(),
        n => format!("{n} people"),
    };
    format!(
        "{} from {people}",
        crate::player_panels::speed(download.bytes_per_sec)
    )
}

pub fn top_bar(ui: &Ui, width: f32) -> El {
    let s = &ui.s;
    let mut left = col().gap(2.0).min_w(0.0).shrink();
    // This PC knows a better name than the file's for what it chose.
    let title = ui
        .playing_title()
        .filter(|title| title.id.is_some())
        .map(|title| title.title.clone())
        .or_else(|| s.title.clone());
    if let Some(title) = &title {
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
    let company = ui.has_company();
    let back = || {
        icon_button(icon::LEFT, "Back to browsing", false, |ui: &mut Ui| {
            ui.leave();
        })
    };
    if let Some(room) = &s.room {
        let sync = match (
            room.online,
            s.drift,
            room.playback.as_ref().map(|p| p.status),
        ) {
            (false, _, _) if room.playback.is_some() => "Reconnecting…".to_string(),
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
        // On their own, a room is nothing they need to know about.
        let line = (company || !room.online).then(|| {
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
                )
        });
        left = left.children(line);
        let link = format!(
            "{}/r/{}#t={}",
            crate::server(),
            room.code,
            room.invite_token
        );
        let copied = ui.copied.is_some_and(|at| at.elapsed() < COPIED_SHOWS);
        let label = if copied { "Copied" } else { "Copy invite" };
        let alone = !company;
        bar = bar
            .children(alone.then(back))
            .child(left.pt(if alone { 6.0 } else { 0.0 }))
            .child(el().grow(1.0))
            .children(
                (room.is_host && company)
                    .then(|| pill("Host tools", false, |ui: &mut Ui| ui.host_tools = true)),
            )
            .child(
                pill(label, false, move |ui: &mut Ui, tx: &mut Tx| {
                    tx.copy(link.clone());
                    (ui.copied, ui.invited) = (Some(Instant::now()), true);
                    tx.wake_after(COPIED_SHOWS + Duration::from_millis(20));
                })
                .key("copy-invite"),
            )
            .children(company.then(|| pill("Leave", false, |ui: &mut Ui| ui.leave())));
    } else {
        bar = bar
            .child(back())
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
    // The smallest window has room for the buttons only. The arrow keys still change the volume.
    let tight = width < 900.0;
    let title = ui.playing_title();
    let line = |line: String| {
        text(line)
            .key("how")
            .font(digits(12.0, 400.0))
            .color(ink::faint())
            .shrink()
            .truncate()
    };
    let how = match &s.download {
        // Opens the download's own card.
        Some(download) => row()
            .key("download")
            .h(30.0)
            .px(10.0)
            .shrink()
            .min_w(0.0)
            .center_y()
            .radius(15.0)
            .fill(if ui.download_open {
                Color::srgb(0xffffff).alpha(0.14)
            } else {
                ink::clear()
            })
            .hover_fill(Color::srgb(0xffffff).alpha(0.2))
            .label("Your download")
            .help("Your download")
            .child(line(if tight {
                format!("{:.0}%", (download.part * 100.0).floor())
            } else if download.part >= 1.0 {
                "Downloaded".into()
            } else {
                let percent = (download.part * 100.0).floor();
                format!("{percent:.0}% · {}", speed(download))
            }))
            .on_press(|ui: &mut Ui| {
                ui.download_open = !ui.download_open;
                (ui.tracks_open, ui.browse.panel) = (false, None);
            }),
        None if tight => el(),
        None => line(format!(
            "Decoded by {}, shown by {}",
            s.decoder.as_deref().unwrap_or("processor"),
            ui.video.as_ref().map_or("", Video::describe)
        )),
    };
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
            icon::STOP,
            if s.room.is_some() {
                "Stop for everyone"
            } else {
                "Stop"
            },
            false,
            |ui: &mut Ui| ui.send(Command::Stop),
        ))
        .child(icon_button(
            if s.muted { icon::MUTED } else { icon::LOUD },
            "Mute",
            false,
            |ui: &mut Ui| ui.send(Command::ToggleMute),
        ))
        .children((!tight).then(|| {
            slider("volume", "Volume", 84.0, volume, |ui, part, _| {
                ui.send(Command::Volume(f64::from(part) * 100.0));
            })
        }))
        .child(el().w(8.0))
        .child(clock)
        .child(el().grow(1.0))
        .child(how)
        .children(title.and_then(|title| title.id.as_ref()).map(|_| {
            icon_button(icon::SWAP, "Change source", false, |ui: &mut Ui| {
                ui.change_source();
            })
        }))
        .children(title.and_then(|title| title.show.as_ref()).map(|_| {
            let open = ui.browse.panel.is_some();
            icon_button(icon::EPISODES, "Episodes", open, |ui: &mut Ui| {
                ui.toggle_episodes();
            })
        }))
        .child(icon_button(
            icon::OPEN,
            "Open a movie or subtitles",
            false,
            |ui: &mut Ui, tx: &mut Tx| {
                ui.open_file(tx);
            },
        ))
        .child(icon_button(
            icon::TRACKS,
            "Subtitles and sound",
            ui.tracks_open,
            |ui: &mut Ui| {
                ui.tracks_open = !ui.tracks_open;
                (ui.download_open, ui.browse.panel) = (false, None);
            },
        ))
        .children(s.room.is_some().then(|| {
            let open = ui.chat_open && ui.browse.panel.is_none();
            icon_button(icon::CHAT, "Chat", open, move |ui: &mut Ui| {
                (ui.chat_open, ui.browse.panel) = (!open, None);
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
        // A near miss of a button isn't a press on the picture, which pauses for everyone.
        .on_background_press(|_: &mut Ui| ())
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

/// How someone's copy of the movie is doing, and whether that holds the room up.
fn member_state(member: &Member, own_files: bool) -> (String, bool) {
    if !member.connected {
        return ("stepped out".into(), false);
    }
    let picking = own_files && member.buffering && member.copy.is_none();
    let (word, holds_up) = match member {
        _ if picking => ("picking a copy", true),
        Member { failed: true, .. } => ("can't play it", true),
        Member {
            buffering: true, ..
        } => ("catching up", true),
        _ => ("watching", false),
    };
    match &member.stats {
        Some(stats) => {
            let percent = (stats.progress * 100.0).round();
            let state = if holds_up {
                word.to_string()
            } else {
                format!("{:.0} s ahead", stats.buffered_sec)
            };
            (format!("{percent:.0}% · {state}"), holds_up)
        }
        None => (word.into(), holds_up),
    }
}

fn person(room: &RoomView, member: &Member) -> El {
    let own_files = matches!(
        room.playback.as_ref().and_then(|p| p.source.as_ref()),
        Some(Source::File { .. })
    );
    let (state, holds_up) = member_state(member, own_files);
    let me = member.id == room.member_id;
    let small = |word: &str, why: &str| {
        text(word.to_string())
            .key(word.to_string())
            .font(style(11.0, 500.0).lh(16.0))
            .color(ink::muted())
            .px(6.0)
            .radius(8.0)
            .fill(ink::raised())
            .help(why.to_string())
    };
    let own = member.copy.is_some_and(|copy| copy.own) && !own_files;
    let details = member.stats.map(|stats| {
        format!(
            "{} down · {:.0} s ready ahead · {} people",
            crate::player_panels::speed(stats.download_bps as u64),
            stats.buffered_sec,
            stats.peers
        )
    });
    let mut state = text(state)
        .key("state")
        .font(digits(12.0, 400.0))
        .color(if holds_up {
            ink::warning()
        } else {
            ink::faint()
        });
    if let Some(details) = details {
        state = state.help(details);
    }
    let remove = (room.is_host && !me).then(|| {
        let question = Question::Remove {
            id: member.id.clone(),
            name: member.name.clone(),
        };
        el().key("remove")
            .size(24.0, 24.0)
            .center()
            .radius(12.0)
            .hover_fill(ink::raised())
            .label(format!("Remove {}", member.name))
            .help("Remove from the party")
            .child(draw(icon::CLOSE, 13.0, false, ink::faint()))
            .on_press(move |ui: &mut Ui| ui.ask(question.clone()))
    });
    row()
        .key(format!("p-{}", member.id))
        .h(24.0)
        .gap(6.0)
        .center_y()
        .opacity(if member.connected { 1.0 } else { 0.6 })
        .child(
            name_first(&member.name, if me { " (you)" } else { "" })
                .font(style(13.0, 600.0))
                .color(name_color(&member.id))
                .shrink()
                .min_w(0.0)
                .truncate(),
        )
        .children(
            member
                .is_host
                .then(|| small("Host", "They picked the movie")),
        )
        .children(member.outdated.then(|| {
            small(
                "Old version",
                "Their BackRow is out of date, so some things may not work for them",
            )
        }))
        .children(own.then(|| small("Own copy", "Watching a copy from their own PC")))
        .child(el().grow(1.0))
        .child(state)
        .children(remove)
}

/// Who paused or moved the movie, for a moment.
pub fn done_by(ui: &Ui, width: f32) -> Option<El> {
    let action =
        ui.s.room
            .as_ref()?
            .playback
            .as_ref()?
            .last_action
            .as_ref()?;
    let who = action.name.as_deref().unwrap_or("Someone");
    let at = format_time(action.position_sec);
    let line = match action.kind.as_str() {
        "play" => name_first(who, &format!(" pressed play at {at}")),
        "pause" => name_first(who, &format!(" paused at {at}")),
        "seek" => name_first(who, &format!(" skipped to {at}")),
        "stop" => name_first(who, " stopped the movie"),
        "source" => name_first(who, " loaded a new movie"),
        "resume" => text("Everyone's caught up, playing"),
        "empty" => text(format!("Paused at {at} when everyone left")),
        // The room says itself who it waits for.
        _ => return None,
    };
    Some(
        el().key("done")
            .absolute(0.0, 76.0)
            .w(width)
            .center()
            .child(
                line.font(digits(13.0, 500.0))
                    .color(ink::text())
                    .px(16.0)
                    .py(7.0)
                    .radius(17.0)
                    .fill(ink::glass()),
            ),
    )
}

/// `jumps`: pressing its time takes everyone there.
pub fn message(m: &crate::protocol::ChatMessage, jumps: bool) -> El {
    let to = m.movie_time_sec;
    let at = text(format_time(to)).key("at").font(digits(12.0, 500.0));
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
                .child(if jumps {
                    at.color(ink::accent_text())
                        .cursor(Cursor::Pointer)
                        .on_press(move |ui: &mut Ui| ui.send(Command::Seek(to)))
                } else {
                    at.color(ink::faint())
                }),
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
            col()
                .key("people")
                .gap(4.0)
                .children(room.members.iter().map(|m| person(room, m))),
        )
        .child(
            col()
                .key("messages")
                .gap(12.0)
                .children(room.chat.iter().map(|m| message(m, true)))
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
            .child(message(found, true)),
    )
}
