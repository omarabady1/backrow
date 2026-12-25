//! What's printed on the ticket for a friend's code, and the paper it's printed on. It's the
//! website's.

use crate::protocol::{INVITE_CODE_LENGTH, code_digits, spaced};
use crate::widgets::*;
use rune::{
    AnimExt, Beat, Color, Curve, Easing, El, Family, Live, Sequence, Shape, Spring, canvas,
    canvas_with, col, el, row, text,
};
use std::f32::consts::FRAC_PI_2;
use std::fmt::Write;
use std::time::Duration;

/// How round the holes along the punched ends are, and about how far apart.
const HOLE: f32 = 6.0;
const HOLE_EVERY: f32 = 22.0;
/// How round the notches at the ends of the tear are.
const NOTCH: f32 = 16.0;
/// How far under the paper its shadow lies.
const SHADOW: f32 = 12.0;

/// The two parts of the ticket. They meet at the tear, and each has its other end punched.
#[derive(Clone, Copy, PartialEq)]
pub enum Part {
    Main,
    /// The part you'd tear off, with the dashes along its edge.
    Stub,
}

// ---- how it moves: as on the phone ----

/// How far up the ticket comes from, which hides it behind the bar on top.
const SLOT: f32 = 500.0;
/// How far a folded stub is turned. Edge on there's nothing to see of it.
const FOLDED: f32 = FRAC_PI_2;
/// How much darker the stub is while it's turned away from the light.
const SHADE: f32 = 0.4;

/// The turns that depend on where the stub is.
struct Turns {
    /// The whole ticket's, which ends up a little askew, as if put down in a hurry.
    askew: Live<f32>,
    /// The stub's, about the tear.
    fold: Live<f32>,
}

impl Turns {
    fn flat() -> Turns {
        Turns {
            askew: Live::new(0.0),
            fold: Live::new(0.0),
        }
    }
}

/// How the ticket comes: it slides out as if from the box office's slot, its stub folds out along
/// the tear, and it comes to rest a little askew.
pub struct Opening {
    slide: Live<[f32; 2]>,
    shade: Live<f32>,
    beside: Turns,
    under: Turns,
}

impl Opening {
    pub fn new() -> Opening {
        let opening = Opening {
            slide: Live::new([0.0; 2]),
            shade: Live::new(0.0),
            beside: Turns::flat(),
            under: Turns::flat(),
        };
        opening.put_back();
        opening
    }

    /// Back in the slot and folded, at once.
    pub fn put_back(&self) {
        self.slide.snap([0.0, -SLOT]);
        self.shade.snap(SHADE);
        self.beside.askew.snap(0.0);
        self.under.askew.snap(0.0);
        self.beside.fold.snap(FOLDED);
        self.under.fold.snap(-FOLDED);
    }

    pub fn play(&self) {
        self.slide.set([0.0; 2]);
        self.shade.set(0.0);
        self.beside.askew.set(-0.021);
        self.under.askew.set(-0.012);
        self.beside.fold.set(0.0);
        self.under.fold.set(0.0);
    }

    fn turns(&self, beside: bool) -> &Turns {
        if beside { &self.beside } else { &self.under }
    }

    /// Moves the ticket as a whole.
    pub fn whole(&self, ticket: El, beside: bool) -> El {
        let askew = &self.turns(beside).askew;
        ticket
            .live_offset(self.slide.smooth(Spring::new(0.46, 0.14)))
            .live_rotation(askew.smooth_with(Spring::new(0.5, 0.55).delay(0.42)))
    }

    /// Hangs the stub on the main part by the tear.
    pub fn stub(&self, stub: El, beside: bool) -> El {
        let unfolding = UNFOLDING.delay(UNFOLDS);
        let fold = self.turns(beside).fold.smooth_with(unfolding);
        let shade = canvas_with(move |[width, height], _| {
            let edge = outline(Part::Stub, beside, (width, height), 0.0);
            Shape::new().fill_svg(&edge, Color::srgb(0x000000))
        })
        .key("shade")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .live_opacity(self.shade.smooth_with(unfolding))
        .inert()
        .a11y_hidden();
        let stub = stub.child(shade).perspective(1400.0);
        if beside {
            stub.origin(0.0, 0.5).live_rotate_y(fold)
        } else {
            stub.origin(0.5, 0.0).live_rotate_x(fold)
        }
    }
}

/// When the stub starts to fold out, and how.
const UNFOLDS: f32 = 0.24;
const UNFOLDING: Spring = Spring::new(0.51, 0.3);

const FAST_THEN_SLOW: Easing = Easing::cubic(0.4, 0.0, 0.2, 1.0);

/// How long it takes from the first tear until both parts are gone.
pub const TORN_FOR: Duration = Duration::from_millis(740);

/// When the stub is off, and the rest starts to leave.
const OFF: f64 = 0.17;
/// Further than any window is tall.
const FAR: f32 = 2400.0;

/// The room let them in: the stub is torn off, from one end of the tear to the other, and drops.
const STUB_FALLS: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(OFF)
        .translate(0.0, 12.0)
        .rotate(0.12)
        .easing(FAST_THEN_SLOW),
    Beat::new(OFF + 0.56)
        .translate(60.0, FAR)
        .rotate(0.5)
        .easing(Easing::cubic(0.11, 0.0, 0.5, 0.0)),
];

/// The main part goes back up into the slot.
const MAIN_LEAVES: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(OFF + 0.09),
    Beat::new(OFF + 0.52)
        .translate(0.0, -SLOT)
        .easing(Easing::cubic(0.4, 0.0, 1.0, 1.0)),
];

/// What was around the ticket fades, and the room is there.
const REST_FADES: &[Beat] = &[
    Beat::new(0.0),
    Beat::new(OFF),
    Beat::new(OFF + 0.38).opacity(0.0).easing(Easing::LINEAR),
];

/// Tears this part of the ticket off the other.
pub fn torn(el: El, part: Part, beside: bool) -> El {
    match part {
        Part::Main => el.sequence(Sequence::new(MAIN_LEAVES)),
        Part::Stub => el
            .origin(0.0, if beside { 1.0 } else { 0.0 })
            .sequence(Sequence::new(STUB_FALLS)),
    }
}

/// Fades what's around the torn ticket.
pub fn makes_way(el: El) -> El {
    el.sequence(Sequence::new(REST_FADES))
}

// ---- what's printed on it, and its paper ----

/// The paper under a part. `beside`: the stub is on the right of the main part, not under it.
pub fn paper(part: Part, beside: bool) -> El {
    canvas_with(move |[width, height], _| {
        let tall = height - SHADOW;
        let outline = |down| outline(part, beside, (width, tall), down);
        let shape = Shape::new()
            .fill_svg(&outline(SHADOW), Color::srgb(0x000000).alpha(0.4))
            .fill_svg(&outline(0.0), ink::pink());
        if part == Part::Main {
            return shape;
        }
        let along = if beside { tall } else { width };
        // Over the main part's edge a little, or a thin line shows where the two meet.
        let meeting = along - 2.0 * NOTCH - 2.0;
        let shape = if beside {
            shape.rect([-1.0, NOTCH + 1.0, 2.0, meeting], ink::pink())
        } else {
            shape.rect([NOTCH + 1.0, -1.0, meeting, 2.0], ink::pink())
        };
        let (from, dash) = (24.0, 7.0);
        let dashes = ((along - 2.0 * from) / (2.0 * dash)).max(1.0) as usize;
        let every = (along - 2.0 * from) / dashes as f32;
        (0..dashes).fold(shape, |shape, i| {
            let at = from + every * i as f32;
            let dash = if beside {
                [-1.5, at, 3.0, dash]
            } else {
                [at, -1.5, dash, 3.0]
            };
            shape.rect(dash, ink::page())
        })
    })
    .key("paper")
    .pin(Some(0.0), Some(0.0), Some(0.0), Some(-SHADOW))
    .a11y_hidden()
}

/// The edge of a part, `down` from where it lies.
fn outline(part: Part, beside: bool, (width, height): (f32, f32), down: f32) -> String {
    // Drawn as the main part with the stub on its right, and then flipped or turned to fit.
    let (long, wide) = if beside {
        (width, height)
    } else {
        (height, width)
    };
    let flipped = part == Part::Stub;
    let place = |x: f32, y: f32| {
        let x = if flipped { long - x } else { x };
        let (x, y) = if beside { (x, y) } else { (y, x) };
        format!("{x:.2} {:.2}", y + down)
    };
    let turn = u8::from(flipped == beside);
    let mut path = format!("M{}", place(0.0, 0.0));
    let mut line = |x, y| write!(path, "L{}", place(x, y));
    let _ = line(long - NOTCH, 0.0);
    let arc = |radius: f32, x, y| format!("A{radius} {radius} 0 0 {turn} {}", place(x, y));
    path += &arc(NOTCH, long, NOTCH);
    let _ = write!(path, "L{}", place(long, wide - NOTCH));
    path += &arc(NOTCH, long - NOTCH, wide);
    let _ = write!(path, "L{}", place(0.0, wide));
    let holes = (wide / HOLE_EVERY).round().max(1.0);
    let every = wide / holes;
    for i in (0..holes as usize).rev() {
        let middle = every * (i as f32 + 0.5);
        let _ = write!(path, "L{}", place(0.0, middle + HOLE));
        path += &arc(HOLE, 0.0, middle - HOLE);
    }
    path + "z"
}

/// "Admit one", up the side.
pub fn admit_one() -> El {
    let mut font = rune::tok::TextStyle {
        family: Family::Named("Anton"),
        ..rune::tok::TextStyle::new(27.0, 400.0)
    };
    font.tracking = 1.6;
    // Turning doesn't change the room it takes, so its length is taken off again on both sides.
    let (long, thick) = (150.0, 30.0);
    let around = (long - thick) / 2.0;
    row()
        .key("admit-one")
        .gap(12.0)
        .a11y_hidden()
        .child(
            col().w(thick).justify_center().child(
                el().size(long, thick)
                    .mx(-around)
                    .center()
                    .rotate(-FRAC_PI_2)
                    .child(text("ADMIT ONE").font(font).color(ink::accent())),
            ),
        )
        .child(el().w(2.0).fill(ink::page()))
}

/// The digits typed so far, with zeros for the rest. All zeros for a link.
fn digits(typed: &str) -> String {
    let mut digits = code_digits(typed).unwrap_or_default();
    digits.truncate(INVITE_CODE_LENGTH);
    format!("{digits:0<INVITE_CODE_LENGTH$}")
}

/// The top line: whose ticket it is, and its number, which is the code.
pub fn heading(typed: &str) -> El {
    row()
        .key("ticket-top")
        .center_y()
        .gap(10.0)
        .a11y_hidden()
        .child(mark(ink::accent(), ink::deep(), ink::page()))
        .child(
            text("BackRow")
                .font(style(16.0, 700.0))
                .color(ink::page())
                .grow(1.0),
        )
        .child(
            text(format!("No. {}", spaced(&digits(typed))))
                .font(style(16.0, 700.0))
                .color(Color::srgb(0xa8151e)),
        )
}

const DETAILS: [(&str, &str); 4] = [
    ("Screen", "Yours"),
    ("Row", "Back"),
    ("Seat", "Comfiest"),
    ("Price", "Free"),
];

/// Where to sit, between two lines.
pub fn details() -> El {
    let across = || el().h(2.0).fill(ink::page());
    let details = DETAILS.iter().enumerate().map(|(i, (name, value))| {
        let detail = col()
            .grow(1.0)
            .py(7.0)
            .pr(8.0)
            .pl(if i == 0 { 0.0 } else { 12.0 })
            .child(text(*name).font(style(13.0, 400.0)).color(ink::page()))
            .child(loud(value, 21.0).color(ink::page()));
        row()
            .key(*name)
            .grow(1.0)
            .children((i > 0).then(|| el().w(2.0).fill(ink::page())))
            .child(detail)
    });
    col()
        .key("details")
        .a11y_hidden()
        .child(across())
        .child(row().children(details))
        .child(across())
}

/// The code as a barcode. It's as wide for every code, so nothing moves while typing.
pub fn barcode(typed: &str) -> El {
    let (bars, width) = bars(&digits(typed));
    let shape = bars
        .iter()
        .fold(Shape::new().view_box(width, 1.0), |shape, (x, wide)| {
            shape.rect([*x, 0.0, *wide, 1.0], ink::page())
        });
    canvas(shape).key("barcode").h(54.0).a11y_hidden()
}

/// Which of a digit's five bars are wide, in the Interleaved 2 of 5 code that tickets use.
const WIDE: [[bool; 5]; 10] = {
    const O: bool = false;
    const I: bool = true;
    [
        [O, O, I, I, O],
        [I, O, O, O, I],
        [O, I, O, O, I],
        [I, I, O, O, O],
        [O, O, I, O, I],
        [I, O, I, O, O],
        [O, I, I, O, O],
        [O, O, O, I, I],
        [I, O, O, I, O],
        [O, I, O, I, O],
    ]
};

/// A real barcode for an even number of digits: where its bars start, how wide they are, and how
/// wide it is in total.
fn bars(digits: &str) -> (Vec<(f32, f32)>, f32) {
    let width = |wide: bool| if wide { 3.0 } else { 1.0 };
    // Bars and the gaps between them take turns. The first digit of a pair is in the bars, the
    // second in the gaps.
    let mut widths = vec![1.0; 4];
    let digits: Vec<usize> = digits.bytes().map(|b| usize::from(b - b'0')).collect();
    for pair in digits.as_chunks::<2>().0 {
        for (bar, gap) in WIDE[pair[0]].iter().zip(WIDE[pair[1]]) {
            widths.extend([width(*bar), width(gap)]);
        }
    }
    widths.extend([3.0, 1.0, 1.0]);
    let mut at = 0.0;
    let mut bars = Vec::new();
    for pair in widths.chunks(2) {
        bars.push((at, pair[0]));
        at += pair.iter().sum::<f32>();
    }
    (bars, at)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The barcode as printed: # for a bar, a space for a gap.
    fn printed(digits: &str) -> String {
        let (bars, width) = bars(digits);
        (0..width as usize)
            .map(|x| x as f32)
            .map(|x| {
                let on = bars.iter().any(|(at, wide)| x >= *at && x < at + wide);
                if on { '#' } else { ' ' }
            })
            .collect()
    }

    #[test]
    fn a_barcode_is_its_start_the_digits_woven_together_and_its_end() {
        // 1 is wide-narrow-narrow-narrow-wide in the bars, 2 is narrow-wide-narrow-narrow-wide in
        // the gaps.
        assert_eq!(printed("12"), "# # ### #   # # ###   ### #");
        assert_eq!(bars("00000000").1, bars("12345678").1);
    }

    #[test]
    fn the_ticket_has_the_code_as_far_as_it_is_typed() {
        assert_eq!(digits(""), "00000000");
        assert_eq!(digits("4821 7"), "48217000");
        assert_eq!(digits("٤٨٢١ 7390"), "48217390");
        assert_eq!(digits("4821 73905"), "48217390");
        assert_eq!(digits("https://films.test/r/ABC123#t=x"), "00000000");
    }
}
