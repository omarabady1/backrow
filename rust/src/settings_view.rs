//! Downloads and settings: the movies this PC downloaded and what happens to them, and how the
//! app behaves.

use crate::browse_view::{PAD, heading, icon_close, line_across, words};
use crate::library::{DOWNLOAD_LIMITS, Download, State};
use crate::protocol::MAX_NAME_LENGTH;
use crate::sync::now_ms;
use crate::ui::{Question, Ui};
use crate::widgets::*;
use rune::{El, FileDialogOptions, ScrollSpec, Tx, col, el, row, text};

pub fn settings_page(ui: &Ui, width: f32, height: f32) -> El {
    let wide = (width - 2.0 * PAD).min(680.0);
    let content = col()
        .key("settings-content")
        .w(wide)
        .pt(28.0)
        .pb(48.0)
        .gap(40.0)
        .child(downloads(ui))
        .child(line_across())
        .child(settings(ui));
    el().key("settings-page")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(rune::Color::srgb(0x000000))
        .label("Downloads and settings")
        .child(
            col()
                .key("page-settings")
                .size(width, height)
                .items_center()
                .scroll(ScrollSpec::default())
                .child(content),
        )
        .child(icon_close(|ui: &mut Ui| ui.close_settings()))
        .modal(false, |ui: &mut Ui| ui.close_settings())
}

fn big(title: &str) -> El {
    text(title.to_string())
        .font(style(24.0, 600.0))
        .color(ink::text())
        .role("heading")
}

fn downloads(ui: &Ui) -> El {
    let all = ui.library.downloads();
    let mut part = col().key("downloads").gap(20.0).child(big("Downloads")).child(words(
        "Movies from your parties. When a party ends you choose to keep or delete your copy. Without \
         an answer it's deleted after 7 days. An unfinished one carries on from where it was when \
         you play it again.",
        ink::muted(),
    ));
    if let Some(problem) = &ui.settings_problem {
        part = part.child(words(problem.clone(), ink::warning()).key("problem"));
    }
    if all.is_empty() {
        part = part.child(words("Nothing downloaded yet.", ink::faint()));
    }
    part.children(all.iter().map(download_row))
}

/// "in 5 days", for something this long away.
fn days_left(at: u64) -> String {
    let hours = (at as f64 - now_ms()).max(0.0) / 3_600_000.0;
    match (hours / 24.0).round() as u64 {
        0 => "today".into(),
        1 => "in a day".into(),
        n => format!("in {n} days"),
    }
}

fn download_row(download: &Download) -> El {
    let state = match (download.state, download.delete_at) {
        (State::Active, _) => "In use by a party".to_string(),
        (State::Pending, Some(at)) => {
            format!("Keep or delete? Otherwise it's deleted {}", days_left(at))
        }
        (State::Pending, None) => "Keep or delete?".into(),
        (State::Kept, _) => "Kept".into(),
    };
    let (keep, dir) = (download.info_hash.clone(), download.dir.clone());
    let gone = (download.info_hash.clone(), download.name.clone());
    let mut buttons = row().gap(8.0).flex_wrap();
    if download.state == State::Pending {
        buttons = buttons.child(pill("Keep it", true, move |ui: &mut Ui| {
            ui.keep_download(&keep);
        }));
    }
    if download.state != State::Active {
        buttons = buttons
            .child(pill(
                "Show in folder",
                false,
                move |ui: &mut Ui, tx: &mut Tx| {
                    let shown = dir.exists() && tx.open_path(&dir).is_ok();
                    ui.settings_problem =
                        (!shown).then(|| format!("{} isn't there any more.", dir.display()));
                },
            ))
            .child(pill("Delete", false, move |ui: &mut Ui| {
                let (info_hash, name) = gone.clone();
                ui.ask(Question::DeleteDownload { info_hash, name });
            }));
    }
    col()
        .key(format!("download-{}", download.info_hash))
        .gap(10.0)
        .child(
            col()
                .child(
                    text(download.name.clone())
                        .font(style(15.0, 500.0))
                        .color(ink::text())
                        .dir_by_paragraph()
                        .wrap(),
                )
                .child(
                    text(format!("{} · {state}", download.how_much()))
                        .font(digits(13.0, 400.0))
                        .color(ink::faint())
                        .wrap(),
                ),
        )
        .child(buttons)
}

/// A setting's name and what it does, with the thing that changes it beside or under them.
fn setting(name: &str, what: &str, beside: Option<El>) -> El {
    row()
        .key(format!("setting-{name}"))
        .gap(20.0)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .gap(2.0)
                .child(heading(name))
                .child(words(what, ink::muted())),
        )
        .children(beside)
}

/// "20 Mbps", as internet plans say it.
pub fn limit_name(kilobytes: u32) -> String {
    if kilobytes == 0 {
        return "No limit".into();
    }
    let megabits = (f64::from(kilobytes) * 8.0 / 100.0).round() / 10.0;
    format!("{megabits} Mbps")
}

/// The speeds to pick from, with the saved one even if it isn't a usual choice.
pub fn limits(ui: &Ui) -> El {
    let now = ui.library.settings().download_limit;
    let mut all = DOWNLOAD_LIMITS.to_vec();
    if !all.contains(&now) {
        all.push(now);
    }
    row()
        .key("limits")
        .flex_wrap()
        .gaps(6.0, 6.0)
        .children(all.into_iter().map(|limit| {
            pill(&limit_name(limit), limit == now, move |ui: &mut Ui| {
                ui.change_settings(|settings| settings.download_limit = limit);
            })
            .h(30.0)
            .px(12.0)
        }))
}

fn settings(ui: &Ui) -> El {
    let settings = ui.library.settings();
    let always_keep = settings.always_keep;
    let change = pill("Change", false, |_: &mut Ui, tx: &mut Tx| {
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
    col()
        .key("settings")
        .gap(26.0)
        .child(big("Settings"))
        .child(text_field(
            "Your name",
            field(&ui.name, "What friends call you", |ui| &mut ui.name)
                .key("your-name")
                .label("Your name")
                .max_len(MAX_NAME_LENGTH),
            None,
        ))
        .child(
            col()
                .gap(8.0)
                .child(setting(
                    "Movies folder",
                    "Each movie gets its own folder inside it. Changing it affects new downloads.",
                    Some(change),
                ))
                .child(
                    text(ui.library.folder().display().to_string())
                        .key("folder")
                        .font(style(13.0, 400.0))
                        .color(ink::faint())
                        .wrap(),
                ),
        )
        .child(
            col()
                .gap(10.0)
                .child(setting(
                    "Download speed",
                    "Leave room for the rest of your internet. You can also change it, or pause, \
                     while you watch.",
                    None,
                ))
                .child(limits(ui)),
        )
        .child(
            col()
                .gap(10.0)
                .child(setting(
                    "Subtitles",
                    "How they look on your screen. You can also change this while you watch.",
                    None,
                ))
                .child(crate::captions_view::look_fields(ui)),
        )
        .child(setting(
            "Always keep",
            "Keep every movie without asking when a party ends.",
            Some(switch("Always keep", always_keep, move |ui: &mut Ui| {
                ui.change_settings(|settings| settings.always_keep = !always_keep);
            })),
        ))
        .child(text_field(
            "Upload limit (KB/s)",
            field(&ui.upload, "50", |ui| &mut ui.upload)
                .key("upload-limit")
                .label("Upload limit in KB/s")
                .max_len(6)
                .on_submit(|ui: &mut Ui, _: &mut Tx| ui.take_upload_limit()),
            None,
        ))
        .child(
            words(
                "BackRow in Rust, a test version. It keeps its own settings and movies, apart from \
                 the BackRow you have.",
                ink::faint(),
            )
            .font(style(12.0, 400.0)),
        )
}
