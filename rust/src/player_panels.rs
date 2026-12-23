//! What opens over the player: the show's episodes, the download, and the host's tools. Also what
//! shows once a party is over.

use crate::addon_parse::Episode;
use crate::browse::{Panel, episode_title};
use crate::browse_view::{heading, known_name, picture, season_pill, sheet, tag, words};
use crate::catalog::seasons;
use crate::engine::{Closed, Command};
use crate::library::State;
use crate::pictures::Size;
use crate::playing::Watch;
use crate::settings_view::limits;
use crate::ui::{Question, Ui};
use crate::widgets::*;
use rune::{Color, El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};
use std::rc::Rc;

/// Every episode here is this tall, so the list can open at the one that's playing.
const EPISODE: f32 = 104.0;
const LIST: &str = "panel-list";

// ---- episodes ----

/// Every season and episode of the show that's playing, to switch without leaving.
pub fn episodes_panel(panel: &Panel, width: f32, height: f32) -> El {
    let wide = (width - 44.0).min(440.0);
    let tall = (height - 76.0 - 100.0).max(200.0);
    let inside = wide - 32.0;
    let head = row()
        .gap(8.0)
        .center_y()
        .child(
            text(panel.show.name.clone())
                .font(style(16.0, 600.0))
                .color(ink::text())
                .dir_by_paragraph()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .truncate()
                .role("heading"),
        )
        .child(icon_button(
            icon::CLOSE,
            "Close episodes",
            false,
            |ui: &mut Ui| ui.browse.panel = None,
        ));
    let mut card = col()
        .key("episodes-panel")
        .pin(None, Some(76.0), Some(22.0), None)
        .w(wide)
        .max_h(tall)
        .padding(16.0)
        .gap(12.0)
        .radius(20.0)
        .fill(Color::srgb(0x111111).alpha(0.96))
        .label(format!("Episodes of {}", panel.show.name))
        // The movie under it isn't there to press.
        .on_background_press(|_: &mut Ui| ())
        .child(head);
    let all = match &panel.episodes {
        None => return card.child(words("Loading the episodes…", ink::muted())),
        Some(Err(problem)) => return card.child(words(problem.clone(), ink::warning())),
        Some(Ok(all)) if all.is_empty() => {
            let none = "Your addons list no episodes for this show.";
            return card.child(words(none, ink::muted()));
        }
        Some(Ok(all)) => all,
    };
    let seasons = seasons(all);
    if seasons.len() > 1 {
        card = card.child(
            row()
                .key("panel-seasons")
                .w(inside)
                .h(32.0)
                .gap(8.0)
                .scroll_x()
                .children(seasons.into_iter().map(|season| {
                    season_pill(season, season == panel.season, |ui, season, tx| {
                        tx.scroll_to_instant(LIST, 0.0, 0.0);
                        if let Some(panel) = &mut ui.browse.panel {
                            panel.season = season;
                        }
                    })
                })),
        );
    }
    let shown: Rc<[usize]> = in_season(all, panel.season).collect();
    let keys = shown.clone();
    let list = col()
        .key(format!("panel-season-{}", panel.season))
        .growth(GrowthSpec::default())
        .virtual_rows(
            shown.len(),
            EPISODE,
            move |ui: &Ui, i| match the_episodes(ui).get(keys[i]) {
                Some(episode) => episode.id.as_str().into(),
                None => i.to_string().into(),
            },
            move |ui: &Ui, i| match (the_episodes(ui).get(shown[i]), &ui.browse.panel) {
                (Some(episode), Some(panel)) => episode_row(ui, panel, episode, inside),
                _ => el().h(EPISODE),
            },
        );
    card.child(
        col()
            .key(LIST)
            .w(inside)
            .h((all.len() as f32 * EPISODE).min(tall - 130.0))
            .scroll(ScrollSpec::default())
            .child(list),
    )
}

fn in_season(all: &[Episode], season: u32) -> impl Iterator<Item = usize> {
    (0..all.len()).filter(move |i| all[*i].season == season)
}

fn the_episodes(ui: &Ui) -> &[Episode] {
    let panel = ui.browse.panel.as_ref();
    match panel.and_then(|panel| panel.episodes.as_ref()) {
        Some(Ok(episodes)) => episodes,
        _ => &[],
    }
}

/// Moves the list to the episode that's playing, once it's here.
pub fn place_episodes(ui: &mut Ui, tx: &mut Tx) {
    let Some(panel) = &mut ui.browse.panel else {
        return;
    };
    let (false, Some(Ok(all))) = (panel.placed, &panel.episodes) else {
        return;
    };
    panel.placed = true;
    let mut shown = in_season(all, panel.season);
    let at = shown.position(|i| Some(&all[i].id) == panel.current.as_ref());
    if let Some(at) = at.filter(|at| *at > 0) {
        tx.scroll_to_instant(LIST, 0.0, at as f32 * EPISODE);
    }
    tx.scroll_into_view_in("panel-seasons", format!("season-pill-{}", panel.season));
}

fn episode_row(ui: &Ui, panel: &Panel, episode: &Episode, width: f32) -> El {
    let number = episode.episode;
    let playing = Some(&episode.id) == panel.current.as_ref();
    let blank = || {
        el().w_full().h_full().center().child(
            text(number.to_string())
                .font(digits(18.0, 400.0))
                .color(ink::faint()),
        )
    };
    let name = episode
        .name
        .clone()
        .unwrap_or_else(|| format!("Episode {number}"));
    let watch = Watch {
        kind: panel.kind.clone(),
        id: episode.id.clone(),
        title: episode_title(&panel.show.name, episode),
        show: Some(panel.show.clone()),
    };
    let play = if playing {
        tag("Playing")
    } else {
        pill("Play", false, move |ui: &mut Ui| {
            ui.change_to(watch.clone());
        })
        .h(30.0)
        .px(12.0)
        .label(format!("Play episode {number}, {name}"))
    };
    row()
        .key(format!("panel-{}", episode.id))
        .size(width, EPISODE)
        .gap(12.0)
        .items_start()
        .child(
            el().size(120.0, 67.5)
                .radius(10.0)
                .clip_rounded(10.0)
                .fill(ink::raised())
                .child(picture(
                    &ui.browse,
                    episode.thumbnail.as_deref(),
                    Size::Thumbnail,
                    blank,
                )),
        )
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .child(
                    text(format!("{number}. {name}"))
                        .font(digits(14.0, if playing { 600.0 } else { 500.0 }))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .wrap()
                        .max_lines(2),
                )
                .children(episode.released.map(|day| {
                    text(day.name())
                        .font(digits(12.0, 400.0))
                        .color(ink::faint())
                }))
                .children(episode.overview.clone().map(|story| {
                    text(story)
                        .font(style(12.0, 400.0))
                        .color(ink::muted())
                        .dir_by_paragraph()
                        .wrap()
                        .max_lines(2)
                })),
        )
        .child(play)
}

// ---- the download ----

/// This PC's copy of the movie: how far along it is, pause or carry on, and its speed.
pub fn download_card(ui: &Ui) -> Option<El> {
    let download = ui.s.download.as_ref()?;
    let done = download.part >= 1.0;
    let percent = (download.part * 100.0).floor();
    let paused = download.paused;
    let state = if done {
        "Downloaded".to_string()
    } else if paused {
        format!("Paused at {percent:.0}%")
    } else {
        format!("{percent:.0}% · {}", speed(download.bytes_per_sec))
    };
    let wide = 300.0;
    let line = |w: f32, fill: Color| el().absolute(0.0, 0.0).size(w, 4.0).radius(2.0).fill(fill);
    let mut card = col()
        .key("download-card")
        .pin(None, None, Some(22.0), Some(72.0))
        .w(wide + 36.0)
        .padding(18.0)
        .gap(12.0)
        .radius(16.0)
        .fill(Color::srgb(0x111111))
        .on_background_press(|_: &mut Ui| ())
        .child(
            row()
                .center_y()
                .child(heading("Your download").grow(1.0))
                .child(
                    text(state)
                        .key("download-state")
                        .font(digits(13.0, 400.0))
                        .color(ink::muted()),
                ),
        )
        .child(
            el().size(wide, 4.0)
                .role("progressbar")
                .label("Downloaded")
                .range_value(download.part, 0.0, 1.0)
                .child(line(wide, Color::srgb(0xffffff).alpha(0.2)))
                .child(line(
                    wide * download.part.clamp(0.0, 1.0) as f32,
                    ink::text(),
                )),
        );
    if done {
        return Some(card);
    }
    let label = if paused { "Resume" } else { "Pause" };
    card = card.child(row().child(pill(label, paused, move |ui: &mut Ui| {
        ui.send(Command::PauseDownload(!paused));
    })));
    if paused {
        card = card.child(
            words(
                "The movie carries on with what's already here.",
                ink::muted(),
            )
            .font(style(13.0, 400.0)),
        );
    }
    Some(
        card.child(
            text("Speed limit")
                .font(style(13.0, 500.0))
                .color(ink::muted()),
        )
        .child(limits(ui)),
    )
}

/// Bytes per second as megabits, the unit people know from speed tests.
pub fn speed(bytes_per_sec: u64) -> String {
    format!("{:.1} Mbps", bytes_per_sec as f64 * 8.0 / 1e6)
}

// ---- the host's tools ----

pub fn host_sheet(ui: &Ui, width: f32, height: f32) -> El {
    let waits = ui.s.room.as_ref().is_some_and(|room| room.wait_for_slow);
    let line = |name: &str, what: &str, button: El| {
        row()
            .key(format!("tool-{name}"))
            .gap(20.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .shrink()
                    .min_w(0.0)
                    .gap(2.0)
                    .child(heading(name))
                    .child(words(what, ink::muted())),
            )
            .child(button)
    };
    let body = vec![
        line(
            "Wait for slow connections",
            "Pause everyone while someone is still loading.",
            switch("Wait for slow connections", waits, move |ui: &mut Ui| {
                ui.send(Command::WaitForSlow(!waits));
            }),
        ),
        line(
            "End the party",
            "Everyone leaves the room, and each person decides whether to keep their copy.",
            pill("End party", false, |ui: &mut Ui| ui.ask(Question::EndParty)),
        ),
    ];
    let close = |ui: &mut Ui| ui.host_tools = false;
    sheet("host-tools", "Host tools", (width, height), close, body)
}

// ---- after a party ----

/// What to say when a party is over for this person.
fn farewell(reason: &str) -> (&'static str, &'static str) {
    match reason {
        "ended" => (
            "That's a wrap",
            "The party is over. Thanks for watching from the back row.",
        ),
        "kicked" => (
            "You've left the party",
            "The host removed you from this room.",
        ),
        "full" => (
            "Every seat is taken",
            "This room is full. Ask the host to make space, then open the link again.",
        ),
        "badInvite" => (
            "This ticket doesn't work",
            "The invite link isn't valid, or the party has already ended. Ask the host for a fresh \
             link.",
        ),
        "replaced" => (
            "You're watching in another window",
            "This room is open in another window, so this one stepped aside.",
        ),
        "gone" => (
            "This party has closed",
            "The host ended it, or nobody was in it for a week.",
        ),
        _ => ("The party has closed", "The room closed the connection."),
    }
}

pub fn closed_sheet(ui: &Ui, closed: &Closed, width: f32, height: f32) -> El {
    let (title, what) = farewell(&closed.reason);
    let mut body = vec![words(what, ink::muted())];
    if closed.reason == "ended" && (closed.source.is_some() || closed.messages > 0) {
        let fact = |name: &str, value: String| {
            row()
                .key(format!("fact-{name}"))
                .gap(16.0)
                .child(words(name, ink::faint()).w(150.0))
                .child(words(value, ink::text()).grow(1.0).min_w(0.0).shrink())
        };
        let count = |n: usize, one: &str, many: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {many}"),
        };
        let movie = closed.source.as_ref();
        body.push(
            col()
                .key("recap")
                .gap(6.0)
                .children(movie.map(|movie| {
                    let name = known_name(ui, Some(movie)).unwrap_or_default();
                    fact("Tonight's screening", name)
                }))
                .child(fact("In the row", count(closed.people, "person", "people")))
                .child(fact("Chat", count(closed.messages, "message", "messages"))),
        );
    }
    if let Some(crate::protocol::Source::Torrent { info_hash, .. }) = &closed.source
        && let Some(download) = ui.library.download(info_hash)
    {
        if download.state == State::Pending {
            let (keep, delete) = (info_hash.clone(), info_hash.clone());
            body.push(crate::browse_view::line_across());
            body.push(heading("Keep your copy?"));
            let rest = format!(
                " ({}) is on this PC. If you don't choose, it's deleted in 7 days.",
                download.how_much()
            );
            body.push(
                name_first(&download.name, &rest)
                    .font(style(14.0, 400.0))
                    .color(ink::muted())
                    .wrap(),
            );
            body.push(
                row()
                    .gap(8.0)
                    .child(pill("Keep it", true, move |ui: &mut Ui| {
                        ui.keep_download(&keep);
                    }))
                    .child(pill("Delete now", false, move |ui: &mut Ui| {
                        ui.delete_download(&delete);
                    })),
            );
        } else if download.state == State::Kept {
            body.push(words(
                "Your copy is kept. You'll find it under Downloads and settings.",
                ink::muted(),
            ));
        }
    }
    let close = |ui: &mut Ui| ui.send(Command::ForgetClosed);
    body.push(row().child(pill("Back to browsing", false, close)));
    sheet("closed-sheet", title, (width, height), close, body)
}

/// Asks before something that can't be taken back.
pub fn question_card(ui: &Ui, question: &Question) -> El {
    let host = ui.s.room.as_ref().is_some_and(|room| room.is_host);
    let (title, what, yes) = match question {
        Question::Leave if host => (
            "Leave the party?".to_string(),
            "The party stays open for a week after everyone goes, and you can come back to it from \
             Join party. To close it for everyone, end it in Host tools."
                .to_string(),
            "Leave",
        ),
        Question::Leave => (
            "Leave the party?".into(),
            "Everyone else keeps watching. You can rejoin from Join party while the party is open."
                .into(),
            "Leave",
        ),
        Question::EndParty => (
            "End the party for everyone?".into(),
            "Nobody can come back to this room. You can start the movie again in a new one.".into(),
            "End party",
        ),
        Question::Remove { name, .. } => (
            format!("Remove {name} from the party?"),
            "They leave the room now.".into(),
            "Remove",
        ),
        Question::ForgetParty(_) => (
            "Remove this party from this PC?".into(),
            "Its saved chat goes with it.".into(),
            "Remove",
        ),
        Question::DeleteDownload { name, .. } => (
            "Delete this movie from this PC?".into(),
            name.clone(),
            "Delete",
        ),
    };
    col()
        .key("question")
        .w(400.0)
        .padding(24.0)
        .gap(16.0)
        .radius(20.0)
        .fill(Color::srgb(0x1a1a1a))
        .child(
            text(title)
                .font(style(20.0, 600.0))
                .color(ink::text())
                .role("heading")
                .dir_by_paragraph()
                .wrap(),
        )
        .child(words(what, ink::muted()))
        .child(
            row()
                .gap(8.0)
                .child(pill(yes, true, |ui: &mut Ui| ui.answer_yes()))
                .child(pill(
                    if *question == Question::Leave {
                        "Stay"
                    } else {
                        "Cancel"
                    },
                    false,
                    |ui: &mut Ui| ui.question = None,
                )),
        )
        .modal(true, |ui: &mut Ui| ui.question = None)
}

/// A movie that now waits for an answer, after leaving its party.
pub fn ended_card(ui: &Ui, width: f32) -> Option<El> {
    let (_, ended) = ui.s.ended.as_ref()?;
    let download = ui.library.download(&ended.info_hash)?;
    if download.state != State::Pending {
        return None;
    }
    let keep = ended.info_hash.clone();
    let rest = format!(
        " ({}) stays on this PC for 7 days, unless you keep it.",
        download.how_much()
    );
    Some(
        el().key("ended")
            .pin(Some(0.0), None, Some(0.0), Some(28.0))
            .px(22.0)
            .center()
            .child(
                row()
                    .key("ended-line")
                    .gap(14.0)
                    .center_y()
                    .max_w((width - 44.0).min(620.0))
                    .pl(20.0)
                    .pr(8.0)
                    .py(8.0)
                    .radius(26.0)
                    .fill(ink::raised())
                    .child(
                        name_first(&download.name, &rest)
                            .font(style(14.0, 400.0))
                            .color(ink::text())
                            .wrap()
                            .grow(1.0)
                            .shrink()
                            .min_w(0.0),
                    )
                    .child(pill("Keep it", true, move |ui: &mut Ui| {
                        ui.keep_download(&keep);
                    })),
            ),
    )
}
