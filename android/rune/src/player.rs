//! What's over the movie.

use crate::ui::{Ui, notice_line};
use crate::widgets::*;
use backrow_phone::sync::format_time;
use backrow_phone::{Command, RoomView, Snapshot};
use rune::{Color, Drag, El, Phase, Transition, col, el, row, text};
use std::time::Instant;

const SIDE: f32 = 24.0;
const ROUND_BUTTON: f32 = 56.0;
const JUMP_SEC: f64 = 10.0;

pub fn player(ui: &Ui, (width, height): (f32, f32), edges: [f32; 4]) -> El {
    let [top, right, bottom, left] = edges;
    let pads = (left.max(SIDE), right.max(SIDE));
    let mut screen = el()
        .key("player")
        .absolute(0.0, 0.0)
        .size(width, height)
        .on_background_press(|ui: &mut Ui| {
            // A touch shows the controls, and another puts them away.
            ui.touched = if ui.controls {
                Instant::now() - std::time::Duration::from_secs(60)
            } else {
                Instant::now()
            };
            ui.tracks_open = false;
        });
    if ui.controls {
        screen = screen
            .child(shade())
            .child(top_bar(ui, width, top, pads))
            .child(middle(ui, (width, height)))
            .child(bottom_bar(ui, (width, height), bottom, pads));
    } else if ui.s.buffering {
        screen = screen.child(middle_words("Loading…", (width, height)));
    }
    if ui.tracks_open {
        screen = screen.child(tracks(ui, pads.1, bottom));
    }
    screen
}

/// Darkens the movie, so that white words are read over anything.
fn shade() -> El {
    el().key("shade")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .fill(ink::night().alpha(0.45))
        .transition(Transition::opacity())
        .a11y_hidden()
}

fn line(words: String, size: f32, color: Color) -> El {
    text(words)
        .font(style(size, 500.0))
        .color(color)
        .dir_by_paragraph()
}

/// "In sync · +12 ms"
fn sync_line(s: &Snapshot, room: &RoomView) -> String {
    if !room.online {
        return "Reconnecting…".into();
    }
    match room.drift_ms {
        Some(ms) if ms.abs() < 300 => format!("In sync · {ms:+} ms"),
        Some(ms) => format!("Catching up · {ms:+} ms"),
        None if room.waiting => "Waiting for someone's copy".into(),
        None if s.playing => "Starting…".into(),
        None => "Connected".into(),
    }
}

fn top_bar(ui: &Ui, width: f32, top: f32, (left, right): (f32, f32)) -> El {
    let s = &ui.s;
    let leave = icon_button(icon::LEFT, "Leave", true, |ui: &mut Ui| {
        ui.send(Command::Leave);
    })
    .size(48.0, 48.0);
    let mut names = col().key("names").grow(1.0).shrink().min_w(0.0).child(
        line(s.title.clone().unwrap_or_default(), 17.0, ink::text())
            .key("title")
            .truncate(),
    );
    names = names.child(
        line(s.how.clone(), 12.0, ink::faint())
            .key("how")
            .truncate(),
    );
    if let Some(room) = &s.room {
        names = names.child(line(sync_line(s, room), 13.0, ink::muted()).key("sync"));
    }
    let code = s.room.as_ref().map(|room| {
        let code = room.code.as_deref().unwrap_or("•••• ••••");
        let here = room.people.len();
        col()
            .key("code")
            .items_end()
            .child(line(format!("Code {code}"), 15.0, ink::text()))
            .child(line(format!("{here} here"), 13.0, ink::muted()))
    });
    col()
        .key("top")
        .absolute(0.0, 0.0)
        .w(width)
        .pt(top.max(12.0))
        .pl(left)
        .pr(right)
        .gap(8.0)
        .transition(Transition::opacity())
        .child(
            row()
                .gap(12.0)
                .center_y()
                .child(leave)
                .child(names)
                .children(code),
        )
        .children(notice_line(ui))
}

fn middle_words(words: &str, (width, height): (f32, f32)) -> El {
    el().key("middle-words")
        .absolute(0.0, 0.0)
        .size(width, height)
        .center()
        .child(line(words.into(), 17.0, ink::text()))
}

fn middle(ui: &Ui, size: (f32, f32)) -> El {
    let s = &ui.s;
    if s.loading {
        return middle_words("Opening…", size);
    }
    let ready = s.room.as_ref().is_some_and(|room| {
        room.asks_everyone && room.people.iter().any(|person| person.me && person.ready)
    });
    let (label, face) = match (s.playing, ready) {
        (true, _) => ("Pause", icon::PAUSE),
        (false, true) => ("You're ready. Waiting for the others", icon::CHECK),
        (false, false) => ("Play", icon::PLAY),
    };
    let around = |path, label: &'static str, by: f64| {
        el().key(label)
            .label(label)
            .size(ROUND_BUTTON, ROUND_BUTTON)
            .radius(ROUND_BUTTON / 2.0)
            .center()
            .child(draw(path, 30.0, false, ink::text()))
            .on_press(move |ui: &mut Ui| ui.press(Command::Jump { by }))
    };
    let play = el()
        .key("play")
        .label(label)
        .size(76.0, 76.0)
        .radius(38.0)
        .center()
        .fill(if ready { ink::pink() } else { ink::text() })
        .child(draw(face, 36.0, !ready, ink::page()))
        .on_press(|ui: &mut Ui| ui.press(Command::TogglePlay));
    let buttons = row()
        .gap(44.0)
        .center_y()
        .child(around(icon::BACK, "Back 10 seconds", -JUMP_SEC))
        .child(play)
        .child(around(icon::FORWARD, "Forward 10 seconds", JUMP_SEC));
    col()
        .key("middle")
        .absolute(0.0, 0.0)
        .size(size.0, size.1)
        .center()
        .gap(14.0)
        .transition(Transition::opacity())
        .child(buttons)
        .children(
            s.room
                .as_ref()
                .filter(|r| r.asks_everyone)
                .map(who_is_ready),
        )
}

/// The movie goes on once everyone has pressed play: this says who has.
fn who_is_ready(room: &RoomView) -> El {
    row()
        .key("who")
        .gap(8.0)
        .children(room.people.iter().enumerate().map(|(i, person)| {
            let state = person
                .trouble
                .unwrap_or(if person.ready { "ready" } else { "not yet" });
            let color = if person.ready {
                ink::page()
            } else {
                ink::text()
            };
            line(format!("{}: {state}", person.name), 14.0, color)
                .key(format!("who-{i}"))
                .px(12.0)
                .py(6.0)
                .radius(ROUND)
                .fill(if person.ready {
                    ink::pink()
                } else {
                    ink::raised()
                })
        }))
}

fn bottom_bar(ui: &Ui, (width, height): (f32, f32), bottom: f32, (left, right): (f32, f32)) -> El {
    let s = &ui.s;
    let wide = width - left - right;
    let shown = ui.scrub.unwrap_or(s.time);
    let subtitles = icon_button(icon::TRACKS, "Subtitles", ui.tracks_open, |ui: &mut Ui| {
        ui.tracks_open = !ui.tracks_open;
        ui.touched = Instant::now();
    })
    .size(48.0, 48.0);
    let below = row()
        .center_y()
        .gap(6.0)
        .child(clock(&format_time(shown), 16.0, 700.0, ink::text()).key("time"))
        .child(line("/".into(), 16.0, ink::muted()))
        .child(clock(&format_time(s.duration), 16.0, 400.0, ink::muted()).key("length"))
        .child(el().grow(1.0))
        .child(subtitles);
    let tall = 104.0 + bottom.max(8.0);
    col()
        .key("bottom")
        .absolute(0.0, height - tall)
        .size(width, tall)
        .pl(left)
        .pr(right)
        .transition(Transition::opacity())
        .child(seek_bar(shown, s.duration, wide))
        .child(below)
}

fn seek_bar(at: f64, length: f64, width: f32) -> El {
    /// The line is thin, but a thumb finds it.
    const HEIGHT: f32 = 48.0;
    const KNOB: f32 = 20.0;
    const THICK: f32 = 6.0;
    let part = if length > 0.0 {
        (at / length).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let travel = (width - KNOB).max(1.0);
    let bar = |wide: f32, fill: Color| {
        el().absolute(0.0, (HEIGHT - THICK) / 2.0)
            .size(wide, THICK)
            .radius(THICK / 2.0)
            .fill(fill)
            .a11y_hidden()
    };
    el().key("seek")
        .role("slider")
        .label("Playback position")
        .range_value(at, 0.0, length.max(1.0))
        .size(width, HEIGHT)
        .on_drag(move |ui: &mut Ui, d: &mut Drag, tx| {
            ui.touched = Instant::now();
            let to = f64::from(part_at(d.x, width, KNOB)) * length;
            if d.phase == Phase::Up {
                ui.scrub = None;
                if !d.cancelled() {
                    ui.s.time = to;
                    ui.press(Command::Seek { to });
                }
            } else {
                ui.scrub = Some(to);
            }
            tx.instant();
        })
        .child(bar(width, Color::srgb(0xffffff).alpha(0.3)))
        .child(bar(KNOB / 2.0 + part * travel, ink::accent()))
        .child(
            el().absolute(part * travel, (HEIGHT - KNOB) / 2.0)
                .size(KNOB, KNOB)
                .radius(KNOB / 2.0)
                .fill(ink::accent())
                .a11y_hidden(),
        )
}

fn tracks(ui: &Ui, right: f32, bottom: f32) -> El {
    let off = !ui.s.subtitles.iter().any(|track| track.on);
    let choices = std::iter::once((None, "No subtitles".to_string(), off)).chain(
        (ui.s.subtitles.iter()).map(|track| (Some(track.id), track.label.clone(), track.on)),
    );
    col()
        .key("tracks")
        .pin(None, Some(right), Some(bottom.max(8.0) + 58.0), None)
        .w(270.0)
        .padding(8.0)
        .radius(12.0)
        .fill(ink::glass())
        .on_background_press(|_: &mut Ui| ())
        .transition(Transition::opacity())
        .children(choices.map(|(id, label, on)| {
            row()
                .key(format!("track-{}", id.unwrap_or(0)))
                .role("radio")
                .label(label.clone())
                .h(48.0)
                .px(12.0)
                .gap(10.0)
                .center_y()
                .radius(ROUND)
                .fill(if on { ink::accent() } else { ink::clear() })
                .child(line(label, 16.0, ink::text()))
                .on_press(move |ui: &mut Ui| {
                    ui.tracks_open = false;
                    ui.press(Command::Subtitle { id });
                })
        }))
}
