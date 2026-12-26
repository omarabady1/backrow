//! The download button of a movie or episode with its progress, and the page of what's downloaded.

use crate::browse_view::{PAD, PICTURE_ROUND, heading, line_across, picture, whole_page, words};
use crate::downloads::{Doing, Shown, find, from_parties};
use crate::library::{Download, State, size};
use crate::pictures::Size;
use crate::playing::Watch;
use crate::seats::seat;
use crate::settings_view::{columns, days_left, setting};
use crate::ui::{Front, Question, Ui};
use crate::widgets::*;
use rune::{Color, El, FileDialogOptions, Tx, col, el, row, text};

const COVER: f32 = 92.0;

/// How far a download is. It's darker while nothing arrives.
fn progress(shown: &Shown, wide: f32, tall: f32) -> El {
    let part = shown.item.part();
    let moves = matches!(shown.doing, Doing::Arriving { .. } | Doing::Done);
    let fill = if moves {
        ink::accent()
    } else {
        ink::accent().alpha(0.5)
    };
    let line = |w: f32, color: Color| {
        let line = el().absolute(0.0, 0.0).size(w, tall);
        line.radius(tall / 2.0).fill(color)
    };
    el().key("progress")
        .size(wide, tall)
        .role("progressbar")
        .label("Downloaded")
        .range_value(part, 0.0, 1.0)
        .child(line(wide, ink::raised_hover()))
        .child(line(wide * part as f32, fill))
}

/// "43% · 1.8 of 4.1 GB"
fn how_far(shown: &Shown) -> String {
    let percent = (shown.item.part() * 100.0).floor();
    match shown.amount() {
        amount if amount.is_empty() => format!("{percent:.0}%"),
        amount => format!("{percent:.0}% · {amount}"),
    }
}

/// Asks before it throws away what's here.
fn cancel(ui: &mut Ui, key: &str) {
    let all = ui.s.downloads.clone();
    let Some(shown) = all.iter().find(|shown| shown.item.key() == key) else {
        return;
    };
    if shown.item.here == 0 && !shown.item.done {
        return ui.delete_one(key);
    }
    ui.ask(Question::DeleteOne {
        key: key.into(),
        name: shown.item.watch.title.clone(),
        done: shown.item.done,
    });
}

/// Pause or resume, or try again, and cancel.
fn controls(shown: &Shown) -> Vec<El> {
    let key = shown.item.key();
    let stops = key.clone();
    let on = matches!(shown.doing, Doing::Paused | Doing::Stopped(_));
    let label = match shown.doing {
        Doing::Paused => "Resume",
        Doing::Stopped(_) => "Try again",
        _ => "Pause",
    };
    vec![
        pill(label, false, move |ui: &mut Ui| ui.pause_one(&key, !on)).key("pause-download"),
        pill("Cancel", false, move |ui: &mut Ui| cancel(ui, &stops)).key("cancel-download"),
    ]
}

/// The words of what it's doing. A problem stands out.
fn what_it_does(shown: &Shown) -> El {
    let color = match shown.doing {
        Doing::Stopped(_) | Doing::Gone => ink::warning(),
        _ => ink::muted(),
    };
    text(shown.line())
        .key("doing")
        .font(style(14.0, 400.0))
        .color(color)
        .wrap()
}

fn downloaded_mark() -> El {
    row()
        .key("downloaded")
        .gap(7.0)
        .center_y()
        .child(draw(icon::CHECK, 18.0, false, ink::pink()))
        .child(
            text("Downloaded")
                .font(style(14.5, 700.0))
                .color(ink::pink()),
        )
}

/// What's beside a title's Play button: the button that downloads it, or the mark that it's here.
pub fn title_button(ui: &Ui, watch: Watch, number: Option<(u32, u32)>) -> Option<El> {
    match find(&ui.s.downloads, &watch).map(|shown| &shown.doing) {
        Some(Doing::Done) => Some(
            outlined(downloaded_mark().h(48.0).px(18.0).radius(ROUND))
                .label("Downloaded. Show downloads")
                .on_press(|ui: &mut Ui| ui.open_downloads()),
        ),
        None | Some(Doing::Gone) => {
            let label = match number {
                Some((season, episode)) => format!("Download S{season} E{episode}"),
                None => "Download".into(),
            };
            let words = text(label.clone()).font(style(14.5, 700.0));
            Some(
                outlined(row())
                    .key("download-title")
                    .h(48.0)
                    .pl(17.0)
                    .pr(22.0)
                    .gap(9.0)
                    .center()
                    .radius(ROUND)
                    .fill(ink::raised())
                    .label(label)
                    .child(draw(icon::DOWNLOAD, 19.0, false, ink::text()))
                    .child(words.color(ink::text()))
                    .on_press(move |ui: &mut Ui| ui.choose_download(watch.clone())),
            )
        }
        Some(_) => None,
    }
}

/// A title's download that isn't whole yet, under its buttons.
pub fn title_progress(ui: &Ui, watch: &Watch, wide: f32) -> Option<El> {
    let shown = find(&ui.s.downloads, watch)?;
    if matches!(shown.doing, Doing::Done | Doing::Gone) {
        return None;
    }
    let wide = wide.min(520.0);
    let inside = wide - 40.0;
    Some(
        col()
            .key("title-download")
            .w(wide)
            .px(20.0)
            .py(16.0)
            .gap(10.0)
            .radius(ROUND)
            .fill(ink::waiting())
            .child(
                row()
                    .gap(12.0)
                    .center_y()
                    .child(
                        text(how_far(shown))
                            .key("how-far")
                            .font(style(15.0, 700.0))
                            .color(ink::text())
                            .grow(1.0),
                    )
                    .child(what_it_does(shown)),
            )
            .child(progress(shown, inside, 6.0))
            .child(row().pt(4.0).gap(8.0).children(controls(shown))),
    )
}

/// The same for an episode, in its row.
pub fn episode_button(ui: &Ui, watch: Watch, number: u32) -> El {
    let shown = find(&ui.s.downloads, &watch);
    let row = row().key("episode-download").gap(8.0).center_y();
    let Some(shown) = shown.filter(|shown| shown.doing != Doing::Gone) else {
        return row.child(
            icon_button(icon::DOWNLOAD, "Download", false, move |ui: &mut Ui| {
                ui.choose_download(watch.clone())
            })
            .label(format!("Download episode {number}")),
        );
    };
    if shown.is_here() {
        return row.child(downloaded_mark());
    }
    let key = shown.item.key();
    let stops = key.clone();
    let waits = matches!(shown.doing, Doing::Paused | Doing::Stopped(_));
    let (path, label) = if waits {
        (icon::PLAY_ON, "Resume the download")
    } else {
        (icon::PAUSE, "Pause the download")
    };
    let percent = format!("{:.0}%", (shown.item.part() * 100.0).floor());
    let how = match shown.doing {
        Doing::Paused => format!("{percent}, paused"),
        Doing::Stopped(_) => "Stopped".into(),
        _ => percent,
    };
    row.child(
        col()
            .key("how-far")
            .w(96.0)
            .gap(6.0)
            .label(shown.line())
            .child(text(how).font(style(13.0, 600.0)).color(ink::text()))
            .child(progress(shown, 96.0, 4.0)),
    )
    .child(icon_button(path, label, false, move |ui: &mut Ui| {
        ui.pause_one(&key, !waits)
    }))
    .child(icon_button(
        icon::CLOSE,
        "Cancel the download",
        false,
        move |ui: &mut Ui| cancel(ui, &stops),
    ))
}

// ---- the page ----

pub fn downloads_page(ui: &Ui, width: f32, height: f32) -> El {
    let whole = (width - 2.0 * PAD).min(1080.0);
    let content = col()
        .w(whole)
        .gap(18.0)
        .child(loud("Downloads", 56.0).pr(60.0))
        .child(downloads(ui, whole));
    whole_page(
        "downloads-page",
        "Downloads",
        (width, height),
        ui.is_front(Front::Downloads),
        |ui: &mut Ui| ui.downloads_open = false,
        content,
    )
}

fn downloads(ui: &Ui, whole: f32) -> El {
    let asked = &ui.s.downloads;
    let from_parties = from_parties(ui.library.downloads(), asked);
    let left = |wide| {
        col()
            .key("downloads-left")
            .child(on_this_pc(ui, &from_parties, wide))
            .child(always_keep(ui))
    };
    let right = |wide| {
        let list = col()
            .key("downloads")
            .children(ui.settings_problem.as_ref().map(|problem| {
                block("problem-block")
                    .py(16.0)
                    .child(words(problem.clone(), ink::warning()).key("problem"))
            }));
        if asked.is_empty() && from_parties.is_empty() {
            return list.child(nothing_here());
        }
        let parties = (!from_parties.is_empty()).then(|| {
            col()
                .key("from-parties")
                .gap(8.0)
                .children((!asked.is_empty()).then(|| el().py(10.0).child(line_across())))
                .child(el().pb(4.0).child(heading("From your parties")))
                .children(from_parties.iter().map(|d| download_block(d, wide)))
        });
        list.children(asked.iter().map(|shown| asked_block(ui, shown, wide)))
            .children(parties)
    };
    columns(whole, 0.38, left, right)
}

fn nothing_here() -> El {
    block("no-downloads")
        .items_center()
        .pt(34.0)
        .pb(0.0)
        .child(
            words(
                "Nothing downloaded yet. Press Download on a movie's page to have it here.",
                ink::muted(),
            )
            .font(style(15.0, 400.0)),
        )
        .child(
            row()
                .pt(10.0)
                .gap(14.0)
                .children((0..3).map(|i| seat(None, i == 1, 84.0))),
        )
}

/// How much room the movies take, in red, and where they are.
fn on_this_pc(ui: &Ui, from_parties: &[Download], wide: f32) -> El {
    let (asked, parties) = (ui.s.downloads.iter(), from_parties.iter());
    let bytes = asked.map(|shown| shown.item.here).sum::<u64>()
        + parties.map(|download| download.size_bytes).sum::<u64>();
    let total = size(bytes);
    let count = match ui.s.downloads.len() + from_parties.len() {
        0 => "Nothing on this PC yet".into(),
        1 => "1 download on this PC".into(),
        n => format!("{n} downloads on this PC"),
    };
    let change = button("Change folder", Paint::Pink, |_: &mut Ui, tx: &mut Tx| {
        let options = FileDialogOptions {
            title: "Choose the movies folder".into(),
            ..FileDialogOptions::default()
        };
        tx.open_folder(options, |ui: &mut Ui, picked, _| match picked {
            Ok(Some(folder)) => ui.settings_problem = ui.library.set_folder(folder).err(),
            Ok(None) => {}
            Err(_) => ui.settings_problem = Some("The folder picker didn't open".into()),
        });
    });
    block("on-this-pc")
        .fill(ink::accent())
        .child(
            col()
                .child(
                    loud(&total, loud_size(&total, wide - 48.0, 1.0, 76.0))
                        .key("total")
                        .role("text"),
                )
                .child(
                    text(count)
                        .key("count")
                        .font(style(16.0, 700.0))
                        .color(ink::text()),
                ),
        )
        .child(
            col()
                .gap(3.0)
                .child(
                    text("New movies go in")
                        .font(style(13.5, 600.0))
                        .color(ink::muted()),
                )
                .child(
                    text(ui.library.folder().display().to_string())
                        .key("folder")
                        .font(style(14.5, 600.0))
                        .color(ink::text())
                        .wrap()
                        .wrap_anywhere(),
                ),
        )
        .child(row().pt(4.0).child(change))
}

fn always_keep(ui: &Ui) -> El {
    let on = ui.library.settings().always_keep;
    block("always-keep").child(setting(
        "Always keep",
        "When a party ends you choose to keep or delete your copy. Without an answer it's deleted \
         after 7 days. Turn this on to keep every movie without being asked. What you download \
         yourself always stays.",
        Some(switch("Always keep", on, move |ui: &mut Ui| {
            ui.change_settings(|settings| settings.always_keep = !on);
        })),
    ))
}

/// Opens the folder a movie is in.
fn show_in_folder(dir: std::path::PathBuf) -> El {
    pill("Show in folder", false, move |ui: &mut Ui, tx: &mut Tx| {
        let shown = dir.exists() && tx.open_path(&dir).is_ok();
        ui.settings_problem = (!shown).then(|| format!("{} isn't there any more.", dir.display()));
    })
}

/// A movie or episode the person asked to download.
fn asked_block(ui: &Ui, shown: &Shown, wide: f32) -> El {
    let item = &shown.item;
    let key = item.key();
    let inside = wide - 20.0 - COVER - 18.0 - 20.0;
    let cover = el()
        .key("cover")
        .size(COVER, COVER * 1.5)
        .radius(PICTURE_ROUND)
        .clip_rounded(PICTURE_ROUND)
        .fill(ink::raised())
        .child(picture(
            &ui.browse,
            item.poster.as_deref(),
            Size::Poster,
            el,
        ));
    let state = if shown.is_here() {
        row()
            .key("state")
            .gap(10.0)
            .center_y()
            .child(downloaded_mark())
            .child(
                text(shown.amount())
                    .font(style(14.0, 400.0))
                    .color(ink::muted()),
            )
    } else {
        what_it_does(shown)
    };
    let mut buttons = row().key("buttons").gap(8.0).flex_wrap();
    if shown.can_play() {
        let watch = item.watch.clone();
        let is_opening = ui.is_opening(&key);
        let label = if is_opening { "Opening…" } else { "Play" };
        buttons = buttons.child(
            pill(label, true, move |ui: &mut Ui| {
                ui.play_download(&watch);
            })
            .key("play-download")
            .label(format!("Play {}", item.watch.title)),
        );
    } else {
        let watch = item.watch.clone();
        buttons = buttons.child(pill("Another source", false, move |ui: &mut Ui| {
            ui.choose_download(watch.clone());
        }));
    }
    if item.done {
        let folder = item.path.as_ref().and_then(|path| path.parent());
        let gone = key.clone();
        buttons = buttons
            .children(folder.map(|folder| show_in_folder(folder.into())))
            .child(pill("Delete", false, move |ui: &mut Ui| cancel(ui, &gone)));
    } else {
        buttons = buttons.children(controls(shown));
    }
    let far = (!item.done).then(|| {
        col()
            .key("far")
            .gap(7.0)
            .child(
                text(how_far(shown))
                    .key("how-far")
                    .font(style(14.0, 700.0))
                    .color(ink::text()),
            )
            .child(progress(shown, inside, 5.0))
    });
    row()
        .key(format!("asked-{key}"))
        .w(wide)
        .px(20.0)
        .py(18.0)
        .gap(18.0)
        .items_start()
        .radius(ROUND)
        .fill(ink::waiting())
        .child(cover)
        .child(
            col()
                .w(inside)
                .gap(9.0)
                .items_start()
                .child(
                    text(item.watch.title.clone())
                        .key("name")
                        .font(style(17.0, 700.0).lh(23.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .wrap(),
                )
                .child(state)
                .children(far)
                .child(buttons.pt(3.0)),
        )
}

/// A movie that a party downloaded. One that waits for an answer is pink.
fn download_block(download: &Download, wide: f32) -> El {
    let asks = download.state == State::Pending;
    let state = match (download.state, download.delete_at) {
        (State::Active, _) => "In use by a party".to_string(),
        (State::Pending, Some(at)) => format!("Deleted {} unless you keep it", days_left(at)),
        (State::Pending, None) => "Keep or delete?".into(),
        (State::Kept, _) => "Kept".into(),
    };
    let (fill, strong, soft) = if asks {
        (ink::pink(), ink::page(), ink::deep())
    } else {
        (ink::waiting(), ink::text(), ink::muted())
    };
    let (keep, dir) = (download.info_hash.clone(), download.dir.clone());
    let gone = (download.info_hash.clone(), download.name.clone());
    let mut buttons = row().key("buttons").gap(8.0).flex_wrap();
    if asks {
        buttons = buttons.child(pill("Keep it", true, move |ui: &mut Ui| {
            ui.keep_download(&keep);
        }));
    }
    if download.state != State::Active {
        buttons =
            buttons
                .child(show_in_folder(dir))
                .child(pill("Delete", false, move |ui: &mut Ui| {
                    let (info_hash, name) = gone.clone();
                    ui.ask(Question::DeleteDownload { info_hash, name });
                }));
    }
    let part = download.progress.filter(|part| *part < 1.0);
    col()
        .key(format!("download-{}", download.info_hash))
        .px(24.0)
        .py(20.0)
        .gap(12.0)
        .radius(ROUND)
        .fill(fill)
        .child(
            // An Arabic name stays on the side the rest is on.
            col()
                .gap(2.0)
                .items_start()
                .child(
                    text(download.name.clone())
                        .font(style(17.0, 700.0).lh(23.0))
                        .color(strong)
                        .dir_by_paragraph()
                        .wrap()
                        .wrap_anywhere(),
                )
                .child(
                    text(format!("{} · {state}", download.how_much()))
                        .key("state")
                        .font(style(14.0, 400.0))
                        .color(soft)
                        .wrap(),
                ),
        )
        .children(part.map(|part| {
            let line = |w: f32, color| el().absolute(0.0, 0.0).size(w, 4.0).radius(2.0).fill(color);
            let long = wide - 48.0;
            el().key("part")
                .size(long, 4.0)
                .a11y_hidden()
                .child(line(long, ink::raised_hover()))
                .child(line(long * part as f32, ink::accent()))
        }))
        .child(buttons)
}
