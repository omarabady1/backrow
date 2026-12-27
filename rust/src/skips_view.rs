//! What comes up over the movie's lower right corner: the button to skip its opening, recap or
//! credits, and the next episode, which starts by itself.

use crate::people_view::free_width;
use crate::player::{BAR_HEIGHT, side_pad};
use crate::skips::{Around, Kind, Offer};
use crate::ui::Ui;
use crate::widgets::*;
use rune::{El, Tx, col, row, text};
use std::time::Instant;

const CARD_WIDTH: f32 = 300.0;

/// Goes along with the movie, and on to the next episode when it's time. Whether something came up,
/// went or counted down.
pub fn follow(ui: &mut Ui, tx: &mut Tx) -> bool {
    let settings = ui.library.settings();
    let around = Around {
        skips: settings.skip_buttons,
        has_next: next(ui).is_some(),
        by_itself: settings.next_by_itself,
        busy: is_covered(ui) || ui.scrub.is_some() || ui.browse.panel.is_some() || ui.is_asking(),
    };
    let before = ui.skips.offer;
    if ui.skips.follow(&ui.s, around, Instant::now()) {
        ui.play_next();
    }
    if let Some(wait) = ui.skips.next_look() {
        tx.wake_after(wait);
    }
    let changed = ui.skips.offer != before;
    if changed {
        // Nobody pressed anything for this, and it still moves in.
        tx.animated();
    }
    changed
}

fn next(ui: &Ui) -> Option<&crate::playing::Watch> {
    ui.browse.beside.as_ref()?.after.as_ref()
}

/// A menu is open in the same corner.
fn is_covered(ui: &Ui) -> bool {
    ui.tracks_open || ui.download_open
}

impl Ui {
    /// To the end of the opening, recap or credits, for everyone. Whether there was one.
    pub fn skip_part(&mut self) -> bool {
        let to = match self.skips.offer {
            Some(Offer::Skip { .. }) => self.skips.end_of_part(&self.s),
            _ => None,
        };
        if let Some(to) = to {
            self.seek(to);
        }
        to.is_some()
    }

    fn play_next(&mut self) {
        self.skips.settle();
        if let Some(watch) = next(self).cloned() {
            self.play_beside(watch);
        }
    }
}

/// Over the controls, whether they show or not, so it stays put when the mouse goes to it.
pub fn corner(ui: &Ui, width: f32) -> Option<El> {
    if is_covered(ui) {
        return None;
    }
    let beside_panel = width - free_width(ui, width) + side_pad(width);
    let (what, right) = match ui.skips.offer? {
        Offer::Skip { kind, fresh } => {
            if !fresh && !ui.controls {
                return None;
            }
            // There's room for it under the chat, but not under the episodes.
            let under = ui.browse.panel.is_none();
            let right = if under { side_pad(width) } else { beside_panel };
            (skip_button(kind), right)
        }
        Offer::Next(seconds) => (next_card(&next(ui)?.title, seconds), beside_panel),
    };
    Some(
        row()
            .key("corner")
            .pin(None, None, Some(right), Some(BAR_HEIGHT + 4.0))
            .child(what),
    )
}

fn skip_button(kind: Kind) -> El {
    button(kind.button(), Paint::Pink, |ui: &mut Ui| {
        ui.skip_part();
    })
    .h(44.0)
    .px(20.0)
    .help("Skips it for everyone (S)")
    .transition(rises(16.0))
}

fn next_card(title: &str, seconds: Option<u32>) -> El {
    let line = match seconds {
        Some(seconds) => format!("Next episode in {seconds}"),
        None => "Next episode".into(),
    };
    col()
        .key("next-card")
        .w(CARD_WIDTH)
        .padding(18.0)
        .gap(4.0)
        .radius(12.0)
        .fill(ink::page())
        .transition(rises(24.0))
        // A near miss of a button isn't a press on the picture, which pauses for everyone.
        .on_background_press(|_: &mut Ui| ())
        .child(
            text(line)
                .key("next-in")
                .font(style(13.0, 500.0))
                .color(ink::muted()),
        )
        .child(
            text(title.to_string())
                .key("next-title")
                .font(style(17.0, 700.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        )
        .child(
            row()
                .pt(10.0)
                .gap(8.0)
                .child(pill("Play now", true, |ui: &mut Ui| ui.play_next()))
                .child(pill("Not now", false, |ui: &mut Ui| ui.skips.settle())),
        )
}
