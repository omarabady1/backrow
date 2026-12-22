//! The window: the movie edge to edge, with the controls and chat drawn over it.

use crate::engine::{Command, Engine, Finding, Snapshot, Track};
use crate::mpv::Mpv;
use crate::protocol::{Member, Status};
use crate::sync::format_time;
use crate::torrents::{Progress, TorrentFile};
use crate::video::Video;
use rune::tok::TextStyle;
use rune::{
    Color, Cursor, Cx, Drag, El, FileDialogOptions, Key, KeyEvent, LineCap, Phase, PointerEvent,
    ScrollSpec, Shape, TextEdit, Transition, Tx, Waker, canvas, col, el, row, text, text_input,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The controls fade this long after the mouse last moved.
const HIDE_AFTER: Duration = Duration::from_millis(2500);
/// With the chat closed, a new message shows over the movie this long.
const MESSAGE_SHOWS: Duration = Duration::from_secs(7);
const CHAT_WIDTH: f32 = 340.0;
const BAR_HEIGHT: f32 = 112.0;
const JUMP_SEC: f64 = 10.0;

/// How long finding people for a torrent is nothing unusual.
const STILL_LOOKING: Duration = Duration::from_secs(90);
const VIDEO_FILES: [&str; 10] = [
    "mkv", "mp4", "m4v", "webm", "avi", "mov", "ts", "m2ts", "wmv", "mpg",
];

/// BackRow's colours: black, greys, and one red kept for playback.
mod ink {
    use rune::Color;
    pub fn text() -> Color {
        Color::srgb(0xffffff)
    }
    pub fn muted() -> Color {
        Color::srgb(0xb4b4b4)
    }
    pub fn faint() -> Color {
        Color::srgb(0x949494)
    }
    pub fn accent() -> Color {
        Color::srgb(0xe8333a)
    }
    pub fn accent_text() -> Color {
        Color::srgb(0xf0575c)
    }
    pub fn warning() -> Color {
        Color::srgb(0xe5a93b)
    }
    pub fn raised() -> Color {
        Color::srgb(0x2a2a2a)
    }
    /// Panels over the movie.
    pub fn glass() -> Color {
        Color::srgb(0x111111).alpha(0.86)
    }
    pub fn clear() -> Color {
        Color::srgb(0x000000).alpha(0.0)
    }
}

mod icon {
    pub const PLAY: &str =
        "M8 5.5v13a1 1 0 0 0 1.5.86l11-6.5a1 1 0 0 0 0-1.72l-11-6.5A1 1 0 0 0 8 5.5z";
    pub const PAUSE: &str = "M7 5h3.5v14H7zM13.5 5H17v14h-3.5z";
    pub const BACK: &str = "M3 12a9 9 0 1 0 3-6.7L3 8M3 3v5h5";
    pub const FORWARD: &str = "M21 12a9 9 0 1 1-3-6.7L21 8M21 3v5h-5";
    pub const FULL: &str = "M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5";
    pub const LOUD: &str =
        "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM15.5 9a4 4 0 0 1 0 6M18.5 6.5a7.5 7.5 0 0 1 0 11";
    pub const MUTED: &str = "M4 9.5v5h3.5L12 18.5v-13L7.5 9.5zM16 9.5l5 5M21 9.5l-5 5";
    pub const CHAT: &str =
        "M5 5h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-8l-5 4v-4H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z";
    pub const TRACKS: &str = "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM7 12.5h4M13.5 12.5H17M7 15.5h7";
    pub const CHECK: &str = "M5 12.5l4.5 4.5L19 7";
    pub const OPEN: &str =
        "M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z";
}

pub struct Ui {
    engine: Option<Engine>,
    video: Option<Video>,
    mpv: Option<Mpv>,
    waker: Option<Waker>,
    /// Why nothing can play here.
    broken: Option<String>,
    s: Snapshot,
    name: TextEdit,
    invite: TextEdit,
    draft: TextEdit,
    /// Which movie of a torrent is picked; None is the first one listed.
    picked: Option<usize>,
    /// The person has the rights to share what they picked.
    rights: bool,
    chat_open: bool,
    tracks_open: bool,
    /// Where the person is dragging the playhead to.
    scrub: Option<f64>,
    moved: Instant,
    controls: bool,
    /// The newest chat message, and when it arrived.
    heard: Option<(u64, Instant)>,
    copied: Option<Instant>,
    size: (u32, u32),
    /// A file named on the command line.
    first_file: Option<PathBuf>,
    first_magnet: Option<String>,
    /// An invite named on the command line.
    first_invite: Option<String>,
    first_room: bool,
}

pub struct Launch {
    pub name: String,
    pub file: Option<PathBuf>,
    pub magnet: Option<String>,
    pub invite: Option<String>,
    pub start_room: bool,
}

impl Ui {
    pub fn new(launch: Launch) -> Ui {
        Ui {
            engine: None,
            video: None,
            mpv: None,
            waker: None,
            broken: None,
            s: Snapshot::default(),
            name: TextEdit::new(launch.name),
            invite: TextEdit::new(""),
            draft: TextEdit::new(""),
            picked: None,
            rights: false,
            chat_open: true,
            tracks_open: false,
            scrub: None,
            moved: Instant::now(),
            controls: true,
            heard: None,
            copied: None,
            size: (0, 0),
            first_file: launch.file,
            first_magnet: launch.magnet,
            first_invite: launch.invite,
            first_room: launch.start_room,
        }
    }

    fn send(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    fn set_controls(&mut self, showing: bool) {
        if self.controls != showing {
            self.controls = showing;
            self.send(Command::LiftSubtitles(showing));
        }
    }

    /// Opens what was pasted: an invite, or a magnet link.
    fn open_link(&mut self) {
        let link = self.invite.text.trim().to_string();
        if link.starts_with("magnet:") {
            (self.picked, self.rights) = (None, false);
            self.send(Command::FindTorrent(link));
            self.invite.replace_text("");
        } else {
            let name = self.name.text.clone();
            self.send(Command::JoinRoom { name, invite: link });
        }
    }

    /// Whether there's a picture to show. Before a movie opens, mpv still has the last one's.
    fn movie_on_screen(&self) -> bool {
        self.s.title.is_some() && self.s.fetching.is_none()
    }

    /// On the start screen, nothing is open and there's no room.
    fn at_start(&self) -> bool {
        self.s.room.is_none() && self.s.title.is_none()
    }

    fn open(tx: &mut Tx) {
        let mut options = FileDialogOptions {
            title: "Open a movie or subtitles".into(),
            ..FileDialogOptions::default()
        };
        let list = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
        options.filters = vec![
            (
                "Movies and torrents".into(),
                list(&[&VIDEO_FILES[..], &["torrent"]].concat()),
            ),
            (
                "Subtitles".into(),
                list(&["srt", "ass", "ssa", "vtt", "sub"]),
            ),
        ];
        tx.open_file(options, |ui: &mut Ui, picked, _| {
            if let Ok(Some(path)) = picked {
                ui.send(Command::Open(path));
            }
        });
    }
}

pub fn setup(ui: &mut Ui, waker: Waker) {
    ui.waker = Some(waker.clone());
    match crate::start(waker) {
        Ok((mpv, video, engine)) => {
            (ui.mpv, ui.video, ui.engine) = (Some(mpv), Some(video), Some(engine));
            ui.send(Command::LiftSubtitles(ui.controls));
            if ui.first_room {
                let name = ui.name.text.clone();
                ui.send(Command::StartRoom { name });
            }
            if let Some(invite) = ui.first_invite.take() {
                let name = ui.name.text.clone();
                ui.send(Command::JoinRoom { name, invite });
            }
            if let Some(file) = ui.first_file.take() {
                ui.send(Command::Open(file));
            }
            if let Some(magnet) = ui.first_magnet.take() {
                ui.send(Command::FindTorrent(magnet));
            }
        }
        Err(e) => ui.broken = Some(e),
    }
}

pub fn close(ui: &mut Ui, _: &mut Tx) {
    if std::env::var_os("BACKROW_LOG").is_some() {
        log_start(ui);
    }
    // The picture stops before the player it comes from.
    ui.video = None;
    if let Some(engine) = ui.engine.take() {
        engine.quit();
    }
    ui.mpv = None;
}

/// How the window came up, for finding out why a PC shows no picture.
fn log_start(ui: &Ui) {
    let marks = rune::marks::marks();
    if let Some((_, first)) = marks.first() {
        for (name, at) in &marks {
            eprintln!("backrow: {:>6} ms {name}", (*at - *first).as_millis());
        }
    }
    for (name, note) in rune::marks::notes() {
        eprintln!("backrow: {name}: {note}");
    }
    let state = ui.video.as_ref().map(Video::state).unwrap_or_default();
    eprintln!("backrow: {state}, swap chain {:#x}", ui.s.swapchain);
}

pub fn poll(ui: &mut Ui, _: f64, tx: &mut Tx) -> bool {
    let Some(engine) = &ui.engine else {
        return false;
    };
    let before = std::mem::replace(&mut ui.s, engine.snapshot());
    let on_screen = ui.movie_on_screen();
    if let Some(video) = &mut ui.video {
        video.attach(ui.s.swapchain);
        if on_screen
            && video.layer_missing()
            && let (Some(mpv), Some(waker)) = (&ui.mpv, &ui.waker)
            && let Err(e) = video.replace_layer(mpv, waker.clone(), ui.size)
        {
            ui.broken = Some(e);
        }
    }
    let newest = |s: &Snapshot| s.room.as_ref().and_then(|r| r.chat.last()).map(|m| m.id);
    let heard = newest(&ui.s);
    if heard != newest(&before) {
        let had_room = before.room.as_ref().is_some_and(|r| r.online);
        ui.heard = heard.filter(|_| had_room).map(|id| (id, Instant::now()));
    }
    if before.playing != ui.s.playing {
        tx.set_keep_awake(ui.s.playing);
        ui.moved = Instant::now();
    }
    let busy = ui.scrub.is_some()
        || ui.tracks_open
        || !ui.s.playing
        || ui.at_start()
        || ui.s.finding.is_some();
    let quiet = ui.moved.elapsed();
    ui.set_controls(busy || quiet < HIDE_AFTER);
    if ui.controls && !busy {
        tx.wake_after(HIDE_AFTER.saturating_sub(quiet) + Duration::from_millis(20));
    }
    true
}

pub fn on_key(ui: &mut Ui, e: &KeyEvent, tx: &mut Tx) -> bool {
    let volume = ui.s.volume;
    match &e.key {
        Key::Text(t) if t == " " || t == "k" => ui.send(Command::TogglePlay),
        Key::Text(t) if t == "j" => ui.send(Command::Jump(-JUMP_SEC)),
        Key::Text(t) if t == "l" => ui.send(Command::Jump(JUMP_SEC)),
        Key::Left => ui.send(Command::Jump(-JUMP_SEC)),
        Key::Right => ui.send(Command::Jump(JUMP_SEC)),
        Key::Up => ui.send(Command::Volume((volume + 5.0).min(100.0))),
        Key::Down => ui.send(Command::Volume((volume - 5.0).max(0.0))),
        Key::Text(t) if t == "m" => ui.send(Command::ToggleMute),
        Key::Text(t) if t == "f" => tx.toggle_full_screen(),
        Key::Text(t) if t == "t" => ui.chat_open = !ui.chat_open,
        Key::Text(t) if t == "c" => {
            let on = selected(&ui.s.tracks, "sub").is_some();
            let first = ui.s.tracks.iter().find(|t| t.kind == "sub").map(|t| t.id);
            ui.send(Command::Subtitles(if on { None } else { first }));
        }
        Key::Escape if ui.tracks_open => ui.tracks_open = false,
        Key::Escape => tx.set_full_screen(false),
        _ => return false,
    }
    ui.moved = Instant::now();
    true
}

fn selected<'a>(tracks: &'a [Track], kind: &str) -> Option<&'a Track> {
    tracks.iter().find(|t| t.kind == kind && t.selected)
}

// ---- pieces ----

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * 1.43)
}

/// Digits all one width, so a running clock doesn't wobble.
fn digits(size: f32, weight: f32) -> TextStyle {
    TextStyle {
        features: "'tnum' 1",
        ..style(size, weight)
    }
}

fn draw(path: &'static str, size: f32, filled: bool, color: Color) -> El {
    let shape = Shape::new().view_box(24.0, 24.0);
    canvas(if filled {
        shape.fill_svg(path, color)
    } else {
        shape.stroke_svg(path, 1.6 * size / 24.0, LineCap::Round, color)
    })
    .size(size, size)
    .a11y_hidden()
}

fn icon_button<M>(
    path: &'static str,
    label: &'static str,
    on: bool,
    press: impl rune::IntoPressHandler<M>,
) -> El {
    let color = if on { ink::text() } else { ink::muted() };
    el().size(36.0, 36.0)
        .center()
        .radius(18.0)
        .fill(if on {
            Color::srgb(0xffffff).alpha(0.14)
        } else {
            ink::clear()
        })
        .hover_fill(Color::srgb(0xffffff).alpha(0.2))
        .key(label)
        .label(label)
        .help(label)
        .child(draw(path, 19.0, false, color))
        .on_press(press)
}

fn pill<M>(label: &str, primary: bool, press: impl rune::IntoPressHandler<M>) -> El {
    let (fill, hover, color) = if primary {
        (ink::text(), Color::srgb(0xe2e2e2), Color::srgb(0x000000))
    } else {
        (ink::raised(), Color::srgb(0x3a3a3a), ink::text())
    };
    row()
        .key(format!("pill-{label}"))
        .h(36.0)
        .px(16.0)
        .center()
        .radius(18.0)
        .fill(fill)
        .hover_fill(hover)
        .child(
            text(label.to_string())
                .font(style(14.0, 500.0))
                .color(color),
        )
        .on_press(press)
}

fn field(
    edit: &TextEdit,
    hint: &str,
    lens: impl for<'a> Fn(&'a mut Ui) -> &'a mut TextEdit + 'static,
) -> El {
    text_input(edit, style(14.0, 400.0))
        .single_line()
        .color(ink::text())
        .placeholder(hint, ink::faint())
        .on_edit(lens)
}

/// A steady colour per person, kept clear of the red that belongs to playback.
fn name_color(id: &str) -> Color {
    let hash = id
        .chars()
        .fold(0u32, |hash, c| hash.wrapping_mul(31).wrapping_add(c as u32));
    let hue = (40 + hash % 270) as f32;
    // hsl(hue 70% 82%)
    let channel = |n: f32| {
        let k = (n + hue / 30.0) % 12.0;
        let c = 0.82 - 0.7 * 0.18 * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0);
        (c * 255.0).round() as u8
    };
    Color::srgb_u8(channel(0.0), channel(8.0), channel(4.0))
}

// ---- the window ----

pub fn view(ui: &Ui, cx: &mut Cx<Ui>) -> El {
    let (width, height) = cx.window_size();
    let root = el()
        .key("root")
        .w_full()
        .h_full()
        .on_pointer_move_local(|ui: &mut Ui, _: PointerEvent, _| {
            ui.moved = Instant::now();
            ui.set_controls(true);
        })
        .on_drop_files(|ui: &mut Ui, files, _| {
            for file in files {
                ui.send(Command::Open(file.clone()));
            }
        });
    if let Some(why) = &ui.broken {
        return root.fill(Color::srgb(0x000000)).center().child(notice(
            "The player couldn't start",
            why,
            None,
        ));
    }

    let mut screen = el()
        .key("screen")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(Color::srgb(0x000000))
        .label("Movie")
        .on_layout_tx(size_changed)
        .on_press(|ui: &mut Ui| ui.send(Command::TogglePlay))
        .on_double_press(|_: &mut Ui, tx: &mut Tx| tx.toggle_full_screen());
    if !ui.controls {
        screen = screen.cursor(Cursor::Hidden);
    }
    if let Some(video) = ui.video.as_ref().filter(|_| ui.movie_on_screen()) {
        screen = video.show(screen);
    }
    let mut root = root.child(screen);

    if let Some(finding) = &ui.s.finding {
        return root.child(page(finding_card(ui, finding, height)));
    }
    if ui.at_start() {
        return root.child(page(start_card(ui)));
    }
    if let Some(message) = middle(ui) {
        root = root.child(
            el().key("middle")
                .absolute(0.0, 0.0)
                .size(width, height)
                .center()
                .child(message),
        );
    }
    let chat = ui.s.room.is_some() && ui.chat_open;
    if chat {
        root = root.child(chat_panel(ui, width, height));
    } else if let Some(message) = heard(ui) {
        root = root.child(message);
    }
    if ui.controls {
        root = root
            .child(top_bar(ui, width))
            .child(bottom_bar(ui, width, height));
        if ui.tracks_open {
            root = root.child(track_menu(ui));
        }
    }
    root
}

fn size_changed(ui: &mut Ui, rect: [f32; 4], tx: &mut Tx) {
    let scale = tx.scale();
    let size = (
        (rect[2] * scale).round().max(1.0) as u32,
        (rect[3] * scale).round().max(1.0) as u32,
    );
    if size != ui.size
        && let (Some(video), Some(mpv)) = (&ui.video, &ui.mpv)
    {
        ui.size = size;
        video.resize(mpv, size.0, size.1);
    }
}

fn notice(title: &str, body: &str, action: Option<El>) -> El {
    col()
        .key("notice")
        .max_w(440.0)
        .padding(24.0)
        .gap(8.0)
        .items_center()
        .radius(20.0)
        .fill(ink::glass())
        .child(
            text(title.to_string())
                .font(style(18.0, 600.0))
                .color(ink::text()),
        )
        .child(
            text(body.to_string())
                .font(style(14.0, 400.0))
                .color(ink::muted())
                .wrap()
                .align(rune::Align::Center),
        )
        .children(action.map(|a| el().pt(8.0).child(a)))
}

/// What the person should know or do, in the middle of the picture.
fn middle(ui: &Ui) -> Option<El> {
    let s = &ui.s;
    if let Some(file) = &s.needs_file {
        return Some(notice(
            "Open your copy of the movie",
            &format!("The room is watching {file}. Pick the same file on this PC."),
            Some(pill("Open my copy", true, |_: &mut Ui, tx: &mut Tx| {
                Ui::open(tx)
            })),
        ));
    }
    if let Some(since) = s.fetching {
        let (title, body) = match &s.download {
            Some(download) if download.checking => (
                "Checking what's already here".to_string(),
                "It carries on from what this PC downloaded before.".to_string(),
            ),
            Some(download) if download.people > 0 => (
                "Getting the start of the movie".to_string(),
                speed(download),
            ),
            _ => (
                looking(since).to_string(),
                "On a torrent with few people sharing it, this can take a few minutes.".to_string(),
            ),
        };
        let guest = s.room.as_ref().is_some_and(|room| !room.is_host);
        return Some(notice(
            &title,
            &body,
            guest.then(|| {
                pill("Use my own copy", false, |_: &mut Ui, tx: &mut Tx| {
                    Ui::open(tx)
                })
            }),
        ));
    }
    if s.title.is_none() {
        let host = s.room.as_ref().is_some_and(|r| r.is_host);
        return Some(if host {
            notice(
                "Pick a movie for the room",
                "Drop a movie or a .torrent file here, choose one, or paste a magnet link.",
                Some(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(
                            row()
                                .w(220.0)
                                .h(36.0)
                                .px(16.0)
                                .center_y()
                                .radius(18.0)
                                .fill(ink::raised())
                                .child(
                                    field(&ui.invite, "Magnet link", |ui| &mut ui.invite)
                                        .key("magnet")
                                        .label("Magnet link")
                                        .on_submit(|ui: &mut Ui, _: &mut Tx| {
                                            if ui.invite.text.trim().starts_with("magnet:") {
                                                ui.open_link();
                                            }
                                        })
                                        .grow(1.0),
                                ),
                        )
                        .child(pill("Open a movie", true, |_: &mut Ui, tx: &mut Tx| {
                            Ui::open(tx)
                        })),
                ),
            )
        } else {
            // The room's own line at the top says it's connecting.
            if !s.room.as_ref().is_some_and(|room| room.online) {
                return None;
            }
            notice(
                "Waiting for the host",
                "The host hasn't picked a movie yet.",
                None,
            )
        });
    }
    let room = s.room.as_ref();
    let waiting = room
        .filter(|r| {
            r.playback
                .as_ref()
                .is_some_and(|p| p.status == Status::Waiting)
        })
        .map(|r| {
            let names: Vec<&str> = r
                .members
                .iter()
                .filter(|m| m.connected && m.buffering)
                .map(|m| {
                    if m.id == r.member_id {
                        "you"
                    } else {
                        m.name.as_str()
                    }
                })
                .collect();
            format!(
                "Waiting for {}",
                if names.is_empty() {
                    "everyone".into()
                } else {
                    names.join(", ")
                }
            )
        });
    if let Some(waiting) = waiting {
        return Some(notice(
            &waiting,
            "The movie carries on by itself once everyone is ready.",
            Some(pill("Carry on without them", false, |ui: &mut Ui| {
                ui.send(Command::SkipWaiting)
            })),
        ));
    }
    (s.loading || s.buffering).then(|| {
        let how = s.download.as_ref().filter(|download| download.part < 1.0);
        text(how.map_or("Loading…".into(), |how| {
            format!("Loading… {}", speed(how))
        }))
        .key("loading")
        .font(style(14.0, 500.0))
        .color(ink::text())
        .px(16.0)
        .py(8.0)
        .radius(18.0)
        .fill(ink::glass())
        .enter_delay(0.4)
    })
}

fn start_card(ui: &Ui) -> El {
    let input = |label: &str, edit: El| {
        col()
            .gap(6.0)
            .child(
                text(label.to_string())
                    .font(style(13.0, 500.0))
                    .color(ink::muted()),
            )
            .child(
                row()
                    .h(44.0)
                    .px(16.0)
                    .center_y()
                    .radius(22.0)
                    .fill(ink::raised())
                    .child(edit.grow(1.0)),
            )
    };
    let join = |ui: &mut Ui, _: &mut Tx| ui.open_link();
    let start = if ui.s.opening_room {
        "Opening a room…"
    } else {
        "Start a room"
    };
    col()
        .key("start")
        .w(420.0)
        .padding(28.0)
        .gap(18.0)
        .radius(20.0)
        .fill(Color::srgb(0x111111))
        .child(
            col()
                .gap(4.0)
                .child(
                    text("BackRow player test")
                        .font(style(20.0, 600.0))
                        .color(ink::text()),
                )
                .child(
                    text(
                        "Built in Rust with Rune. It plays files and torrents, alone or in a room.",
                    )
                    .font(style(14.0, 400.0))
                    .color(ink::muted())
                    .wrap(),
                ),
        )
        .child(input(
            "Your name",
            field(&ui.name, "Name", |ui| &mut ui.name)
                .key("name")
                .label("Your name"),
        ))
        .child(
            row()
                .gap(8.0)
                .child(pill("Open a movie", true, |_: &mut Ui, tx: &mut Tx| {
                    Ui::open(tx)
                }))
                .child(pill(start, false, |ui: &mut Ui| {
                    let name = ui.name.text.clone();
                    ui.send(Command::StartRoom { name });
                })),
        )
        .child(input(
            "Or paste an invite or a magnet link",
            field(&ui.invite, "Invite or magnet link", |ui| &mut ui.invite)
                .key("invite")
                .label("Invite or magnet link")
                .on_submit(join),
        ))
        .child(row().child(pill("Go", false, join)))
        .children(ui.s.notice.as_ref().map(|n| {
            text(n.clone())
                .key("start-notice")
                .font(style(13.0, 400.0))
                .color(ink::warning())
                .wrap()
        }))
}

fn page(card: El) -> El {
    el().key("start-page")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .center()
        .child(card)
}

/// Opening a torrent: waiting for its file list, then picking a movie from it.
fn finding_card(ui: &Ui, finding: &Finding, height: f32) -> El {
    let title = |label: &str| {
        text(label.to_string())
            .font(style(20.0, 600.0))
            .color(ink::text())
            .wrap()
    };
    let name = text(finding.name.clone())
        .key("torrent-name")
        .font(style(14.0, 400.0))
        .color(ink::muted())
        .dir_by_paragraph()
        .truncate();
    let cancel = pill("Cancel", false, |ui: &mut Ui| {
        ui.send(Command::CancelTorrent)
    });
    let card = col()
        .key("torrent")
        .w(560.0)
        .padding(28.0)
        .gap(18.0)
        .radius(20.0)
        .fill(Color::srgb(0x111111));
    let Some(videos) = &finding.videos else {
        return card
            .child(
                col()
                    .gap(4.0)
                    .child(title(looking(finding.since)))
                    .child(name)
                    .child(
                        text("Someone sharing it has to send its list of files first.")
                            .font(style(14.0, 400.0))
                            .color(ink::muted())
                            .wrap(),
                    ),
            )
            .child(row().child(cancel));
    };
    let picked = ui
        .picked
        .filter(|index| videos.iter().any(|video| video.index == *index))
        .or_else(|| {
            // The first episode, or the movie rather than its extras.
            let largest = videos.iter().map(|video| video.size).max()?;
            let first = videos.iter().find(|video| video.size >= largest / 2)?;
            Some(first.index)
        });
    let choice = |video: &TorrentFile| {
        let index = video.index;
        let on = picked == Some(index);
        row()
            .key(format!("video-{index}"))
            .h(40.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .radius(10.0)
            .hover_fill(ink::raised())
            .child(el().size(7.0, 7.0).radius(3.5).fill(if on {
                ink::accent()
            } else {
                ink::clear()
            }))
            .child(
                text(video.name.clone())
                    .font(style(14.0, if on { 600.0 } else { 400.0 }))
                    .color(if on { ink::text() } else { ink::muted() })
                    .dir_by_paragraph()
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text(size(video.size))
                    .font(digits(13.0, 400.0))
                    .color(ink::faint()),
            )
            .on_press(move |ui: &mut Ui| ui.picked = Some(index))
    };
    let rights = row()
        .key("rights")
        .gap(10.0)
        .center_y()
        .label("I have the rights to share this")
        .child(
            el().size(20.0, 20.0)
                .center()
                .radius(6.0)
                .fill(if ui.rights {
                    ink::text()
                } else {
                    ink::raised()
                })
                .children(
                    ui.rights
                        .then(|| draw(icon::CHECK, 14.0, false, Color::srgb(0x000000))),
                ),
        )
        .child(
            text("I have the rights to share this")
                .font(style(14.0, 400.0))
                .color(ink::text()),
        )
        .on_press(|ui: &mut Ui| ui.rights = !ui.rights);
    let ready = ui.rights;
    let play = pill("Play", ready, move |ui: &mut Ui| {
        if let Some(index) = picked.filter(|_| ui.rights) {
            (ui.picked, ui.rights) = (None, false);
            ui.send(Command::PlayTorrent(index));
        }
    })
    .opacity(if ready { 1.0 } else { 0.5 });
    card.child(
        col()
            .gap(4.0)
            .child(title(if videos.len() == 1 {
                "Play this torrent"
            } else {
                "Pick what to play"
            }))
            .child(name),
    )
    .child(
        col()
            .key("videos")
            .children(videos.iter().map(choice))
            .scroll(ScrollSpec::default())
            .max_h((height - 300.0).clamp(80.0, 360.0))
            .min_h(0.0),
    )
    .child(
        text("It downloads while you watch, and stops when you leave.")
            .font(style(13.0, 400.0))
            .color(ink::muted())
            .wrap(),
    )
    .child(rights)
    .child(row().gap(8.0).child(play).child(cancel))
}

fn looking(since: Instant) -> &'static str {
    if since.elapsed() < STILL_LOOKING {
        "Finding people sharing it"
    } else {
        "Still looking for people sharing it"
    }
}

fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_000_000.0;
    if megabytes >= 1000.0 {
        format!("{:.1} GB", megabytes / 1000.0)
    } else {
        format!("{megabytes:.0} MB")
    }
}

/// "1.2 MB/s from 5 people"
fn speed(download: &Progress) -> String {
    let people = match download.people {
        1 => "1 person".to_string(),
        n => format!("{n} people"),
    };
    let megabytes = download.bytes_per_sec as f64 / 1_000_000.0;
    format!("{megabytes:.1} MB/s from {people}")
}

fn top_bar(ui: &Ui, width: f32) -> El {
    let s = &ui.s;
    let mut left = col().gap(2.0).min_w(0.0).shrink();
    if let Some(title) = &s.title {
        left = left.child(
            text(title.clone())
                .key("title")
                .font(style(15.0, 600.0))
                .color(ink::text())
                .dir_by_paragraph()
                .truncate(),
        );
    }
    let mut bar = row()
        .key("top")
        .absolute(0.0, 0.0)
        .size(width, 84.0)
        .px(22.0)
        .pt(16.0)
        .gap(12.0)
        .items_start()
        .gradient(Color::srgb(0x000000).alpha(0.7), ink::clear())
        .transition(Transition::opacity());
    if let Some(room) = &s.room {
        let sync = match (
            room.online,
            s.drift,
            room.playback.as_ref().map(|p| p.status),
        ) {
            (false, _, _) => "Connecting…".to_string(),
            (true, Some(drift), Some(Status::Playing)) => {
                let ms = (drift * 1000.0).round();
                format!(
                    "{} · {ms:+.0} ms",
                    if drift.abs() < 0.3 {
                        "In sync"
                    } else {
                        "Catching up"
                    }
                )
            }
            _ => "Connected".to_string(),
        };
        left = left.child(
            row()
                .gap(8.0)
                .center_y()
                .child(el().size(7.0, 7.0).radius(3.5).fill(if room.online {
                    ink::accent()
                } else {
                    ink::faint()
                }))
                .child(
                    text(format!("Room {} · {sync}", room.code))
                        .key("sync")
                        .font(style(13.0, 400.0))
                        .color(ink::muted()),
                ),
        );
        let link = format!(
            "{}/r/{}#t={}",
            crate::server(),
            room.code,
            room.invite_token
        );
        let copied = ui
            .copied
            .is_some_and(|at| at.elapsed() < Duration::from_secs(2));
        let label = if copied { "Copied" } else { "Copy invite" };
        bar = bar
            .child(left)
            .child(el().grow(1.0))
            .child(
                pill(label, false, move |ui: &mut Ui, tx: &mut Tx| {
                    tx.copy(link.clone());
                    ui.copied = Some(Instant::now());
                    tx.wake_after(Duration::from_millis(2050));
                })
                .key("copy-invite"),
            )
            .child(pill("Leave", false, |ui: &mut Ui| {
                ui.send(Command::LeaveRoom)
            }));
    } else {
        bar = bar.child(left).child(el().grow(1.0)).child(pill(
            if s.opening_room {
                "Opening a room…"
            } else {
                "Watch with friends"
            },
            false,
            |ui: &mut Ui| {
                let name = ui.name.text.clone();
                ui.send(Command::StartRoom { name });
            },
        ));
    }
    match &s.notice {
        Some(notice) => el()
            .key("top-with-notice")
            .absolute(0.0, 0.0)
            .size(width, 130.0)
            .child(bar)
            .child(
                text(notice.clone())
                    .key("notice-line")
                    .absolute(22.0, 84.0)
                    .font(style(13.0, 500.0))
                    .color(ink::warning())
                    .px(14.0)
                    .py(7.0)
                    .radius(17.0)
                    .fill(ink::glass()),
            ),
        None => bar,
    }
}

fn bottom_bar(ui: &Ui, width: f32, height: f32) -> El {
    let s = &ui.s;
    let shown = ui.scrub.unwrap_or(s.time);
    let playing = s.playing;
    let play = el()
        .key("play")
        .size(44.0, 44.0)
        .center()
        .radius(22.0)
        .fill(ink::text())
        .hover_fill(Color::srgb(0xe2e2e2))
        .label(if playing { "Pause" } else { "Play" })
        .child(draw(
            if playing { icon::PAUSE } else { icon::PLAY },
            22.0,
            true,
            Color::srgb(0x000000),
        ))
        .on_press(|ui: &mut Ui| ui.send(Command::TogglePlay));
    let clock = row()
        .child(
            text(format_time(shown))
                .key("time")
                .font(digits(14.0, 600.0))
                .color(ink::text()),
        )
        .child(
            text(format!(" / {}", format_time(s.duration)))
                .font(digits(14.0, 400.0))
                .color(ink::muted()),
        );
    let volume = if s.muted {
        0.0
    } else {
        (s.volume / 100.0).clamp(0.0, 1.0) as f32
    };
    let how = ui.video.as_ref().map_or("", Video::describe);
    let decoder = s.decoder.as_deref().unwrap_or("processor");
    let controls = row()
        .gap(6.0)
        .center_y()
        .child(play)
        .child(el().w(4.0))
        .child(icon_button(
            icon::BACK,
            "Back 10 seconds",
            false,
            |ui: &mut Ui| {
                ui.send(Command::Jump(-JUMP_SEC));
            },
        ))
        .child(icon_button(
            icon::FORWARD,
            "Forward 10 seconds",
            false,
            |ui: &mut Ui| {
                ui.send(Command::Jump(JUMP_SEC));
            },
        ))
        .child(icon_button(
            if s.muted { icon::MUTED } else { icon::LOUD },
            "Mute",
            false,
            |ui: &mut Ui| ui.send(Command::ToggleMute),
        ))
        .child(slider("volume", "Volume", 84.0, volume, |ui, part, _| {
            ui.send(Command::Volume(f64::from(part) * 100.0));
        }))
        .child(el().w(8.0))
        .child(clock)
        .child(el().grow(1.0))
        .child(
            text(match &s.download {
                Some(download) if download.part >= 1.0 => "Downloaded".into(),
                Some(download) => {
                    format!(
                        "{:.0}% here · {}",
                        (download.part * 100.0).floor(),
                        speed(download)
                    )
                }
                None => format!("Decoded by {decoder}, shown by {how}"),
            })
            .key("how")
            .font(style(12.0, 400.0))
            .color(ink::faint())
            .shrink()
            .truncate(),
        )
        .child(icon_button(
            icon::OPEN,
            "Open a movie or subtitles",
            false,
            |_: &mut Ui, tx: &mut Tx| {
                Ui::open(tx);
            },
        ))
        .child(icon_button(
            icon::TRACKS,
            "Subtitles and sound",
            ui.tracks_open,
            |ui: &mut Ui| {
                ui.tracks_open = !ui.tracks_open;
            },
        ))
        .children(s.room.is_some().then(|| {
            icon_button(icon::CHAT, "Chat", ui.chat_open, |ui: &mut Ui| {
                ui.chat_open = !ui.chat_open
            })
        }))
        .child(icon_button(
            icon::FULL,
            "Full screen",
            false,
            |_: &mut Ui, tx: &mut Tx| {
                tx.toggle_full_screen();
            },
        ));
    let part = if s.duration > 0.0 {
        (shown / s.duration).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    col()
        .key("bottom")
        .absolute(0.0, height - BAR_HEIGHT)
        .size(width, BAR_HEIGHT)
        .px(22.0)
        .pt(26.0)
        .gap(6.0)
        .gradient(ink::clear(), Color::srgb(0x000000).alpha(0.85))
        .transition(Transition::opacity())
        .child(slider(
            "seek",
            "Playback position",
            width - 44.0,
            part,
            |ui, part, phase| {
                let to = f64::from(part) * ui.s.duration;
                if phase == Phase::Up {
                    ui.scrub = None;
                    ui.s.time = to;
                    ui.send(Command::Seek(to));
                } else {
                    ui.scrub = Some(to);
                }
            },
        ))
        .child(controls)
}

/// A line with a knob. `set` gets how far along it was dragged, from 0 to 1.
fn slider(
    key: &'static str,
    label: &'static str,
    width: f32,
    part: f32,
    set: impl Fn(&mut Ui, f32, Phase) + 'static,
) -> El {
    const HEIGHT: f32 = 20.0;
    const KNOB: f32 = 12.0;
    let color = if key == "seek" {
        ink::accent()
    } else {
        ink::text()
    };
    let travel = (width - KNOB).max(1.0);
    let line = |w: f32, fill: Color| {
        el().absolute(0.0, (HEIGHT - 4.0) / 2.0)
            .size(w.max(0.0), 4.0)
            .radius(2.0)
            .fill(fill)
            .a11y_hidden()
    };
    el().key(key)
        .role("slider")
        .label(label)
        .range_value(f64::from(part), 0.0, 1.0)
        .size(width, HEIGHT)
        .cursor(Cursor::Pointer)
        .on_drag(move |ui: &mut Ui, d: &mut Drag, tx| {
            if d.phase == Phase::Up && d.cancelled() {
                ui.scrub = None;
                return;
            }
            set(ui, ((d.x - KNOB / 2.0) / travel).clamp(0.0, 1.0), d.phase);
            tx.instant();
        })
        .child(line(width, Color::srgb(0xffffff).alpha(0.25)))
        .child(line(KNOB / 2.0 + part * travel, color))
        .child(
            el().absolute(part * travel, (HEIGHT - KNOB) / 2.0)
                .size(KNOB, KNOB)
                .radius(KNOB / 2.0)
                .fill(color)
                .a11y_hidden(),
        )
}

fn language(code: &str) -> &str {
    match code {
        "ar" | "ara" => "Arabic",
        "en" | "eng" => "English",
        "fr" | "fre" | "fra" => "French",
        "es" | "spa" => "Spanish",
        "de" | "ger" | "deu" => "German",
        "it" | "ita" => "Italian",
        "tr" | "tur" => "Turkish",
        "ja" | "jpn" => "Japanese",
        "ko" | "kor" => "Korean",
        other => other,
    }
}

fn track_menu(ui: &Ui) -> El {
    let choice = |key: String, label: String, on: bool, command: Box<dyn Fn() -> Command>| {
        row()
            .key(key)
            .h(34.0)
            .px(12.0)
            .gap(10.0)
            .center_y()
            .radius(10.0)
            .hover_fill(ink::raised())
            .child(el().size(7.0, 7.0).radius(3.5).fill(if on {
                ink::accent()
            } else {
                ink::clear()
            }))
            .child(
                text(label)
                    .font(style(14.0, if on { 600.0 } else { 400.0 }))
                    .color(if on { ink::text() } else { ink::muted() })
                    .dir_by_paragraph()
                    .shrink()
                    .truncate(),
            )
            .on_press(move |ui: &mut Ui| {
                ui.send(command());
                ui.tracks_open = false;
            })
    };
    let heading = |label: &str| {
        text(label.to_string())
            .font(style(12.0, 600.0))
            .color(ink::faint())
            .px(12.0)
            .pt(8.0)
    };
    let name = |t: &Track| {
        let mut parts: Vec<&str> = Vec::new();
        parts.extend(t.lang.as_deref().map(language));
        parts.extend(t.title.as_deref());
        let codec = t
            .codec
            .as_deref()
            .filter(|_| t.kind == "audio")
            .map(str::to_uppercase);
        parts.extend(codec.as_deref());
        if parts.is_empty() {
            format!("Track {}", t.id)
        } else {
            parts.join(" · ")
        }
    };
    let tracks = |kind: &'static str| ui.s.tracks.iter().filter(move |t| t.kind == kind);
    let none = selected(&ui.s.tracks, "sub").is_none();
    let mut list = col()
        .key("tracks")
        .child(heading("Subtitles"))
        .child(choice(
            "sub-off".into(),
            "Off".into(),
            none,
            Box::new(|| Command::Subtitles(None)),
        ));
    for t in tracks("sub") {
        let id = t.id;
        list = list.child(choice(
            format!("sub-{id}"),
            name(t),
            t.selected,
            Box::new(move || Command::Subtitles(Some(id))),
        ));
    }
    list = list.child(heading("Sound"));
    for t in tracks("audio") {
        let id = t.id;
        list = list.child(choice(
            format!("audio-{id}"),
            name(t),
            t.selected,
            Box::new(move || Command::Audio(id)),
        ));
    }
    col()
        .key("track-menu")
        .pin(None, None, Some(22.0), Some(72.0))
        .w(300.0)
        .max_h(380.0)
        .padding(8.0)
        .radius(16.0)
        .fill(Color::srgb(0x111111))
        .child(list.scroll(ScrollSpec::default()).shrink().min_h(0.0))
}

fn message(m: &crate::protocol::ChatMessage) -> El {
    let to = m.movie_time_sec;
    col()
        .key(format!("m{}", m.id))
        .gap(2.0)
        .child(
            row()
                .gap(8.0)
                .items_baseline()
                .child(
                    text(m.name.clone())
                        .font(style(13.0, 600.0))
                        .color(name_color(&m.member_id)),
                )
                .child(
                    text(format_time(to))
                        .key("at")
                        .font(digits(12.0, 500.0))
                        .color(ink::accent_text())
                        .cursor(Cursor::Pointer)
                        .on_press(move |ui: &mut Ui| ui.send(Command::Seek(to))),
                ),
        )
        .child(
            text(m.text.clone())
                .font(style(14.0, 400.0))
                .color(ink::text())
                .dir_by_paragraph()
                .wrap(),
        )
}

fn chat_panel(ui: &Ui, width: f32, height: f32) -> El {
    let Some(room) = &ui.s.room else { return el() };
    let top = 76.0;
    let here = |m: &&Member| m.connected;
    let people = room.members.iter().filter(here).map(|m| {
        let state = if m.failed {
            Some("can't play it")
        } else if m.buffering {
            Some("not ready")
        } else {
            None
        };
        let me = if m.id == room.member_id { " (you)" } else { "" };
        row()
            .key(format!("p-{}", m.id))
            .gap(6.0)
            .child(
                text(format!("{}{me}", m.name))
                    .font(style(13.0, 600.0))
                    .color(name_color(&m.id)),
            )
            .children(state.map(|s| text(s).font(style(12.0, 400.0)).color(ink::warning())))
    });
    let send = |ui: &mut Ui, _: &mut Tx| {
        ui.send(Command::Chat(ui.draft.text.clone()));
        ui.draft.replace_text("");
    };
    col()
        .key("chat")
        .absolute(width - CHAT_WIDTH - 22.0, top)
        // Ends above the subtitles, so it never covers them.
        .size(CHAT_WIDTH, (height * 0.86 - top - BAR_HEIGHT).max(200.0))
        .padding(16.0)
        .gap(12.0)
        .radius(20.0)
        .fill(ink::glass())
        .child(
            row()
                .key("people")
                .flex_wrap()
                .gaps(4.0, 14.0)
                .children(people),
        )
        .child(
            col()
                .key("messages")
                .gap(12.0)
                .children(room.chat.iter().map(message))
                .scroll(ScrollSpec::stick_bottom())
                .grow(1.0)
                .min_h(0.0),
        )
        .child(
            row()
                .h(40.0)
                .pl(16.0)
                .center_y()
                .radius(20.0)
                .fill(ink::raised())
                .child(
                    field(
                        &ui.draft,
                        &format!("Message at {}", format_time(ui.s.time)),
                        |ui| &mut ui.draft,
                    )
                    .key("draft")
                    .label("Message")
                    .dir_by_paragraph()
                    .on_submit(send)
                    .grow(1.0),
                )
                .child(el().padding(3.0).child(pill("Send", true, send).h(34.0))),
        )
}

/// With the chat closed, a new message shows for a moment.
fn heard(ui: &Ui) -> Option<El> {
    let (id, at) = ui.heard?;
    if at.elapsed() > MESSAGE_SHOWS {
        return None;
    }
    let found = ui.s.room.as_ref()?.chat.iter().rev().find(|m| m.id == id)?;
    Some(
        el().key("heard")
            .pin(None, Some(76.0), Some(22.0), None)
            .max_w(CHAT_WIDTH)
            .px(16.0)
            .py(12.0)
            .radius(16.0)
            .fill(ink::glass())
            .transition(Transition::opacity())
            .child(message(found)),
    )
}
