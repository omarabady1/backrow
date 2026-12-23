//! Who's in the room: their seats at the top, and the panel at the side with how everyone is doing
//! and the chat.

use crate::engine::{Command, RoomView};
use crate::player::{UNDER_TOP, chat_part, heard, side_pad};
use crate::protocol::{Member, Source, Status};
use crate::seats::{SEAT_TALL, heads, seat};
use crate::ui::{Copied, Question, Ui};
use crate::widgets::*;
use rune::{Align, El, ScrollSpec, Transition, Tx, col, el, row, text};

/// The panel at the side, with the people and the chat.
pub const SIDE_WIDTH: f32 = 340.0;
const AROUND: f32 = 18.0;
const GAP: f32 = 14.0;
/// This many sit in a row of the panel.
const IN_A_ROW: usize = 4;
const BETWEEN: f32 = 8.0;
const PLACE: f32 = (SIDE_WIDTH - 2.0 * AROUND - 3.0 * BETWEEN) / IN_A_ROW as f32;
/// A seat with a name and how they're doing under it.
const PLACE_TALL: f32 = 110.0;
const HEAD: f32 = 34.0;
/// With no more than this many, their seats are larger.
const FEW: usize = 3;
const LARGE_PLACE: f32 = 90.0;
/// Less than this and the chat is no use.
const LEAST_CHAT: f32 = 160.0;
/// This many seats show at the top.
const MOST_SEATS: usize = 3;

/// How tall the panel is. It ends above the subtitles, so it never covers them.
fn side_height(height: f32) -> f32 {
    (height * 0.86 - UNDER_TOP - 112.0).max(200.0)
}

/// Whether the people and the chat both have room in the panel.
pub fn fits_both(height: f32) -> bool {
    side_height(height) >= 2.0 * AROUND + HEAD + 2.0 * GAP + PLACE_TALL + LEAST_CHAT
}

/// How much of the window's width the panel at the side leaves free.
pub fn free_width(ui: &Ui, width: f32) -> f32 {
    let open = ui.s.room.is_some() && (ui.chat_open || ui.shows_people());
    if open || ui.browse.panel.is_some() {
        width - SIDE_WIDTH - side_pad(width)
    } else {
        width
    }
}

pub fn side(ui: &Ui, room: &RoomView, width: f32, height: f32) -> El {
    let tall = side_height(height);
    let (people, chat) = (ui.shows_people(), ui.chat_open);
    let place = col()
        .key("side")
        .absolute(width - SIDE_WIDTH - side_pad(width), UNDER_TOP)
        .w(SIDE_WIDTH)
        .items_end();
    if !people && !chat {
        return place.children(heard(ui));
    }
    let panel = col()
        .key("side-panel")
        .w(SIDE_WIDTH)
        .max_h(tall)
        .padding(AROUND)
        .gap(GAP)
        .radius(12.0)
        .fill(ink::glass())
        // The movie under it isn't there to press.
        .on_background_press(|_: &mut Ui| ());
    let left = tall - 2.0 * AROUND - HEAD - GAP;
    let seats = if chat { left - GAP - LEAST_CHAT } else { left };
    let panel = if chat { panel.h(tall) } else { panel };
    let panel = if people {
        panel.child(people_part(ui, room, seats))
    } else {
        panel.child(head("Chat", None, "Close chat", |ui, tx| {
            ui.show_chat(false, tx);
        }))
    };
    place
        .child(panel.children(chat.then(|| chat_part(ui, room))))
        .children(
            (!chat)
                .then(|| heard(ui).map(|said| said.mt(10.0)))
                .flatten(),
        )
}

fn head(title: &str, beside: Option<El>, close: &'static str, press: fn(&mut Ui, &mut Tx)) -> El {
    row()
        .key("side-head")
        .h(HEAD)
        .gap(4.0)
        .center_y()
        .child(loud(title, 28.0).grow(1.0).min_w(0.0))
        .children(beside)
        .child(icon_button(icon::CLOSE, close, false, press))
}

/// Everyone in the room, each with the head they have here.
fn everyone(room: &RoomView) -> impl Iterator<Item = (&Member, usize)> {
    let heads = heads(room.members.iter().map(|m| m.id.as_str()));
    room.members.iter().zip(heads)
}

/// The seats of who's here. Pressing them opens the list.
pub fn faces(ui: &Ui, room: &RoomView) -> El {
    let here: Vec<_> = everyone(room).filter(|(m, _)| m.connected).collect();
    let open = ui.shows_people() && ui.browse.panel.is_none();
    let count = format!("{} here", here.len());
    row()
        .key("faces")
        .h(44.0)
        .pl(10.0)
        .pr(14.0)
        .gap(4.0)
        .center_y()
        .radius(ROUND)
        .fill(ink::raised())
        .hover_fill(ink::raised_hover())
        .label(format!("Who's here: {count}"))
        .help("Who's here")
        .children(
            here.iter()
                .take(MOST_SEATS)
                .map(|(m, head)| seat(Some(*head), false, 28.0).key(format!("face-{}", m.id))),
        )
        .child(
            text(count)
                .key("here")
                .pl(6.0)
                .font(style(14.5, 700.0))
                .color(ink::text()),
        )
        .on_press(move |ui: &mut Ui| ui.show_people(!open))
}

fn people_part(ui: &Ui, room: &RoomView, most: f32) -> El {
    // The code is at the top. The link is for those whose BackRow doesn't know codes yet.
    let copied = ui.just_copied() == Some(Copied::Link);
    let link = quiet(
        if copied { "Copied" } else { "Copy link" },
        |ui: &mut Ui, tx: &mut Tx| ui.copy_link(tx),
    )
    .key("copy-link")
    .help("For friends on BackRow 0.2.0, which only knows links");
    let large_tall = PLACE_TALL + (LARGE_PLACE - PLACE) * SEAT_TALL;
    let place = if room.members.len() <= FEW && large_tall <= most {
        (LARGE_PLACE, large_tall)
    } else {
        (PLACE, PLACE_TALL)
    };
    let rows = room.members.len().div_ceil(IN_A_ROW).max(1) as f32;
    let tall = rows * (place.1 + BETWEEN) - BETWEEN;
    // With more people than fit, half a row shows that there's more.
    let shown = if tall > most {
        most.clamp(PLACE_TALL, PLACE_TALL * 1.5 + BETWEEN)
    } else {
        tall
    };
    let alone = (room.members.len() == 1).then(|| {
        text("Just you so far. Send friends the code to fill the row.")
            .key("alone")
            .font(style(13.5, 400.0))
            .color(ink::muted())
            .wrap()
    });
    col()
        .key("people")
        .gap(GAP)
        .label("In the room")
        .child(head(
            &format!("{} in the row", room.here()),
            Some(link),
            "Close the list",
            |ui, _| ui.show_people(false),
        ))
        .child(
            col()
                .key("rows")
                .h(shown)
                .child(
                    row()
                        .flex_wrap()
                        .gaps(BETWEEN, BETWEEN)
                        .children(everyone(room).map(|(m, head)| person(room, m, head, place))),
                )
                .scroll(ScrollSpec::default()),
        )
        .children(alone)
}

/// How someone is doing, in a word or two, and whether that holds the room up.
fn member_state(room: &RoomView, member: &Member) -> (String, bool) {
    if !member.connected {
        return ("Cut off".into(), member.ready.is_some());
    }
    // A movie from the host's PC waits for each friend to pick their own copy.
    let picking = own_files(room) && member.buffering && member.copy.is_none();
    let holds_up = match member {
        _ if picking => Some("Picking a copy"),
        Member { failed: true, .. } => Some("Can't play it"),
        Member {
            buffering: true, ..
        } => Some("Catching up"),
        _ => None,
    };
    let percent = member
        .stats
        .filter(|stats| stats.progress < 1.0)
        .map(|stats| format!("{:.0}%", (stats.progress * 100.0).floor()));
    if let Some(word) = holds_up {
        let percent = percent.map_or(String::new(), |percent| format!(", {percent}"));
        return (format!("{word}{percent}"), true);
    }
    let paused = room.playback.as_ref().filter(|playback| {
        let last = playback.last_action.as_ref();
        playback.status == Status::Paused
            && last.is_some_and(|last| {
                last.kind == "pause" && last.name.as_deref() == Some(&member.name)
            })
    });
    let word = if member.ready == Some(true) {
        "Ready".into()
    } else if member.outdated {
        "Old version".into()
    } else if paused.is_some() {
        "Paused it".into()
    } else if let Some(percent) = percent {
        format!("{percent} here")
    } else if member.is_host {
        "Host".into()
    } else {
        "Watching".into()
    };
    (word, false)
}

/// The movie is a file of the host's, so everyone opens their own.
fn own_files(room: &RoomView) -> bool {
    matches!(
        room.playback.as_ref().and_then(|p| p.source.as_ref()),
        Some(Source::File { .. })
    )
}

/// The rest of what's known about someone, for who points at their seat.
fn about(room: &RoomView, member: &Member, state: &str) -> String {
    let mut parts = vec![member.name.clone()];
    if member.is_host {
        parts.push("picked the movie".into());
    }
    if state != "Host" {
        parts.push(state.to_lowercase());
    }
    if member.outdated {
        parts.push("their BackRow is out of date, so some things may not work for them".into());
    }
    if member.copy.is_some_and(|copy| copy.own) && !own_files(room) {
        parts.push("watching a copy from their own PC".into());
    }
    if let Some(stats) = member.stats {
        parts.push(format!(
            "{} down, {:.0} s ready ahead, {} people",
            crate::player_panels::speed(stats.download_bps as u64),
            stats.buffered_sec,
            stats.peers
        ));
    }
    parts.join(" · ")
}

/// `place`: how wide and tall there's room for.
fn person(room: &RoomView, member: &Member, head: usize, (wide, tall): (f32, f32)) -> El {
    let (state, holds_up) = member_state(room, member);
    let about = about(room, member, &state);
    let me = member.id == room.member_id;
    let remove = (room.can_remove() && !me).then(|| {
        let question = Question::Remove {
            id: member.id.clone(),
            name: member.name.clone(),
        };
        el().key("remove")
            .pin(None, Some(-4.0), Some(-4.0), None)
            .size(24.0, 24.0)
            .center()
            .radius(12.0)
            .hover_fill(ink::raised_hover())
            .label(format!("Remove {}", member.name))
            .help("Remove from the party")
            .child(draw(icon::CLOSE, 13.0, false, ink::faint()))
            .on_press(move |ui: &mut Ui| ui.ask(question.clone()))
    });
    // Whoever is cut off leaves an empty seat.
    let head = member.connected.then_some(head);
    col()
        .key(format!("p-{}", member.id))
        .size(wide, tall)
        .items_center()
        .opacity(if member.connected { 1.0 } else { 0.6 })
        .help(about)
        .child(seat(head, holds_up, wide))
        .child(
            text(if me { "You" } else { &member.name }.to_string())
                .key("name")
                .pt(4.0)
                .max_w(wide)
                .font(style(13.5, 700.0).lh(18.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        )
        .child(
            text(state)
                .key("state")
                .max_w(wide)
                .font(style(12.0, 400.0).lh(14.0))
                .color(if holds_up {
                    ink::warning()
                } else {
                    ink::muted()
                })
                .align(Align::Center)
                .wrap()
                .max_lines(2),
        )
        .children(remove)
}

const READY_SEAT: f32 = 52.0;

/// While the movie is paused: who has pressed play, and who the others still wait for.
pub fn who_is_ready(room: &RoomView) -> El {
    let mine = room.me().is_some_and(|me| me.ready == Some(true));
    let ready = |m: &Member| m.connected && m.ready == Some(true);
    let count = room.members.iter().filter(|m| ready(m)).count();
    let gone: Vec<&Member> = room.members.iter().filter(|m| !m.connected).collect();
    let places = everyone(room).map(|(m, head)| {
        let is_ready = ready(m);
        let head = m.connected.then_some(head);
        col()
            .key(format!("ready-{}", m.id))
            .w(READY_SEAT + 12.0)
            .items_center()
            .child(
                el().size(READY_SEAT, READY_SEAT * SEAT_TALL)
                    .child(
                        seat(head, false, READY_SEAT)
                            .key("ready-seat")
                            .opacity(if is_ready { 1.0 } else { 0.45 }),
                    )
                    .children(is_ready.then(|| {
                        el().key("tick")
                            .pin(None, None, Some(-4.0), Some(-2.0))
                            .size(22.0, 22.0)
                            .center()
                            .radius(11.0)
                            .fill(ink::pink())
                            .child(draw(icon::CHECK, 14.0, false, ink::page()))
                            .transition(Transition::scale(0.4))
                    })),
            )
            .child(
                text(
                    if m.id == room.member_id {
                        "You"
                    } else {
                        &m.name
                    }
                    .to_string(),
                )
                .pt(5.0)
                .max_w(READY_SEAT + 12.0)
                .font(style(12.5, 700.0).lh(16.0))
                .color(if is_ready { ink::text() } else { ink::faint() })
                .dir_by_paragraph()
                .truncate(),
            )
            .label(format!(
                "{}: {}",
                m.name,
                match (m.connected, is_ready) {
                    (false, _) => "cut off",
                    (true, true) => "ready",
                    (true, false) => "not ready yet",
                }
            ))
    });
    let how = match gone.as_slice() {
        [] => format!("{count} of {} ready", room.members.len()),
        [one] => format!("Waiting for {} to come back", one.name),
        more => format!("Waiting for {} people to come back", more.len()),
    };
    let button = if mine {
        pill("Not yet", false, |ui: &mut Ui| ui.send(Command::NotReady))
            .help("Take back that you're ready")
    } else {
        pill("I'm ready", true, |ui: &mut Ui| {
            ui.send(Command::TogglePlay);
        })
    };
    // Someone who can't come back holds everyone up, so the way out is right here.
    let remove = gone
        .first()
        .filter(|_| room.can_remove())
        .map(|gone| remove_button(gone));
    col()
        .key("who-is-ready")
        .padding(14.0)
        .gap(12.0)
        .radius(12.0)
        .fill(ink::glass())
        // The movie under it isn't there to press.
        .on_background_press(|_: &mut Ui| ())
        .items_start()
        .child(row().flex_wrap().gaps(6.0, 8.0).children(places))
        .child(
            row()
                .flex_wrap()
                .gaps(12.0, 8.0)
                .center_y()
                .child(button)
                .children(remove)
                .child(
                    text(how)
                        .key("how-many")
                        .font(style(14.0, 600.0))
                        .color(ink::text()),
                ),
        )
}

/// Asks before it removes them.
pub fn remove_button(member: &Member) -> El {
    let question = Question::Remove {
        id: member.id.clone(),
        name: member.name.clone(),
    };
    pill(
        &format!("Remove {}", member.name),
        false,
        move |ui: &mut Ui| ui.ask(question.clone()),
    )
}
