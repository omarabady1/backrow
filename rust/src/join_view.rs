//! Joining a party: the ticket for a friend's code, the parties this PC was in, and starting one.

use crate::browse_view::{PAD, heading, known_name, line_across, sheet, words};
use crate::parties::Party;
use crate::player::{address_field, message};
use crate::protocol::MAX_NAME_LENGTH;
use crate::sync::{ago, format_time};
use crate::ui::{Question, Ui};
use crate::widgets::*;
use rune::{Color, El, ScrollSpec, Shape, TextEdit, Tx, canvas, col, el, row, text, text_input};

/// The bar on top, and the space under it.
const TOP: f32 = 68.0 + 26.0;
/// How many past parties are listed until the person asks for all of them.
const PARTIES_SHOWN: usize = 4;
/// Narrower than this, the parts go under each other.
const SIDE_BY_SIDE: f32 = 900.0;

/// Joining friends, going back to a party, or playing something of your own.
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
    col()
        .key("join")
        .min_h(height)
        .pt(TOP)
        .items_center()
        .child(ticket(ui, wide))
        .child(parts.key("parts").w(wide).pt(42.0).pb(28.0))
        .child(el().grow(1.0))
        .child(seats(width))
}

/// The ticket: a friend's code and your name go on it.
fn ticket(ui: &Ui, wide: f32) -> El {
    let join = |ui: &mut Ui, _: &mut Tx| ui.join_party();
    let two = wide >= SIDE_BY_SIDE - 2.0 * PAD;
    let stub = |key: &'static str| {
        col()
            .key(key)
            .px(34.0)
            .py(28.0)
            .justify_center()
            .radius(18.0)
            .fill(ink::pink())
            .drop_shadow(0.0, 12.0, 0.0, Color::srgb(0x000000).alpha(0.4))
    };
    let label = |line: &str| {
        text(line.to_string())
            .font(style(15.0, 700.0))
            .color(ink::page())
    };
    let tear = Color::srgb(0xe79a94);
    let dashes = if two {
        col()
            .pin(Some(-1.5), Some(18.0), None, Some(18.0))
            .w(3.0)
            .clip_y()
    } else {
        row()
            .pin(Some(18.0), Some(-1.5), Some(18.0), None)
            .h(3.0)
            .clip_x()
    };
    let dashes = dashes.key("tear").gap(5.0).children((0..90).map(|i| {
        let (w, h) = if two { (3.0, 7.0) } else { (7.0, 3.0) };
        el().key(format!("dash-{i}")).size(w, h).fill(tear)
    }));
    let question = if two {
        "Someone sent\nyou a code?"
    } else {
        "Someone sent you a code?"
    };
    let left = if two { (wide * 0.48).round() } else { wide };
    let size = loud_size(question, left - 68.0, if two { 2.0 } else { 1.0 }, 58.0);
    let code = on_ticket(&ui.invite, "0000 0000", 24.0, |ui| &mut ui.invite)
        .key("invite")
        .label("Invite code")
        .on_submit(join);
    let going = if ui.s.finding_party {
        "Joining…"
    } else {
        "Join them"
    };
    let writing = stub("code-stub")
        .w(if two { wide - left } else { wide })
        .gap(8.0)
        .child(label("8 digits from your friend, or their link"))
        .child(
            row().gap(10.0).child(boxed(code, 58.0)).child(
                button(going, Paint::Red, join)
                    .key("join-them")
                    .h(58.0)
                    .px(22.0),
            ),
        )
        .children(ui.s.notice.as_ref().map(|problem| {
            text(problem.clone())
                .key("problem")
                .font(style(14.5, 600.0))
                .color(ink::deep())
                .dir_by_paragraph()
                .wrap()
        }))
        .child(label("Your name").pt(6.0))
        .child(boxed(
            on_ticket(&ui.name, "What friends call you", 16.0, |ui| &mut ui.name)
                .key("name")
                .label("Your name")
                .max_len(MAX_NAME_LENGTH)
                .dir_by_paragraph(),
            46.0,
        ))
        .child(dashes);
    let whole = if two { row() } else { col() };
    whole
        .key("ticket")
        .w(wide)
        // A little askew, as if put down in a hurry.
        .rotate(if two { -0.021 } else { -0.012 })
        .child(
            stub("title-stub")
                .w(left)
                .child(loud(question, size).color(ink::page())),
        )
        .child(writing)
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

fn boxed(edit: El, tall: f32) -> El {
    row()
        .h(tall)
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .radius(ROUND)
        .border(3.0, ink::page())
        .fill(Color::srgb(0xffffff))
        .child(edit.px(16.0).py(8.0).grow(1.0))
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
                    pill(empty, false, |ui: &mut Ui| {
                        ui.start_room();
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

/// Heads from behind, on a square 200 wide with the neck at about 80. They're the website's.
const HEADS: [&str; 5] = [
    // Short hair.
    "M100 6a32 34 0 0 1 32 34q0 24-14 40h-36q-14-16-14-40a32 34 0 0 1 32-34z",
    // A bun.
    "M100 16a30 32 0 0 1 30 32q0 18-12 32h-36q-12-14-12-32a30 32 0 0 1 30-32z\
     M83 13a17 13 0 1 1 34 0a17 13 0 1 1-34 0z",
    // A scarf.
    "M100 4a36 38 0 0 1 36 40q2 24 14 42h-100q12-18 14-42a36 38 0 0 1 36-40z",
    // Headphones.
    "M100 14a30 32 0 0 1 30 32q0 20-12 34h-36q-12-14-12-34a30 32 0 0 1 30-32z\
     M61 46a39 40 0 0 1 78 0h-9a30 32 0 0 0-60 0z\
     M56 40q0-6 6-6h10v32h-10q-6 0-6-6z\
     M128 34h10q6 0 6 6v20q0 6-6 6h-10z",
    // A ponytail.
    "M100 8a31 33 0 0 1 31 33q0 22-13 39h-36q-13-17-13-39a31 33 0 0 1 31-33z\
     M120 14q34-10 42 24q4 24-10 44q-2-26-24-38z",
];
const SEAT: f32 = 150.0;

/// The front row along the bottom of the window, every seat taken and one of them pink.
fn seats(width: f32) -> El {
    let count = ((width - 40.0) / (SEAT + 24.0)).floor().max(3.0) as usize;
    let seat = |i: usize| {
        let pink = i == count / 2;
        let (back, pad, arms) = if pink {
            (ink::pink(), ink::accent_text(), Color::srgb(0xe0444b))
        } else {
            (ink::accent(), Color::srgb(0xe0444b), ink::deep())
        };
        let shape = Shape::new()
            .view_box(200.0, 168.0)
            .fill_svg(HEADS[(i * 3) % HEADS.len()], ink::pink())
            .fill_svg("M28 168V104q0-44 44-44h56q44 0 44 44V168z", back)
            .fill_svg("M46 168V108q0-30 30-30h48q30 0 30 30V168z", pad)
            .fill_svg(
                "M4 168v-18q0-14 14-14h6q14 0 14 14v18z\
                 M162 168v-18q0-14 14-14h6q14 0 14 14v18z",
                arms,
            );
        canvas(shape)
            .key(format!("seat-{i}"))
            .size(SEAT, SEAT * 0.84)
    };
    row()
        .key("seats")
        .w(width)
        .px(20.0)
        .justify_around()
        .a11y_hidden()
        .children((0..count).map(seat))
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
        return Some(pill("Rejoin", primary, move |ui: &mut Ui| {
            ui.rejoin(code.clone());
        }));
    }
    party.source.as_ref()?;
    let asks = party.needs_rights() && !primary;
    let again = pill("Start again", primary, move |ui: &mut Ui| {
        if asks {
            ui.read_party(&code);
        } else {
            ui.start_again(code.clone());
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
            .children(party.chat.iter().map(|m| message(m, false)))
    });
    sheet(
        "past-sheet",
        &party_name(ui, party),
        (width, height),
        close,
        body,
    )
}
