//! The browsing screens: rows of posters, search, a title's page, and the sheets over them.

use crate::addon_parse::{Card, Details, Episode, Stream, StreamSource};
use crate::addons::{AddonInfo, Found, MAX_SEARCH_LENGTH, Row};
use crate::browse::{
    Browse, Managing, OpenTitle, SEARCH, SourceRow, Sources, TITLE, WATCHING, row_key,
};
use crate::catalog::{Category, kind_name, row_title, season_name, seasons};
use crate::downloads::Doing;
use crate::downloads_view::{episode_button, title_button, title_progress};
use crate::join_view::{join_page, past_sheet};
use crate::my_list_view::{list_button, my_list};
use crate::pictures::{Picture, Size};
use crate::playing::is_playing;
use crate::protocol::Source;
use crate::release::sharpness;
use crate::ticket::makes_way;
use crate::ui::{Front, Ui};
use crate::updates::Status;
use crate::watching::{Offer, Watched};
use crate::widgets::*;
use rune::{
    Align, Color, Cx, El, GrowthSpec, IntersectionSpec, Key, KeyEvent, ScrollSpec, Transition, Tx,
    col, el, row, text,
};
use std::f32::consts::FRAC_PI_2;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

pub const PAD: f32 = 28.0;
pub const GAP: f32 = 14.0;
/// How round posters and other pictures are.
pub const PICTURE_ROUND: f32 = 4.0;
pub const BAR: f32 = 68.0;
const POSTER: f32 = 176.0;
/// The name and year under a poster.
pub const POSTER_TEXT: f32 = 52.0;
/// Rows load this far before they come on screen.
const AHEAD: f32 = 400.0;
/// About how tall a row of posters is, with its heading.
const SHELF: f32 = 26.0 + 43.0 + POSTER * 1.5 + POSTER_TEXT;
/// How much of a long list is laid out on each side of what's in sight, in times that. The less, the
/// quicker the window is drawn again.
const BESIDE_SIGHT: f32 = 0.75;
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
        (browse.category.name(), category(ui, width, height))
    };
    let mut screen = el()
        .key("browse")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::page())
        .child(scrolling(name, width, height, content))
        .child(bar(ui, width));
    if let Some(open) = &browse.open {
        screen = screen.child(title_page(ui, open, width, height));
    }
    if !ui.downloads_open {
        // That page has it over itself.
        screen = screen.child(sources_drawer(ui, width, height));
    }
    if browse.managing.is_some() {
        screen = screen.child(addons_page(ui, width, height));
    }
    if let Some(party) = &ui.past {
        screen = screen.child(past_sheet(ui, party, width, height));
    }
    screen
}

/// The page for joining a party, over the room it led to, while the ticket is torn.
pub fn torn_page(ui: &Ui, cx: &Cx<Ui>) -> El {
    let (width, height) = cx.window_size();
    let top = ui.browse.tops.get(JOIN).copied().unwrap_or_default();
    let behind = el()
        .key("behind")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::page());
    el().key("torn")
        .absolute(0.0, 0.0)
        .size(width, height)
        .inert()
        .a11y_hidden()
        // It takes the place of the same page, so nothing should fade in.
        .transition(Transition::none())
        .instant_entrances()
        .child(makes_way(behind))
        .child(join_page(ui, width, height).absolute(0.0, -top).w(width))
        .child(makes_way(bar(ui, width)))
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

/// Puts every page back where it was, once they're on screen again. The rows do that themselves.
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
}

// ---- the bar on top ----

fn bar(ui: &Ui, width: f32) -> El {
    let browse = &ui.browse;
    let searching = !browse.query().is_empty();
    // The smallest window has just enough room.
    let tight = width < 980.0;
    let tightest = width < 820.0;
    let is_on = |category: Category| {
        browse.category == category && !searching && !ui.joining && ui.torn.is_none()
    };
    let go = |ui: &mut Ui, tx: &mut Tx, category: Category| {
        ui.joining = false;
        ui.browse.show(category);
        tx.scroll_to_instant(format!("page-{}", category.name()), 0.0, 0.0);
    };
    let on_my_list = is_on(Category::MyList);
    let tab = |category: Category| {
        let on = is_on(category);
        let tab = row()
            .key(format!("tab-{}", category.name()))
            .h(44.0)
            .px(match () {
                _ if tightest => 7.0,
                _ if tight => 9.0,
                _ => 14.0,
            })
            .center()
            .radius(ROUND);
        slot(tab, on.then(|| chosen("tabs", ROUND, ink::raised_hover())))
            .child(
                text(category.name())
                    .font(style(15.0, 600.0))
                    .color(ink::text()),
            )
            .on_press(move |ui: &mut Ui, tx: &mut Tx| go(ui, tx, category))
    };
    let clear = icon_button(
        icon::CLOSE,
        "Clear search",
        false,
        |ui: &mut Ui, tx: &mut Tx| {
            ui.browse.clear_search();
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
                    ui.browse.clear_search();
                }
                clears
            })
            .grow(1.0),
        )
        .children((!browse.search.text.is_empty()).then_some(clear));
    let join = if tightest { "Join" } else { "Join a party" };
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
        .children((!tightest).then(|| mark(ink::accent(), Color::srgb(0x8f4a4c), ink::text())))
        .children(
            (width >= 1090.0).then(|| text("BackRow").font(style(20.0, 700.0)).color(ink::text())),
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
                    button(join, Paint::Pink, |ui: &mut Ui| ui.show_joining())
                        .key("join-party")
                        .label("Join a party")
                        .h(44.0)
                        .px(if tight { 10.0 } else { 18.0 }),
                )
                .child(
                    pill("My List", on_my_list, move |ui: &mut Ui, tx: &mut Tx| {
                        go(ui, tx, Category::MyList)
                    })
                    .h(44.0)
                    .px(if tight { 10.0 } else { 16.0 }),
                )
                .child(
                    pill("Addons", false, |ui: &mut Ui| ui.browse.manage())
                        .h(44.0)
                        .px(if tight { 10.0 } else { 16.0 }),
                )
                .child(downloads_button(ui))
                .child(settings_button(ui)),
        )
}

/// The way to what's downloaded, with a dot while something arrives.
fn downloads_button(ui: &Ui) -> El {
    let mut all = ui.s.downloads.iter();
    let arrives = all.any(|shown| matches!(shown.doing, Doing::Arriving { .. }));
    let button = icon_button(icon::DOWNLOAD, "Downloads", false, |ui: &mut Ui| {
        ui.open_downloads()
    });
    button.key("downloads-button").children(arrives.then(|| {
        el().key("arriving")
            .absolute(25.0, 3.0)
            .size(9.0, 9.0)
            .radius(4.5)
            .fill(ink::accent())
            .a11y_hidden()
    }))
}

/// Opens the settings. A dot says that an update is ready there.
fn settings_button(ui: &Ui) -> El {
    let ready = matches!(ui.update, Status::Ready { .. });
    let label = if ready {
        "Settings. An update is ready"
    } else {
        "Settings"
    };
    let button = icon_button(icon::SETTINGS, label, false, |ui: &mut Ui| {
        ui.open_settings()
    });
    button.key("settings").children(ready.then(|| {
        el().key("update-ready")
            .absolute(25.0, 3.0)
            .size(9.0, 9.0)
            .radius(4.5)
            .fill(ink::pink())
            .a11y_hidden()
    }))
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

fn category(ui: &Ui, width: f32, height: f32) -> El {
    let browse = &ui.browse;
    if browse.category == Category::MyList {
        return my_list(browse, width);
    }
    let is_home = browse.category == Category::Home;
    let page = col()
        .pt(BAR)
        .pb(48.0)
        .children(is_home.then(|| watching(ui, width)).flatten())
        .children(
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
    let mut page = page.child(shelves(browse, several, width));
    if !lists.failed.is_empty() {
        let line = format!("Couldn't reach {}.", lists.failed.join(" and "));
        page = page.child(note("unreachable", &line, Some(again())));
    } else if browse.rows.is_empty() {
        let open = pill("Open addons", true, |ui: &mut Ui| ui.browse.manage());
        page = page.child(note("nothing", browse.category.none(), Some(open)));
    }
    page
}

/// How a picture that was waited for comes in.
fn fades_in() -> Transition {
    Transition::opacity().springs(rune::tok::motion::pair::REFLOW)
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
        Picture::Here { pixels, is_new } => {
            let here = el()
                .key("picture")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels_fit(&pixels, size.fit())
                .a11y_hidden();
            // One that was waited for fades in. One that's here already is there from the start.
            if is_new {
                here.transition(fades_in())
            } else {
                here
            }
        }
        Picture::OnItsWay => el(),
        Picture::None => instead(),
    }
}

/// How wide a card of something that was started is.
const STILL: f32 = 272.0;

/// What was started and not finished, and the next episodes of shows.
fn watching(ui: &Ui, width: f32) -> Option<El> {
    let all = ui.browse.watching.all().iter();
    let cards: Vec<El> = all
        .filter_map(|watched| Some(started(ui, watched, watched.offer()?)))
        .collect();
    if cards.is_empty() {
        return None;
    }
    let overflows = cards.len() as f32 * (STILL + GAP) - GAP > width - 2.0 * PAD;
    let arrow = |path: &'static str, label: &'static str, by: f32| {
        icon_button(path, label, false, move |ui: &mut Ui, tx: &mut Tx| {
            let left = ui.browse.tops.get(WATCHING).copied().unwrap_or_default();
            tx.scroll_to("watching-strip", (left + by * width).max(0.0), 0.0);
        })
    };
    let head = row()
        .w(width)
        .px(PAD)
        .pb(6.0)
        .center_y()
        .child(loud(WATCHING, 34.0))
        .child(el().grow(1.0))
        .children(overflows.then(|| {
            row()
                .gap(6.0)
                .child(arrow(icon::LEFT, "Scroll what you started back", -0.85))
                .child(arrow(icon::RIGHT, "Scroll what you started on", 0.85))
        }));
    let strip = row()
        .key("watching-strip")
        .w(width)
        .px(PAD)
        .scroll_x()
        .child(row().key("started").gap(GAP).children(cards))
        .on_scroll_offset_state(|ui: &mut Ui, at, tx| {
            ui.browse.tops.insert(WATCHING, at.offset[0]);
            tx.live_only();
        });
    Some(
        col()
            .key("watching")
            .w(width)
            .pt(18.0)
            .pb(18.0)
            .child(head)
            .child(strip),
    )
}

/// "1 h 12 min left"
fn time_left(seconds: f64) -> String {
    let minutes = (seconds / 60.0).ceil().max(1.0) as u64;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min left"),
        (hours, 0) => format!("{hours} h left"),
        (hours, minutes) => format!("{hours} h {minutes} min left"),
    }
}

/// Something to carry on with: a press plays it from where it stopped.
fn started(ui: &Ui, watched: &Watched, offer: Offer) -> El {
    let browse = &ui.browse;
    let (key, gone) = (watched.key(), watched.key());
    let name = watched.name();
    let is_opening = ui.s.opening_room && browse.carrying_on.as_ref() == Some(&key);
    let what = match offer {
        _ if is_opening => "Opening…".into(),
        Offer::Rest(_, left) => time_left(left),
        Offer::Next(_) => "Next episode".into(),
    };
    let friends = match &watched.friends[..] {
        [] => None,
        [one] => Some(format!("with {one}")),
        [one, others @ ..] => Some(format!("with {one} and {} more", others.len())),
    };
    let line = [watched.number(), Some(what), friends];
    let line = line.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let tall = STILL * 9.0 / 16.0;
    let progress = match offer {
        Offer::Rest(part, _) => Some(
            el().key("progress")
                .absolute(0.0, tall - 5.0)
                .size(STILL, 5.0)
                .fill(Color::srgb(0xffffff).alpha(0.3))
                .child(
                    el().size(STILL * part.clamp(0.02, 1.0) as f32, 5.0)
                        .fill(ink::accent()),
                ),
        ),
        Offer::Next(_) => None,
    };
    // Some episodes have no picture, whatever the addon says.
    let wide = || picture(browse, watched.known.wide.as_deref(), Size::Still, el);
    let still = el()
        .key("still")
        .size(STILL, tall)
        .radius(PICTURE_ROUND)
        .clip_rounded(PICTURE_ROUND)
        .fill(ink::waiting())
        .child(picture(browse, watched.picture(), Size::Still, wide).group_scale(1.04))
        .child(
            el().key("play")
                .absolute((STILL - 48.0) / 2.0, (tall - 48.0) / 2.0)
                .size(48.0, 48.0)
                .center()
                .radius(24.0)
                .fill(ink::page().alpha(0.72))
                .group_fill(ink::accent())
                .child(draw(icon::PLAY, 24.0, true, ink::text())),
        )
        .children(progress);
    let card = col()
        .key("card")
        .w(STILL)
        .label(format!("Carry on with {name}. {line}"))
        .child(still)
        .child(
            text(name.clone())
                .key("name")
                .pt(9.0)
                .font(style(15.0, 600.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        )
        .child(
            text(line)
                .key("line")
                .font(style(13.0, 400.0))
                .color(ink::muted())
                .truncate(),
        )
        .on_press(move |ui: &mut Ui| ui.carry_on(&key));
    el().key(format!("started-{gone}"))
        .w(STILL)
        .hover_group()
        .child(card)
        .child(
            icon_button(
                icon::CLOSE,
                "Remove from this row",
                false,
                move |ui: &mut Ui| ui.browse.forget_watching(&gone),
            )
            .absolute(STILL - 40.0, 8.0)
            .size(32.0, 32.0)
            .fill(ink::page().alpha(0.72))
            .hover_fill(ink::page())
            .group_opacity(0.0, 1.0),
        )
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

/// The addons' lists. Only those in sight and a few more are laid out: Movies has more than twenty,
/// and the window is laid out again for every picture that comes.
fn shelves(browse: &Browse, name_addon: bool, width: f32) -> El {
    let is_empty = |row: &&Arc<Row>| {
        let shelf = browse.shelves.get(&row_key(row));
        shelf.is_some_and(|shelf| shelf.is_empty())
    };
    let rows = browse.rows.iter().filter(|row| !is_empty(row));
    let rows: Rc<[(String, Arc<Row>)]> = rows.map(|row| (row_key(row), row.clone())).collect();
    let keys = rows.clone();
    col()
        .key(format!("shelves-{}", browse.category.name()))
        .growth(GrowthSpec::default())
        .virtual_rows(
            rows.len(),
            SHELF,
            move |_: &Ui, i| keys[i].0.clone().into(),
            move |ui: &Ui, i| shelf(&ui.browse, &rows[i].1, name_addon, width),
        )
        .virtual_overscan(BESIDE_SIGHT, BESIDE_SIGHT / 2.0)
}

/// A row of posters. It loads when it nears the screen, and brings more as it's scrolled.
fn shelf(browse: &Browse, row_: &Arc<Row>, name_addon: bool, width: f32) -> El {
    let key = row_key(row_);
    let shelf = browse.shelves.get(&key);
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
        let (shown, scrolled, returns) = (row_.clone(), key.clone(), key.clone());
        let strip = strip_key.clone();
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
                    card.map_or_else(el, |card| poster(ui, card, POSTER, &build))
                },
            )
            .virtual_rows_append_only()
            .virtual_overscan(BESIDE_SIGHT, BESIDE_SIGHT / 2.0)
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
            // It isn't there while it's out of sight, and comes back where it was.
            .on_mount(move |ui: &mut Ui, tx: &mut Tx| {
                let left = ui.browse.shelves.get(&returns).map_or(0.0, |s| s.left);
                if left > 0.0 {
                    tx.scroll_to_instant(strip.clone(), left, 0.0);
                }
                tx.live_only();
            })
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
    if started {
        shelf
    } else {
        let near = IntersectionSpec::new().root_margin([AHEAD, 0.0, AHEAD, 0.0]);
        shelf.on_intersection(near, move |ui: &mut Ui, seen, _| {
            if seen.is_intersecting {
                ui.browse.more(&load);
            }
        })
    }
}

/// `place`: the row it's in, since a title can be in several.
pub fn poster(ui: &Ui, card: &Card, width: f32, place: &str) -> El {
    let browse = &ui.browse;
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
        let cover = frame()
            .key("cover")
            .clip_rounded(PICTURE_ROUND)
            .child(picture(browse, card.poster.as_deref(), Size::Poster, blank).group_scale(1.04))
            // The same cover is on the title's page, so it moves there and back.
            .matched(place.clone())
            .matched_motion(COVER);
        // On its way it's drawn over everything. Once something else has opened, it's under that.
        if is_covered(ui) {
            cover.matched_in_place()
        } else {
            cover
        }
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

/// Whether something is open over the rows.
fn is_covered(ui: &Ui) -> bool {
    ui.browse.open.is_some()
        || ui.browse.managing.is_some()
        || ui.settings_open
        || ui.downloads_open
        || ui.past.is_some()
        || ui.question.is_some()
}

/// The titles found of one kind.
fn the_found(ui: &Ui, group: usize) -> &[Card] {
    let groups = ui.browse.results().map(|(_, found)| &found.groups);
    groups
        .and_then(|groups| groups.get(group))
        .map_or(&[], |(_, titles)| titles)
}

/// How many posters go side by side in this much room, and how wide each is.
pub fn grid(room: f32) -> (usize, f32) {
    let columns = ((room + GAP) / (140.0 + GAP)).floor().max(1.0);
    let each = ((room + GAP) / columns - GAP).floor();
    (columns as usize, each)
}

fn search_results(browse: &Browse, width: f32) -> El {
    let page = col().pt(BAR).pb(48.0);
    let Some((query, Found { groups, failed })) = browse.results() else {
        return page.child(note("searching", "Searching…", None).enter_delay(0.3));
    };
    let room = width - 2.0 * PAD;
    let (columns, each) = grid(room);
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
                            .map(|card| poster(ui, card, each, SEARCH).key(card.id.clone())),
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
fn title_page(ui: &Ui, open: &OpenTitle, width: f32, height: f32) -> El {
    let browse = &ui.browse;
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
                ui.watch(watch);
            }
        }))
        .key("play-title")
        .opacity(if is_ready { 1.0 } else { 0.5 })
    });
    let number = next.map(|episode| (episode.season, episode.episode));
    let watch = is_ready.then(|| browse.watch(next)).flatten();
    let download = watch.clone().and_then(|w| title_button(ui, w, number));
    let far = watch.and_then(|watch| title_progress(ui, &watch, words_wide));
    let buttons = row()
        .key("start")
        .flex_wrap()
        .gaps(8.0, 8.0)
        .children(play)
        .child(list_button(browse))
        .children(download)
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
        .child(buttons.transition(rises(48.0)).enter_delay(0.16))
        .children(far.map(|far| far.transition(rises(20.0))));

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
    let page = steps_back(el().key("title-page"))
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
        });
    in_front(page, ui.is_front(Front::Title), close)
}

/// How the cover travels between its row and the page.
const COVER: rune::Spring = rune::tok::motion::REFLOW;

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
                Some(episode) => el().pb(8.0).child(episode_row(ui, episode, width)),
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

fn episode_row(ui: &Ui, episode: &Episode, width: f32) -> El {
    let browse = &ui.browse;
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
        .children((browse.watch(Some(episode))).map(|watch| episode_button(ui, watch, number)))
        .child(
            pill("Play", false, move |ui: &mut Ui| {
                if let Some(watch) = ui.browse.watch(Some(&play)) {
                    ui.watch(watch);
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
    is_front: bool,
    close: fn(&mut Ui),
    body: Vec<El>,
) -> El {
    let panel = col()
        .key(key)
        .w((width - 32.0).min(540.0))
        .max_h(height - 48.0)
        .radius(12.0)
        .fill(ink::page())
        .label(title.to_string())
        .child(
            col()
                .key(format!("{key}-body"))
                .padding(28.0)
                .gap(16.0)
                .child(
                    loud(
                        title,
                        loud_size(title, (width - 88.0).min(440.0), 2.0, 40.0),
                    )
                    .pr(36.0),
                )
                .children(body)
                .scroll(ScrollSpec::default())
                .shrink()
                .min_h(0.0),
        )
        .child(icon_button(icon::CLOSE, "Close", false, close).pin(
            None,
            Some(20.0),
            Some(20.0),
            None,
        ))
        .transition(rises(48.0));
    let key = format!("{key}-over");
    over(key, (width, height), true, is_front, close, panel)
}

pub fn words(line: impl Into<String>, color: Color) -> El {
    text(line.into())
        .font(style(14.0, 400.0))
        .color(color)
        .dir_by_paragraph()
        .wrap()
}

// ---- choosing a source ----

/// How wide the panel with the sources is. A small window it fills.
const SOURCES_WIDE: f32 = 580.0;

/// Where to watch a title from: a ticket for each source, in a panel that comes in from the side.
/// The rights and the button stay in view under them.
pub fn sources_drawer(ui: &Ui, width: f32, height: f32) -> El {
    let browse = &ui.browse;
    let wide = if width < 760.0 { width } else { SOURCES_WIDE };
    drawer(
        format!("sources-over-{}", browse.sources_shown),
        (width, height),
        wide,
        ui.is_front(Front::Sources),
        |ui: &mut Ui| ui.press_beside_sources(),
        browse
            .sources
            .as_ref()
            .map(|sources| sources_panel(sources, wide)),
    )
}

fn sources_panel(sources: &Sources, wide: f32) -> El {
    let close = |ui: &mut Ui| ui.close_sources();
    let pad = 24.0;
    let inside = wide - 2.0 * pad;
    let title = &sources.watch.title;
    let what = if sources.playing.is_some() {
        "Another source carries on from where you are, for everyone."
    } else if sources.download.is_some() {
        "Choose where to download it from."
    } else {
        "Choose where to watch it from."
    };
    let head = col()
        .key("sources-head")
        .px(pad)
        .pt(22.0)
        .pb(16.0)
        .gap(4.0)
        .child(
            loud(title, loud_size(title, inside - 52.0, 2.0, 44.0))
                .max_lines(3)
                .pr(52.0),
        )
        .child(words(what, ink::muted()).font(style(15.0, 400.0)));
    let inside = col().px(pad).pb(pad).transition(Transition::opacity());
    let list = match sources.addons.as_ref() {
        None => inside
            .key("looking")
            .child(words("Looking for sources…", ink::muted()).font(style(15.0, 400.0))),
        Some(addons) if addons.is_empty() => inside
            .key("none")
            .child(no_sources(sources.playing.is_some())),
        // Only the ones in sight and a few more are laid out: a popular movie has hundreds, and with
        // all of them there the panel would stutter on its way in and out.
        Some(_) => inside
            .key("source-list")
            .gap(8.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                sources.rows(),
                132.0,
                |ui: &Ui, i| {
                    let sources = ui.browse.sources.as_ref();
                    sources.map_or(String::new(), |s| s.row_key(i)).into()
                },
                |ui: &Ui, i| match &ui.browse.sources {
                    Some(sources) => source_row(sources, i),
                    None => el(),
                },
            )
            .virtual_overscan(BESIDE_SIGHT, BESIDE_SIGHT / 2.0),
    };
    let any = !matches!(&sources.addons, Some(addons) if addons.is_empty());
    col()
        .key("sources-sheet")
        .fill(ink::page())
        .label(title.clone())
        .child(head)
        .child(
            col()
                .key("sources")
                .w(wide)
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(list),
        )
        .children(any.then(|| sources_foot(sources, wide, pad)))
        .child(
            icon_button(icon::CLOSE, "Close", false, close)
                .pin(None, Some(20.0), Some(20.0), None)
                .fill(ink::raised()),
        )
}

fn no_sources(is_playing: bool) -> El {
    let what = "None of your addons supplies video for this. You can play a file from your PC, or \
                add an addon that has it.";
    let ways = row()
        .flex_wrap()
        .gaps(8.0, 8.0)
        .child(pill(
            "Use a file on your PC",
            true,
            |ui: &mut Ui, tx: &mut Tx| {
                ui.close_sources();
                ui.open_for_title(tx);
            },
        ))
        .child(pill("Open addons", false, |ui: &mut Ui| {
            ui.close_sources();
            ui.browse.manage();
        }));
    block("no-sources")
        .child(words(what, ink::text()).font(style(15.0, 400.0)))
        // The addons open over the browsing screens only.
        .children((!is_playing).then_some(ways))
}

/// The rights, what's happening, and the button that starts it.
fn sources_foot(sources: &Sources, wide: f32, pad: f32) -> El {
    let chosen = sources.chosen_source();
    let torrent = matches!(chosen, Some(StreamSource::Torrent { .. }));
    let mut foot = col()
        .key("sources-foot")
        .w(wide)
        .px(pad)
        .py(18.0)
        .gap(14.0)
        .fill(ink::waiting())
        .child(check_box(
            if sources.watch.show.is_some() {
                "I have the rights to share and watch this show"
            } else {
                "I have the rights to share and watch this"
            },
            sources.rights,
            |ui: &mut Ui| ui.browse.toggle_rights(),
        ));
    if sources.trying.is_some() && torrent {
        foot = foot.child(
            words(
                "This can take a minute or more when few people share it. You can choose another \
                 source meanwhile.",
                ink::muted(),
            )
            .key("patience"),
        );
    }
    if let Some(problem) = &sources.problem {
        foot = foot.child(words(problem.clone(), ink::warning()).key("problem"));
    }
    let ready = chosen.is_some() && sources.rights && sources.trying.is_none();
    let label = match (chosen, sources.trying, torrent) {
        (None, ..) if sources.at_once => "Looking for a similar source…",
        (None, ..) if sources.playing.is_some() => "Choose another source",
        (None, ..) if sources.download.is_some() => "Choose a source to download",
        (None, ..) => "Choose a source to play",
        _ if sources.download.is_some() => "Download",
        (_, None, _) => "Play",
        (_, Some(_), true) => "Finding people sharing it…",
        (_, Some(_), false) => "Opening it…",
    };
    foot.child(
        pill(label, true, |ui: &mut Ui| ui.play_source())
            .key("play-source")
            .h(52.0)
            .opacity(if ready { 1.0 } else { 0.45 }),
    )
}

fn source_row(sources: &Sources, at: usize) -> El {
    let Some((addon_at, addon, row)) = sources.row(at) else {
        return el();
    };
    let quiet = |line: String| words(line, ink::muted()).font(style(14.0, 400.0));
    match (row, &addon.answer) {
        (SourceRow::Name, _) => text(addon.name.clone())
            .font(style(14.0, 700.0))
            .color(ink::muted())
            .dir_by_paragraph()
            .truncate()
            .pt(if addon_at > 0 { 14.0 } else { 0.0 }),
        (_, None) => quiet("Looking…".into()),
        (_, Some(Err(problem))) => quiet(problem.clone()),
        (SourceRow::Stream(i), Some(Ok(answer))) => {
            source_ticket(sources, (addon_at, i), &answer.streams[i])
        }
        (SourceRow::Note, Some(Ok(answer))) if answer.unplayable == 0 => {
            quiet("Nothing for this one.".into())
        }
        (SourceRow::Note, Some(Ok(answer))) => {
            let unplayable = answer.unplayable;
            let more = if answer.streams.is_empty() {
                ""
            } else {
                "more "
            };
            let what = if unplayable == 1 {
                "source isn't"
            } else {
                "sources aren't"
            };
            quiet(format!(
                "{unplayable} {more}{what} in a form BackRow can play."
            ))
        }
    }
}

/// A source, as a ticket with how sharp it is on its stub. The chosen one is pink.
fn source_ticket(sources: &Sources, at: (usize, usize), stream: &Stream) -> El {
    const STUB: f32 = 92.0;
    // Until another is chosen, the one that's playing stands out as the chosen one does.
    let is_now = sources.chosen.is_none() && sources.playing.is_some();
    let on = sources.chosen == Some(at) || (is_now && sources.used_at() == Some(at));
    let playing = sources
        .playing
        .as_ref()
        .is_some_and(|source| is_playing(&stream.from, source));
    let mark = (playing || sources.is_used(at)).then(|| {
        let (fill, color) = if on {
            (ink::accent(), ink::text())
        } else {
            (ink::pink(), ink::page())
        };
        let word = if sources.playing.is_some() {
            "Playing now"
        } else {
            "Used last time"
        };
        text(word)
            .key("mark")
            .font(style(12.5, 700.0).lh(21.0))
            .color(color)
            .px(8.0)
            .radius(4.0)
            .fill(fill)
    });
    let what = match stream.from {
        StreamSource::Torrent { .. } => "Torrent",
        StreamSource::Url(_) => "Direct",
    };
    let about = stream.description.as_deref().unwrap_or_default();
    let sharp = sharpness(&stream.name).or_else(|| sharpness(about));
    let (strong, soft, dashes) = if on {
        (ink::page(), ink::deep(), Color::srgb(0xe79a94))
    } else {
        (ink::text(), ink::muted(), ink::raised_hover())
    };
    // Addons break names over lines to fit a narrow list.
    let name = stream.name.lines().map(str::trim).collect::<Vec<_>>();
    let line = row()
        .key(format!("source-{}-{}", at.0, at.1))
        .role("radio")
        .label(name.join(" "))
        .min_h(64.0)
        .radius(ROUND)
        .fill(ink::waiting());
    let stub = match sharp {
        Some(sharp) => loud(sharp, 27.0).color(strong),
        None => draw(icon::PLAY, 22.0, true, strong),
    };
    let line = slot(line, on.then(|| chosen("source", ROUND, ink::pink())))
        .child(el().key("stub").w(STUB).center().child(stub))
        .child(tear(dashes).pin(Some(STUB), Some(9.0), None, Some(9.0)))
        .child(
            col()
                .key("about")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .pl(20.0)
                .pr(16.0)
                .py(14.0)
                .gap(3.0)
                .child(
                    row()
                        .gap(12.0)
                        .items_start()
                        .child(
                            words(name.join(" "), strong)
                                .font(style(15.0, 700.0))
                                .grow(1.0)
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(
                            text(what)
                                .key("kind")
                                .font(style(13.0, 600.0).lh(21.0))
                                .color(soft),
                        )
                        .children(mark),
                )
                .children(stream.description.clone().map(|about| {
                    words(about, soft)
                        .font(style(13.5, 400.0).lh(20.0))
                        .wrap_anywhere()
                })),
        );
    if playing {
        return line.hover_border(ink::clear());
    }
    line.on_press(move |ui: &mut Ui| ui.choose_source(at))
}

// ---- addons ----

/// A page over everything: its name in large letters, and the way out in the corner.
pub fn whole_page(
    key: &'static str,
    label: &'static str,
    (width, height): (f32, f32),
    is_front: bool,
    close: fn(&mut Ui),
    content: El,
) -> El {
    let page = steps_back(el().key(key))
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(ink::page())
        .label(label)
        .child(
            col()
                .key(format!("{key}-scroll"))
                .size(width, height)
                .items_center()
                .scroll(ScrollSpec::default())
                .child(content.key(format!("{key}-content")).pt(26.0).pb(PAD)),
        )
        .child(icon_close(close).size(44.0, 44.0))
        .transition(rises(48.0));
    in_front(page, is_front, close)
}

/// The addons: one to add by its link, what they are, and the ones there are.
fn addons_page(ui: &Ui, width: f32, height: f32) -> El {
    let browse = &ui.browse;
    let close = |ui: &mut Ui| ui.browse.managing = None;
    let Some(managing) = &browse.managing else {
        return el();
    };
    let whole = (width - 2.0 * PAD).min(1080.0);
    let two = width >= 900.0;
    let left = if two { 372.0 } else { whole };
    let right = if two { whole - left - 8.0 } else { whole };
    let about = block("addons-about").child(words(
        "Addons supply the lists, search and movie details you browse, and some supply video. Each \
         one's server sees your IP address and what you look up there. Only add ones you trust, and \
         only watch what you have the rights to.",
        ink::muted(),
    ));
    let beside = col()
        .key("addons-left")
        .w(left)
        .gap(8.0)
        .child(new_addon(managing, left))
        // In a small window the addons come before the small print.
        .children(two.then(|| about.clone()));
    let list = col()
        .key("addon-list")
        .w(right)
        .gap(8.0)
        .children(match &managing.addons {
            Some(addons) => addons
                .iter()
                .map(|addon| addon_block(browse, addon))
                .collect(),
            None => vec![words("Loading…", ink::muted()).enter_delay(0.4)],
        });
    let parts = if two { row().items_start() } else { col() };
    let content = col()
        .w(whole)
        .gap(18.0)
        .child(loud("Addons", 56.0).pr(60.0))
        .child(
            parts
                .key("addons-parts")
                .gap(8.0)
                .child(beside)
                .child(list)
                .children((!two).then_some(about)),
        );
    let is_front = ui.is_front(Front::Addons);
    whole_page(
        "addons-page",
        "Addons",
        (width, height),
        is_front,
        close,
        content,
    )
}

/// The pink block that takes an addon's link.
fn new_addon(managing: &Managing, wide: f32) -> El {
    let add = |ui: &mut Ui, _: &mut Tx| ui.browse.add_addon();
    let typed = !managing.link.text.trim().is_empty();
    let ready = !managing.busy && typed;
    let label = if managing.busy && typed {
        "Checking…"
    } else {
        "Add"
    };
    let link = rune::text_input(&managing.link, style(15.0, 600.0))
        .single_line()
        .color(ink::page())
        .placeholder("https://…/manifest.json", Color::srgb(0x8c6361))
        .on_edit_opt(|ui: &mut Ui| {
            ui.browse
                .managing
                .as_mut()
                .map(|managing| &mut managing.link)
        })
        .key("addon-link")
        .label("The addon's link")
        .on_submit(add);
    let title = "Add one by its link";
    block("new-addon")
        .fill(ink::pink())
        .child(loud(title, loud_size(title, wide - 48.0, 1.0, 34.0)).color(ink::page()))
        .child(
            row().gap(8.0).child(boxed(link, 50.0)).child(
                button(label, Paint::Red, add)
                    .key("add-addon")
                    .h(50.0)
                    .opacity(if ready { 1.0 } else { 0.5 }),
            ),
        )
        .children(managing.problem.as_ref().map(|problem| {
            words(problem.clone(), ink::deep())
                .font(style(14.5, 600.0))
                .key("problem")
        }))
        .child(
            words(
                "For AIOMetadata, finish its setup page first, then paste the link it gives you.",
                ink::deep(),
            )
            .key("hint"),
        )
}

fn addon_block(browse: &Browse, addon: &AddonInfo) -> El {
    let strength = if addon.enabled { 1.0 } else { 0.5 };
    let initial = || {
        let first: String = addon.name.chars().take(1).collect();
        el().w_full().h_full().center().child(loud(&first, 26.0))
    };
    let host = if addon.built_in {
        "Comes with BackRow".into()
    } else {
        addon.host.clone()
    };
    let (id, on) = (addon.id.clone(), addon.enabled);
    let head = row()
        .key("addon-head")
        .gap(16.0)
        .center_y()
        .child(
            el().key("logo")
                .size(52.0, 52.0)
                .radius(ROUND)
                .clip_rounded(ROUND)
                .fill(ink::raised())
                .opacity(strength)
                .child(picture(
                    browse,
                    addon.logo.as_deref(),
                    Size::AddonLogo,
                    initial,
                )),
        )
        .child(
            col()
                .key("addon-name")
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .opacity(strength)
                .child(
                    text(addon.name.clone())
                        .font(style(17.0, 700.0))
                        .color(ink::text())
                        .truncate(),
                )
                // One that never answered only has its address for a name.
                .children((host != addon.name).then(|| {
                    text(host)
                        .font(style(13.5, 400.0))
                        .color(ink::faint())
                        .truncate()
                })),
        )
        .child(switch(
            &format!("Use {}", addon.name),
            on,
            move |ui: &mut Ui| {
                ui.browse.set_addon(id.clone(), !on);
            },
        ));
    let remove = (!addon.built_in).then(|| {
        let id = addon.id.clone();
        quiet("Remove", move |ui: &mut Ui| {
            ui.browse.remove_addon(id.clone());
        })
        .label(format!("Remove {}", addon.name))
        .mr(-10.0)
    });
    let foot = (addon.has_streams || remove.is_some()).then(|| {
        row()
            .key("addon-foot")
            .min_h(30.0)
            .center_y()
            .children(addon.has_streams.then(|| tag("Supplies video")))
            .child(el().grow(1.0))
            .children(remove)
    });
    col()
        .key(format!("addon-{}", addon.id))
        .px(20.0)
        .pt(20.0)
        .pb(if foot.is_some() { 12.0 } else { 20.0 })
        .gap(10.0)
        .radius(ROUND)
        .fill(ink::waiting())
        .child(head)
        .children((!addon.description.is_empty()).then(|| {
            words(addon.description.clone(), ink::muted())
                .key("description")
                .max_lines(3)
                .opacity(strength)
        }))
        .children(
            addon
                .problem
                .as_ref()
                .map(|problem| words(problem.clone(), ink::warning()).key("problem")),
        )
        .children(foot)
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
