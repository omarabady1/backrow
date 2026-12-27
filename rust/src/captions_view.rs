//! The subtitle menu: what the movie has, what's online, their timing and look. The sound tracks
//! are here too.

use crate::browse_view::{PAD, words};
use crate::engine::{Command, Search, Showing, Track, is_same};
use crate::subtitle_menu::{self, Line, has_lines, online};
use crate::subtitles::{
    Background, Choice, Language, Look, OFFSET_STEP_SEC, Position, Size, offset_name,
};
use crate::ui::Ui;
use crate::widgets::*;
use rune::{Color, El, ScrollSpec, Tx, col, el, row, text};

const WIDE: f32 = 400.0;
const INSIDE: f32 = WIDE - 2.0 * AROUND;
const AROUND: f32 = 14.0;
/// Everything in the menu but the list.
const FIXED: f32 = 434.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    File,
    Online(Language),
    Sound,
}

fn in_file<'a>(ui: &'a Ui, kind: &'a str) -> impl Iterator<Item = &'a Track> {
    ui.s.tracks.iter().filter(move |t| t.is_in_file(kind))
}

/// Opens where the current subtitles are, or at the file's own if it has any.
pub fn first_tab(ui: &Ui) -> Tab {
    match &ui.s.subtitles.movie.choice {
        Choice::Online { language, .. } => Tab::Online(*language),
        Choice::File { .. } => Tab::File,
        Choice::Off if in_file(ui, "sub").next().is_some() => Tab::File,
        Choice::Off => Tab::Online(Language::Arabic),
    }
}

pub fn track_menu(ui: &Ui, height: f32) -> El {
    let subtitles = &ui.s.subtitles;
    let is_on = subtitles.movie.choice != Choice::Off;
    let head = row()
        .center_y()
        .child(row().grow(1.0).child(loud("Subtitles", 26.0)))
        .child(quiet("Add a file", |ui: &mut Ui, tx: &mut Tx| {
            ui.pick_subtitles(tx);
        }))
        .children(is_on.then(|| {
            quiet("Turn off", |ui: &mut Ui| {
                ui.send(Command::Subtitles(Choice::Off));
            })
        }));
    let has_searched = matches!(subtitles.search, Search::Done(_));
    let sounds = in_file(ui, "audio").count();
    let mut tabs = vec![(Tab::File, "In the file", Some(in_file(ui, "sub").count()))];
    for language in Language::ALL {
        let count = online(&ui.s, language).len();
        let count = (has_searched || count > 0).then_some(count);
        tabs.push((Tab::Online(language), language.name(), count));
    }
    if sounds > 1 {
        tabs.push((Tab::Sound, "Sound", Some(sounds)));
    }
    let labels = tabs.iter().map(|(tab, name, count)| {
        let count = count.map_or(String::new(), |count| format!("  {count}"));
        (format!("{name}{count}"), *tab == ui.tab)
    });
    let all: Vec<Tab> = tabs.iter().map(|(tab, ..)| *tab).collect();
    let tabs = segmented("subtitle-tabs", labels.collect(), move |ui, i| {
        ui.tab = all[i];
    });

    let list = match ui.tab {
        Tab::File => file_list(ui),
        Tab::Online(language) => online_list(ui, language),
        Tab::Sound => sound_list(ui),
    };
    let tall = (height - 82.0 - 16.0 - FIXED).clamp(88.0, 330.0);
    let mut card = col()
        .key("track-menu")
        .pin(None, None, Some(PAD), Some(82.0))
        .w(WIDE)
        .max_h(height - 82.0 - 12.0)
        .padding(AROUND)
        .gap(10.0)
        .radius(12.0)
        .fill(ink::page())
        .label("Subtitles")
        .on_background_press(|_: &mut Ui| ())
        .child(head)
        .child(tabs)
        .child(
            list.key(format!("subtitle-list-{:?}", ui.tab))
                .w(INSIDE)
                .max_h(tall)
                .min_h(0.0)
                .scroll(ScrollSpec::default()),
        );
    let failed = match &subtitles.showing {
        Showing::Failed(problem) => Some(problem),
        _ => subtitles.not_added.as_ref(),
    };
    if let Some(problem) = failed {
        card = card.child(note(problem.clone(), ink::warning()).key("subtitle-problem"));
    }
    card.child(
        col()
            .key("subtitle-settings")
            .px(14.0)
            .py(8.0)
            .gap(2.0)
            .radius(ROUND)
            .fill(ink::waiting())
            .child(timing(ui))
            .child(by_itself(ui))
            .children(how_timed(ui))
            .children(has_lines(&ui.s).then(by_line))
            .child(look_fields(ui)),
    )
    .transition(rises(24.0))
}

fn note(line: impl Into<String>, color: Color) -> El {
    words(line, color).font(style(13.0, 400.0))
}

fn file_list(ui: &Ui) -> El {
    let lines = subtitle_menu::in_file(&ui.s.tracks);
    if lines.is_empty() {
        return col().child(note(subtitle_menu::NONE_IN_FILE, ink::muted()));
    }
    col()
        .gap(4.0)
        .children(lines.into_iter().map(|line| subtitle_row(ui, line)))
}

fn online_list(ui: &Ui, language: Language) -> El {
    let lines = online(&ui.s, language);
    let search = &ui.s.subtitles.search;
    let state = match search {
        Search::Idle | Search::Searching => Some(note(subtitle_menu::SEARCHING, ink::muted())),
        Search::Failed(problem) => Some(note(problem.clone(), ink::warning())),
        Search::Done(_) if !lines.is_empty() => None,
        Search::Done(_) => {
            let title = ui.playing_title().map(|title| title.title.as_str());
            let none = subtitle_menu::none_online(&ui.s, language, title);
            Some(note(none, ink::muted()))
        }
    };
    let friends = ui.has_company();
    col()
        .gap(4.0)
        .children(lines.into_iter().map(|line| subtitle_row(ui, line)))
        .children(state.map(|state| state.key("search-state")))
        .children(subtitle_menu::has_found(search, language).then(|| {
            note(subtitle_menu::where_from(friends), ink::faint())
                .key("from")
                .pt(6.0)
        }))
}

fn sound_list(ui: &Ui) -> El {
    col().gap(4.0).children(in_file(ui, "audio").map(|track| {
        let id = track.id;
        let codec = track.codec.as_deref().map(str::to_uppercase);
        line_row(
            &format!("audio-{id}"),
            &track.name(),
            codec.into_iter().collect(),
            track.selected.then_some(""),
            move |ui: &mut Ui| ui.send(Command::Audio(id)),
        )
    }))
}

fn subtitle_row(ui: &Ui, line: Line) -> El {
    let subtitles = &ui.s.subtitles;
    let on = is_same(&line.choice, &subtitles.movie.choice);
    let state = on.then_some(match subtitles.showing {
        Showing::Loading => "Loading…",
        _ => "",
    });
    let key = match &line.choice {
        Choice::Online { id, .. } => id.clone(),
        Choice::File { stream } => format!("stream-{stream}"),
        Choice::Off => "off".into(),
    };
    let choice = line.choice;
    line_row(&key, &line.name, line.meta, state, move |ui: &mut Ui| {
        ui.send(Command::Subtitles(choice.clone()));
    })
}

/// `state` is set for the chosen one: what's happening to it, or empty for a tick.
fn line_row(
    key: &str,
    name: &str,
    meta: Vec<String>,
    state: Option<&str>,
    press: impl Fn(&mut Ui) + 'static,
) -> El {
    let on = state.is_some();
    let line = row()
        .key(format!("line-{key}"))
        .role("radio")
        .label(name.to_string())
        .w(INSIDE)
        .px(14.0)
        .py(9.0)
        .gap(10.0)
        .center_y()
        .radius(ROUND)
        .fill(ink::waiting());
    let (strong, soft) = if on {
        (ink::page(), ink::deep())
    } else {
        (ink::text(), ink::muted())
    };
    slot(
        line,
        on.then(|| chosen("subtitle-line", ROUND, ink::pink())),
    )
    .child(
        col()
            .grow(1.0)
            .shrink()
            .min_w(0.0)
            .child(
                text(name.to_string())
                    .font(style(14.0, if on { 700.0 } else { 500.0 }))
                    .color(strong)
                    .dir_by_paragraph()
                    .truncate(),
            )
            .children((!meta.is_empty()).then(|| {
                text(meta.join(" · "))
                    .font(style(12.0, 400.0))
                    .color(soft)
                    .truncate()
            })),
    )
    .children(state.map(|state| match state {
        "" => draw(icon::CHECK, 16.0, false, strong),
        state => text(state.to_string()).font(style(12.0, 400.0)).color(soft),
    }))
    .help(name.to_string())
    .on_press(press)
}

// ---- timing and look ----

fn setting(name: &str, choice: El) -> El {
    row()
        .key(format!("look-{name}"))
        .h(36.0)
        .center_y()
        .child(
            text(name.to_string())
                .font(style(13.0, 500.0))
                .color(ink::muted())
                .grow(1.0),
        )
        .child(choice)
}

pub fn timing(ui: &Ui) -> El {
    let now = ui.s.subtitles.movie.offset_sec;
    let step = |path, label, by: f64| {
        icon_button(path, label, false, move |ui: &mut Ui| {
            let now = ui.s.subtitles.movie.offset_sec;
            // Shown at once, so quick presses add up.
            ui.s.subtitles.movie.offset_sec = now + by;
            ui.send(Command::SetSubtitleOffset(now + by));
        })
        .size(30.0, 30.0)
    };
    setting(
        "Timing",
        row()
            .center_y()
            .child(step(
                icon::MINUS,
                "Show subtitles earlier",
                -OFFSET_STEP_SEC,
            ))
            .child(
                row()
                    .key("offset")
                    .w(104.0)
                    .h(30.0)
                    .center()
                    .radius(ROUND)
                    .hover_fill(ink::raised())
                    .label(format!("Subtitle timing: {}. Reset", offset_name(now)))
                    .help("Back to on time")
                    .child(
                        text(offset_name(now))
                            .font(style(13.0, 500.0))
                            .color(ink::text()),
                    )
                    .on_press(|ui: &mut Ui| ui.send(Command::SetSubtitleOffset(0.0))),
            )
            .child(step(icon::PLUS, "Show subtitles later", OFFSET_STEP_SEC)),
    )
}

/// Whether subtitles are timed to the movie by themselves.
fn by_itself(ui: &Ui) -> El {
    let times = ui.s.subtitles.times;
    let labels = vec![("On".to_string(), times), ("Off".to_string(), !times)];
    setting(
        "Match the movie",
        segmented("subtitle-times", labels, |ui, i| {
            ui.s.subtitles.times = i == 0;
            ui.send(Command::TimeSubtitles(i == 0));
        })
        .w(110.0),
    )
}

pub fn how_timed(ui: &Ui) -> Option<El> {
    let line = subtitle_menu::how_timed(ui.s.subtitles.timed)?;
    Some(note(line, ink::muted()).key("how-timed").pb(6.0))
}

/// The way to time them by hand.
fn by_line() -> El {
    setting(
        "Still off?",
        pill("Press the line you hear", false, |ui: &mut Ui| {
            ui.list_lines(true);
        })
        .h(30.0)
        .px(12.0),
    )
}

/// How this person's subtitles look: here and in settings.
pub fn look_fields(ui: &Ui) -> El {
    let look = ui.s.subtitles.look;
    fn choice<T: Copy + PartialEq + 'static>(
        key: &'static str,
        all: [(T, &str); 3],
        most: usize,
        now: T,
        set: fn(&mut Look, T),
    ) -> El {
        let labels = all[..most]
            .iter()
            .map(|(value, name)| (name.to_string(), *value == now));
        let values = all.map(|(value, _)| value);
        segmented(key, labels.collect(), move |ui, i| {
            let mut look = ui.s.subtitles.look;
            set(&mut look, values[i]);
            ui.set_look(look);
        })
        .w(228.0)
    }
    col()
        .key("look")
        .gap(6.0)
        .child(setting(
            "Size",
            choice(
                "size",
                [
                    (Size::Small, "Small"),
                    (Size::Medium, "Medium"),
                    (Size::Large, "Large"),
                ],
                3,
                look.size,
                |look, size| look.size = size,
            ),
        ))
        .child(setting(
            "Position",
            choice(
                "position",
                [
                    (Position::Bottom, "Bottom"),
                    (Position::Picture, "On picture"),
                    (Position::High, "Higher"),
                ],
                3,
                look.position,
                |look, position| look.position = position,
            ),
        ))
        .child(setting(
            "Background",
            choice(
                "background",
                [
                    (Background::None, "Outline"),
                    (Background::Box, "Box"),
                    (Background::None, ""),
                ],
                2,
                look.background,
                |look, background| look.background = background,
            ),
        ))
}

/// Something that shows for a moment, such as the host's pick.
pub fn flash_line(ui: &Ui, width: f32) -> Option<El> {
    let (flash, _) = ui.flash.as_ref()?;
    let line = if flash.name.is_empty() {
        text(flash.rest.clone()).dir_by_paragraph()
    } else {
        name_first(&flash.name, &flash.rest)
    };
    Some(
        el().key("flash")
            .absolute(0.0, 84.0)
            .w(width)
            .px(PAD)
            .center()
            .child(
                line.font(style(13.0, 500.0))
                    .color(ink::text())
                    .max_w((width - 2.0 * PAD).min(620.0))
                    .truncate()
                    .px(16.0)
                    .py(7.0)
                    .radius(ROUND)
                    .fill(ink::glass()),
            ),
    )
}
