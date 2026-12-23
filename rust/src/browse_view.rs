//! The browsing screens: rows of posters, search, a title's page, and the sheets over them.

use crate::addon_parse::{Card, Details, Episode, StreamSource, Streams};
use crate::addons::{AddonInfo, Found, MAX_SEARCH_LENGTH, Row};
use crate::browse::{Browse, OpenTitle, SEARCH, SourceAddon, Sources, TITLE, row_key};
use crate::catalog::{Category, kind_name, row_title, season_name, seasons};
use crate::join_view::{join_page, past_sheet};
use crate::pictures::{Picture, Size};
use crate::playing::is_playing;
use crate::protocol::Source;
use crate::ui::Ui;
use crate::widgets::*;
use rune::{
    Align, Color, Cx, El, GrowthSpec, IntersectionSpec, Key, KeyEvent, ScrollSpec, Shape,
    Transition, Tx, canvas, col, el, row, text,
};
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub const PAD: f32 = 28.0;
const GAP: f32 = 14.0;
/// How round posters and other pictures are.
const PICTURE_ROUND: f32 = 4.0;
const BAR: f32 = 68.0;
const POSTER: f32 = 176.0;
/// The name and year under a poster.
const POSTER_TEXT: f32 = 52.0;
/// Rows load this far before they come on screen.
const AHEAD: f32 = 400.0;
/// The page for joining a party.
const JOIN: &str = "join";
/// About how tall an episode is, with the space under it.
const EPISODE: f32 = 120.0;

pub fn browsing(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let (width, height) = cx.window_size();
    let browse = &ui.browse;
    let searching = !browse.query().is_empty();
    let (name, content) = if ui.joining {
        (JOIN, join_page(ui, width, height))
    } else if searching {
        (SEARCH, search_results(browse, width))
    } else {
        (browse.category.name(), category(browse, width, height))
    };
    let mut screen = el()
        .key("browse")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::page())
        .child(scrolling(name, width, height, content))
        .child(bar(ui, width));
    if let Some(open) = &browse.open {
        screen = screen.child(title_page(browse, open, width, height));
    }
    if let Some(sources) = &browse.sources {
        screen = screen.child(sources_sheet(sources, width, height));
    }
    if browse.managing.is_some() {
        screen = screen.child(addons_sheet(browse, width, height));
    }
    if let Some(party) = &ui.past {
        screen = screen.child(past_sheet(ui, party, width, height));
    }
    screen
}

/// A page that remembers how far down it is.
fn scrolling(name: &'static str, width: f32, height: f32, content: El) -> El {
    col()
        .key(format!("page-{name}"))
        .size(width, height)
        .scroll(ScrollSpec::default())
        .child(content.w(width))
        .on_scroll_offset_state(move |ui: &mut Ui, at, tx| {
            ui.browse.tops.insert(name, at.offset[1]);
            tx.live_only();
        })
}

/// Puts every page and row back where it was, once they're on screen again.
pub fn return_to_place(browse: &Browse, tx: &mut Tx) {
    let name = if browse.query().is_empty() {
        browse.category.name()
    } else {
        SEARCH
    };
    let mut back = |name: &str| {
        if let Some(top) = browse.tops.get(name).filter(|top| **top > 0.0) {
            tx.scroll_to_instant(format!("page-{name}"), 0.0, *top);
        }
    };
    back(name);
    if browse.open.is_some() {
        back(TITLE);
    }
    for row in &browse.rows {
        let key = row_key(row);
        if let Some(shelf) = browse.shelves.get(&key).filter(|shelf| shelf.left > 0.0) {
            tx.scroll_to_instant(format!("strip-{key}"), shelf.left, 0.0);
        }
    }
}

// ---- the bar on top ----

/// The BackRow mark: the screen in red, a front row in the dark, and the back row lit.
fn mark() -> El {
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
            ink::accent(),
        )
        .fill_svg(&seats(12.0), Color::srgb(0x8f4a4c))
        .fill_svg(&seats(18.0), ink::text());
    canvas(shape).size(30.0, 30.0).a11y_hidden()
}

fn bar(ui: &Ui, width: f32) -> El {
    let browse = &ui.browse;
    let searching = !browse.query().is_empty();
    // The smallest window has just enough room.
    let tight = width < 800.0;
    let tab = |category: Category| {
        let on = browse.category == category && !searching && !ui.joining;
        let tab = row()
            .key(format!("tab-{}", category.name()))
            .h(44.0)
            .px(if tight { 9.0 } else { 14.0 })
            .center()
            .radius(ROUND);
        slot(tab, on.then(|| chosen("tabs", ROUND, ink::raised())))
            .child(
                text(category.name())
                    .font(style(15.0, 600.0))
                    .color(ink::text()),
            )
            .on_press(move |ui: &mut Ui, tx: &mut Tx| {
                ui.joining = false;
                ui.browse.show(category);
                tx.scroll_to_instant(format!("page-{}", category.name()), 0.0, 0.0);
            })
    };
    let clear = icon_button(
        icon::CLOSE,
        "Clear search",
        false,
        |ui: &mut Ui, tx: &mut Tx| {
            ui.browse.search.replace_text("");
            tx.focus("search", false);
        },
    );
    let search = row()
        .key("search-box")
        .size(360.0, 44.0)
        .shrink()
        .min_w(110.0)
        .pl(14.0)
        .pr(2.0)
        .gap(10.0)
        .center_y()
        .radius(ROUND)
        .fill(ink::raised())
        .children(
            // The words need its room in the smallest window.
            (!tight || browse.search.text.is_empty())
                .then(|| draw(icon::SEARCH, 18.0, false, ink::muted())),
        )
        .child(
            field(
                &browse.search,
                if width < 1100.0 {
                    "Search"
                } else {
                    "Search movies and shows"
                },
                |ui| &mut ui.browse.search,
            )
            .key("search")
            .label("Search movies and shows")
            .max_len(MAX_SEARCH_LENGTH)
            .dir_by_paragraph()
            .on_input_change(|ui: &mut Ui, tx: &mut Tx| {
                ui.joining = false;
                ui.browse.typed();
                tx.wake_after(crate::browse::SEARCH_WAIT + Duration::from_millis(5));
            })
            .on_input_key(|ui: &mut Ui, e: &KeyEvent, _: &mut Tx| {
                let clears = e.key == Key::Escape && !ui.browse.search.text.is_empty();
                if clears {
                    ui.browse.search.replace_text("");
                }
                clears
            })
            .grow(1.0),
        )
        .children((!browse.search.text.is_empty()).then_some(clear));
    row()
        .key("browse-bar")
        // What's scrolled under it isn't there to press.
        .on_background_press(|_: &mut Ui| ())
        .absolute(0.0, 0.0)
        .size(width, BAR)
        .fill(ink::page())
        .px(if tight { 16.0 } else { PAD })
        .gap(if tight { 6.0 } else { 14.0 })
        .center_y()
        .child(mark())
        .children(
            (width >= 900.0).then(|| text("BackRow").font(style(20.0, 700.0)).color(ink::text())),
        )
        .child(row().gap(2.0).children(Category::ALL.map(tab)))
        .child(el().grow(1.0))
        .child(search)
        .child(el().grow(1.0))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    button("Join a party", Paint::Pink, |ui: &mut Ui| ui.show_joining())
                        .h(44.0)
                        .px(if tight { 10.0 } else { 18.0 }),
                )
                .child(
                    pill("Addons", false, |ui: &mut Ui| ui.browse.manage())
                        .h(44.0)
                        .px(if tight { 10.0 } else { 16.0 }),
                )
                .child(icon_button(
                    icon::SETTINGS,
                    "Downloads and settings",
                    false,
                    |ui: &mut Ui| ui.open_settings(),
                )),
        )
}

// ---- pages ----

/// A line in the middle of the page, with what to do about it.
pub fn note(key: &'static str, line: &str, action: Option<El>) -> El {
    col()
        .key(key)
        .w_full()
        .px(PAD)
        .py(64.0)
        .gap(14.0)
        .items_center()
        .child(
            text(line.to_string())
                .font(style(14.0, 400.0))
                .color(ink::muted())
                .align(Align::Center)
                .wrap(),
        )
        .children(action)
}

fn category(browse: &Browse, width: f32, height: f32) -> El {
    let page = col().pt(BAR).pb(48.0).children(
        browse
            .featured()
            .map(|card| featured(browse, card, width, height)),
    );
    let again = || pill("Try again", false, |ui: &mut Ui| ui.browse.load_lists());
    let Some(lists) = &browse.lists else {
        return page.child(note("loading", "Loading…", None).enter_delay(0.4));
    };
    let first = browse.rows.first().map(|row| &row.addon_id);
    let several = browse.rows.iter().any(|row| Some(&row.addon_id) != first);
    let mut page = page.children(
        browse
            .rows
            .iter()
            .filter_map(|row| shelf(browse, row, several, width)),
    );
    if !lists.failed.is_empty() {
        let line = format!("Couldn't reach {}.", lists.failed.join(" and "));
        page = page.child(note("unreachable", &line, Some(again())));
    } else if browse.rows.is_empty() {
        let open = pill("Open addons", true, |ui: &mut Ui| ui.browse.manage());
        page = page.child(note("nothing", browse.category.none(), Some(open)));
    }
    page
}

/// A picture filling its box, or `instead` when there's none to show.
pub fn picture(
    browse: &Browse,
    address: Option<&str>,
    size: Size,
    instead: impl FnOnce() -> El,
) -> El {
    let found = match (address, &browse.pictures) {
        (Some(address), Some(pictures)) => pictures.get(address, size),
        _ => Picture::None,
    };
    match found {
        Picture::Here(pixels) => el()
            .key("picture")
            .absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .pixels_fit(&pixels, size.fit())
            .a11y_hidden(),
        Picture::OnItsWay => el(),
        Picture::None => instead(),
    }
}

/// One title from the first list: its name as large as fits, and its picture in the dark beside it.
fn featured(browse: &Browse, card: &Card, width: f32, height: f32) -> El {
    let tall = (height * 0.54).clamp(320.0, 480.0).round();
    let wide = (width * 0.52 - PAD).min(640.0);
    let open = card.clone();
    let story = card.description.clone().unwrap_or_default();
    // Two lines of it, with the story and the button under them.
    let most = ((tall - 180.0) / 2.12).min(104.0);
    let picture_wide = (width * 0.76).round();
    // In a small window the words reach further over the picture.
    let clear_from = if width < 1000.0 { 0.85 } else { 0.56 };
    let shade = |angle: f32, dark: f32, clear: f32| {
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .linear_gradient(angle, [(dark, ink::page()), (clear, ink::clear())])
    };
    el().key("featured")
        .size(width, tall)
        .child(
            el().key("backdrop")
                .absolute(width - picture_wide, 0.0)
                .size(picture_wide, tall)
                .clip_y()
                .child(
                    picture(browse, card.background.as_deref(), Size::Backdrop, el)
                        .surface_anchor(Align::Center, Align::Start),
                )
                // Not a mask: Rune leaves those out on a PC without a graphics card.
                .child(shade(FRAC_PI_2, 0.04, clear_from).key("fade")),
        )
        .child(
            col()
                .absolute(PAD, 0.0)
                .size(wide, tall)
                .justify_center()
                .gap(14.0)
                .items_start()
                .child(
                    loud(&card.name, loud_size(&card.name, wide, 2.0, most))
                        .key("title-name")
                        .max_w(wide)
                        .max_lines(3),
                )
                .child(
                    text(story)
                        .font(style(16.0, 400.0).lh(24.0))
                        .color(ink::muted())
                        .max_w(440.0)
                        .dir_by_paragraph()
                        .wrap()
                        .max_lines(2),
                )
                .child(
                    pill("Watch it", true, move |ui: &mut Ui| {
                        ui.browse.open_title(open.clone(), None);
                    })
                    .h(48.0)
                    .px(22.0),
                ),
        )
}

/// A row of posters. It loads when it nears the screen, and brings more as it's scrolled.
fn shelf(browse: &Browse, row_: &Arc<Row>, name_addon: bool, width: f32) -> Option<El> {
    let key = row_key(row_);
    let shelf = browse.shelves.get(&key);
    if shelf.is_some_and(|shelf| shelf.is_empty()) {
        return None;
    }
    let titles = shelf.map_or(0, |shelf| shelf.titles.len());
    let failed = shelf.is_some_and(|shelf| shelf.failed);
    let overflows = titles as f32 * (POSTER + GAP) - GAP > width - 2.0 * PAD;
    let name = row_title(row_);
    let strip_key = format!("strip-{key}");
    let arrow = |path: &'static str, label: String, by: f32| {
        let (key, strip) = (key.clone(), strip_key.clone());
        icon_button(path, "", false, move |ui: &mut Ui, tx: &mut Tx| {
            let left = ui.browse.shelves.get(&key).map_or(0.0, |shelf| shelf.left);
            tx.scroll_to(strip.clone(), (left + by * width).max(0.0), 0.0);
        })
        .key(label.clone())
        .label(label)
    };
    let head = row()
        .w(width)
        .px(PAD)
        .pb(6.0)
        .center_y()
        .gap(6.0)
        .child(loud(&name, 34.0))
        .children(name_addon.then(|| {
            text(row_.addon_name.clone())
                .font(style(12.0, 400.0))
                .color(ink::faint())
        }))
        .child(el().grow(1.0))
        .children(overflows.then(|| {
            row()
                .gap(6.0)
                .child(arrow(icon::LEFT, format!("Scroll {name} back"), -0.85))
                .child(arrow(icon::RIGHT, format!("Scroll {name} on"), 0.85))
        }));
    let tall = POSTER * 1.5 + POSTER_TEXT;
    let strip = if titles == 0 {
        let blank = |i: i32| {
            col().key(format!("wait-{i}")).child(
                el().size(POSTER, POSTER * 1.5)
                    .radius(PICTURE_ROUND)
                    .fill(ink::waiting()),
            )
        };
        let sorry = || {
            let row_ = row_.clone();
            col()
                .key("failed")
                .h(120.0)
                .gap(12.0)
                .center_y()
                .items_start()
                .child(
                    text(format!("{} didn't answer.", row_.addon_name))
                        .font(style(14.0, 400.0))
                        .color(ink::muted()),
                )
                .child(pill("Try again", false, move |ui: &mut Ui| {
                    ui.browse.more(&row_)
                }))
        };
        let blanks = row().key("wait").w(width).px(PAD).gap(GAP).clip_x();
        if failed {
            blanks.child(sorry())
        } else {
            blanks.h(tall).children((0..10).map(blank))
        }
    } else {
        let (keys, build) = (key.clone(), key.clone());
        let (shown, scrolled) = (row_.clone(), key.clone());
        let posters = row()
            .key("posters")
            .h_full()
            .gap(GAP)
            .virtual_cols(
                titles,
                POSTER,
                move |ui: &Ui, i| {
                    let card = ui
                        .browse
                        .shelves
                        .get(&keys)
                        .and_then(|shelf| shelf.titles.get(i));
                    card.map_or_else(
                        || i.to_string(),
                        |card| format!("{}|{}", card.kind, card.id),
                    )
                    .into()
                },
                move |ui: &Ui, i| {
                    let card = ui
                        .browse
                        .shelves
                        .get(&build)
                        .and_then(|shelf| shelf.titles.get(i));
                    card.map_or_else(el, |card| poster(&ui.browse, card, POSTER, &build))
                },
            )
            .virtual_rows_append_only()
            .on_visible_rows(move |ui: &mut Ui, range| {
                ui.browse.row_shows(&shown, range.end);
                false
            });
        row()
            .key(strip_key)
            .size(width, tall)
            .px(PAD)
            .scroll_x()
            .child(posters)
            .on_scroll_offset_state(move |ui: &mut Ui, at, tx| {
                if let Some(shelf) = ui.browse.shelves.get_mut(&scrolled) {
                    shelf.left = at.offset[0];
                }
                tx.live_only();
            })
    };
    let started = shelf.is_some();
    let load = row_.clone();
    let shelf = col()
        .key(format!("shelf-{key}"))
        .w(width)
        .pt(26.0)
        .child(head)
        .child(strip);
    Some(if started {
        shelf
    } else {
        let near = IntersectionSpec::new().root_margin([AHEAD, 0.0, AHEAD, 0.0]);
        shelf.on_intersection(near, move |ui: &mut Ui, seen, _| {
            if seen.is_intersecting {
                ui.browse.more(&load);
            }
        })
    })
}

/// `place`: the row it's in, since a title can be in several.
fn poster(browse: &Browse, card: &Card, width: f32, place: &str) -> El {
    let label = match &card.year {
        Some(year) => format!("{} ({year})", card.name),
        None => card.name.clone(),
    };
    let blank = || {
        el().w_full().h_full().padding(14.0).center().child(
            text(card.name.clone())
                .font(style(14.0, 500.0))
                .color(ink::muted())
                .align(Align::Center)
                .wrap()
                .max_lines(5)
                .max_w(width - 28.0),
        )
    };
    let open = card.clone();
    let place = format!("{place}/{}", card.id);
    let from = browse.open.as_ref().and_then(|open| open.from.as_ref());
    let frame = || {
        el().size(width, width * 1.5)
            .radius(PICTURE_ROUND)
            .fill(ink::waiting())
    };
    let cover = if from == Some(&place) {
        // It's up on the title's page.
        frame().key("gone")
    } else {
        frame()
            .key("cover")
            .clip_rounded(PICTURE_ROUND)
            .child(picture(browse, card.poster.as_deref(), Size::Poster, blank).group_scale(1.04))
            // The same cover is on the title's page, so it moves there and back.
            .matched(place.clone())
            .matched_motion(COVER)
    };
    col()
        .w(width)
        .label(label.clone())
        .help_when_descendant_truncated("name", label, None)
        .hover_group()
        .child(cover)
        .child(
            text(card.name.clone())
                .key("name")
                .pt(9.0)
                .font(style(15.0, 600.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        )
        .child(
            text(card.year.clone().unwrap_or_default())
                .font(style(13.0, 400.0))
                .color(ink::faint()),
        )
        .on_press(move |ui: &mut Ui| {
            ui.browse.open_title(open.clone(), Some(place.clone()));
        })
}

/// The titles found of one kind.
fn the_found(ui: &Ui, group: usize) -> &[Card] {
    let groups = ui.browse.found.1.as_ref().map(|found| &found.groups);
    groups
        .and_then(|groups| groups.get(group))
        .map_or(&[], |(_, titles)| titles)
}

fn search_results(browse: &Browse, width: f32) -> El {
    let page = col().pt(BAR).pb(48.0);
    let query = browse.query();
    let Some(Found { groups, failed }) =
        browse.found.1.as_ref().filter(|_| browse.found.0 == query)
    else {
        return page.child(note("searching", "Searching…", None).enter_delay(0.3));
    };
    let room = width - 2.0 * PAD;
    let columns = ((room + GAP) / (140.0 + GAP)).floor().max(1.0);
    let each = ((room + GAP) / columns - GAP).floor();
    let columns = columns as usize;
    let mut page = page.children(groups.iter().enumerate().map(|(group, (kind, titles))| {
        let lines = titles.len().div_ceil(columns);
        let grid = col()
            .key(format!("grid-{columns}"))
            .growth(GrowthSpec::default())
            .virtual_rows(
                lines,
                each * 1.5 + POSTER_TEXT + 22.0,
                move |ui: &Ui, i| match the_found(ui, group).get(i * columns) {
                    Some(card) => card.id.as_str().into(),
                    None => i.to_string().into(),
                },
                move |ui: &Ui, i| {
                    let line = the_found(ui, group).chunks(columns).nth(i);
                    row().gap(GAP).pb(22.0).children(
                        line.unwrap_or_default().iter().map(|card| {
                            poster(&ui.browse, card, each, SEARCH).key(card.id.clone())
                        }),
                    )
                },
            );
        col()
            .key(format!("group-{kind}"))
            .px(PAD)
            .pt(26.0)
            .gap(12.0)
            .child(loud(&kind_name(kind), 34.0))
            .child(grid)
    }));
    if groups.is_empty() && failed.is_empty() {
        page = page.child(note(
            "nothing",
            &format!("Nothing found for “{query}”."),
            None,
        ));
    }
    if !failed.is_empty() {
        let so = if groups.is_empty() {
            ", so there's nothing to show"
        } else {
            ""
        };
        page = page.child(note(
            "missed",
            &format!("{} didn't answer{so}.", failed.join(" and ")),
            None,
        ));
    }
    page
}

// ---- a title's page ----

/// The page of one title: its cover and name over its picture, and what's known of it under them.
/// The cover comes up from the poster that was pressed, and the rest rises after it.
fn title_page(browse: &Browse, open: &OpenTitle, width: f32, height: f32) -> El {
    let card = open.shown();
    let details = open
        .details
        .as_ref()
        .and_then(|details| details.as_ref().ok());
    let small = width < 900.0 || height < 620.0;
    let cover_wide: f32 = if small { 140.0 } else { 200.0 };
    let cover_tall = cover_wide * 1.5;
    let between = if small { 20.0 } else { 32.0 };
    let whole = (width - 2.0 * PAD).min(1240.0);
    let words_wide = (whole - cover_wide - between).min(860.0);
    let tall = (height * 0.62).clamp(300.0, 580.0).round();

    let blank = || {
        el().w_full().h_full().padding(14.0).center().child(
            text(card.name.clone())
                .font(style(15.0, 600.0))
                .color(ink::muted())
                .align(Align::Center)
                .wrap()
                .max_lines(5)
                .max_w(cover_wide - 28.0),
        )
    };
    let cover = el()
        .key("title-cover")
        .size(cover_wide, cover_tall)
        .radius(PICTURE_ROUND)
        .clip_rounded(PICTURE_ROUND)
        .fill(ink::waiting())
        .child(picture(browse, card.poster.as_deref(), Size::Poster, blank))
        .transition(rises(120.0));
    let cover = match &open.from {
        Some(place) => cover.matched(place.clone()).matched_motion(COVER),
        None => cover,
    };

    let mut about = row().key("facts").flex_wrap().gaps(12.0, 6.0).center_y();
    if let Some(rating) = details.and_then(|d| d.imdb_rating.as_ref()) {
        about = about.child(
            text(format!("IMDb {rating}"))
                .key("rating")
                .font(style(14.0, 700.0))
                .color(ink::page())
                .px(9.0)
                .py(3.0)
                .radius(4.0)
                .fill(ink::pink()),
        );
    }
    let genres = details.map(|d| d.genres.join(", "));
    let facts: Vec<String> = [
        card.year.clone(),
        details.and_then(|d| d.runtime.clone()),
        genres.filter(|genres| !genres.is_empty()),
    ]
    .into_iter()
    .flatten()
    .collect();
    about = about.child(
        text(facts.join(" · "))
            .key("facts-line")
            .font(style(15.0, 600.0))
            .color(ink::text())
            .dir_by_paragraph()
            .wrap(),
    );

    let next = browse.next_episode();
    let play = match next {
        Some(episode) => format!("Play S{} E{}", episode.season, episode.episode),
        None => "Play".into(),
    };
    let big = |button: El| button.h(48.0).px(22.0);
    let is_ready = details.is_some();
    // Its place is kept while the details are on their way.
    let play = (!matches!(open.details, Some(Err(_)))).then(|| {
        big(pill(&play, true, |ui: &mut Ui| {
            let next = ui.browse.next_episode();
            if let Some(watch) = ui.browse.watch(next) {
                ui.browse.find_sources(watch, None, None);
            }
        }))
        .key("play-title")
        .opacity(if is_ready { 1.0 } else { 0.5 })
    });
    let buttons = row()
        .key("start")
        .flex_wrap()
        .gaps(8.0, 8.0)
        .children(play)
        .child(big(pill(
            "Use a file on your PC",
            false,
            |ui: &mut Ui, tx: &mut Tx| ui.open_for_title(tx),
        )));
    let most = if small { 52.0 } else { 88.0 };
    let words_part = col()
        .key("words")
        .w(words_wide)
        .gap(if small { 12.0 } else { 16.0 })
        .items_start()
        .child(
            loud(&card.name, loud_size(&card.name, words_wide, 2.0, most))
                .key("title-name")
                .max_w(words_wide)
                .max_lines(3)
                .transition(rises(48.0))
                .enter_delay(0.06),
        )
        .child(about.transition(rises(48.0)).enter_delay(0.11))
        .child(buttons.transition(rises(48.0)).enter_delay(0.16));

    let mut body = col()
        .key("title-body")
        .w(whole)
        .ml(PAD)
        .pt((tall - cover_tall * 0.86).max(BAR + 12.0))
        .pb(PAD)
        .gap(28.0)
        .child(
            row()
                .key("title-top")
                .gap(between)
                .items_end()
                .child(cover)
                .child(words_part),
        );
    if let Some(Err(problem)) = &open.details {
        body = body.child(
            text(problem.clone())
                .key("problem")
                .font(style(15.0, 500.0))
                .color(ink::warning())
                .wrap(),
        );
    }
    body = body.child(
        title_blocks(card.description.as_deref(), details, whole)
            .transition(rises(64.0))
            .enter_delay(0.2),
    );
    if let Some(details) = details {
        if !details.episodes.is_empty() {
            body = body.child(episodes(open, &details.episodes, whole));
        }
        let from = format!(
            "Details from {}. Watch alone, or invite friends at any point.",
            details.addon_name
        );
        body = body.child(
            text(from)
                .key("from")
                .font(style(13.0, 400.0))
                .color(ink::faint())
                .wrap(),
        );
    }
    let content = el()
        .child(title_picture(
            browse,
            card.background.as_deref(),
            width,
            tall,
        ))
        .child(body);
    let close = |ui: &mut Ui| ui.browse.open = None;
    el().key("title-page")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::page())
        .label(card.name.clone())
        .child(scrolling(TITLE, width, height, content))
        .child(
            icon_button(icon::LEFT, "Back", false, close)
                .absolute(PAD, 18.0)
                .size(44.0, 44.0)
                .fill(ink::raised())
                .hover_fill(ink::raised_hover()),
        )
        // It leaves the way it came: down, while the cover goes back to its row.
        .transition(Transition {
            removal: Transition::offset(0.0, 90.0)
                .combined(Transition::opacity())
                .removal,
            ..Transition::opacity()
        })
        .modal(false, close)
}

/// How the cover travels between its row and the page.
const COVER: rune::Spring = rune::tok::motion::REFLOW;

/// Comes up from this far below as it fades in.
fn rises(far: f32) -> Transition {
    Transition::offset(0.0, far).combined(Transition::opacity())
}

/// The wide picture behind a title's name, dark where the words are.
fn title_picture(browse: &Browse, address: Option<&str>, width: f32, height: f32) -> El {
    let shade = |angle: f32, stops: [(f32, Color); 2]| {
        el().absolute(0.0, 0.0)
            .w_full()
            .h_full()
            .linear_gradient(angle, stops)
    };
    el().key("backdrop")
        .absolute(0.0, 0.0)
        .size(width, height)
        .clip_y()
        .child(
            picture(browse, address, Size::Backdrop, el)
                .surface_anchor(Align::Center, Align::Start),
        )
        // Not a mask: Rune leaves those out on a PC without a graphics card.
        .child(
            shade(
                FRAC_PI_2,
                [(0.1, ink::page().alpha(0.82)), (0.75, ink::clear())],
            )
            .key("side-fade"),
        )
        .child(
            el().key("fade")
                .absolute(0.0, height * 0.3)
                .size(width, height * 0.7)
                .gradient(ink::clear(), ink::page()),
        )
}

/// What the title is about, and beside it on red who made it.
fn title_blocks(story: Option<&str>, details: Option<&Details>, width: f32) -> El {
    let beside = width >= 760.0;
    let people = |key: &'static str, what: &'static str, names: &[String]| {
        (!names.is_empty()).then(|| {
            col()
                .key(key)
                .gap(3.0)
                .child(text(what).font(style(13.5, 600.0)).color(ink::muted()))
                .child(
                    text(names.join(", "))
                        .font(style(16.0, 700.0).lh(23.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .wrap(),
                )
        })
    };
    let made = details.and_then(|details| {
        let made = [
            people("directors", "Directed by", &details.directors),
            people("cast", "With", &details.cast),
        ];
        let block = col()
            .key("made")
            .padding(24.0)
            .gap(16.0)
            .radius(ROUND)
            .fill(ink::accent());
        let any = made.iter().any(Option::is_some);
        any.then(|| block.children(made.into_iter().flatten()))
    });
    let has_made = made.is_some();
    let story_wide = if beside && has_made {
        (width - 8.0) * 0.62
    } else {
        width
    };
    let story = story.map(|story| {
        el().key("story")
            .padding(24.0)
            .radius(ROUND)
            .fill(ink::waiting())
            .child(
                text(story.to_string())
                    .font(style(17.0, 400.0).lh(27.0))
                    .color(ink::text())
                    .max_w((story_wide - 48.0).min(680.0))
                    .dir_by_paragraph()
                    .wrap(),
            )
    });
    let blocks = if beside { row() } else { col() };
    let both = beside && story.is_some() && made.is_some();
    let part = |block: El, much: f32| block.w(if both { (width - 8.0) * much } else { width });
    blocks
        .key("blocks")
        .w(width)
        .gap(8.0)
        .children(story.map(|story| part(story, 0.62)))
        .children(made.map(|made| part(made, 0.38)))
}

/// The way out of a page, in its corner.
pub fn icon_close(close: fn(&mut Ui)) -> El {
    icon_button(icon::CLOSE, "Close", false, close)
        .pin(None, Some(18.0), Some(PAD), None)
        .fill(ink::raised())
}

/// `group`: the seasons it's one of.
pub fn season_pill(
    group: &'static str,
    season: u32,
    on: bool,
    choose: fn(&mut Ui, u32, &mut Tx),
) -> El {
    let press = move |ui: &mut Ui, tx: &mut Tx| choose(ui, season, tx);
    choice(group, &season_name(season), on, press)
}

/// A word in a small box.
pub fn tag(word: &str) -> El {
    text(word.to_string())
        .key(format!("tag-{word}"))
        .font(style(12.0, 400.0).lh(20.0))
        .color(ink::muted())
        .px(8.0)
        .radius(4.0)
        .fill(ink::raised())
}

/// A show's episodes, a season at a time.
fn episodes(open: &OpenTitle, all: &[Episode], width: f32) -> El {
    let seasons = seasons(all);
    let season = |season: u32| {
        season_pill("seasons", season, season == open.season, |ui, season, _| {
            if let Some(open) = &mut ui.browse.open {
                open.season = season;
            }
        })
    };
    let few = (seasons.len() > 1).then(|| {
        row()
            .key("seasons")
            .flex_wrap()
            .gaps(8.0, 8.0)
            .children(seasons.iter().map(|s| season(*s)))
    });
    // Only the episodes near the screen are drawn, and only their pictures fetched.
    let shown: Rc<[usize]> = (0..all.len())
        .filter(|i| all[*i].season == open.season)
        .collect();
    let keys = shown.clone();
    let list = col()
        .key(format!("season-{}", open.season))
        .growth(GrowthSpec::default())
        .virtual_rows(
            shown.len(),
            EPISODE,
            move |ui: &Ui, i| match the_episodes(ui).get(keys[i]) {
                Some(episode) => episode.id.as_str().into(),
                None => i.to_string().into(),
            },
            move |ui: &Ui, i| match the_episodes(ui).get(shown[i]) {
                Some(episode) => el().pb(8.0).child(episode_row(&ui.browse, episode, width)),
                None => el(),
            },
        );
    col()
        .key("episodes")
        .w(width)
        .pt(14.0)
        .gap(18.0)
        .child(loud("Episodes", 34.0))
        .children(few)
        .child(list)
}

/// The open title's episodes, in the order its addon lists them.
fn the_episodes(ui: &Ui) -> &[Episode] {
    let details = ui
        .browse
        .open
        .as_ref()
        .and_then(|open| open.details.as_ref());
    match details {
        Some(Ok(details)) => &details.episodes,
        _ => &[],
    }
}

fn episode_row(browse: &Browse, episode: &Episode, width: f32) -> El {
    let number = episode.episode;
    let blank = || {
        el().w_full().h_full().center().child(
            text(number.to_string())
                .font(style(22.0, 400.0))
                .color(ink::faint()),
        )
    };
    let tall = EPISODE - 8.0;
    let art = if width < 760.0 {
        130.0
    } else {
        tall * 16.0 / 9.0
    };
    let name = episode
        .name
        .clone()
        .unwrap_or_else(|| format!("Episode {number}"));
    let play = episode.clone();
    row()
        .key(format!("episode-{}", episode.id))
        .w(width)
        .h(EPISODE - 8.0)
        .pr(16.0)
        .gap(18.0)
        .center_y()
        .radius(ROUND)
        .clip_rounded(ROUND)
        .fill(ink::waiting())
        .child(el().size(art, tall).fill(ink::raised()).child(picture(
            browse,
            episode.thumbnail.as_deref(),
            Size::Thumbnail,
            blank,
        )))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    text(format!("{number}. {name}"))
                        .font(style(16.0, 700.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .truncate(),
                )
                .children(episode.released.map(|day| {
                    text(day.name())
                        .font(style(13.0, 400.0))
                        .color(ink::faint())
                }))
                .children(episode.overview.clone().map(|story| {
                    text(story)
                        .pt(4.0)
                        .font(style(14.0, 400.0).lh(19.0))
                        .color(ink::muted())
                        .dir_by_paragraph()
                        .wrap()
                        .max_lines(2)
                })),
        )
        .child(
            pill("Play", false, move |ui: &mut Ui| {
                if let Some(watch) = ui.browse.watch(Some(&play)) {
                    ui.browse.find_sources(watch, None, None);
                }
            })
            .label(format!("Play episode {number}, {name}")),
        )
}

// ---- sheets ----

/// A panel over the page, with the page dimmed behind it.
pub fn sheet(
    key: &'static str,
    title: &str,
    (width, height): (f32, f32),
    close: fn(&mut Ui),
    body: Vec<El>,
) -> El {
    let panel = col()
        .key(key)
        .w((width - 32.0).min(520.0))
        .max_h(height - 48.0)
        .radius(12.0)
        .fill(ink::page())
        .label(title.to_string())
        .child(
            col()
                .key(format!("{key}-body"))
                .padding(22.0)
                .gap(16.0)
                .child(loud(title, 30.0).pr(36.0))
                .children(body)
                .scroll(ScrollSpec::default())
                .shrink()
                .min_h(0.0),
        )
        .child(icon_button(icon::CLOSE, "Close", false, close).pin(
            None,
            Some(14.0),
            Some(14.0),
            None,
        ))
        .modal(true, close);
    el().key(format!("{key}-over"))
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::dimmed())
        .center()
        .child(panel)
}

pub fn words(line: impl Into<String>, color: Color) -> El {
    text(line.into())
        .font(style(14.0, 400.0))
        .color(color)
        .dir_by_paragraph()
        .wrap()
}

pub fn sources_sheet(sources: &Sources, width: f32, height: f32) -> El {
    let mut body = Vec::new();
    let close = |ui: &mut Ui| ui.close_sources();
    if sources.playing.is_some() {
        body.push(words(
            "Another source carries on from where you are, for everyone.",
            ink::muted(),
        ));
    }
    match &sources.addons {
        None => body.push(words("Looking for sources…", ink::muted())),
        Some(addons) if addons.is_empty() => body.push(words(
            "None of your addons supplies video for this. Close this and use a file on your PC, or \
             add an addon that does under Addons.",
            ink::muted(),
        )),
        Some(addons) => body.push(
            col()
                .key("sources")
                .gap(18.0)
                .max_h((height * 0.46).min(420.0))
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .children(
                    addons
                        .iter()
                        .enumerate()
                        .map(|(i, addon)| source_group(sources, i, addon)),
                ),
        ),
    }
    if let Some(source) = sources.chosen_source() {
        let torrent = matches!(source, StreamSource::Torrent { .. });
        body.push(check_box(
            "I have the rights to share and watch this",
            sources.rights,
            |ui: &mut Ui| {
                if let Some(sources) = &mut ui.browse.sources {
                    sources.rights = !sources.rights;
                }
            },
        ));
        if sources.trying.is_some() && torrent {
            body.push(words(
                "This can take a minute or more when few people share it. You can choose another source \
                 meanwhile.",
                ink::muted(),
            ));
        }
        if let Some(problem) = &sources.problem {
            body.push(words(problem.clone(), ink::warning()).key("problem"));
        }
        let ready = sources.rights && sources.trying.is_none();
        let label = match (sources.trying, torrent) {
            (None, _) => "Play",
            (Some(_), true) => "Finding people sharing it…",
            (Some(_), false) => "Opening it…",
        };
        let play = pill(label, ready, |ui: &mut Ui| ui.play_source())
            .key("play-source")
            .opacity(if ready { 1.0 } else { 0.6 });
        body.push(row().child(play));
    }
    sheet(
        "sources-sheet",
        &sources.watch.title,
        (width, height),
        close,
        body,
    )
}

fn source_group(sources: &Sources, addon_at: usize, addon: &SourceAddon) -> El {
    let quiet = |line: String| words(line, ink::muted()).font(style(13.0, 400.0));
    let group = col().key(format!("addon-{addon_at}")).gap(4.0).child(
        text(addon.name.clone())
            .font(style(13.0, 500.0))
            .color(ink::faint())
            .pb(4.0),
    );
    let Streams {
        streams,
        unplayable,
    } = match &addon.answer {
        None => return group.child(quiet(format!("Asking {}…", addon.name))),
        Some(Err(problem)) => return group.child(quiet(problem.clone())),
        Some(Ok(answer)) => answer,
    };
    let mut group = group.children(streams.iter().enumerate().map(|(i, stream)| {
        let at = (addon_at, i);
        let on = sources.chosen == Some(at);
        let playing = sources
            .playing
            .as_ref()
            .is_some_and(|source| is_playing(&stream.from, source));
        let what = match stream.from {
            StreamSource::Torrent { .. } => "Torrent",
            StreamSource::Url(_) => "Direct",
        };
        let line = row()
            .key(format!("source-{addon_at}-{i}"))
            .role("radio")
            .label(stream.name.clone())
            .px(12.0)
            .py(10.0)
            .gap(12.0)
            .items_start()
            .radius(12.0);
        let line = slot(line, on.then(|| chosen("source", 12.0, ink::raised())))
            .child(
                el().size(16.0, 16.0)
                    .mt(2.0)
                    .center()
                    .radius(8.0)
                    .border(1.5, if on { ink::text() } else { ink::faint() })
                    .children(on.then(|| el().size(8.0, 8.0).radius(4.0).fill(ink::text()))),
            )
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(words(stream.name.clone(), ink::text()).font(style(14.0, 500.0)))
                    .children(stream.description.clone().map(quiet)),
            )
            .child(if playing {
                tag("Playing")
            } else {
                text(what).font(style(13.0, 400.0)).color(ink::faint())
            });
        if playing {
            return line;
        }
        line.hover_fill(ink::raised())
            .on_press(move |ui: &mut Ui| ui.choose_source(at))
    }));
    if streams.is_empty() && *unplayable == 0 {
        group = group.child(quiet("Nothing for this one.".into()));
    }
    if *unplayable > 0 {
        let more = if streams.is_empty() { "" } else { "more " };
        let what = if *unplayable == 1 {
            "source isn't"
        } else {
            "sources aren't"
        };
        group = group.child(quiet(format!(
            "{unplayable} {more}{what} in a form BackRow can play."
        )));
    }
    group
}

fn addons_sheet(browse: &Browse, width: f32, height: f32) -> El {
    let close = |ui: &mut Ui| ui.browse.managing = None;
    let Some(managing) = &browse.managing else {
        return el();
    };
    let add = |ui: &mut Ui, _: &mut Tx| ui.browse.add_addon();
    let ready = !managing.busy && !managing.link.text.trim().is_empty();
    let label = if managing.busy && !managing.link.text.trim().is_empty() {
        "Checking…"
    } else {
        "Add"
    };
    let link = text_field(
        "Add one by its link",
        rune::text_input(&managing.link, style(14.0, 400.0))
            .single_line()
            .color(ink::text())
            .placeholder("https://…/manifest.json", ink::faint())
            .on_edit_opt(|ui: &mut Ui| {
                ui.browse
                    .managing
                    .as_mut()
                    .map(|managing| &mut managing.link)
            })
            .key("addon-link")
            .label("Add one by its link")
            .on_submit(add),
        Some(
            pill(label, ready, add)
                .key("add-addon")
                .opacity(if ready { 1.0 } else { 0.5 }),
        ),
    );
    let mut body = vec![
        words(
            "Addons supply the lists, search and movie details you browse, and some supply video. Each \
             one's server sees your IP address and what you look up there. Only add ones you trust, and \
             only watch what you have the rights to.",
            ink::muted(),
        ),
        link,
        words(
            "For AIOMetadata, finish its setup page first, then paste the link it gives you.",
            ink::faint(),
        )
        .font(style(12.0, 400.0)),
    ];
    if let Some(problem) = &managing.problem {
        body.push(words(problem.clone(), ink::warning()).key("problem"));
    }
    if let Some(addons) = &managing.addons {
        body.push(
            col()
                .key("addon-list")
                .pt(8.0)
                .gap(18.0)
                .children(addons.iter().map(|addon| addon_row(browse, addon))),
        );
    }
    sheet("addons-sheet", "Addons", (width, height), close, body)
}

fn addon_row(browse: &Browse, addon: &AddonInfo) -> El {
    let initial = || {
        let first: String = addon.name.chars().take(1).collect();
        el().w_full()
            .h_full()
            .center()
            .child(text(first).font(style(14.0, 600.0)).color(ink::muted()))
    };
    let small = |line: &str, color: Color| words(line, color).font(style(13.0, 400.0)).pt(4.0);
    let about = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .child(
            text(addon.name.clone())
                .font(style(14.0, 500.0))
                .color(ink::text()),
        )
        .child(
            text(if addon.built_in {
                "Comes with BackRow".into()
            } else {
                addon.host.clone()
            })
            .font(style(12.0, 400.0))
            .color(ink::faint())
            .truncate(),
        )
        .children(
            (!addon.description.is_empty())
                .then(|| small(&addon.description, ink::muted()).max_lines(3)),
        )
        .children(
            addon
                .problem
                .as_ref()
                .map(|problem| small(problem, ink::warning())),
        )
        .children(
            addon
                .has_streams
                .then(|| small("Supplies video sources.", ink::muted())),
        );
    let remove = (!addon.built_in).then(|| {
        let id = addon.id.clone();
        text("Remove")
            .key("remove")
            .font(style(13.0, 500.0))
            .color(ink::muted())
            .radius(12.0)
            .hover_fill(ink::raised())
            .px(10.0)
            .py(3.0)
            .label(format!("Remove {}", addon.name))
            .on_press(move |ui: &mut Ui| ui.browse.remove_addon(id.clone()))
    });
    let (id, on) = (addon.id.clone(), addon.enabled);
    row()
        .key(format!("addon-{}", addon.id))
        .gap(12.0)
        .items_start()
        .child(
            el().size(40.0, 40.0)
                .radius(10.0)
                .clip_rounded(10.0)
                .fill(ink::raised())
                .child(picture(
                    browse,
                    addon.logo.as_deref(),
                    Size::AddonLogo,
                    initial,
                )),
        )
        .child(about)
        .children(remove)
        .child(switch(
            &format!("Use {}", addon.name),
            on,
            move |ui: &mut Ui| {
                ui.browse.set_addon(id.clone(), !on);
            },
        ))
}

pub fn line_across() -> El {
    el().h(1.0).w_full().fill(ink::raised())
}

pub fn heading(line: &str) -> El {
    loud(line, 22.0)
}

/// What a source is called: by its title, when it was picked from one here.
pub fn known_name(ui: &Ui, source: Option<&Source>) -> Option<String> {
    let source = source?;
    let known = ui.browse.remembered.titles.of(source);
    Some(match known.filter(|title| title.id.is_some()) {
        Some(title) => title.title.clone(),
        None => source.movie_name(),
    })
}
