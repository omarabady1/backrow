//! The pieces every screen is built from.

pub use crate::library::size;
use crate::ui::Ui;
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, Direction, Drag, El, Family, LineCap, Phase, PointerButton, Shape, Spring,
    SpringPair, TextEdit, Transition, canvas, col, el, row, text, text_input,
};

/// BackRow's colours, the website's at night: one dark wine ground, red to press and for playback,
/// pink for what stands out and for quieter words.
pub mod ink {
    use rune::Color;
    pub fn text() -> Color {
        Color::srgb(0xffffff)
    }
    pub fn muted() -> Color {
        Color::srgb(0xffd3cd)
    }
    pub fn faint() -> Color {
        Color::srgb(0xd9a09b)
    }
    /// The ground of every screen, and the words on pink.
    pub fn page() -> Color {
        Color::srgb(0x2a070b)
    }
    pub fn accent() -> Color {
        Color::srgb(0xc81e27)
    }
    pub fn accent_hover() -> Color {
        Color::srgb(0xde3640)
    }
    pub fn accent_text() -> Color {
        Color::srgb(0xffb3a8)
    }
    /// A darker red, for problems written on pink and the arms of the seats.
    pub fn deep() -> Color {
        Color::srgb(0x7d0f17)
    }
    pub fn pink() -> Color {
        Color::srgb(0xffd3cd)
    }
    pub fn warning() -> Color {
        Color::srgb(0xf2b84b)
    }
    /// Buttons and fields.
    pub fn raised() -> Color {
        Color::srgb(0x4a1117)
    }
    pub fn raised_hover() -> Color {
        Color::srgb(0x651b23)
    }
    /// Where a picture will be, and lines across.
    pub fn waiting() -> Color {
        Color::srgb(0x3b0c12)
    }
    /// What a sheet lies over.
    pub fn dimmed() -> Color {
        Color::srgb(0x120204).alpha(0.76)
    }
    /// What the movie fades into behind the controls.
    pub fn night() -> Color {
        Color::srgb(0x180306)
    }
    /// Panels over the movie.
    pub fn glass() -> Color {
        page().alpha(0.93)
    }
    pub fn clear() -> Color {
        page().alpha(0.0)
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
    pub const PREVIOUS: &str = "M18 6.5v11l-9-5.5zM5.5 6v12";
    pub const NEXT: &str = "M6 6.5v11l9-5.5zM18.5 6v12";
    pub const MINUS: &str = "M6 12h12";
    pub const PLUS: &str = "M6 12h12M12 6v12";
    pub const DOWNLOAD: &str = "M12 4v11.5M7 10.5l5 5 5-5M5 20h14";
    /// Play, in lines, beside others that are.
    pub const PLAY_ON: &str = "M8.5 6v12l9.5-6z";
    pub const OPEN: &str =
        "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";
}

/// How wide the round end of the film's line is.
pub const SEEK_KNOB: f32 = 16.0;
/// How round buttons, fields and small boxes are.
pub const ROUND: f32 = 8.0;

/// The font files BackRow brings: one to read, and the poster letters with their Arabic match.
pub const FONTS: &[&[u8]] = &[
    include_bytes!("../fonts/SchibstedGrotesk.ttf"),
    include_bytes!("../fonts/Anton.ttf"),
    include_bytes!("../fonts/Lalezar.ttf"),
];

/// Letters the poster fonts have: Latin and Arabic, and what goes between words.
fn has_poster_letters(line: &str) -> bool {
    line.chars().all(|c| {
        !c.is_alphabetic() || matches!(c as u32, 0..=0x24f | 0x600..=0x6ff | 0x1e00..=0x1eff)
    })
}

/// A heading in the website's tall poster letters. Alphabets those don't have get the usual ones.
pub fn loud(line: &str, size: f32) -> El {
    let font = if has_poster_letters(line) {
        TextStyle {
            family: Family::Named("Anton, Lalezar"),
            ..TextStyle::new(size, 400.0)
        }
        .lh((size * 1.08).round())
    } else {
        TextStyle::new((size * 0.8).round(), 800.0).lh((size * 1.08).round())
    };
    text(line.to_uppercase())
        .font(font)
        .color(ink::text())
        .role("heading")
        .label(line.to_string())
        .dir_by_paragraph()
        .wrap()
}

/// The largest poster letters, up to `most`, with which `line` fits `lines` lines this wide.
pub fn loud_size(line: &str, width: f32, lines: f32, most: f32) -> f32 {
    /// About how wide a letter is, for letters one point tall.
    fn wide(word: &str) -> f32 {
        word.chars()
            .map(|c| match c {
                'I' | 'i' | '.' | ',' | ':' | '\'' | '!' | ' ' => 0.24,
                'M' | 'm' | 'W' | 'w' => 0.62,
                _ => 0.48,
            })
            .sum()
    }
    let longest = line.split_whitespace().map(wide).fold(0.1, f32::max);
    // Lines break between words, so they're rarely full.
    let full = if lines > 1.0 { 0.82 } else { 1.0 };
    (width / longest)
        .min(width * lines * full / wide(line).max(0.1))
        .clamp(28.0_f32.min(most), most)
        .floor()
}

pub fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * 1.43)
}

/// "1:02:07", without wobbling as it runs: the digits are all one width, the colons are not.
pub fn clock(time: &str, size: f32, weight: f32, color: Color) -> El {
    let mut line = row().label(time.to_string());
    for (i, part) in time.split(':').enumerate() {
        if i > 0 {
            line = line.child(
                text(":")
                    .font(style(size, weight))
                    .color(color)
                    .a11y_hidden(),
            );
        }
        line = line.child(
            text(part.to_string())
                .key(format!("part-{i}"))
                .font(digits(size, weight))
                .color(color)
                .a11y_hidden(),
        );
    }
    line
}

/// Digits all one width.
fn digits(size: f32, weight: f32) -> TextStyle {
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
    outlined(el().size(36.0, 36.0))
        .center()
        .radius(ROUND)
        .fill(if on { open_fill() } else { ink::clear() })
        .key(label)
        .label(label)
        .help(label)
        .child(draw(path, 19.0, false, color))
        .on_press(press)
}

/// What a button is painted with.
#[derive(Clone, Copy, PartialEq)]
pub enum Paint {
    Red,
    Pink,
    Dark,
}

pub fn button<M>(label: &str, paint: Paint, press: impl rune::IntoPressHandler<M>) -> El {
    let (fill, hover, color) = match paint {
        Paint::Red => (ink::accent(), ink::accent_hover(), ink::text()),
        Paint::Pink => (ink::pink(), ink::text(), ink::page()),
        Paint::Dark => (ink::raised(), ink::raised_hover(), ink::text()),
    };
    row()
        .key(format!("pill-{label}"))
        .h(38.0)
        .px(16.0)
        .center()
        .radius(ROUND)
        .fill(fill)
        .hover_fill(hover)
        .child(
            text(label.to_string())
                .font(style(14.5, 700.0))
                .color(color),
        )
        .on_press(press)
}

pub fn pill<M>(label: &str, primary: bool, press: impl rune::IntoPressHandler<M>) -> El {
    let paint = if primary { Paint::Red } else { Paint::Dark };
    button(label, paint, press)
}

/// A button that's only words, for what's done now and then.
pub fn quiet<M>(label: &str, press: impl rune::IntoPressHandler<M>) -> El {
    row()
        .key(format!("quiet-{label}"))
        .h(30.0)
        .px(10.0)
        .center()
        .radius(ROUND)
        .hover_fill(ink::raised())
        .child(
            text(label.to_string())
                .font(style(13.0, 500.0))
                .color(ink::muted()),
        )
        .on_press(press)
}

/// What marks the chosen one of a few buttons. It slides over when another is chosen: `group` is
/// the same for all of them. It goes under the words, in a button from `slot`.
pub fn chosen(group: &str, radius: f32, fill: Color) -> El {
    el().key("chosen")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .radius(radius)
        .fill(fill)
        .matched(group.to_string())
        .matched_in_place()
        .matched_motion(rune::tok::motion::SETTLE)
        .transition(Transition::opacity())
        .a11y_hidden()
}

/// A thin line around it under the mouse. A brighter fill there would outshine the chosen one.
pub fn outlined(button: El) -> El {
    button
        .border(1.0, ink::clear())
        .hover_border(ink::pink().alpha(0.6))
}

/// The fill of a button over the movie that has something open.
pub fn open_fill() -> Color {
    Color::srgb(0xffffff).alpha(0.22)
}

/// One of a few buttons, with the mark when it's the chosen one. Then it's drawn before the
/// others, so the mark slides under their words.
pub fn slot(button: El, mark: Option<El>) -> El {
    match mark {
        Some(mark) => button.paint_order(-1).child(mark),
        // Something in its place, so the words stay the same ones when it comes and goes.
        None => outlined(button).child(
            el().key("not-chosen")
                .pin(Some(0.0), Some(0.0), None, None)
                .a11y_hidden(),
        ),
    }
}

/// One of a few separate buttons of which one is chosen. `group` is the same for all of them.
pub fn choice<M>(group: &str, label: &str, on: bool, press: impl rune::IntoPressHandler<M>) -> El {
    let place = row()
        .key(format!("{group}-{label}"))
        .role("radio")
        .h(32.0)
        .px(14.0)
        .center()
        .radius(ROUND)
        .fill(ink::raised());
    slot(place, on.then(|| chosen(group, ROUND, ink::accent())))
        .child(
            text(label.to_string())
                .font(style(14.5, 700.0))
                .color(ink::text()),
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
        .radius(ROUND)
        .fill(ink::raised())
        .children(labels.into_iter().enumerate().map(|(i, (label, on))| {
            let pick = pick.clone();
            let place = row()
                .key(format!("{key}-{i}"))
                .role("radio")
                .label(label.clone())
                .h(28.0)
                .px(6.0)
                .grow(1.0)
                .center()
                .radius(ROUND - 2.0);
            slot(place, on.then(|| chosen(key, ROUND - 2.0, ink::accent())))
                .child(text(label).font(style(13.0, 500.0)).color(if on {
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

pub fn notice(title: &str, body: &str, action: Option<El>) -> El {
    col()
        .key("notice")
        .max_w(440.0)
        .shrink()
        .min_w(0.0)
        .padding(24.0)
        .gap(8.0)
        .items_center()
        .radius(12.0)
        .fill(ink::glass())
        .child(loud(title, 28.0).align(rune::Align::Center))
        .child(
            text(body.to_string())
                .font(style(14.0, 400.0))
                .color(ink::muted())
                .wrap()
                .align(rune::Align::Center),
        )
        .children(action.map(|a| el().pt(8.0).child(a)))
}

/// A flat dark block, as the website's pages are laid out in.
pub fn block(key: &'static str) -> El {
    col()
        .key(key)
        .padding(24.0)
        .gap(14.0)
        .radius(ROUND)
        .fill(ink::waiting())
}

/// A white box with an ink edge, for a field on pink.
pub fn boxed(edit: El, tall: f32) -> El {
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

/// The BackRow mark: the screen, and two rows of seats.
pub fn mark(screen: Color, back: Color, front: Color) -> El {
    let seats = |y: f32| {
        [3.0, 9.5, 16.0]
            .map(|x| {
                let (right, bottom) = (x + 5.0, y + 4.0);
                format!("M{x} {y}H{right}V{bottom}H{x}z")
            })
            .concat()
    };
    let shape = Shape::new()
        .view_box(24.0, 24.0)
        .fill_svg(
            "M4 2h16a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2z",
            screen,
        )
        .fill_svg(&seats(12.0), back)
        .fill_svg(&seats(18.0), front);
    canvas(shape).size(30.0, 30.0).a11y_hidden()
}

/// The dashes along which a ticket tears, down its left side.
pub fn tear(color: Color) -> El {
    col()
        .key("tear")
        .w(3.0)
        .gap(5.0)
        .clip_y()
        .a11y_hidden()
        .children((0..90).map(|i| el().key(format!("dash-{i}")).size(3.0, 7.0).fill(color)))
}

/// Comes up from this far below as it fades in, and leaves the same way.
pub fn rises(far: f32) -> Transition {
    Transition::offset(0.0, far).combined(Transition::opacity())
}

/// Lets the mouse's back button step back from here. Whatever covers the window needs its own,
/// because what's under it doesn't hear the mouse.
pub fn steps_back(el: El) -> El {
    el.on_button(|ui: &mut Ui, button, _| button == PointerButton::Back && ui.step_back())
}

/// What's in front of all else takes every press and key. Only that one may: with a second one under
/// it, Rune can pick the wrong one once the page under them was made anew, and then nothing on the
/// screen can be pressed.
pub fn in_front(el: El, is_front: bool, close: impl Fn(&mut Ui) + 'static) -> El {
    if is_front { el.modal(false, close) } else { el }
}

/// A panel over the window, which is dimmed behind it. `outside`: a press beside it closes it too.
/// The panel says where it is, or it's in the middle.
pub fn over(
    key: String,
    (width, height): (f32, f32),
    outside: bool,
    is_front: bool,
    close: impl Fn(&mut Ui) + Clone + 'static,
    panel: El,
) -> El {
    let press = close.clone();
    let place = steps_back(el().key(key))
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::dimmed())
        .center()
        .clip_x()
        .on_background_press(move |ui: &mut Ui| {
            if outside {
                press(ui);
            }
        });
    in_front(place, is_front, close)
        .child(panel)
        .transition(Transition::opacity())
}

/// How drawers and messages move in and out, slower than Rune's own so the eye can follow them.
pub const GENTLE: SpringPair = SpringPair::new(Spring::new(0.45, 0.0), Spring::new(0.4, 0.0));

/// A panel that slides in from the side of the window and out again, and dims what's beside it.
/// This is there without a panel too, so that the panel and the dimming each leave their own way.
/// The key has to be a new one each time it opens. In one kept from before the page under it changed,
/// Rune let no press through to the panel.
pub fn drawer(
    key: String,
    (width, height): (f32, f32),
    wide: f32,
    is_front: bool,
    close: impl Fn(&mut Ui) + Clone + 'static,
    panel: Option<El>,
) -> El {
    let place = el()
        .key(key)
        .absolute(0.0, 0.0)
        .size(width, height)
        .clip_x();
    let Some(panel) = panel else {
        return place;
    };
    let panel = panel
        .absolute(width - wide, 0.0)
        .size(wide, height)
        .on_background_press(|_: &mut Ui| ())
        // Leaving, it stays solid until it's out of the window.
        .transition(
            Transition::offset(wide, 0.0)
                .springs(GENTLE)
                .fade_last(0.01),
        );
    let dimmed = el()
        .key("dimmed")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::dimmed())
        .on_background_press(close.clone())
        .transition(Transition::opacity().springs(GENTLE));
    in_front(steps_back(place), is_front, close)
        .child(dimmed)
        .child(panel.on_background_press(|_: &mut Ui| ()))
}

/// Something open over the player that a press anywhere beside it closes.
pub fn beside(key: &'static str, close: impl Fn(&mut Ui) + 'static) -> El {
    el().key(key)
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .on_background_press(close)
}

/// How far along a line this wide `x` is, from 0 to 1. The knob stays within its ends.
pub fn part_at(x: f32, width: f32, knob: f32) -> f32 {
    ((x - knob / 2.0) / (width - knob).max(1.0)).clamp(0.0, 1.0)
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
    // The film's own line is the one that stands out.
    let (color, thick, knob) = if key == "seek" {
        (ink::accent(), 8.0, SEEK_KNOB)
    } else {
        (ink::text(), 4.0, 12.0)
    };
    let travel = (width - knob).max(1.0);
    let part_at = move |x: f32| part_at(x, width, knob);
    let line = |w: f32, fill: Color| {
        el().absolute(0.0, (HEIGHT - thick) / 2.0)
            .size(w.max(0.0), thick)
            .radius(thick / 2.0)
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
            set(ui, part_at(d.x), d.phase);
            tx.instant();
        })
        .child(line(width, Color::srgb(0xffffff).alpha(0.25)))
        .child(line(knob / 2.0 + part * travel, color))
        .child(
            el().absolute(part * travel, (HEIGHT - knob) / 2.0)
                .size(knob, knob)
                .radius(knob / 2.0)
                .fill(color)
                .a11y_hidden(),
        )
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
                .radius(ROUND)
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
                .fill(if on { ink::accent() } else { ink::raised() })
                .border(1.5, if on { ink::accent() } else { ink::faint() })
                .children(on.then(|| draw(icon::CHECK, 14.0, false, ink::text()))),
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
            ink::accent()
        } else {
            ink::raised_hover()
        })
        .child(
            el().absolute(if on { 18.0 } else { 2.0 }, 2.0)
                .size(16.0, 16.0)
                .radius(8.0)
                .fill(ink::text()),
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
