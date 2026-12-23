//! The browsing screens: rows of posters, search, a title's page, and the sheets over them.

use crate::addon_parse::{Card, Episode, StreamSource, Streams};
use crate::addons::{AddonInfo, Found, MAX_SEARCH_LENGTH, Row};
use crate::browse::{Browse, OpenTitle, SEARCH, SourceAddon, Sources, TITLE, row_key};
use crate::catalog::{Category, kind_name, row_title, season_name, seasons};
use crate::parties::Party;
use crate::pictures::{Picture, Size};
use crate::player::address_field;
use crate::playing::is_playing;
use crate::protocol::{MAX_NAME_LENGTH, Source};
use crate::sync::{ago, format_time};
use crate::ui::{Question, Ui};
use crate::widgets::*;
use rune::{
    Align, Color, Cx, El, GrowthSpec, IntersectionSpec, Key, KeyEvent, ScrollSpec, Shape,
    SurfaceFit, Tx, canvas, col, el, row, text,
};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub const PAD: f32 = 22.0;
const GAP: f32 = 14.0;
const BAR: f32 = 72.0;
const POSTER: f32 = 158.0;
/// The name and year under a poster.
const POSTER_TEXT: f32 = 49.0;
/// Rows load this far before they come on screen.
const AHEAD: f32 = 400.0;
/// About how tall an episode is, with the space under it.
const EPISODE: f32 = 120.0;

pub fn browsing(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let (width, height) = cx.window_size();
    let browse = &ui.browse;
    let searching = !browse.query().is_empty();
    let (name, content) = if searching {
        (SEARCH, search_results(browse, width))
    } else {
        (browse.category.name(), category(browse, width, height))
    };
    let mut screen = el()
        .key("browse")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(Color::srgb(0x000000))
        .child(scrolling(name, width, height, content))
        .child(
            // Keeps the bar readable over bright posters.
            el().key("shade")
                .absolute(0.0, 0.0)
                .size(width, BAR * 1.6)
                .gradient(Color::srgb(0x000000).alpha(0.95), ink::clear()),
        )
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
    if ui.joining {
        screen = screen.child(party_sheet(ui, width, height));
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
        .child(content.w(width).pb(48.0))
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

/// The BackRow mark: the screen in red, a front row in grey, and the back row lit.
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
        .fill_svg(&seats(12.0), Color::srgb(0x555555))
        .fill_svg(&seats(18.0), ink::text());
    canvas(shape).size(24.0, 24.0).a11y_hidden()
}

fn bar(ui: &Ui, width: f32) -> El {
    let browse = &ui.browse;
    let searching = !browse.query().is_empty();
    // The smallest window has just enough room.
    let tight = width < 800.0;
    let tab = |category: Category| {
        let on = browse.category == category && !searching;
        row()
            .key(format!("tab-{}", category.name()))
            .h(36.0)
            .px(if tight { 9.0 } else { 12.0 })
            .center()
            .radius(18.0)
            .fill(if on {
                Color::srgb(0xffffff).alpha(0.14)
            } else {
                ink::clear()
            })
            .hover_fill(Color::srgb(0xffffff).alpha(0.2))
            .child(text(category.name()).font(style(14.0, 500.0)).color(if on {
                ink::text()
            } else {
                ink::muted()
            }))
            .on_press(move |ui: &mut Ui, tx: &mut Tx| {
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
        .size(380.0, 40.0)
        .shrink()
        .min_w(120.0)
        .pl(14.0)
        .pr(2.0)
        .gap(10.0)
        .center_y()
        .radius(20.0)
        .fill(ink::raised())
        .child(draw(icon::SEARCH, 18.0, false, ink::faint()))
        .child(
            field(
                &browse.search,
                if width < 900.0 {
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
        .px(if tight { 16.0 } else { PAD })
        .gap(if tight { 8.0 } else { 16.0 })
        .center_y()
        .child(mark())
        .children(
            (width >= 900.0).then(|| text("BackRow").font(style(15.0, 600.0)).color(ink::text())),
        )
        .child(row().gap(2.0).children(Category::ALL.map(tab)))
        .child(el().grow(1.0))
        .child(search)
        .child(el().grow(1.0))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(pill("Join party", true, |ui: &mut Ui| {
                    ui.show_party_sheet()
                }))
                .child(pill("Addons", false, |ui: &mut Ui| ui.browse.manage()))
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
    let page = col();
    let page = match browse.featured() {
        Some(card) => page.child(featured(browse, card, width, height)),
        None => page.pt(BAR),
    };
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
        Picture::Here { pixels, .. } => el()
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

/// The wide picture behind a title, fading into the page.
fn backdrop(browse: &Browse, address: Option<&str>, width: f32, height: f32) -> El {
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
            el().key("fade")
                .absolute(0.0, height * 0.35)
                .size(width, height * 0.65)
                .gradient(ink::clear(), Color::srgb(0x000000)),
        )
}

/// The title's own logo when there is one, else its name.
fn title_name(browse: &Browse, card: &Card, width: f32) -> El {
    let logo = card.logo.as_deref().zip(browse.pictures.as_ref());
    match logo.map(|(logo, pictures)| pictures.get(logo, Size::TitleLogo)) {
        Some(Picture::Here { pixels, shape }) => {
            let most = [width.min(380.0), 130.0];
            let w = most[0].min(most[1] * shape);
            el().key("title-logo")
                .size(w, w / shape)
                .pixels_fit(&pixels, SurfaceFit::Fit)
                .role("heading")
                .label(card.name.clone())
        }
        Some(Picture::OnItsWay) => el().h(60.0),
        _ => text(card.name.clone())
            .key("title-name")
            .font(style(36.0, 600.0).lh(42.0))
            .color(ink::text())
            .dir_by_paragraph()
            .wrap(),
    }
}

/// One title from the first list, large, with its backdrop.
fn featured(browse: &Browse, card: &Card, width: f32, height: f32) -> El {
    let tall = (height * 0.56).clamp(360.0, 520.0);
    let wide = (width - 2.0 * PAD).min(556.0);
    let open = card.clone();
    let story = card.description.clone().unwrap_or_default();
    el().key("featured")
        .size(width, tall)
        .child(backdrop(browse, card.background.as_deref(), width, tall))
        .child(
            col()
                .pin(Some(PAD), None, None, Some(28.0))
                .w(wide)
                .gap(16.0)
                .items_start()
                .child(title_name(browse, card, wide))
                .child(
                    text(story)
                        .font(style(15.0, 400.0).lh(23.0))
                        .color(Color::srgb(0xd0d0d0))
                        .dir_by_paragraph()
                        .wrap()
                        .max_lines(3),
                )
                .child(pill("See details", true, move |ui: &mut Ui| {
                    ui.browse.open_title(open.clone());
                })),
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
        .child(
            text(name.clone())
                .font(style(16.0, 600.0))
                .color(ink::text())
                .role("heading"),
        )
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
                    .radius(12.0)
                    .fill(Color::srgb(0x111111)),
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
                    card.map_or_else(el, |card| poster(&ui.browse, card, POSTER))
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

fn poster(browse: &Browse, card: &Card, width: f32) -> El {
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
    col()
        .w(width)
        .label(label.clone())
        .help_when_descendant_truncated("name", label, None)
        .hover_group()
        .child(
            el().size(width, width * 1.5)
                .radius(12.0)
                .clip_rounded(12.0)
                .fill(Color::srgb(0x111111))
                .child(
                    picture(browse, card.poster.as_deref(), Size::Poster, blank).group_scale(1.04),
                ),
        )
        .child(
            text(card.name.clone())
                .key("name")
                .pt(9.0)
                .font(style(14.0, 500.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        )
        .child(
            text(card.year.clone().unwrap_or_default())
                .font(digits(12.0, 400.0))
                .color(ink::faint()),
        )
        .on_press(move |ui: &mut Ui| ui.browse.open_title(open.clone()))
}

/// The titles found of one kind.
fn the_found(ui: &Ui, group: usize) -> &[Card] {
    let groups = ui.browse.found.1.as_ref().map(|found| &found.groups);
    groups
        .and_then(|groups| groups.get(group))
        .map_or(&[], |(_, titles)| titles)
}

fn search_results(browse: &Browse, width: f32) -> El {
    let page = col().pt(BAR);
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
                        line.unwrap_or_default()
                            .iter()
                            .map(|card| poster(&ui.browse, card, each).key(card.id.clone())),
                    )
                },
            );
        col()
            .key(format!("group-{kind}"))
            .px(PAD)
            .pt(26.0)
            .gap(12.0)
            .child(
                text(kind_name(kind))
                    .font(style(16.0, 600.0))
                    .color(ink::text())
                    .role("heading"),
            )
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

fn title_page(browse: &Browse, open: &OpenTitle, width: f32, height: f32) -> El {
    let card = open.shown();
    let details = open
        .details
        .as_ref()
        .and_then(|details| details.as_ref().ok());
    let wide = (width - 3.0 * PAD).min(794.0);
    let line = |line: String| {
        text(line)
            .font(digits(14.0, 400.0))
            .color(ink::muted())
            .dir_by_paragraph()
            .wrap()
    };
    let mut body = col()
        .w(wide)
        .ml(2.0 * PAD)
        .pt((height * 0.34).min(320.0))
        .gap(16.0)
        .items_start()
        .child(title_name(browse, &card, wide));
    let rating = details
        .and_then(|d| d.imdb_rating.as_ref())
        .map(|rating| format!("IMDb {rating}"));
    let facts: Vec<String> = [
        card.year.clone(),
        details.and_then(|d| d.runtime.clone()),
        rating,
    ]
    .into_iter()
    .flatten()
    .collect();
    if !facts.is_empty() {
        body = body.child(line(facts.join(" · ")).key("facts"));
    }
    if let Some(details) = details.filter(|d| !d.genres.is_empty()) {
        body = body.child(
            row()
                .key("genres")
                .flex_wrap()
                .gaps(6.0, 6.0)
                .children(details.genres.iter().map(|g| tag(g))),
        );
    }
    if let Some(story) = &card.description {
        body = body.child(
            text(story.clone())
                .key("story")
                .font(style(16.0, 400.0).lh(25.0))
                .color(Color::srgb(0xdcdcdc))
                .max_w(600.0)
                .dir_by_paragraph()
                .wrap(),
        );
    }
    match &open.details {
        None => {
            body = body.child(
                line("Loading the details…".into())
                    .key("loading")
                    .enter_delay(0.4),
            )
        }
        Some(Err(problem)) => {
            body = body.child(line(problem.clone()).key("problem").color(ink::warning()))
        }
        Some(Ok(_)) => {}
    }
    let next = browse.next_episode();
    let play = match next {
        Some(episode) => format!("Play S{} E{}", episode.season, episode.episode),
        None => "Play".into(),
    };
    let play = details.map(|_| {
        pill(&play, true, |ui: &mut Ui| {
            let next = ui.browse.next_episode();
            if let Some(watch) = ui.browse.watch(next) {
                ui.browse.find_sources(watch, None, None);
            }
        })
        .key("play-title")
    });
    let hint = if next.is_some() {
        "Play an episode from an addon, or pick one on your PC. Watch alone, or invite friends at any point."
    } else {
        "Play it from an addon, or pick it on your PC. Watch alone, or invite friends at any point."
    };
    body = body.child(
        col()
            .key("start")
            .gap(8.0)
            .child(row().gap(10.0).children(play).child(pill(
                "Use a file on your PC",
                details.is_none(),
                |ui: &mut Ui, tx: &mut Tx| ui.open_for_title(tx),
            )))
            .child(
                text(hint)
                    .font(style(13.0, 400.0))
                    .color(ink::faint())
                    .wrap(),
            ),
    );
    if let Some(details) = details {
        let people = |key: &'static str, what: &'static str, names: &[String]| {
            (!names.is_empty()).then(|| {
                row()
                    .key(key)
                    .w(wide.min(600.0))
                    .gap(12.0)
                    .child(
                        text(what)
                            .font(style(14.0, 400.0))
                            .color(ink::faint())
                            .w(84.0),
                    )
                    .child(line(names.join(", ")).grow(1.0).min_w(0.0))
            })
        };
        let directors = if details.directors.len() > 1 {
            "Directors"
        } else {
            "Director"
        };
        body = body
            .children(people("directors", directors, &details.directors))
            .children(people("cast", "Cast", &details.cast));
        if !details.episodes.is_empty() {
            body = body.child(episodes(open, &details.episodes, wide));
        }
        let from = format!("Details from {}", details.addon_name);
        body = body.child(text(from).font(style(12.0, 400.0)).color(ink::faint()));
    }
    let tall = (height * 0.62).min(600.0);
    let content = el()
        .child(backdrop(browse, card.background.as_deref(), width, tall))
        .child(body);
    el().key("title-page")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(Color::srgb(0x000000))
        .label(card.name.clone())
        .child(scrolling(TITLE, width, height, content))
        .child(icon_close(|ui: &mut Ui| ui.browse.open = None))
        .modal(false, |ui: &mut Ui| ui.browse.open = None)
}

/// The way out of a page, in its corner.
pub fn icon_close(close: fn(&mut Ui)) -> El {
    icon_button(icon::CLOSE, "Close", false, close)
        .pin(None, Some(18.0), Some(PAD), None)
        .fill(Color::srgb(0x000000).alpha(0.6))
}

pub fn season_pill(season: u32, on: bool, choose: fn(&mut Ui, u32, &mut Tx)) -> El {
    pill(&season_name(season), on, move |ui: &mut Ui, tx: &mut Tx| {
        choose(ui, season, tx);
    })
    .key(format!("season-pill-{season}"))
    .h(32.0)
    .px(14.0)
}

/// A word on a small grey pill.
pub fn tag(word: &str) -> El {
    text(word.to_string())
        .key(format!("tag-{word}"))
        .font(style(12.0, 400.0).lh(20.0))
        .color(ink::muted())
        .px(8.0)
        .radius(10.0)
        .fill(Color::srgb(0x222222))
}

/// A show's episodes, a season at a time.
fn episodes(open: &OpenTitle, all: &[Episode], width: f32) -> El {
    let seasons = seasons(all);
    let season = |season: u32| {
        season_pill(season, season == open.season, |ui, season, _| {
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
                Some(episode) => el().pb(18.0).child(episode_row(&ui.browse, episode, width)),
                None => el(),
            },
        );
    col()
        .key("episodes")
        .w(width)
        .pt(14.0)
        .gap(18.0)
        .child(
            text("Episodes")
                .font(style(20.0, 600.0))
                .color(ink::text())
                .role("heading"),
        )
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
                .font(digits(22.0, 400.0))
                .color(ink::faint()),
        )
    };
    let art = if width < 600.0 { 110.0 } else { 180.0 };
    let name = episode
        .name
        .clone()
        .unwrap_or_else(|| format!("Episode {number}"));
    let play = episode.clone();
    row()
        .key(format!("episode-{}", episode.id))
        .w(width)
        .gap(18.0)
        .items_start()
        .child(
            el().size(art, art * 9.0 / 16.0)
                .radius(12.0)
                .clip_rounded(12.0)
                .fill(Color::srgb(0x111111))
                .child(picture(
                    browse,
                    episode.thumbnail.as_deref(),
                    Size::Thumbnail,
                    blank,
                )),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .shrink()
                .child(
                    text(format!("{number}. {name}"))
                        .font(digits(15.0, 500.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .wrap(),
                )
                .children(episode.released.map(|day| {
                    text(day.name())
                        .font(digits(13.0, 400.0))
                        .color(ink::faint())
                }))
                .children(episode.overview.clone().map(|story| {
                    text(story)
                        .pt(6.0)
                        .font(style(14.0, 400.0))
                        .color(ink::muted())
                        .dir_by_paragraph()
                        .wrap()
                        .max_lines(3)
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
        .radius(20.0)
        .fill(Color::srgb(0x111111))
        .label(title.to_string())
        .child(
            col()
                .key(format!("{key}-body"))
                .padding(22.0)
                .gap(16.0)
                .child(
                    text(title.to_string())
                        .font(style(20.0, 600.0))
                        .color(ink::text())
                        .role("heading")
                        .dir_by_paragraph()
                        .pr(36.0)
                        .wrap(),
                )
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
        .fill(Color::srgb(0x000000).alpha(0.7))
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
            .radius(12.0)
            .fill(if on {
                Color::srgb(0x222222)
            } else {
                ink::clear()
            })
            .child(
                el().size(16.0, 16.0)
                    .mt(2.0)
                    .center()
                    .radius(8.0)
                    .border(
                        1.5,
                        if on {
                            ink::text()
                        } else {
                            Color::srgb(0x777777)
                        },
                    )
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
        line.hover_fill(Color::srgb(0x222222))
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

/// How many past parties the sheet lists until the person asks for all of them.
const PARTIES_SHOWN: usize = 4;

/// Joining friends, going back to a party, or playing something of your own.
fn party_sheet(ui: &Ui, width: f32, height: f32) -> El {
    let close = |ui: &mut Ui| ui.joining = false;
    let join = |ui: &mut Ui, _: &mut Tx| ui.join_party();
    let find = |ui: &mut Ui| ui.find_address();
    let empty = if ui.s.opening_room {
        "Opening a room…"
    } else {
        "Start an empty party"
    };
    let mut body = vec![
        text_field(
            "Invite code",
            field(&ui.invite, "8 digits, or an invite link", |ui| {
                &mut ui.invite
            })
            .key("invite")
            .label("Invite code")
            .on_submit(join),
            Some(pill(
                if ui.s.finding_party {
                    "Joining…"
                } else {
                    "Join"
                },
                true,
                join,
            )),
        ),
        text_field(
            "Your name",
            field(&ui.name, "What friends call you", |ui| &mut ui.name)
                .key("name")
                .label("Your name")
                .max_len(MAX_NAME_LENGTH),
            None,
        ),
    ];
    if let Some(problem) = &ui.s.notice {
        body.push(words(problem.clone(), ink::warning()).key("problem"));
    }
    if !ui.parties.is_empty() {
        let shown = if ui.all_parties {
            ui.parties.len()
        } else {
            PARTIES_SHOWN
        };
        body.push(line_across());
        body.push(
            col()
                .key("parties")
                .gap(6.0)
                .child(heading("Your parties"))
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
                })),
        );
    }
    body.push(line_across());
    body.push(text_field(
        "Or play something you have, alone or for friends you invite",
        address_field(ui),
        Some(pill(
            if ui.s.trying_link {
                "Opening…"
            } else {
                "Open"
            },
            false,
            find,
        )),
    ));
    body.push(
        row()
            .flex_wrap()
            .gaps(8.0, 8.0)
            .child(pill(
                "Open a movie or torrent file",
                false,
                |ui: &mut Ui, tx: &mut Tx| ui.open_file(tx),
            ))
            .child(pill(empty, false, |ui: &mut Ui| {
                ui.start_room();
            })),
    );
    sheet("party-sheet", "Join a party", (width, height), close, body)
}

pub fn line_across() -> El {
    el().h(1.0).w_full().fill(Color::srgb(0x222222))
}

pub fn heading(line: &str) -> El {
    text(line.to_string())
        .font(style(15.0, 600.0))
        .color(ink::text())
        .role("heading")
}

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

/// What a source is called: by its title, when it was picked from one here.
pub fn known_name(ui: &Ui, source: Option<&Source>) -> Option<String> {
    let source = source?;
    let known = ui.browse.remembered.titles.of(source);
    Some(match known.filter(|title| title.id.is_some()) {
        Some(title) => title.title.clone(),
        None => source.movie_name(),
    })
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
                .radius(12.0)
                .hover_fill(Color::srgb(0x222222))
                .help("See the chat")
                .child(
                    text(party_name(ui, party))
                        .font(style(14.0, 500.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .truncate(),
                )
                .child(
                    text(party_line(party))
                        .font(digits(13.0, 400.0))
                        .color(ink::faint())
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
fn past_sheet(ui: &Ui, party: &Party, width: f32, height: f32) -> El {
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
            .children(party.chat.iter().map(|m| crate::player::message(m, false)))
    });
    sheet(
        "past-sheet",
        &party_name(ui, party),
        (width, height),
        close,
        body,
    )
}
