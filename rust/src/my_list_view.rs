//! My List: the button on a title's page that puts it there, and the screen with all of them.

use crate::addon_parse::Card;
use crate::browse::Browse;
use crate::browse_view::{BAR, GAP, PAD, POSTER_TEXT, grid, note, poster};
use crate::catalog::Category;
use crate::ui::Ui;
use crate::widgets::*;
use rune::{El, GrowthSpec, col, el, row, text};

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
        .child(
            text(Category::MyList.name())
                .font(style(14.5, 700.0))
                .color(color),
        )
        .on_press(move |ui: &mut Ui| ui.browse.list_open(!on))
}

/// The screen with what was put aside for later, newest first.
pub fn my_list(browse: &Browse, width: f32) -> El {
    let page = col().pt(BAR).pb(48.0);
    let titles = browse.my_list.all().len();
    if titles == 0 {
        return page.child(note("nothing", Category::MyList.none(), None));
    }
    let (columns, each) = grid(width - 2.0 * PAD);
    let posters = col()
        .key(format!("grid-{columns}"))
        .growth(GrowthSpec::default())
        .virtual_rows(
            titles.div_ceil(columns),
            each * 1.5 + POSTER_TEXT + 22.0,
            move |ui: &Ui, i| match ui.browse.my_list.all().get(i * columns) {
                Some(card) => key(card).into(),
                None => i.to_string().into(),
            },
            move |ui: &Ui, i| {
                let line = ui.browse.my_list.all().chunks(columns).nth(i);
                let line = line.unwrap_or_default().iter();
                row()
                    .gap(GAP)
                    .pb(22.0)
                    .children(line.map(|card| listed(ui, card, each)))
            },
        );
    page.child(
        col()
            .key("my-list")
            .px(PAD)
            .pt(26.0)
            .gap(12.0)
            .child(loud(Category::MyList.name(), 34.0))
            .child(posters),
    )
}

/// A movie and a show can have the same id.
fn key(card: &Card) -> String {
    format!("{}|{}", card.kind, card.id)
}

/// A title on the list. Under the mouse it can be taken off there.
fn listed(ui: &Ui, card: &Card, width: f32) -> El {
    let gone = card.clone();
    let place = format!("my-list/{}", card.kind);
    el().key(key(card))
        .w(width)
        .hover_group()
        .child(poster(ui, card, width, &place))
        .child(
            icon_button(
                icon::CLOSE,
                "Remove from My List",
                false,
                move |ui: &mut Ui| ui.browse.list(gone.clone(), false),
            )
            .label(format!("Remove {} from My List", card.name))
            .absolute(width - 40.0, 8.0)
            .size(32.0, 32.0)
            .fill(ink::page().alpha(0.72))
            .hover_fill(ink::page())
            .group_opacity(0.0, 1.0),
        )
}
