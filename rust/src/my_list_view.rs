//! My List: the button on a title's page that puts it there, and the row on Home.

use crate::addon_parse::Card;
use crate::browse::{Browse, MY_LIST};
use crate::browse_view::{BESIDE_SIGHT, GAP, PAD, POSTER, POSTER_TEXT, poster};
use crate::ui::Ui;
use crate::widgets::*;
use rune::{El, Tx, col, el, row, text};

const STRIP: &str = "my-list-strip";

/// Puts the open title on My List, or takes it off. The words stay as they are, so nothing beside it
/// moves; a tick says that it's there.
pub fn list_button(browse: &Browse) -> El {
    let on = browse.is_listed();
    let (path, color, label) = if on {
        (icon::CHECK, ink::pink(), "Remove from My List")
    } else {
        (icon::PLUS, ink::text(), "Add to My List")
    };
    outlined(row())
        .key("list-title")
        .h(48.0)
        .pl(17.0)
        .pr(22.0)
        .gap(9.0)
        .center()
        .radius(ROUND)
        .fill(ink::raised())
        .label(label)
        .help(label)
        .child(draw(path, 19.0, false, color))
        .child(text(MY_LIST).font(style(14.5, 700.0)).color(color))
        .on_press(move |ui: &mut Ui, tx: &mut Tx| {
            ui.browse.list_open(!on);
            if !on {
                // It's the first in the row, which may be further along.
                tx.scroll_to_instant(STRIP, 0.0, 0.0);
            }
        })
}

/// What was put aside for later. None when that's nothing.
pub fn my_list(browse: &Browse, width: f32) -> Option<El> {
    let titles = browse.my_list.all().len();
    if titles == 0 {
        return None;
    }
    let overflows = titles as f32 * (POSTER + GAP) - GAP > width - 2.0 * PAD;
    let arrow = |path: &'static str, label: &'static str, by: f32| {
        icon_button(path, label, false, move |ui: &mut Ui, tx: &mut Tx| {
            let left = ui.browse.tops.get(MY_LIST).copied().unwrap_or_default();
            tx.scroll_to(STRIP, (left + by * width).max(0.0), 0.0);
        })
    };
    let head = row()
        .w(width)
        .px(PAD)
        .pb(6.0)
        .center_y()
        .child(loud(MY_LIST, 34.0))
        .child(el().grow(1.0))
        .children(overflows.then(|| {
            row()
                .gap(6.0)
                .child(arrow(icon::LEFT, "Scroll My List back", -0.85))
                .child(arrow(icon::RIGHT, "Scroll My List on", 0.85))
        }));
    let posters = row()
        .key("listed")
        .h_full()
        .gap(GAP)
        .virtual_cols(
            titles,
            POSTER,
            |ui: &Ui, i| match ui.browse.my_list.all().get(i) {
                Some(card) => format!("{}|{}", card.kind, card.id).into(),
                None => i.to_string().into(),
            },
            |ui: &Ui, i| {
                let card = ui.browse.my_list.all().get(i);
                card.map_or_else(el, |card| listed(ui, card))
            },
        )
        .virtual_overscan(BESIDE_SIGHT, BESIDE_SIGHT / 2.0);
    let strip = row()
        .key(STRIP)
        .size(width, POSTER * 1.5 + POSTER_TEXT)
        .px(PAD)
        .scroll_x()
        .child(posters)
        // It comes back where it was, as after a movie.
        .on_mount(|ui: &mut Ui, tx: &mut Tx| {
            let left = ui.browse.tops.get(MY_LIST).copied().unwrap_or_default();
            if left > 0.0 {
                tx.scroll_to_instant(STRIP, left, 0.0);
            }
            tx.live_only();
        })
        .on_scroll_offset_state(|ui: &mut Ui, at, tx| {
            ui.browse.tops.insert(MY_LIST, at.offset[0]);
            tx.live_only();
        });
    Some(
        col()
            .key("my-list")
            .w(width)
            .pt(26.0)
            .child(head)
            .child(strip),
    )
}

/// A title in the row. Under the mouse it can be taken off there.
fn listed(ui: &Ui, card: &Card) -> El {
    let gone = card.clone();
    // Movies and shows can have the same ids.
    let place = format!("{STRIP}/{}", card.kind);
    el().w(POSTER)
        .hover_group()
        .child(poster(ui, card, POSTER, &place))
        .child(
            icon_button(
                icon::CLOSE,
                "Remove from My List",
                false,
                move |ui: &mut Ui| ui.browse.list(gone.clone(), false),
            )
            .label(format!("Remove {} from My List", card.name))
            .absolute(POSTER - 40.0, 8.0)
            .size(32.0, 32.0)
            .fill(ink::page().alpha(0.72))
            .hover_fill(ink::page())
            .group_opacity(0.0, 1.0),
        )
}
