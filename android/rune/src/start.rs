//! Before the movie: joining or starting a party, and picking what to play.

use crate::ui::{Ui, notice_line};
use crate::widgets::*;
use backrow_phone::{Command, RoomView};
use rune::{El, ScrollSpec, Tx, col, el, row, text};

const PAD: f32 = 20.0;
/// Big enough for a thumb.
const TALL: f32 = 52.0;

pub fn page(ui: &Ui, (width, height): (f32, f32), edges: [f32; 4]) -> El {
    let [top, right, bottom, left] = edges;
    let wide = (width - left - right - 2.0 * PAD).min(480.0);
    let parts = match &ui.s.room {
        Some(room) => party(ui, room),
        None => start(ui),
    };
    el().key("page")
        .size(width, height - bottom)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .key("parts")
                .w(width)
                .items_center()
                .pt(top + 28.0)
                .pb(28.0)
                .child(
                    col()
                        .w(wide)
                        .gap(18.0)
                        .child(brand())
                        .children(notice_line(ui))
                        .children(parts),
                ),
        )
}

fn brand() -> El {
    row()
        .key("brand")
        .gap(12.0)
        .center_y()
        .child(mark(ink::pink(), ink::accent(), ink::accent()))
        .child(loud("Back Row", 30.0))
        .child(el().grow(1.0))
        .child(words("Rust + Rune", 14.0))
}

fn words(line: &str, size: f32) -> El {
    text(line.to_string())
        .font(style(size, 400.0))
        .color(ink::muted())
        .dir_by_paragraph()
        .wrap()
}

fn wide_button<M>(label: &str, paint: Paint, press: impl rune::IntoPressHandler<M>) -> El {
    row().child(button(label, paint, press).h(TALL).grow(1.0))
}

/// The two ways to a movie that's on the phone.
fn movies(own: &str) -> [El; 2] {
    [
        wide_button(own, Paint::Red, |_: &mut Ui| pick_movie()),
        wide_button("Play the sample movie", Paint::Dark, |_: &mut Ui| {
            play_sample()
        }),
    ]
}

#[cfg(target_os = "android")]
use backrow_phone::{pick_movie, play_sample};
#[cfg(not(target_os = "android"))]
fn pick_movie() {}
#[cfg(not(target_os = "android"))]
fn play_sample() {}

fn start(ui: &Ui) -> Vec<El> {
    let join = |ui: &mut Ui| {
        ui.send(Command::Join {
            name: ui.name.text.clone(),
            invite: ui.invite.text.clone(),
        });
    };
    let name = field(&ui.name, "What friends call you", |ui| &mut ui.name)
        .key("name")
        .label("Your name");
    let code = field(&ui.invite, "0000 0000", |ui| &mut ui.invite)
        .key("invite")
        .label("Invite code")
        .on_submit(move |ui: &mut Ui, _: &mut Tx| join(ui));
    let waiting = if ui.s.entering {
        "One moment…"
    } else {
        "Join them"
    };
    vec![
        block("friends")
            .child(loud("Watch together", 30.0))
            .child(text_field("Your name", name, None))
            .child(text_field("Your friend's 8-digit code", code, None))
            .child(wide_button(waiting, Paint::Pink, join))
            .child(wide_button("Start a party", Paint::Dark, |ui: &mut Ui| {
                let name = ui.name.text.clone();
                ui.send(Command::Start { name });
            })),
        block("alone")
            .child(loud("Try it alone", 30.0))
            .children(movies("Choose a movie on this phone")),
    ]
}

fn party(ui: &Ui, room: &RoomView) -> Vec<El> {
    let code = room.code.as_deref().unwrap_or("•••• ••••");
    let mut parts = vec![
        block("code")
            .child(words("Friends join with this code, on a PC too", 15.0))
            .child(loud(code, 52.0).key("code-digits")),
        people(room),
    ];
    parts.push(if let Some(name) = &ui.s.needs_file {
        block("own-copy")
            .child(loud("Open your copy", 30.0))
            .child(words(name, 16.0))
            .child(words(
                "A movie file isn't sent to anyone, and this test version can't download. \
                 Everyone opens a copy of their own.",
                15.0,
            ))
            .children(movies("Choose it on this phone"))
    } else if room.host {
        let link = field(&ui.link, "https://…", |ui| &mut ui.link)
            .key("link")
            .label("Link to a movie");
        let open = button("Open", Paint::Pink, |ui: &mut Ui| {
            let address = ui.link.text.clone();
            ui.send(Command::Link { address });
        });
        block("pick")
            .child(loud("Pick the movie", 30.0))
            .children(movies("Choose a movie on this phone"))
            .child(text_field("Or paste a link to the file", link, Some(open)))
    } else {
        block("wait").child(words("Waiting for the host to pick a movie.", 16.0))
    });
    parts.push(wide_button("Leave", Paint::Dark, |ui: &mut Ui| {
        ui.send(Command::Leave);
    }));
    parts
}

fn people(room: &RoomView) -> El {
    let line = |(i, person): (usize, &backrow_phone::Person)| {
        let mut about: Vec<&str> = Vec::new();
        about.extend(person.me.then_some("you"));
        about.extend(person.host.then_some("host"));
        about.extend(person.trouble);
        row()
            .key(format!("person-{i}"))
            .gap(8.0)
            .child(
                text(person.name.clone())
                    .font(style(16.0, 600.0))
                    .color(ink::text())
                    .dir_by_paragraph(),
            )
            .child(words(&about.join(" · "), 16.0))
    };
    block("people")
        .child(words(
            if room.online {
                "Who's here"
            } else {
                "Connecting…"
            },
            15.0,
        ))
        .children(room.people.iter().enumerate().map(line))
}
