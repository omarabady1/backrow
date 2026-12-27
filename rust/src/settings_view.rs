//! Settings: how the app behaves. What's downloaded has a page of its own, in `downloads_view.rs`.

use crate::browse_view::{PAD, heading, whole_page, words};
use crate::library::DOWNLOAD_LIMITS;
use crate::protocol::MAX_NAME_LENGTH;
use crate::subtitles::{Background, Look, Position, Size};
use crate::sync::now_ms;
use crate::ui::{Front, Ui};
use crate::updates::{Status, VERSION};
use crate::widgets::*;
use rune::{Color, El, Tx, col, el, row, text};

pub fn settings_page(ui: &Ui, width: f32, height: f32) -> El {
    let whole = (width - 2.0 * PAD).min(1080.0);
    let content = col()
        .w(whole)
        .gap(18.0)
        .children(ready_update(ui))
        .child(loud("Settings", 56.0).pr(60.0))
        .child(settings(ui, whole));
    whole_page(
        "settings-page",
        "Settings",
        (width, height),
        ui.is_front(Front::Settings),
        |ui: &mut Ui| ui.close_settings(),
        content,
    )
}

fn restart() -> El {
    button(
        "Restart to update",
        Paint::Pink,
        |ui: &mut Ui, tx: &mut Tx| ui.update_now(tx),
    )
}

/// A version that's ready is the first thing on the page. Someone who looked for it from here is
/// further down, where it says so too, and nothing moves under their mouse.
fn ready_update(ui: &Ui) -> Option<El> {
    let Status::Ready { version, .. } = &ui.update else {
        return None;
    };
    let what = format!("You have {VERSION}. The new version also installs when you close BackRow.");
    let words = setting(
        &format!("BackRow {version} is ready"),
        &what,
        Some(restart()),
    );
    // Beside it is the button that closes the page.
    let block = block("update").fill(ink::accent()).grow(1.0).child(words);
    (!ui.update_asked).then(|| row().key("ready-update").pr(64.0).child(block))
}

/// Which BackRow this is, and how its next version is coming along.
fn updates(ui: &Ui) -> El {
    let news = match &ui.update {
        Status::Off => {
            "It's a test version. It keeps its own settings and movies, apart from the BackRow you have."
                .into()
        }
        Status::Checking => "Looking for a newer one…".into(),
        Status::Newest if ui.update_asked => "It's the newest version, checked just now.".into(),
        Status::Newest => "It's the newest version.".into(),
        Status::Downloading { version, percent } => {
            format!("Downloading version {version}, {percent}%.")
        }
        Status::Ready { version, .. } => format!("Version {version} is ready."),
        Status::Failed(why) => format!("Couldn't get the newest version. {why}"),
    };
    let check = |ui: &mut Ui| ui.check_for_updates();
    let button = match &ui.update {
        Status::Newest | Status::Failed(_) => Some(pill("Check for updates", false, check)),
        Status::Ready { .. } => Some(restart()),
        _ => None,
    };
    let what = format!("This is BackRow {VERSION}. {news}");
    // As tall with the button as without it.
    block("updates-block")
        .min_h(94.0)
        .child(setting("Updates", &what, button))
}

/// Two columns of blocks, or one under the other when there's no room. The left one is this much
/// of the width.
pub fn columns(whole: f32, much: f32, left: impl Fn(f32) -> El, right: impl Fn(f32) -> El) -> El {
    let two = whole >= 840.0;
    let first = if two {
        ((whole - 8.0) * much).round()
    } else {
        whole
    };
    let second = if two { whole - 8.0 - first } else { whole };
    let parts = if two { row().items_start() } else { col() };
    parts
        .gap(8.0)
        .child(left(first).w(first).gap(8.0))
        .child(right(second).w(second).gap(8.0))
}

/// "in 5 days", for something this long away.
pub fn days_left(at: u64) -> String {
    let hours = (at as f64 - now_ms()).max(0.0) / 3_600_000.0;
    match (hours / 24.0).round() as u64 {
        0 => "today".into(),
        1 => "in a day".into(),
        n => format!("in {n} days"),
    }
}

// ---- settings ----

/// A setting's name and what it does, with the thing that changes it beside or under them.
pub fn setting(name: &str, what: &str, beside: Option<El>) -> El {
    row()
        .key(format!("setting-{name}"))
        .gap(20.0)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(4.0)
                .child(heading(name))
                .child(words(what, ink::muted())),
        )
        .children(beside.map(|beside| el().pt(3.0).child(beside)))
}

/// "20 Mbps", as internet plans say it.
pub fn limit_name(kilobytes: u32) -> String {
    if kilobytes == 0 {
        return "No limit".into();
    }
    let megabits = (f64::from(kilobytes) * 8.0 / 100.0).round() / 10.0;
    format!("{megabits} Mbps")
}

/// The speeds to pick from, with the saved one even if it isn't a usual choice.
pub fn limits(ui: &Ui) -> El {
    let now = ui.library.settings().download_limit;
    let mut all = DOWNLOAD_LIMITS.to_vec();
    if !all.contains(&now) {
        all.push(now);
    }
    row()
        .key("limits")
        .flex_wrap()
        .gaps(6.0, 6.0)
        .children(all.into_iter().map(|limit| {
            let pick = move |ui: &mut Ui| {
                ui.change_settings(|settings| settings.download_limit = limit);
            };
            choice("limit", &limit_name(limit), limit == now, pick)
                .h(32.0)
                .px(12.0)
        }))
}

fn settings(ui: &Ui, whole: f32) -> El {
    let left = |_| {
        col()
            .key("settings-left")
            .child(
                block("name-block")
                    .child(setting(
                        "Your name",
                        "What friends see next to your seat.",
                        None,
                    ))
                    .child(field_box(
                        field(&ui.name, "What friends call you", |ui| &mut ui.name)
                            .key("your-name")
                            .label("Your name")
                            .max_len(MAX_NAME_LENGTH)
                            .dir_by_paragraph(),
                    )),
            )
            .child(
                block("speed-block")
                    .child(setting(
                        "Download speed",
                        "Leave room for the rest of your internet. You can also change it, or \
                         pause, while you watch.",
                        None,
                    ))
                    .child(limits(ui))
                    .child(
                        setting(
                            "Upload limit",
                            "How much of a torrent you pass on to others, in KB/s.",
                            None,
                        )
                        .pt(12.0),
                    )
                    .child(
                        field_box(
                            field(&ui.upload, "50", |ui| &mut ui.upload)
                                .key("upload-limit")
                                .label("Upload limit in KB/s")
                                .max_len(6)
                                .on_submit(|ui: &mut Ui, _: &mut Tx| ui.take_upload_limit()),
                        )
                        .w(140.0),
                    ),
            )
            .child(episodes(ui))
    };
    let right =
        |wide| {
            col().key("settings-right").child(
            block("subtitles-block")
                .child(setting(
                    "Subtitles",
                    "How they look on your screen. You can also change this while you watch.",
                    None,
                ))
                .child(little_screen(ui.s.subtitles.look, wide - 48.0))
                .child(crate::captions_view::look_fields(ui)),
        )
        .child(updates(ui))
        };
    columns(whole, 0.5, left, right)
}

fn episodes(ui: &Ui) -> El {
    let settings = ui.library.settings();
    let (next, skip) = (settings.next_by_itself, settings.skip_buttons);
    let turn_next = move |ui: &mut Ui| ui.change_settings(|s| s.next_by_itself = !next);
    let turn_skip = move |ui: &mut Ui| ui.change_settings(|s| s.skip_buttons = !skip);
    block("episodes-block")
        .child(setting(
            "Skip buttons",
            "To go past an intro, recap or credits. TheIntroDB is asked when they are for what you \
             play, and knows many shows but not all.",
            Some(switch("Skip buttons", skip, turn_skip)),
        ))
        .child(
            setting(
                "Next episode by itself",
                "In an episode's credits the next one starts after 10 seconds, unless you say not \
                 now.",
                Some(switch("Next episode by itself", next, turn_next)),
            )
            .pt(12.0),
        )
}

fn field_box(edit: El) -> El {
    row()
        .h(46.0)
        .center_y()
        .radius(ROUND)
        .fill(ink::raised())
        .child(edit.px(16.0).py(12.0).grow(1.0))
}

/// A screen with a wide movie on it, to see how the subtitles will look: black bars and all.
fn little_screen(look: Look, wide: f32) -> El {
    const LINE: &str = "Is this seat taken?";
    let tall = (wide * 0.44).round();
    let bar = (tall * 0.12).round();
    let letters = (tall
        * match look.size {
            Size::Small => 0.058,
            Size::Medium => 0.074,
            Size::Large => 0.098,
        })
    .round();
    let lift = match look.position {
        Position::Bottom => 3.0,
        Position::Picture => bar + 4.0,
        Position::High => bar + tall * 0.12,
    };
    let black = Color::srgb(0x000000);
    let line = text(LINE)
        .font(style(letters, 600.0).lh((letters * 1.25).round()))
        .color(ink::text());
    let line = match look.background {
        Background::Box => line.px(5.0).fill(black.alpha(0.6)),
        Background::None => [(-1.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)]
            .into_iter()
            .fold(line, |line, (x, y)| line.text_shadow(x, y, 0.0, black)),
    };
    let moon = tall * 0.34;
    el().key("little-screen")
        .size(wide, tall)
        .radius(4.0)
        .clip_rounded(4.0)
        .fill(black)
        .label("How subtitles will look")
        .child(
            el().absolute(0.0, bar)
                .size(wide, tall - 2.0 * bar)
                .linear_gradient(0.0, [(0.0, ink::accent_hover()), (1.0, ink::deep())])
                .child(
                    el().absolute(wide * 0.68, tall * 0.1)
                        .size(moon, moon)
                        .radius(moon / 2.0)
                        .fill(ink::pink()),
                ),
        )
        .child(
            row()
                .key("little-line")
                .pin(Some(0.0), None, Some(0.0), Some(lift))
                .justify_center()
                .child(line),
        )
}
