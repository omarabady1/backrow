//! Who's in the room: their faces at the top, and the list at the side with how everyone is doing.

use crate::engine::RoomView;
use crate::player::{BAR_HEIGHT, chat_panel, heard};
use crate::protocol::{Member, Source, spaced};
use crate::ui::{Copied, Question, Ui};
use crate::widgets::*;
use rune::{Color, El, ScrollSpec, Tx, col, el, row, text};

/// The column at the side, with the people and the chat.
pub const SIDE_WIDTH: f32 = 340.0;
const SIDE_TOP: f32 = 76.0;
const GAP: f32 = 10.0;
const ROW: f32 = 36.0;
/// The list without its rows.
const AROUND_ROWS: f32 = 116.0;
/// Less than this and the chat is no use.
const LEAST_CHAT: f32 = 190.0;
/// This many rows show at once beside the chat; more scroll.
const MOST_ROWS: usize = 6;
/// This many faces show at the top.
const MOST_FACES: usize = 3;

/// How tall the column is. It ends above the subtitles, so it never covers them.
fn side_height(height: f32) -> f32 {
    (height * 0.86 - SIDE_TOP - BAR_HEIGHT).max(200.0)
}

/// Whether the people and the chat both have room in the column.
pub fn fits_both(height: f32) -> bool {
    side_height(height) >= AROUND_ROWS + 2.0 * ROW + GAP + LEAST_CHAT
}

pub fn side(ui: &Ui, room: &RoomView, width: f32, height: f32) -> El {
    let tall = side_height(height);
    let (people, chat) = (ui.shows_people(), ui.chat_open);
    let left = if chat { tall - GAP - LEAST_CHAT } else { tall };
    let rows = (left - AROUND_ROWS).clamp(ROW, MOST_ROWS as f32 * ROW);
    col()
        .key("side")
        .absolute(width - SIDE_WIDTH - 22.0, SIDE_TOP)
        .size(SIDE_WIDTH, tall)
        .gap(GAP)
        .items_end()
        .children(people.then(|| people_card(ui, room, rows)))
        .children(chat.then(|| chat_panel(ui, room)))
        .children((!chat).then(|| heard(ui)).flatten())
}

/// A person's initial in their colour.
pub fn avatar(id: &str, name: &str, size: f32) -> El {
    let first = name.trim().chars().next().unwrap_or('?');
    el().key("avatar")
        .size(size, size)
        .center()
        .radius(size / 2.0)
        .fill(name_fill(id))
        .child(
            text(first.to_uppercase().to_string())
                .font(style((size * 0.44).round(), 600.0))
                .color(name_color(id)),
        )
}

/// The faces of who's here. Pressing them opens the list.
pub fn faces(ui: &Ui, room: &RoomView) -> El {
    let (size, step) = (26.0, 19.0);
    let here: Vec<&Member> = room.members.iter().filter(|m| m.connected).collect();
    let shown = here.len().min(MOST_FACES);
    let mut stack = el().size(size + step * shown.saturating_sub(1) as f32, size);
    for (i, member) in here.iter().take(shown).enumerate() {
        // Each lies over the one before, with a gap in between.
        let ring = size + 4.0;
        stack = stack.child(
            el().key(format!("face-{}", member.id))
                .absolute(i as f32 * step - 2.0, -2.0)
                .size(ring, ring)
                .center()
                .radius(ring / 2.0)
                .fill(ink::raised())
                .child(avatar(&member.id, &member.name, size)),
        );
    }
    let open = ui.shows_people() && ui.browse.panel.is_none();
    let label = format!("Who's here: {}", here_line(here.len()));
    row()
        .key("faces")
        .h(36.0)
        .pl(6.0)
        .pr(14.0)
        .gap(8.0)
        .center_y()
        .radius(18.0)
        .fill(ink::raised())
        .hover_fill(Color::srgb(0x3a3a3a))
        .label(label)
        .help("Who's here")
        .child(stack)
        .child(
            text(here_line(here.len()))
                .key("here")
                .font(digits(14.0, 500.0))
                .color(ink::text()),
        )
        .on_press(move |ui: &mut Ui| ui.show_people(!open))
}

fn here_line(count: usize) -> String {
    format!("{count} here")
}

fn people_card(ui: &Ui, room: &RoomView, rows: f32) -> El {
    let card = col()
        .key("people")
        .w(SIDE_WIDTH)
        .padding(16.0)
        .gap(10.0)
        .radius(20.0)
        .fill(ink::glass())
        .label("In the room")
        .on_background_press(|_: &mut Ui| ())
        .child(
            row()
                .h(24.0)
                .gap(8.0)
                .center_y()
                .child(
                    text("In the room")
                        .font(style(16.0, 600.0))
                        .color(ink::text())
                        .role("heading"),
                )
                .child(
                    text(here_line(room.here()))
                        .key("count")
                        .font(digits(12.0, 400.0))
                        .color(ink::faint())
                        .grow(1.0),
                )
                .child(icon_button(
                    icon::CLOSE,
                    "Close the list",
                    false,
                    |ui: &mut Ui| ui.show_people(false),
                )),
        )
        .child(
            col()
                .key("rows")
                .max_h(rows)
                .min_h(0.0)
                .children(room.members.iter().map(|m| person(room, m)))
                .scroll(ScrollSpec::default()),
        );
    let alone = (room.members.len() == 1).then(|| {
        text("Just you so far. Send the invite to fill the row.")
            .key("alone")
            .font(style(13.0, 400.0))
            .color(ink::muted())
    });
    card.children(alone).child(invite_line(ui, room))
}

/// The code to give friends, and the link for those whose BackRow doesn't know codes yet.
fn invite_line(ui: &Ui, room: &RoomView) -> El {
    let copy = |what: Copied, name: &'static str| {
        if ui.just_copied() == Some(what) {
            "Copied"
        } else {
            name
        }
    };
    let code = room.invite_code.as_ref();
    row()
        .key("invite")
        .h(30.0)
        .gap(2.0)
        .center_y()
        .child(
            text(code.map_or("Invite friends".into(), |code| spaced(code)))
                .key("code")
                .font(digits(16.0, 600.0))
                .color(ink::text())
                .grow(1.0),
        )
        .children(code.map(|_| {
            quiet(
                copy(Copied::Code, "Copy code"),
                |ui: &mut Ui, tx: &mut Tx| ui.copy_invite(tx),
            )
            .key("copy-code")
        }))
        .child(
            quiet(
                copy(Copied::Link, "Copy link"),
                |ui: &mut Ui, tx: &mut Tx| ui.copy_link(tx),
            )
            .key("copy-link")
            .help("For friends on BackRow 0.2.0, which only knows links"),
        )
}

/// How someone's copy of the movie is doing, and whether that holds the room up.
fn member_state(member: &Member, own_files: bool) -> (String, bool) {
    if !member.connected {
        return ("Stepped out".into(), false);
    }
    // A movie from the host's PC waits for each friend to pick their own copy.
    let picking = own_files && member.buffering && member.copy.is_none();
    let (word, holds_up) = match member {
        _ if picking => ("Picking a copy", true),
        Member { failed: true, .. } => ("Can't play it", true),
        Member {
            buffering: true, ..
        } => ("Catching up", true),
        _ => ("Watching", false),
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
        .h(ROW)
        .gap(6.0)
        .center_y()
        .opacity(if member.connected { 1.0 } else { 0.6 })
        .child(avatar(&member.id, &member.name, 26.0))
        .child(
            name_first(&member.name, if me { " (you)" } else { "" })
                .font(style(14.0, 500.0))
                .color(ink::text())
                .pl(4.0)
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
