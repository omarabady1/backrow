//! The pieces every screen is built from.

use crate::ui::Ui;
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, Direction, Drag, El, LineCap, Phase, Shape, TextEdit, canvas, col, el, row,
    text, text_input,
};

/// BackRow's colours: black, greys, and one red kept for playback.
pub mod ink {
    use rune::Color;
    pub fn text() -> Color {
        Color::srgb(0xffffff)
    }
    pub fn muted() -> Color {
        Color::srgb(0xb4b4b4)
    }
    pub fn faint() -> Color {
        Color::srgb(0x949494)
    }
    pub fn accent() -> Color {
        Color::srgb(0xe8333a)
    }
    pub fn accent_text() -> Color {
        Color::srgb(0xf0575c)
    }
    pub fn warning() -> Color {
        Color::srgb(0xe5a93b)
    }
    pub fn raised() -> Color {
        Color::srgb(0x2a2a2a)
    }
    /// Panels over the movie.
    pub fn glass() -> Color {
        Color::srgb(0x111111).alpha(0.86)
    }
    pub fn clear() -> Color {
        Color::srgb(0x000000).alpha(0.0)
    }
}

pub mod icon {
    pub const PLAY: &str =
        "M8 5.5v13a1 1 0 0 0 1.5.86l11-6.5a1 1 0 0 0 0-1.72l-11-6.5A1 1 0 0 0 8 5.5z";
    pub const PAUSE: &str = "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z";
    pub const BACK: &str = "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5";
    pub const FORWARD: &str = "M21 12a9 9 0 1 1-3-6.7L21 8M21 3v5h-5";
    pub const FULL: &str = "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5";
    pub const LOUD: &str =
        "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11";
    pub const MUTED: &str = "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM16 9.5l5 5M21 9.5l-5 5";
    pub const CHAT: &str =
        "M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8l-5 4v-4H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z";
    pub const TRACKS: &str = "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM7 12.5h4M13.5 12.5H17M7 15.5h7";
    pub const CHECK: &str = "M5 12.5l4.5 4.5L19 7";
    pub const CLOSE: &str = "M6 6l12 12M18 6L6 18";
    pub const SEARCH: &str = "M4.5 11a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0-13 0M16 16l4.5 4.5";
    pub const LEFT: &str = "M14.5 5.5L8 12l6.5 6.5";
    pub const RIGHT: &str = "M9.5 5.5L16 12l-6.5 6.5";
    pub const SETTINGS: &str = "M4 7h9M19 7h1M4 17h1M11 17h9M13 7a3 3 0 1 0 6 0a3 3 0 1 0-6 0M5 17a3 3 0 1 0 6 0a3 3 0 1 0-6 0";
    pub const STOP: &str = "M7 7h10v10H7z";
    pub const SWAP: &str = "M4 8h14M14.5 4.5L18 8l-3.5 3.5M20 16H6M9.5 12.5L6 16l3.5 3.5";
    pub const EPISODES: &str = "M4 6h16M4 12h9M4 18h9M16.5 12.5v7l5-3.5z";
    pub const MINUS: &str = "M6 12h12";
    pub const PLUS: &str = "M6 12h12M12 6v12";
    pub const OPEN: &str =
        "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";
}

pub fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * 1.43)
}

/// Digits all one width, so a running clock doesn't wobble.
pub fn digits(size: f32, weight: f32) -> TextStyle {
    TextStyle {
        features: "'tnum' 1",
        ..style(size, weight)
    }
}

pub fn draw(path: &'static str, size: f32, filled: bool, color: Color) -> El {
    let shape = Shape::new().view_box(24.0, 24.0);
    canvas(if filled {
        shape.fill_svg(path, color)
    } else {
        shape.stroke_svg(path, 1.6 * size / 24.0, LineCap::Round, color)
    })
    .size(size, size)
    .a11y_hidden()
}

pub fn icon_button<M>(
    path: &'static str,
    label: &'static str,
    on: bool,
    press: impl rune::IntoPressHandler<M>,
) -> El {
    let color = if on { ink::text() } else { ink::muted() };
    el().size(36.0, 36.0)
        .center()
        .radius(18.0)
        .fill(if on {
            Color::srgb(0xffffff).alpha(0.14)
        } else {
            ink::clear()
        })
        .hover_fill(Color::srgb(0xffffff).alpha(0.2))
        .key(label)
        .label(label)
        .help(label)
        .child(draw(path, 19.0, false, color))
        .on_press(press)
}

pub fn pill<M>(label: &str, primary: bool, press: impl rune::IntoPressHandler<M>) -> El {
    let (fill, hover, color) = if primary {
        (ink::text(), Color::srgb(0xe2e2e2), Color::srgb(0x000000))
    } else {
        (ink::raised(), Color::srgb(0x3a3a3a), ink::text())
    };
    row()
        .key(format!("pill-{label}"))
        .h(36.0)
        .px(16.0)
        .center()
        .radius(18.0)
        .fill(fill)
        .hover_fill(hover)
        .child(
            text(label.to_string())
                .font(style(14.0, 500.0))
                .color(color),
        )
        .on_press(press)
}

/// A button that's only words, for what's done now and then.
pub fn quiet<M>(label: &str, press: impl rune::IntoPressHandler<M>) -> El {
    row()
        .key(format!("quiet-{label}"))
        .h(30.0)
        .px(10.0)
        .center()
        .radius(15.0)
        .hover_fill(ink::raised())
        .child(
            text(label.to_string())
                .font(style(13.0, 500.0))
                .color(ink::muted()),
        )
        .on_press(press)
}

/// A few things of which one is chosen, side by side. `pick` gets which was pressed.
pub fn segmented(
    key: &'static str,
    labels: Vec<(String, bool)>,
    pick: impl Fn(&mut Ui, usize) + 'static,
) -> El {
    let pick = std::rc::Rc::new(pick);
    row()
        .key(key)
        .h(32.0)
        .padding(2.0)
        .radius(16.0)
        .fill(Color::srgb(0x1e1e1e))
        .children(labels.into_iter().enumerate().map(|(i, (label, on))| {
            let pick = pick.clone();
            row()
                .key(format!("{key}-{i}"))
                .role("radio")
                .label(label.clone())
                .h(28.0)
                .px(6.0)
                .grow(1.0)
                .center()
                .radius(14.0)
                .fill(if on {
                    Color::srgb(0x444444)
                } else {
                    ink::clear()
                })
                .hover_fill(Color::srgb(if on { 0x444444 } else { 0x2a2a2a }))
                .child(text(label).font(digits(13.0, 500.0)).color(if on {
                    ink::text()
                } else {
                    ink::muted()
                }))
                .on_press(move |ui: &mut Ui| pick(ui, i))
        }))
}

pub fn field(
    edit: &TextEdit,
    hint: &str,
    lens: impl for<'a> Fn(&'a mut Ui) -> &'a mut TextEdit + 'static,
) -> El {
    text_input(edit, style(14.0, 400.0))
        .single_line()
        .color(ink::text())
        .placeholder(hint, ink::faint())
        .on_edit(lens)
}

/// A steady colour per person, kept clear of the red that belongs to playback.
pub fn name_color(id: &str) -> Color {
    name_shade(id, 0.7, 0.82)
}

/// The same colour, dark, for behind their initial.
pub fn name_fill(id: &str) -> Color {
    name_shade(id, 0.35, 0.3)
}

fn name_shade(id: &str, saturation: f32, lightness: f32) -> Color {
    let hash = id
        .chars()
        .fold(0u32, |hash, c| hash.wrapping_mul(31).wrapping_add(c as u32));
    let hue = (40 + hash % 270) as f32;
    let spread = saturation * lightness.min(1.0 - lightness);
    let channel = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        let c = lightness - spread * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (c * 255.0).round() as u8
    };
    Color::srgb_u8(channel(0.0), channel(8.0), channel(4.0))
}

pub fn notice(title: &str, body: &str, action: Option<El>) -> El {
    col()
        .key("notice")
        .max_w(440.0)
        .padding(24.0)
        .gap(8.0)
        .items_center()
        .radius(20.0)
        .fill(ink::glass())
        .child(
            text(title.to_string())
                .font(style(18.0, 600.0))
                .color(ink::text()),
        )
        .child(
            text(body.to_string())
                .font(style(14.0, 400.0))
                .color(ink::muted())
                .wrap()
                .align(rune::Align::Center),
        )
        .children(action.map(|a| el().pt(8.0).child(a)))
}

/// A line with a knob. `set` gets how far along it was dragged, from 0 to 1.
pub fn slider(
    key: &'static str,
    label: &'static str,
    width: f32,
    part: f32,
    set: impl Fn(&mut Ui, f32, Phase) + 'static,
) -> El {
    const HEIGHT: f32 = 20.0;
    const KNOB: f32 = 12.0;
    let color = if key == "seek" {
        ink::accent()
    } else {
        ink::text()
    };
    let travel = (width - KNOB).max(1.0);
    let line = |w: f32, fill: Color| {
        el().absolute(0.0, (HEIGHT - 4.0) / 2.0)
            .size(w.max(0.0), 4.0)
            .radius(2.0)
            .fill(fill)
            .a11y_hidden()
    };
    el().key(key)
        .role("slider")
        .label(label)
        .range_value(f64::from(part), 0.0, 1.0)
        .size(width, HEIGHT)
        .cursor(Cursor::Pointer)
        .on_drag(move |ui: &mut Ui, d: &mut Drag, tx| {
            if d.phase == Phase::Up && d.cancelled() {
                ui.scrub = None;
                return;
            }
            set(ui, ((d.x - KNOB / 2.0) / travel).clamp(0.0, 1.0), d.phase);
            tx.instant();
        })
        .child(line(width, Color::srgb(0xffffff).alpha(0.25)))
        .child(line(KNOB / 2.0 + part * travel, color))
        .child(
            el().absolute(part * travel, (HEIGHT - KNOB) / 2.0)
                .size(KNOB, KNOB)
                .radius(KNOB / 2.0)
                .fill(color)
                .a11y_hidden(),
        )
}

pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.0;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0)
    } else {
        format!("{megabytes:.0} MB")
    }
}

/// A field in a rounded box under its name, with a button beside it when there's one.
pub fn text_field(name: &str, edit: El, button: Option<El>) -> El {
    col()
        .gap(6.0)
        .child(
            text(name.to_string())
                .font(style(13.0, 500.0))
                .color(ink::muted()),
        )
        .child(
            row()
                .h(44.0)
                .pr(if button.is_some() { 4.0 } else { 0.0 })
                .center_y()
                .radius(22.0)
                .fill(ink::raised())
                // Its own padding, so a click anywhere in the pill lands in the field.
                .child(
                    edit.pl(16.0)
                        .pr(if button.is_some() { 8.0 } else { 16.0 })
                        .py(12.0)
                        .grow(1.0),
                )
                .children(button),
        )
}

pub fn check_box<M>(label: &'static str, on: bool, press: impl rune::IntoPressHandler<M>) -> El {
    row()
        .key("check-box")
        .gap(10.0)
        .center_y()
        .role("checkbox")
        .label(label)
        .child(
            el().size(20.0, 20.0)
                .center()
                .radius(6.0)
                .fill(if on { ink::text() } else { ink::raised() })
                .children(on.then(|| draw(icon::CHECK, 14.0, false, Color::srgb(0x000000)))),
        )
        .child(text(label).font(style(14.0, 400.0)).color(ink::text()))
        .on_press(press)
}

pub fn switch<M>(label: &str, on: bool, press: impl rune::IntoPressHandler<M>) -> El {
    el().key("switch")
        .size(36.0, 20.0)
        .mt(2.0)
        .radius(10.0)
        .role("switch")
        .label(label.to_string())
        .fill(if on {
            ink::text()
        } else {
            Color::srgb(0x444444)
        })
        .child(
            el().absolute(if on { 18.0 } else { 2.0 }, 2.0)
                .size(16.0, 16.0)
                .radius(8.0)
                .fill(if on {
                    Color::srgb(0x000000)
                } else {
                    ink::text()
                }),
        )
        .on_press(press)
}

/// An English line that begins with a name, which may be Arabic: the line still reads left to
/// right around it.
pub fn name_first(name: &str, rest: &str) -> El {
    text(format!("{name}{rest}"))
        .dir(Direction::Ltr)
        .isolate(0..name.len(), Direction::Auto)
}
