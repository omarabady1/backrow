//! What's over the movie: its title and room, the controls, tracks and chat.

use crate::browse_view::PAD;
use crate::engine::{Command, RoomView};
use crate::people_view::{SIDE_WIDTH, faces, remove_button, who_is_ready};
use crate::playing::Watch;
use crate::protocol::{ChatMessage, Member, Status, spaced};
use crate::sync::format_time;
use crate::torrents::Progress;
use crate::ui::{Copied, JUMP_SEC, Ui};
use crate::video::Video;
use crate::widgets::*;
use rune::{
    Cursor, Direction, El, Phase, PointerEvent, ScrollSpec, Transition, Tx, col, el, row, text,
};
use std::time::{Duration, Instant};

/// With the chat closed, a new message shows over the movie this long.
pub const MESSAGE_SHOWS: Duration = Duration::from_millis(3400);
pub const BAR_HEIGHT: f32 = 124.0;
/// How long finding people for a torrent is nothing unusual.
const STILL_LOOKING: Duration = Duration::from_secs(90);
const READY_BUTTON: f32 = 76.0;

/// The middle of the picture: what the person should know or do, and while the movie waits for
/// everyone to press play, the button for that and who has.
pub fn middle(ui: &Ui) -> Option<El> {
    let s = &ui.s;
    let asks = s.room.as_ref().filter(|room| room.asks_everyone());
    let loading = (s.loading || s.buffering).then(|| {
        let how = s.download.as_ref().filter(|download| download.part < 1.0);
        how.map_or("Loading…".into(), |how| {
            format!("Loading… {}", speed(how))
        })
    });
    let (main, seats) = match (needs(ui), asks) {
        (Some(notice), asks) => (Some(notice), asks.map(|room| who_is_ready(room, None))),
        (None, Some(room)) => (Some(ready_button(room)), Some(who_is_ready(room, loading))),
        (None, None) => (loading.map(loading_line), None),
    };
    main.map(|main| {
        col()
            .key("middle-column")
            .max_w_full()
            .gap(14.0)
            .items_center()
            .child(main)
            .children(seats)
    })
}

fn loading_line(line: String) -> El {
    text(line)
        .key("loading")
        .font(style(14.0, 500.0))
        .color(ink::text())
        .px(16.0)
        .py(8.0)
        .radius(ROUND)
        .fill(ink::glass())
        .enter_delay(0.4)
}

/// Plays the movie once everyone has pressed it. Until then it's a check mark, and another press
/// takes it back.
fn ready_button(room: &RoomView) -> El {
    let ready = room.is_ready();
    let (what, face) = if ready {
        ("You're ready. Press to take it back", icon::CHECK)
    } else {
        ("I'm ready", icon::PLAY)
    };
    el().key("ready-button")
        .size(READY_BUTTON, READY_BUTTON)
        .center()
        .radius(READY_BUTTON / 2.0)
        .fill(if ready { ink::pink() } else { ink::text() })
        .hover_fill(ink::pink())
        .label(what)
        .help(what)
        .child(draw(face, 36.0, !ready, ink::page()))
        .on_press(|ui: &mut Ui| ui.press_ready())
        .transition(Transition::scale(0.8).combined(Transition::opacity()))
}

/// What keeps the movie from playing, and what to do about it.
fn needs(ui: &Ui) -> Option<El> {
    let s = &ui.s;
    if let Some(file) = &s.needs_file {
        return Some(notice(
            "Open your copy of the movie",
            &format!("The room is watching {file}. Pick the same file on this PC."),
            Some(pill("Open my copy", true, |ui: &mut Ui, tx: &mut Tx| {
                ui.pick_copy(tx)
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
        return Some(notice(
            &title,
            &body,
            Some(pill(
                "Use a copy on my PC",
                false,
                |ui: &mut Ui, tx: &mut Tx| ui.pick_copy(tx),
            )),
        ));
    }
    // The room's own line at the top says when it's connecting.
    if s.title.is_none() && s.entering {
        return None;
    }
    if s.title.is_none() {
        let host = s.room.as_ref().is_some_and(|r| r.is_host);
        return Some(if host {
            notice(
                "Pick a movie for the room",
                "Drop a movie or a .torrent file here, choose one, or paste a magnet link or a direct \
                 link to a video.",
                Some(
                    row()
                        .flex_wrap()
                        .gaps(8.0, 8.0)
                        .justify_center()
                        .child(
                            row()
                                .w(260.0)
                                .h(38.0)
                                .px(14.0)
                                .center_y()
                                .radius(ROUND)
                                .fill(ink::raised())
                                .child(address_field(ui).grow(1.0)),
                        )
                        .child(pill("Open a movie", true, |ui: &mut Ui, tx: &mut Tx| {
                            ui.open_file(tx)
                        })),
                ),
            )
        } else {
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
    let waiting = s.room.as_ref().filter(|room| {
        let playback = room.playback.as_ref();
        playback.is_some_and(|playback| playback.status == Status::Waiting)
    });
    waiting.map(waiting_for)
}

/// The movie waits, for everyone, until each person can watch it.
fn waiting_for(room: &RoomView) -> El {
    let names = |holds: fn(&Member) -> bool| -> Vec<&str> {
        let is_me = |m: &Member| m.id == room.member_id;
        let held = room.members.iter().filter(|m| holds(m));
        held.map(|m| if is_me(m) { "you" } else { &m.name })
            .collect()
    };
    let gone = names(|m| !m.connected);
    let broken = names(|m| m.connected && m.failed);
    let loading = names(|m| m.connected && m.buffering);
    let (who, why) = if !gone.is_empty() {
        (
            gone,
            "The connection dropped. The movie goes on once they're back.",
        )
    } else if !broken.is_empty() {
        (
            broken,
            "The movie doesn't play there yet. It goes on for everyone once it does.",
        )
    } else {
        (
            loading,
            "The movie carries on by itself once everyone is ready.",
        )
    };
    let title = match who.as_slice() {
        [] => "Waiting for everyone".to_string(),
        who => format!("Waiting for {}", who.join(", ")),
    };
    let stuck = room.members.iter().find(|m| {
        let can_return = m.connected && !m.failed;
        !can_return && m.id != room.member_id
    });
    let remove = stuck.filter(|_| room.can_remove()).map(remove_button);
    notice(&title, why, remove)
}

/// Where a magnet link or a link to a video is pasted. Enter opens it.
pub fn address_field(ui: &Ui) -> El {
    const WHAT: &str = "Magnet link or https:// link";
    field(&ui.address, WHAT, |ui| &mut ui.address)
        .key("address")
        .label(WHAT)
        .on_submit(|ui: &mut Ui, _: &mut Tx| ui.find_address())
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

/// The smallest window has room for the buttons only.
const TIGHT: f32 = 900.0;
const SMALLEST: f32 = 800.0;
const TOP_BUTTON: f32 = 44.0;
/// Wide enough for all they say, so they don't change size.
const CODE_WIDTH: f32 = 146.0;
const LINK_WIDTH: f32 = 106.0;
/// Where the top bar ends and other things may start.
pub const UNDER_TOP: f32 = 84.0;

/// The space at the left and right of the controls.
pub fn side_pad(width: f32) -> f32 {
    if width < TIGHT { 16.0 } else { PAD }
}

pub fn top_bar(ui: &Ui, width: f32) -> El {
    let s = &ui.s;
    let tight = width < TIGHT;
    let mut left = col().gap(1.0).min_w(0.0).shrink();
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
                .font(style(17.0, 700.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        );
    }
    let mut bar = row()
        .key("top")
        .absolute(0.0, 0.0)
        .size(width, 130.0)
        .px(side_pad(width))
        .pt(20.0)
        .gap(if tight { 8.0 } else { 12.0 })
        .items_start()
        .gradient(ink::night().alpha(0.85), ink::night().alpha(0.0))
        .transition(Transition::opacity());
    let big = |button: El| button.h(TOP_BUTTON).px(if tight { 12.0 } else { 18.0 });
    let company = ui.has_company();
    let back = || {
        icon_button(icon::LEFT, "Back to browsing", false, |ui: &mut Ui| {
            ui.leave();
        })
        .size(TOP_BUTTON, TOP_BUTTON)
        .fill(ink::raised())
        .hover_fill(ink::raised_hover())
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
            text(sync)
                .key("sync")
                .font(style(13.0, 400.0))
                .color(if room.online {
                    ink::muted()
                } else {
                    ink::warning()
                })
                .truncate()
        });
        let lines = usize::from(title.is_some()) + usize::from(line.is_some());
        left = left.children(line);
        let way_out = if company {
            big(pill("Leave", false, |ui: &mut Ui| ui.leave()))
        } else {
            back()
        };
        bar = bar
            .child(way_out)
            .child(left.pt(if lines > 1 { 0.0 } else { 10.0 }))
            .child(el().grow(1.0))
            .child(faces(ui, room))
            .children((room.is_host && company).then(|| {
                big(pill("Host tools", false, |ui: &mut Ui| {
                    ui.host_tools = true
                }))
            }))
            .child(invite(ui, room, big));
    } else {
        bar = bar
            .child(back())
            .child(left.pt(10.0))
            .child(el().grow(1.0))
            .child(big(button(
                if s.opening_room {
                    "Opening a room…"
                } else {
                    "Watch with friends"
                },
                Paint::Pink,
                |ui: &mut Ui| {
                    ui.start_room();
                },
            )));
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
                    .absolute(side_pad(width), UNDER_TOP)
                    .font(style(14.0, 500.0))
                    .color(ink::warning())
                    .px(14.0)
                    .py(8.0)
                    .radius(ROUND)
                    .fill(ink::glass()),
            ),
        None => bar,
    }
}

/// Plays the episode before or after: "Next episode: Severance S01E03".
fn episode_button(path: &'static str, which: &'static str, watch: &Watch) -> El {
    let what = format!("{which}: {}", watch.title);
    let watch = watch.clone();
    icon_button(path, which, false, move |ui: &mut Ui| {
        ui.play_beside(watch.clone());
    })
    .label(what.clone())
    .help(what)
}

pub fn bottom_bar(ui: &Ui, width: f32, height: f32) -> El {
    let s = &ui.s;
    let shown = ui.scrub.unwrap_or(s.time);
    let playing = s.playing;
    // The arrow keys still change the volume in the smallest window.
    let tight = width < TIGHT;
    let pad = side_pad(width);
    let around = if tight { 48.0 } else { 56.0 };
    // Pressed, and the others haven't all yet. The check mark for it is in the middle.
    let ready = s
        .room
        .as_ref()
        .is_some_and(|room| room.asks_everyone() && room.is_ready());
    let (what, face) = match (playing, ready) {
        (true, _) => ("Pause", icon::PAUSE),
        (false, true) => ("Waiting for the others", icon::PLAY),
        (false, false) => ("Play", icon::PLAY),
    };
    let play = el()
        .key("play")
        .size(around, around)
        .center()
        .radius(around / 2.0)
        .fill(ink::text())
        .hover_fill(ink::pink())
        .opacity(if ready { 0.45 } else { 1.0 })
        .label(what)
        .help(what)
        .child(draw(face, 26.0, true, ink::page()))
        .on_press(|ui: &mut Ui| ui.send(Command::TogglePlay));
    let time = row()
        .center_y()
        .gap(5.0)
        .child(clock(&format_time(shown), 16.0, 700.0, ink::text()).key("time"))
        .child(text("/").font(style(16.0, 400.0)).color(ink::muted()))
        .child(clock(&format_time(s.duration), 16.0, 400.0, ink::muted()).key("length"));
    let volume = if s.sound.muted {
        0.0
    } else {
        (s.sound.volume / 100.0).clamp(0.0, 1.0) as f32
    };
    let title = ui.playing_title();
    let beside = ui.browse.beside.as_ref();
    // In the smallest window, the list of episodes has to do for going back.
    let before = beside.filter(|_| width >= SMALLEST);
    let line = |line: String| {
        text(line)
            .key("how")
            .font(style(12.0, 400.0))
            .color(ink::faint())
            .shrink()
            .truncate()
    };
    // Opens the card about this PC's copy.
    let your_copy = |label: &'static str, word: String| {
        outlined(row())
            .key("your-copy")
            .h(30.0)
            .px(10.0)
            .shrink()
            .min_w(0.0)
            .center_y()
            .radius(ROUND)
            .fill(if ui.download_open {
                open_fill()
            } else {
                ink::clear()
            })
            .label(label)
            .help(label)
            .child(line(word))
            .on_press(|ui: &mut Ui| {
                ui.download_open = !ui.download_open;
                (ui.tracks_open, ui.browse.panel) = (false, None);
            })
    };
    let how = match &s.download {
        _ if s.copy.is_some() => your_copy("Your copy", "Your copy".into()),
        Some(download) => {
            let percent = (download.part * 100.0).floor();
            your_copy(
                "Your download",
                if tight {
                    format!("{percent:.0}%")
                } else if download.part >= 1.0 {
                    "Downloaded".into()
                } else {
                    format!("{percent:.0}% · {}", speed(download))
                },
            )
        }
        None if tight => el(),
        None => line(format!(
            "Decoded by {}, shown by {}",
            s.decoder.as_deref().unwrap_or("processor"),
            ui.video.as_ref().map_or("", Video::describe)
        )),
    };
    let controls = row()
        .gap(if tight { 4.0 } else { 6.0 })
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
            if s.sound.muted {
                icon::MUTED
            } else {
                icon::LOUD
            },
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
        .child(time)
        .child(el().grow(1.0))
        .child(how)
        .children(title.and_then(|title| title.id.as_ref()).map(|_| {
            icon_button(icon::SWAP, "Change source", false, |ui: &mut Ui| {
                ui.change_source();
            })
        }))
        .children(
            before
                .and_then(|b| b.before.as_ref())
                .map(|watch| episode_button(icon::PREVIOUS, "Previous episode", watch)),
        )
        .children(
            beside
                .and_then(|b| b.after.as_ref())
                .map(|watch| episode_button(icon::NEXT, "Next episode", watch)),
        )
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
            |ui: &mut Ui| ui.toggle_tracks(),
        ))
        .children(s.room.is_some().then(|| {
            let open = ui.chat_open && ui.browse.panel.is_none();
            icon_button(icon::CHAT, "Chat", open, move |ui: &mut Ui, tx: &mut Tx| {
                ui.show_chat(!open, tx);
            })
        }))
        .child(icon_button(
            icon::FULL,
            "Full screen",
            false,
            |ui: &mut Ui, tx: &mut Tx| ui.toggle_full_screen(tx),
        ));
    let bar = width - 2.0 * pad;
    let part = if s.duration > 0.0 {
        (shown / s.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    col()
        .key("bottom")
        .absolute(0.0, height - BAR_HEIGHT)
        .size(width, BAR_HEIGHT)
        .px(pad)
        .pt(26.0)
        .gap(8.0)
        .gradient(ink::night().alpha(0.0), ink::night().alpha(0.94))
        .transition(Transition::opacity())
        // A near miss of a button isn't a press on the picture, which pauses for everyone.
        .on_background_press(|_: &mut Ui| ())
        .child(
            seek_marks(ui, bar)
                .child(slider(
                    "seek",
                    "Playback position",
                    bar,
                    part,
                    |ui, part, phase| {
                        let to = f64::from(part) * ui.s.duration;
                        if phase == Phase::Up {
                            ui.scrub = None;
                            ui.seek(to);
                        } else {
                            ui.scrub = Some(to);
                        }
                    },
                ))
                .children(time_there(ui, bar)),
        )
        .child(controls)
}

/// The two ways to get friends in, each copied with a click: the code they type, and the link they
/// open. The code's place is there while the room server is still asked for it.
fn invite(ui: &Ui, room: &RoomView, big: impl Fn(El) -> El) -> El {
    let copied = ui.just_copied();
    let code = (!room.has_no_code).then(|| {
        let label = match &room.invite_code {
            Some(_) if copied == Some(Copied::Code) => "Copied".to_string(),
            Some(code) => format!("Code {}", spaced(code)),
            None => "Code •••• ••••".into(),
        };
        let button = button(&label, Paint::Pink, |ui: &mut Ui, tx: &mut Tx| {
            ui.copy_code(tx)
        });
        big(button)
            .key("copy-code")
            .min_w(CODE_WIDTH)
            .help("Copy the code, for friends to type in BackRow or on its website")
    });
    let paint = if code.is_some() {
        Paint::Dark
    } else {
        Paint::Pink
    };
    let label = if copied == Some(Copied::Link) {
        "Copied"
    } else {
        "Copy link"
    };
    let link = button(label, paint, |ui: &mut Ui, tx: &mut Tx| ui.copy_link(tx));
    row().key("invite").gap(8.0).children(code).child(
        big(link)
            .key("copy-link")
            .min_w(LINK_WIDTH)
            .help("Copy the invite link, which opens BackRow"),
    )
}

/// A tick over the seek bar for every moment someone wrote about.
fn seek_marks(ui: &Ui, width: f32) -> El {
    let length = ui.s.duration;
    let chat = ui.s.room.as_ref().map_or(&[][..], |room| &room.chat);
    let mut places: Vec<i32> = chat
        .iter()
        .filter(|m| length > 0.0 && m.movie_time_sec > 0.0 && m.movie_time_sec <= length)
        .map(|m| {
            ((m.movie_time_sec / length) as f32 * (width - SEEK_KNOB) + SEEK_KNOB / 2.0 - 1.0)
                as i32
        })
        .collect();
    places.sort_unstable();
    places.dedup();
    el().key("seek-bar")
        .size(width, 20.0)
        .children(places.into_iter().map(|at| {
            el().absolute(at as f32, 0.0)
                .size(2.0, 5.0)
                .radius(1.0)
                .fill(ink::muted())
                .a11y_hidden()
        }))
        .on_pointer_move_local(|ui: &mut Ui, at: PointerEvent, tx| {
            ui.point_at(at.x);
            tx.instant();
        })
        .on_hover_change(|ui: &mut Ui, over, _| {
            if !over {
                ui.pointing = None;
            }
        })
}

/// The time at the spot on the seek bar that the mouse is at, or that the playhead is dragged to.
fn time_there(ui: &Ui, width: f32) -> Option<El> {
    /// Room for "10:00:00".
    const WIDE: f32 = 76.0;
    let length = Some(ui.s.duration).filter(|length| *length > 0.0)?;
    let (x, time) = match (ui.scrub, ui.pointing) {
        (Some(to), _) => {
            let part = (to / length).clamp(0.0, 1.0) as f32;
            (part * (width - SEEK_KNOB) + SEEK_KNOB / 2.0, to)
        }
        (None, Some(x)) => (x, f64::from(part_at(x, width, SEEK_KNOB)) * length),
        (None, None) => return None,
    };
    let left = (x - WIDE / 2.0).clamp(0.0, (width - WIDE).max(0.0));
    Some(
        row()
            .key("time-there")
            .absolute(left, -32.0)
            .size(WIDE, 26.0)
            .justify_center()
            .a11y_hidden()
            .child(
                row()
                    .h(26.0)
                    .px(9.0)
                    .center_y()
                    .radius(ROUND)
                    .fill(ink::page())
                    .child(clock(&format_time(time), 14.0, 600.0, ink::text())),
            ),
    )
}

/// Who did what to the movie, in poster letters under the title: for a moment, or as long as a
/// friend's pause lasts and the controls show.
pub fn done_by(ui: &Ui, lately: bool, width: f32) -> Option<El> {
    let room = ui.s.room.as_ref()?;
    let playback = room.playback.as_ref()?;
    let action = playback.last_action.as_ref()?;
    // Set apart, so that an Arabic name at the start doesn't turn the English line around.
    let who = format!(
        "\u{2068}{}\u{2069}",
        action.name.as_deref().unwrap_or("someone")
    );
    let at = format_time(action.position_sec);
    let asks = room.asks_everyone();
    let stays = asks || (action.kind == "pause" && playback.status == Status::Paused);
    if !lately && !(stays && ui.controls && ui.has_company()) {
        return None;
    }
    let line = match action.kind.as_str() {
        "seek" if !lately => "Paused".to_string(),
        "wait" if playback.status == Status::Paused => {
            // Once they're back or out, it's a pause like any other.
            let gone = |m: &Member| !m.connected && action.name.as_ref() == Some(&m.name);
            match room.members.iter().any(gone) {
                true => format!("{who} lost connection"),
                false => "Paused".into(),
            }
        }
        "play" if room.waits_for_all() => "Everyone's ready".into(),
        "play" => format!("Played by {who}"),
        "pause" => format!("Paused by {who}"),
        "seek" => format!("Skipped to {at} by {who}"),
        "stop" => format!("Stopped by {who}"),
        "source" => format!("New movie from {who}"),
        "resume" => "Everyone's caught up".into(),
        "empty" => format!("Paused at {at} when everyone left"),
        // The room says itself who it waits for.
        _ => return None,
    };
    let most_wide = width - 2.0 * side_pad(width);
    let most = if ui.window_height() < 600.0 {
        40.0
    } else {
        60.0
    };
    let top = if ui.s.notice.is_some() {
        UNDER_TOP + 44.0
    } else {
        UNDER_TOP
    };
    Some(
        el().key("done")
            .absolute(0.0, 0.0)
            .size(width, top + 150.0)
            // Without the controls there's nothing dark behind it yet.
            .children((asks || !ui.controls).then(|| {
                el().absolute(0.0, 0.0)
                    .w_full()
                    .h_full()
                    .gradient(ink::night().alpha(0.7), ink::night().alpha(0.0))
            }))
            .child(
                col()
                    .key("done-column")
                    .absolute(side_pad(width), top)
                    .max_w(most_wide)
                    .gap(14.0)
                    .items_start()
                    .child(
                        loud(&line, loud_size(&line, most_wide, 2.0, most))
                            .key("done-line")
                            // English words, whatever the name in them.
                            .dir(Direction::Ltr)
                            .max_w(most_wide)
                            .max_lines(2)
                            .text_shadow(0.0, 2.0, 10.0, ink::night().alpha(0.8)),
                    ),
            )
            .transition(Transition::opacity()),
    )
}

/// `jumps`: pressing its time takes everyone there. `named`: it says who wrote it, which the next
/// ones by the same person don't.
pub fn message(m: &ChatMessage, jumps: bool, named: bool) -> El {
    let to = m.movie_time_sec;
    let at = text(format_time(to))
        .key("at")
        .font(style(14.0, 700.0).lh(20.0))
        .color(ink::accent_text());
    let at = if jumps {
        at.cursor(Cursor::Pointer)
            .help("Take everyone to this moment")
            .on_press(move |ui: &mut Ui| ui.seek(to))
    } else {
        at
    };
    col()
        .key(format!("m{}", m.id))
        .gap(5.0)
        .items_start()
        .children(named.then(|| {
            text(m.name.clone())
                .font(style(13.5, 700.0))
                .color(ink::muted())
                .dir_by_paragraph()
                .truncate()
        }))
        .child(
            row()
                .max_w_full()
                .px(13.0)
                .py(9.0)
                .gap(7.0)
                .items_start()
                .corners([12.0, 12.0, 12.0, 2.0])
                .fill(ink::raised())
                .child(at)
                .child(
                    text(m.text.clone())
                        .font(style(14.5, 400.0).lh(20.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .wrap()
                        .shrink()
                        .min_w(0.0),
                ),
        )
}

/// The chat: what was said, and a field for more. It takes what's left of the panel at the side.
pub fn chat_part(ui: &Ui, room: &RoomView) -> El {
    let send = |ui: &mut Ui, _: &mut Tx| {
        ui.send(Command::Chat(ui.draft.text.clone()));
        ui.draft.replace_text("");
    };
    let mut before = None;
    let said = room.chat.iter().map(|m| {
        let named = before != Some(&m.member_id);
        before = Some(&m.member_id);
        message(m, true, named).pt(if named { 5.0 } else { 0.0 })
    });
    col()
        .key("chat")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(12.0)
        .label("Chat")
        .child(
            col()
                .key("messages")
                .gap(5.0)
                .children(room.chat.is_empty().then(|| {
                    text(
                        "No messages yet. Everything you send is stamped with the scene it's \
                         about.",
                    )
                    .font(style(13.5, 400.0))
                    .color(ink::faint())
                    .wrap()
                }))
                .children(said)
                .scroll(ScrollSpec::stick_bottom())
                .grow(1.0)
                .min_h(0.0),
        )
        .child(
            row()
                .gap(8.0)
                .child(
                    row()
                        .h(46.0)
                        .grow(1.0)
                        .min_w(0.0)
                        .center_y()
                        .radius(ROUND)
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
                            // Its own padding, so a click anywhere in the box lands in the field.
                            .px(14.0)
                            .py(12.0)
                            .grow(1.0),
                        ),
                )
                .child(pill("Send", true, send).h(46.0)),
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
            .max_w(SIDE_WIDTH)
            .px(16.0)
            .py(12.0)
            .radius(12.0)
            .fill(ink::glass())
            .transition(rises(24.0).springs(GENTLE))
            .child(message(found, true, true)),
    )
}
