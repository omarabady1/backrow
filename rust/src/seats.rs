//! Cinema seats from behind, with people in them. They're the website's.

use crate::widgets::ink;
use rune::{Color, El, Shape, canvas};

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

/// How tall a seat is, for its width.
pub const SEAT_TALL: f32 = 0.84;

/// The head of everyone in a row, in order. It's always the same one for the same person, unless
/// someone before them has it.
pub fn heads<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<usize> {
    let mut heads: Vec<usize> = Vec::new();
    for id in ids {
        let first = head_of(id) % HEADS.len();
        let free = (0..HEADS.len())
            .map(|i| (first + i) % HEADS.len())
            .find(|head| !heads.contains(head));
        heads.push(free.unwrap_or(first));
    }
    heads
}

fn head_of(id: &str) -> usize {
    id.bytes()
        .fold(7u32, |hash, b| hash.wrapping_mul(31).wrapping_add(b.into())) as usize
}

/// A seat this wide, with a head over it when it's taken. A pink one stands out from the row.
pub fn seat(head: Option<usize>, pink: bool, width: f32) -> El {
    let middle = Color::srgb(0xe0444b);
    let (back, pad, arms) = if pink {
        (ink::pink(), ink::accent_text(), middle)
    } else {
        (ink::accent(), middle, ink::deep())
    };
    let mut shape = Shape::new().view_box(200.0, 168.0);
    if let Some(head) = head {
        shape = shape.fill_svg(HEADS[head % HEADS.len()], ink::pink());
    }
    let shape = shape
        .fill_svg("M28 168V104q0-44 44-44h56q44 0 44 44V168z", back)
        .fill_svg("M46 168V108q0-30 30-30h48q30 0 30 30V168z", pad)
        .fill_svg(
            "M4 168v-18q0-14 14-14h6q14 0 14 14v18z\
             M162 168v-18q0-14 14-14h6q14 0 14 14v18z",
            arms,
        );
    canvas(shape).size(width, width * SEAT_TALL).a11y_hidden()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_in_a_row_look_different_while_there_are_enough_heads() {
        let ids: Vec<String> = (0..7).map(|i| format!("someone-{i}")).collect();
        let row = heads(ids.iter().map(String::as_str));
        let first: std::collections::HashSet<_> = row[..HEADS.len()].iter().collect();
        assert_eq!((row.len(), first.len()), (7, HEADS.len()));
        assert_eq!(row[0], heads([ids[0].as_str()].into_iter())[0]);
    }
}
