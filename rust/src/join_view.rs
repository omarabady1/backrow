//! Joining a party: the ticket for a friend's code, the parties this PC was in, and starting one.

use crate::browse_view::{PAD, heading, known_name, line_across, sheet, words};
use crate::engine::{Command, NO_NAME};
use crate::parties::Party;
use crate::player::{address_field, message};
use crate::protocol::{MAX_NAME_LENGTH, typed_code};
use crate::seats::seat;
use crate::sync::{ago, format_time};
use crate::ticket::{self, Part};
use crate::ui::{Front, Question, Ui};
use crate::widgets::*;
use rune::{Color, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, el, row, text, text_input};

/// The bar on top, and the space under it.
const TOP: f32 = 68.0 + 26.0;
/// How many past parties are listed until the person asks for all of them.
const PARTIES_SHOWN: usize = 4;
/// Narrower than this, the parts go under each other.
const SIDE_BY_SIDE: f32 = 900.0;

/// The ticket's field for the person's name.
pub const NAME_FIELD: &str = "name";

/// Joining friends, going back to a party, or playing something of your own. Once they're in, it
/// makes way for the room, and the ticket is torn.
pub fn join_page(ui: &Ui, width: f32, height: f32) -> El {
    let wide = (width - 2.0 * PAD).min(1080.0);
    let two = width >= SIDE_BY_SIDE;
    let gap = 56.0;
    let each = if two { (wide - gap) / 2.0 } else { wide };
    let own = start_your_own(ui).w(each);
    let parts = if ui.parties.is_empty() {
        col().child(own)
    } else {
        let parties = your_parties(ui).w(each);
        let parts = if two { row().items_start() } else { col() };
        parts
            .gap(if two { gap } else { 40.0 })
            .child(parties)
            .child(own)
    };
    let around = |part: El| match ui.torn {
        Some(_) => ticket::makes_way(part),
        None => part,
    };
    col()
        .key("join")
        .min_h(height)
        .pt(TOP)
        .items_center()
        // In front of the rest when it falls.
        .child(ticket(ui, wide).paint_order(1))
        .child(around(parts.key("parts").w(wide).pt(42.0).pb(28.0)))
        .child(el().grow(1.0))
        .child(around(seats(width)))
        .on_mount(Ui::ticket_is_here)
}

/// The ticket: a friend's code and your name go on it.
fn ticket(ui: &Ui, wide: f32) -> El {
    let join = |ui: &mut Ui, tx: &mut Tx| ui.join_party(tx);
    let two = wide >= SIDE_BY_SIDE - 2.0 * PAD;
    let label = |line: &str| {
        text(line.to_string())
            .font(style(15.0, 700.0))
            .color(ink::page())
    };
    let left = if two { (wide * 0.56).round() } else { wide };
    let (edge, side) = if two {
        (44.0 + 24.0, 26.0)
    } else {
        (0.0, 24.0)
    };
    let question = if two {
        "Someone sent\nyou a code?"
    } else {
        "Someone sent you a code?"
    };
    let lines = if two { 2.0 } else { 1.0 };
    let size = loud_size(question, left - edge - 2.0 * side, lines, 54.0);
    let hint = match &ui.ticket_link {
        Some(link) if link.has_no_code => "Your invite",
        _ => "0000 0000",
    };
    let code = on_ticket(&ui.invite, hint, 24.0, |ui| &mut ui.invite)
        .key("invite")
        .label("Invite code")
        .on_input_change(|ui: &mut Ui, _: &mut Tx| {
            // What was wrong with the last one says nothing about this one.
            if ui.s.notice.is_some() {
                ui.send(Command::ForgetNotice);
            }
            ui.ticket_link = None;
            if ui.read_link() {
                return;
            }
            if let Some((code, caret)) = typed_code(&ui.invite.text, ui.invite.focus) {
                ui.invite.amend_text(code);
                ui.invite.set_caret(caret);
            }
        })
        .on_input_key(|ui: &mut Ui, e: &KeyEvent, _: &mut Tx| {
            // The space comes back by itself, so Delete takes the digit after it.
            let edit = &mut ui.invite;
            let space = edit
                .text
                .get(edit.focus..)
                .is_some_and(|rest| rest.starts_with(' '));
            if e.key == Key::Delete && edit.anchor == edit.focus && space {
                edit.set_caret(edit.focus + 1);
            }
            false
        })
        .on_submit(join);
    let going = if ui.s.finding_party || ui.torn.is_some() {
        "Joining…"
    } else {
        "Join them"
    };
    let main = row()
        .key("main-part")
        .w(left)
        .px(side)
        .py(26.0)
        .gap(24.0)
        .child(ticket::paper(Part::Main, two))
        .children(two.then(ticket::admit_one))
        .child(
            col()
                .key("printed")
                .grow(1.0)
                .min_w(0.0)
                .child(ticket::heading(&ui.invite.text))
                .child(loud(question, size).color(ink::page()).pt(16.0).pb(20.0))
                .child(el().grow(1.0))
                .child(ticket::details()),
        );
    let stub = col()
        .key("code-stub")
        .w(if two { wide - left } else { wide })
        .pl(side)
        .pr(if two { 34.0 } else { side })
        .py(26.0)
        .gap(8.0)
        .child(ticket::paper(Part::Stub, two))
        .child(label("8 digits from your friend, or their link"))
        .child(
            row().gap(10.0).child(boxed(code, 58.0)).child(
                button(going, Paint::Dark, join)
                    .key("join-them")
                    .fill(ink::page())
                    .h(58.0)
                    .px(20.0),
            ),
        )
        .children(ui.s.notice.as_ref().map(|line| problem("problem", line)))
        .child(label("Your name").pt(6.0))
        .child(
            row().child(boxed(
                on_ticket(&ui.name, "What friends call you", 16.0, |ui| &mut ui.name)
                    .key(NAME_FIELD)
                    .label("Your name")
                    .max_len(MAX_NAME_LENGTH)
                    .on_input_change(|ui: &mut Ui, _: &mut Tx| ui.nameless = false)
                    .dir_by_paragraph(),
                46.0,
            )),
        )
        .children(ui.nameless.then(|| problem("no-name", NO_NAME)))
        .child(el().grow(1.0).min_h(8.0))
        .child(ticket::barcode(&ui.invite.text));
    let (main, stub) = match ui.torn {
        Some(_) => (
            ticket::torn(main, Part::Main, two),
            ticket::torn(stub, Part::Stub, two),
        ),
        None => (main, ui.opening.stub(stub, two)),
    };
    let whole = if two { row() } else { col() };
    let whole = whole.key("ticket").w(wide).child(main).child(stub);
    ui.opening.whole(whole, two)
}

/// What's wrong with a field, under it.
fn problem(key: &'static str, line: &str) -> El {
    text(line.to_string())
        .key(key)
        .font(style(14.5, 600.0))
        .color(ink::deep())
        .dir_by_paragraph()
        .wrap()
}

/// A field in ink on the ticket's white boxes.
fn on_ticket(
    edit: &TextEdit,
    hint: &str,
    size: f32,
    lens: impl for<'a> Fn(&'a mut Ui) -> &'a mut TextEdit + 'static,
) -> El {
    text_input(edit, style(size, 700.0))
        .single_line()
        .color(ink::page())
        .placeholder(hint, Color::srgb(0x8c6361))
        .on_edit(lens)
}

fn your_parties(ui: &Ui) -> El {
    let shown = if ui.all_parties {
        ui.parties.len()
    } else {
        PARTIES_SHOWN
    };
    col()
        .key("parties")
        .gap(8.0)
        .child(loud("Your parties", 34.0))
        .children(
            ui.parties
                .iter()
                .take(shown)
                .map(|party| party_row(ui, party)),
        )
        .children((ui.parties.len() > shown).then(|| {
            let label = format!("Show all {}", ui.parties.len());
            row().pt(6.0).child(pill(&label, false, |ui: &mut Ui| {
                ui.all_parties = true;
            }))
        }))
}

fn start_your_own(ui: &Ui) -> El {
    let find = |ui: &mut Ui| ui.find_address();
    let opening = if ui.s.trying_link {
        "Opening…"
    } else {
        "Open"
    };
    let empty = if ui.s.opening_room {
        "Opening a room…"
    } else {
        "Start an empty party"
    };
    col()
        .key("own")
        .gap(14.0)
        .child(loud("Start your own", 34.0))
        .child(
            words(
                "Open a movie, a torrent or a link. Watch alone, or send friends the code.",
                ink::muted(),
            )
            .font(style(15.0, 400.0)),
        )
        .child(
            row()
                .flex_wrap()
                .gaps(10.0, 10.0)
                .child(
                    pill(
                        "Open a movie or torrent file",
                        true,
                        |ui: &mut Ui, tx: &mut Tx| ui.open_file(tx),
                    )
                    .h(46.0),
                )
                .child(
                    pill(empty, false, |ui: &mut Ui, tx: &mut Tx| {
                        ui.start_party(tx);
                    })
                    .h(46.0),
                ),
        )
        .child(text_field(
            "Or paste a link",
            address_field(ui),
            Some(button(opening, Paint::Pink, find)),
        ))
}

// ---- the seats ----

const SEAT: f32 = 150.0;

/// The front row along the bottom of the window, every seat taken and one of them pink.
fn seats(width: f32) -> El {
    let count = ((width - 40.0) / (SEAT + 24.0)).floor().max(3.0) as usize;
    row()
        .key("seats")
        .w(width)
        .px(20.0)
        .justify_around()
        .a11y_hidden()
        .children(
            (0..count).map(|i| seat(Some(i * 3), i == count / 2, SEAT).key(format!("seat-{i}"))),
        )
}

// ---- parties this PC was in ----

/// "3 hours ago · with Laila · stopped at 0:21"
fn party_line(party: &Party) -> String {
    let others = party.others();
    let mut parts = vec![
        ago(party.last_seen_at),
        if others.is_empty() {
            "just you".into()
        } else {
            format!("with {}", others.join(", "))
        },
    ];
    if party.source.is_some() {
        parts.push(format!("stopped at {}", format_time(party.position_sec)));
    }
    parts.join(" · ")
}

fn party_name(ui: &Ui, party: &Party) -> String {
    known_name(ui, party.source.as_ref()).unwrap_or_else(|| "No movie yet".into())
}

/// Goes back into a party, or starts it again.
fn way_back(party: &Party, primary: bool) -> Option<El> {
    let code = party.code.clone();
    if party.is_open() {
        return Some(pill("Rejoin", primary, move |ui: &mut Ui, tx: &mut Tx| {
            ui.rejoin(code.clone(), tx);
        }));
    }
    party.source.as_ref()?;
    let asks = party.needs_rights() && !primary;
    let again = pill("Start again", primary, move |ui: &mut Ui, tx: &mut Tx| {
        if asks {
            ui.read_party(&code);
        } else {
            ui.start_again(code.clone(), tx);
        }
    });
    Some(again)
}

fn party_row(ui: &Ui, party: &Party) -> El {
    let (code, gone) = (party.code.clone(), party.code.clone());
    row()
        .key(format!("party-{}", party.code))
        .gap(8.0)
        .center_y()
        .child(
            col()
                .key("read")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .px(12.0)
                .ml(-12.0)
                .py(8.0)
                .radius(ROUND)
                .hover_fill(ink::raised())
                .help("See the chat")
                .child(
                    text(party_name(ui, party))
                        .font(style(16.0, 600.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .truncate(),
                )
                .child(
                    text(party_line(party))
                        .font(style(14.0, 400.0))
                        .color(ink::muted())
                        .truncate(),
                )
                .on_press(move |ui: &mut Ui| ui.read_party(&code)),
        )
        .children(way_back(party, false))
        .child(icon_button(
            icon::CLOSE,
            "Remove from this PC",
            false,
            move |ui: &mut Ui| ui.ask(Question::ForgetParty(gone.clone())),
        ))
}

/// A party this PC was in: its chat to read, and the way back.
pub fn past_sheet(ui: &Ui, party: &Party, width: f32, height: f32) -> El {
    let close = |ui: &mut Ui| ui.past = None;
    let open = party.is_open();
    let mut body = vec![
        words(party_line(party), ink::muted()),
        words(
            if open {
                "The party is still open. Rejoin to pick up with everyone where the movie is now."
            } else if party.source.is_some() {
                "This party has closed. Start it again to watch from where it stopped, with a new \
                 invite for your friends."
            } else {
                "This party has closed."
            },
            ink::muted(),
        ),
    ];
    let asks = !open && party.needs_rights();
    if asks {
        body.push(check_box(
            "I have the rights to share and watch this",
            ui.rights,
            |ui: &mut Ui| ui.rights = !ui.rights,
        ));
    }
    if let Some(back) = way_back(party, true) {
        let ready = !asks || ui.rights;
        body.push(row().child(back).opacity(if ready { 1.0 } else { 0.5 }));
    }
    body.push(line_across());
    body.push(heading(&match party.chat.len() {
        1 => "Chat · 1 message".to_string(),
        n => format!("Chat · {n} messages"),
    }));
    body.push(if party.chat.is_empty() {
        words("Nobody wrote anything in this one.", ink::faint())
    } else {
        col()
            .key("saved-chat")
            .gap(12.0)
            .max_h((height * 0.4).min(360.0))
            .scroll(ScrollSpec::default())
            .children(party.chat.iter().map(|m| message(m, false, true)))
    });
    sheet(
        "past-sheet",
        &party_name(ui, party),
        (width, height),
        ui.is_front(Front::PastParty),
        close,
        body,
    )
}
