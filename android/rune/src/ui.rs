//! What the screens know, and which one shows.

use crate::widgets::*;
use crate::{player, start};
use backrow_phone::{Command, Engine, Snapshot};
use rune::{Cx, El, Key, KeyEvent, TextEdit, Tx, Waker, el, text};
use std::time::{Duration, Instant};

/// The controls go this long after the last touch, while the movie plays.
const HIDE_AFTER: Duration = Duration::from_secs(4);

pub struct Ui {
    pub engine: Option<Engine>,
    pub s: Snapshot,
    pub broken: Option<String>,
    pub name: TextEdit,
    pub invite: TextEdit,
    pub link: TextEdit,
    /// Where the seek bar is being dragged to.
    pub scrub: Option<f64>,
    pub controls: bool,
    pub touched: Instant,
    pub tracks_open: bool,
    watching: bool,
}

impl Default for Ui {
    fn default() -> Ui {
        Ui {
            engine: None,
            s: Snapshot::default(),
            broken: None,
            name: TextEdit::new(""),
            invite: TextEdit::new(""),
            link: TextEdit::new(""),
            scrub: None,
            controls: true,
            touched: Instant::now(),
            tracks_open: false,
            watching: false,
        }
    }
}

impl Ui {
    pub fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    /// A press on the player's controls keeps them there a while longer.
    pub fn press(&mut self, command: Command) {
        self.touched = Instant::now();
        self.send(command);
    }

    pub fn has_movie(&self) -> bool {
        self.s.loaded || self.s.loading
    }

    /// Closes what's open, or goes back to the start. Whether there was anywhere to go.
    pub fn step_back(&mut self) -> bool {
        if self.tracks_open {
            self.tracks_open = false;
        } else if self.has_movie() || self.s.room.is_some() {
            self.send(Command::Leave);
        } else {
            return false;
        }
        true
    }
}

#[cfg(target_os = "android")]
fn engine(waker: Waker) -> Result<Engine, String> {
    backrow_phone::engine_with(Box::new(move || waker()))
}

/// For looking at the screens on a computer.
#[cfg(not(target_os = "android"))]
fn engine(waker: Waker) -> Result<Engine, String> {
    let server = std::env::var("BACKROW_SERVER").unwrap_or("http://127.0.0.1:8787".into());
    let options = [("vo", "null"), ("ao", "null")].map(|(k, v)| (k.to_string(), v.to_string()));
    Engine::start(&server, &options, Box::new(move || waker()))
}

pub fn setup(ui: &mut Ui, waker: Waker) {
    match engine(waker) {
        Ok(engine) => ui.engine = Some(engine),
        Err(problem) => ui.broken = Some(problem),
    }
}

pub fn poll(ui: &mut Ui, _: f64, tx: &mut Tx) -> bool {
    let Some(engine) = &ui.engine else {
        return false;
    };
    let new = engine.snapshot();
    let changed = new != ui.s;
    let began = !ui.s.loaded && new.loaded;
    ui.s = new;
    if began {
        ui.touched = Instant::now();
    }
    if ui.has_movie() != ui.watching {
        ui.watching = !ui.watching;
        #[cfg(target_os = "android")]
        backrow_phone::watch(ui.watching);
    }
    let quiet = ui.touched.elapsed();
    let busy = !ui.s.playing || ui.scrub.is_some() || ui.tracks_open;
    let shown = busy || quiet < HIDE_AFTER;
    if shown && !busy {
        tx.wake_after(HIDE_AFTER.saturating_sub(quiet) + Duration::from_millis(20));
    }
    let turned = std::mem::replace(&mut ui.controls, shown) != shown;
    if turned {
        tx.animated();
    }
    changed || turned
}

/// The phone's Back comes in as Escape.
pub fn on_key(ui: &mut Ui, key: &KeyEvent, _: &mut Tx) -> bool {
    key.key == Key::Escape && ui.step_back()
}

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let (width, height) = cx.window_size();
    let [top, right, bottom, left] = cx.safe_area();
    let bottom = bottom.max(cx.keyboard_inset());
    let root = el().key("root").w_full().h_full();
    if let Some(why) = &ui.broken {
        let sorry = notice("The player couldn't start", why, None);
        return root.fill(ink::page()).center().child(sorry);
    }
    let edges = [top, right, bottom, left];
    if ui.has_movie() {
        // Nothing painted behind it: the movie shows through.
        return root.child(player::player(ui, (width, height), edges));
    }
    root.fill(ink::page())
        .child(start::page(ui, (width, height), edges))
}

/// What went wrong or changed, until it's pressed away.
pub fn notice_line(ui: &Ui) -> Option<El> {
    ui.s.notice.as_ref().map(|line| {
        text(line.clone())
            .key("notice-line")
            .font(style(15.0, 500.0))
            .color(ink::warning())
            .px(14.0)
            .py(10.0)
            .radius(ROUND)
            .fill(ink::raised())
            .dir_by_paragraph()
            .wrap()
            .on_press(|ui: &mut Ui| ui.send(Command::ForgetNotice))
    })
}
