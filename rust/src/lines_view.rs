//! The list of what's said around now, over the subtitle menu: pressing a line as it's heard moves
//! the subtitles there.

use crate::browse_view::{PAD, words};
use crate::captions_view::{how_timed, timing};
use crate::engine::{Command, Line, Showing};
use crate::subtitle_menu::{has_lines, line_now};
use crate::sync::format_time;
use crate::ui::Ui;
use crate::widgets::*;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, row, text};

const WIDE: f32 = 400.0;
const AROUND: f32 = 14.0;
const INSIDE: f32 = WIDE - 2.0 * AROUND;
/// Every line has room for two, so the list can go to the one that's said now.
const LINE: f32 = 54.0;
/// Everything here but the list.
const FIXED: f32 = 236.0;
const LIST: &str = "lines-list";
const HOW: &str = "Press a line as you hear it, and the subtitles move there. For more time, pause \
                   the movie at a line and find it here.";

/// Where the open list is.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lines {
    /// How far down it's scrolled, and how much of it shows.
    top: f32,
    tall: f32,
    /// The line that was said when it was last looked at, and how many there were.
    now: Option<(usize, usize)>,
}

impl Lines {
    fn shows(&self, line: usize) -> bool {
        let from = line as f32 * LINE;
        from >= self.top - 1.0 && from + LINE <= self.top + self.tall + 1.0
    }

    /// Where to scroll once this line is said, if anywhere. The list only moves when the line it
    /// followed runs out of it, so that it holds still under the mouse.
    fn follow(&mut self, now: usize, count: usize) -> Option<f32> {
        let before = self.now.replace((now, count));
        let to = (now as f32 - 1.0).max(0.0) * LINE;
        match before {
            Some((line, all)) if all == count => {
                (line != now && self.shows(line) && !self.shows(now)).then_some(to)
            }
            _ => Some(to),
        }
    }
}

/// Keeps the list where the movie is.
pub fn follow_lines(ui: &mut Ui, tx: &mut Tx) {
    let (now, count) = (line_now(&ui.s), ui.s.subtitles.lines.len());
    let Some(lines) = &mut ui.lines else { return };
    if count == 0 {
        lines.now = None;
        return;
    }
    let is_new = lines.now.is_none_or(|(_, all)| all != count);
    if let Some(to) = lines.follow(now.unwrap_or(0), count) {
        if is_new {
            lines.top = to;
            tx.scroll_to_instant(LIST, 0.0, to);
        } else {
            tx.scroll_to(LIST, 0.0, to);
        }
    }
}

pub fn lines_menu(ui: &Ui, lines: &Lines, height: f32) -> El {
    let count = ui.s.subtitles.lines.len();
    let now = line_now(&ui.s);
    let is_away = count > 0 && lines.tall > 0.0 && !lines.shows(now.unwrap_or(0));
    let head = row()
        .center_y()
        .gap(6.0)
        .child(icon_button(
            icon::LEFT,
            "Back to subtitles",
            false,
            |ui: &mut Ui| ui.list_lines(false),
        ))
        .child(row().grow(1.0).child(loud("Press the line you hear", 22.0)))
        .children(is_away.then(|| {
            quiet("Now", |ui: &mut Ui, tx: &mut Tx| {
                let now = line_now(&ui.s).unwrap_or(0) as f32;
                tx.scroll_to(LIST, 0.0, (now - 1.0).max(0.0) * LINE);
            })
        }))
        .child(icon_button(
            icon::CLOSE,
            "Close the lines",
            false,
            |ui: &mut Ui| ui.toggle_tracks(),
        ));
    let tall = (height - 82.0 - 16.0 - FIXED).clamp(2.0 * LINE, 8.0 * LINE);
    let list = if count == 0 {
        // The subtitles are on their way, or others were chosen that have no list.
        let line = if has_lines(&ui.s) || ui.s.subtitles.showing == Showing::Loading {
            "Loading…"
        } else {
            "These subtitles can't be moved like this."
        };
        col().h(tall).child(note(line))
    } else {
        col()
            .key(LIST)
            .w(INSIDE)
            .h(tall)
            .radius(ROUND)
            .fill(ink::waiting())
            .scroll(ScrollSpec::default())
            .on_scroll_offset_state(|ui: &mut Ui, at, tx| {
                let now = line_now(&ui.s).unwrap_or(0);
                if let Some(lines) = &mut ui.lines {
                    let shown = lines.shows(now);
                    (lines.top, lines.tall) = (at.offset[1], at.viewport[1]);
                    if lines.shows(now) == shown {
                        tx.live_only();
                    }
                }
            })
            .child(
                col()
                    .key("lines")
                    .growth(GrowthSpec::default())
                    .virtual_rows(
                        count,
                        LINE,
                        |ui: &Ui, i| match ui.s.subtitles.lines.get(i) {
                            Some(line) => format!("say-{}", line.own).into(),
                            None => i.to_string().into(),
                        },
                        |ui: &Ui, i| match ui.s.subtitles.lines.get(i) {
                            Some(line) => line_to_press(ui, line, line_now(&ui.s) == Some(i)),
                            None => el().h(LINE),
                        },
                    ),
            )
    };
    col()
        .key("lines-menu")
        .pin(None, None, Some(PAD), Some(82.0))
        .w(WIDE)
        .max_h(height - 82.0 - 12.0)
        .padding(AROUND)
        .gap(10.0)
        .radius(12.0)
        .fill(ink::page())
        .label("Press the line you hear")
        .on_background_press(|_: &mut Ui| ())
        .child(head)
        .child(note(HOW))
        .child(list)
        .child(
            col()
                .key("lines-timing")
                .px(14.0)
                .py(8.0)
                .gap(2.0)
                .radius(ROUND)
                .fill(ink::waiting())
                .child(timing(ui))
                .children(how_timed(ui)),
        )
        .transition(rises(24.0))
}

fn note(line: &str) -> El {
    words(line.to_string(), ink::muted()).font(style(13.0, 400.0))
}

/// Without the marks that say from which side it's laid out.
fn plain_words(line: &str) -> String {
    line.replace(['\u{202a}', '\u{202b}', '\u{202c}'], "")
        .replace('\n', " ")
}

fn line_to_press(ui: &Ui, line: &Line, is_now: bool) -> El {
    let own = line.own;
    let at = line.at + ui.s.subtitles.movie.offset_sec;
    let (strong, soft) = if is_now {
        (ink::page(), ink::deep())
    } else {
        (ink::text(), ink::faint())
    };
    row()
        .key(format!("press-{own}"))
        .role("button")
        .label(plain_words(&line.text))
        .size(INSIDE, LINE)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(ROUND)
        .fill(if is_now { ink::pink() } else { ink::clear() })
        .hover_fill(if is_now { ink::pink() } else { ink::raised() })
        .child(
            row()
                .w(56.0)
                .child(clock(&format_time(at), 12.0, 400.0, soft)),
        )
        .child(
            text(line.text.clone())
                .font(style(14.0, if is_now { 700.0 } else { 500.0 }))
                .color(strong)
                .dir_by_paragraph()
                .wrap()
                .max_lines(2)
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .on_press(move |ui: &mut Ui| ui.send(Command::HearLine(own)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holds_still_until_the_line_leaves_it() {
        let mut lines = Lines::default();
        // It opens at the line that's said now, with the one before it in sight.
        assert_eq!(lines.follow(10, 100), Some(9.0 * LINE));
        (lines.top, lines.tall) = (9.0 * LINE, 5.0 * LINE);
        for now in 11..14 {
            assert_eq!(lines.follow(now, 100), None);
        }
        assert_eq!(lines.follow(14, 100), Some(13.0 * LINE));
        lines.top = 13.0 * LINE;
        // The person is looking somewhere else.
        lines.top = 60.0 * LINE;
        assert_eq!(lines.follow(15, 100), None);
        // Other subtitles.
        assert_eq!(lines.follow(0, 80), Some(0.0));
    }

    #[test]
    fn says_a_line_without_its_marks() {
        assert_eq!(plain_words("\u{202b}نعم\u{202c}\nYes"), "نعم Yes");
    }
}
