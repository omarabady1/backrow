//! The window: the movie edge to edge, with the controls and chat drawn over it.

use crate::browse::Browse;
use crate::browse_view::{browsing, return_to_place};
use crate::catalog::Category;
use crate::engine::{Command, Engine, Finding, Snapshot, Track};
use crate::mpv::Mpv;
use crate::player::{
    COPIED_SHOWS, MESSAGE_SHOWS, bottom_bar, chat_panel, heard, looking, middle, top_bar,
    track_menu,
};
use crate::torrents::TorrentFile;
use crate::video::Video;
use crate::widgets::*;
use rune::{
    Color, Cursor, Cx, El, FileDialogOptions, Key, KeyEvent, PointerButton, PointerEvent,
    ScrollSpec, TextEdit, Tx, Waker, col, el, row, text,
};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// The controls fade this long after the mouse last moved.
const HIDE_AFTER: Duration = Duration::from_millis(2500);
/// How long a problem shows while browsing.
const NOTICE_SHOWS: Duration = Duration::from_secs(8);
pub const JUMP_SEC: f64 = 10.0;
const VIDEO_FILES: [&str; 10] = [
    "mkv", "mp4", "m4v", "webm", "avi", "mov", "ts", "m2ts", "wmv", "mpg",
];

pub struct Ui {
    engine: Option<Engine>,
    pub video: Option<Video>,
    mpv: Option<Mpv>,
    waker: Option<Waker>,
    /// Why nothing can play here.
    broken: Option<String>,
    pub s: Snapshot,
    pub name: TextEdit,
    pub invite: TextEdit,
    pub magnet: TextEdit,
    pub draft: TextEdit,
    pub browse: Browse,
    /// The sheet for joining a party is open.
    pub joining: bool,
    /// Asking whether to leave the party.
    leaving: bool,
    /// Counts the tries to play a title.
    tries: u32,
    /// When the notice on screen appeared.
    noticed: Instant,
    /// What's on screen for a while only, as last drawn: controls, notice, message, "Copied".
    passing: [bool; 4],
    /// Which movie of a torrent is picked; None is the first one listed.
    picked: Option<usize>,
    /// The person has the rights to share what they picked.
    rights: bool,
    pub chat_open: bool,
    pub tracks_open: bool,
    /// Where the person is dragging the playhead to.
    pub scrub: Option<f64>,
    moved: Instant,
    controls: bool,
    /// The newest chat message, and when it arrived.
    pub heard: Option<(u64, Instant)>,
    pub copied: Option<Instant>,
    size: (u32, u32),
    /// A file named on the command line.
    first_file: Option<PathBuf>,
    first_magnet: Option<String>,
    /// An invite named on the command line.
    first_invite: Option<String>,
    first_room: bool,
}

pub struct Launch {
    /// None for the one used last.
    pub name: Option<String>,
    pub file: Option<PathBuf>,
    pub magnet: Option<String>,
    pub invite: Option<String>,
    pub start_room: bool,
}

impl Ui {
    pub fn new(launch: Launch) -> Ui {
        let browse = Browse::new();
        let name = launch.name.unwrap_or_else(|| {
            let account = if cfg!(windows) { "USERNAME" } else { "USER" };
            match browse.remembered.name.as_str() {
                "" => std::env::var(account).unwrap_or_default(),
                name => name.to_string(),
            }
        });
        Ui {
            engine: None,
            video: None,
            mpv: None,
            waker: None,
            broken: None,
            s: Snapshot::default(),
            name: TextEdit::new(name),
            invite: TextEdit::new(""),
            magnet: TextEdit::new(""),
            draft: TextEdit::new(""),
            browse,
            joining: false,
            leaving: false,
            tries: 0,
            noticed: Instant::now(),
            passing: [false; 4],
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

    pub fn send(&self, command: Command) {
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

    /// The person's name for friends, kept for next time.
    pub fn take_name(&mut self) -> String {
        let name = self.name.text.trim().to_string();
        if self.browse.remembered.name != name {
            self.browse.remembered.name.clone_from(&name);
            self.browse.remember();
        }
        name
    }

    pub fn start_room(&mut self) {
        let name = self.take_name();
        self.send(Command::StartRoom { name });
    }

    pub fn show_party_sheet(&mut self) {
        self.joining = true;
        self.send(Command::ForgetNotice);
    }

    pub fn join_party(&mut self) {
        let (name, invite) = (self.take_name(), self.invite.text.trim().to_string());
        self.send(Command::JoinRoom { name, invite });
    }

    pub fn find_magnet(&mut self) {
        let magnet = self.magnet.text.trim().to_string();
        if !magnet.is_empty() {
            (self.picked, self.rights) = (None, false);
            self.send(Command::FindTorrent(magnet));
        }
    }

    // ---- choosing a source for a title ----

    /// Stops looking for people when that's still going on.
    fn stop_trying(&mut self) {
        let sources = self.browse.sources.as_mut();
        if sources.is_some_and(|sources| sources.trying.take().is_some()) {
            self.send(Command::CancelTorrent);
        }
    }

    pub fn close_sources(&mut self) {
        self.stop_trying();
        self.browse.sources = None;
    }

    pub fn choose_source(&mut self, at: (usize, usize)) {
        self.stop_trying();
        if let Some(sources) = &mut self.browse.sources {
            (sources.chosen, sources.problem) = (Some(at), None);
        }
    }

    pub fn play_source(&mut self) {
        let Some(sources) = &self.browse.sources else {
            return;
        };
        let Some(from) = sources.chosen_source().cloned() else {
            return;
        };
        if !sources.rights || sources.trying.is_some() {
            return;
        }
        let title = sources.watch.title.clone();
        let allowed = self.browse.may_play(&from);
        self.tries += 1;
        let number = self.tries;
        if let Some(sources) = &mut self.browse.sources {
            sources.trying = allowed.is_ok().then_some(number);
            sources.problem = allowed.err();
            if sources.problem.is_some() {
                return;
            }
        }
        self.send(Command::PlayTitle {
            number,
            title,
            from,
        });
    }

    /// One step back: out of a sheet, a title, the search or the movie. Whether there was one.
    fn step_back(&mut self) -> bool {
        let at_start = self.at_start();
        let browse = &mut self.browse;
        if self.leaving {
            self.leaving = false;
        } else if !at_start {
            if self.s.room.is_some() {
                self.leaving = true;
            } else {
                self.send(Command::Close);
            }
        } else if self.s.finding.is_some() {
            self.send(Command::CancelTorrent);
        } else if self.joining {
            self.joining = false;
        } else if browse.managing.is_some() {
            browse.managing = None;
        } else if browse.sources.is_some() {
            self.close_sources();
        } else if browse.open.is_some() {
            browse.open = None;
        } else if !browse.search.text.is_empty() {
            browse.search.replace_text("");
        } else if browse.category != Category::Home {
            browse.show(Category::Home);
        } else {
            return false;
        }
        true
    }

    /// Whether there's a picture to show. Before a movie opens, mpv still has the last one's.
    fn movie_on_screen(&self) -> bool {
        self.s.title.is_some() && self.s.fetching.is_none()
    }

    /// Browsing: nothing is open and there's no room.
    fn at_start(&self) -> bool {
        self.s.room.is_none() && self.s.title.is_none()
    }

    pub fn open(tx: &mut Tx) {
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
    ui.browse.start(waker.clone());
    match crate::start(waker) {
        Ok((mpv, video, engine)) => {
            (ui.mpv, ui.video, ui.engine) = (Some(mpv), Some(video), Some(engine));
            ui.send(Command::LiftSubtitles(ui.controls));
            if ui.first_room {
                ui.start_room();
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
    let news = take_in_browsing(ui, tx);
    let Some(engine) = &ui.engine else {
        return news;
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
    follow_player(ui, &before, tx);
    let newest = |s: &Snapshot| s.room.as_ref().and_then(|r| r.chat.last()).map(|m| m.id);
    let heard = newest(&ui.s);
    if heard != newest(&before) {
        tx.wake_after(MESSAGE_SHOWS + Duration::from_millis(20));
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
    let lately = |at: Option<Instant>, shows| at.is_some_and(|at| at.elapsed() < shows);
    let passing = [
        ui.controls,
        ui.noticed.elapsed() < NOTICE_SHOWS,
        lately(ui.heard.map(|(_, at)| at), MESSAGE_SHOWS),
        lately(ui.copied, COPIED_SHOWS),
    ];
    let passed = std::mem::replace(&mut ui.passing, passing) != passing;
    news || passed || ui.s.number != before.number
}

/// Whether there was anything new to show.
fn take_in_browsing(ui: &mut Ui, tx: &mut Tx) -> bool {
    ui.browse.scale = tx.scale();
    let arrived = ui.browse.take_in();
    let searched = ui.browse.found.0.clone();
    if let Some(wait) = ui.browse.search_when_rested() {
        tx.wake_after(wait + Duration::from_millis(5));
    }
    arrived || searched != ui.browse.found.0
}

/// Moves between browsing and the movie as the player says.
fn follow_player(ui: &mut Ui, before: &Snapshot, tx: &mut Tx) {
    let trying = ui.browse.sources.as_ref().and_then(|s| s.trying);
    if let Some((number, answer)) = ui.s.answer.clone()
        && trying == Some(number)
    {
        match (answer, &mut ui.browse.sources) {
            (Err(problem), Some(sources)) => {
                (sources.trying, sources.problem) = (None, Some(problem));
            }
            _ => ui.browse.playing(),
        }
    }
    if ui.s.notice != before.notice {
        ui.noticed = Instant::now();
        tx.wake_after(NOTICE_SHOWS + Duration::from_millis(20));
    }
    let was_browsing = before.room.is_none() && before.title.is_none();
    if !ui.at_start() || ui.s.finding.is_some() {
        ui.joining = false;
    } else if !was_browsing {
        ui.tracks_open = false;
        tx.set_full_screen(false);
        return_to_place(&ui.browse, tx);
    }
    if ui.s.room.is_none() {
        ui.leaving = false;
    }
}

pub fn on_key(ui: &mut Ui, e: &KeyEvent, tx: &mut Tx) -> bool {
    let back = e.key == Key::Left && e.mods.alt;
    if back || (e.key == Key::Escape && (ui.at_start() || ui.leaving)) {
        return ui.step_back();
    }
    if ui.at_start() || ui.leaving {
        return false;
    }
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

pub fn selected<'a>(tracks: &'a [Track], kind: &str) -> Option<&'a Track> {
    tracks.iter().find(|t| t.kind == kind && t.selected)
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
        })
        .on_button(|ui: &mut Ui, button, _| button == PointerButton::Back && ui.step_back());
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
        .on_layout_tx(size_changed);
    if !ui.at_start() {
        screen = screen
            .on_press(|ui: &mut Ui| ui.send(Command::TogglePlay))
            .on_double_press(|_: &mut Ui, tx: &mut Tx| tx.toggle_full_screen());
    }
    if !ui.controls {
        screen = screen.cursor(Cursor::Hidden);
    }
    if let Some(video) = ui.video.as_ref().filter(|_| ui.movie_on_screen()) {
        screen = video.show(screen);
    }
    let mut root = root.child(screen);

    if ui.at_start() {
        root = root.child(browsing(ui, cx));
        let fresh = ui.noticed.elapsed() < NOTICE_SHOWS;
        if let Some(line) = ui.s.notice.as_ref().filter(|_| fresh && !ui.joining) {
            root = root.child(toast(line, width));
        }
    }
    if let Some(finding) = &ui.s.finding {
        return root.child(over(finding_card(ui, finding, height), width, height));
    }
    if ui.at_start() {
        return root;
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
    if ui.leaving {
        root = root.child(over(leave_card(ui), width, height));
    }
    root
}

/// A problem, shown for a moment over the browsing screens.
fn toast(line: &str, width: f32) -> El {
    el().key("toast")
        .pin(Some(0.0), None, Some(0.0), Some(28.0))
        .px(22.0)
        .center()
        .child(
            text(line.to_string())
                .key("toast-line")
                .font(style(14.0, 500.0))
                .color(ink::text())
                .max_w((width - 44.0).min(560.0))
                .px(18.0)
                .py(10.0)
                .radius(20.0)
                .fill(ink::raised())
                .dir_by_paragraph()
                .wrap(),
        )
}

fn leave_card(ui: &Ui) -> El {
    let host = ui.s.room.as_ref().is_some_and(|room| room.is_host);
    let what = if host {
        "Your friends can carry on, but nobody can pick another movie in this room."
    } else {
        "You can come back with the same invite link."
    };
    col()
        .key("leave")
        .w(380.0)
        .padding(24.0)
        .gap(16.0)
        .radius(20.0)
        .fill(Color::srgb(0x111111))
        .child(
            text("Leave the party?")
                .font(style(20.0, 600.0))
                .color(ink::text())
                .role("heading"),
        )
        .child(
            text(what)
                .font(style(14.0, 400.0))
                .color(ink::muted())
                .wrap(),
        )
        .child(
            row()
                .gap(8.0)
                .child(pill("Leave", true, |ui: &mut Ui| {
                    ui.send(Command::LeaveRoom);
                }))
                .child(pill("Stay", false, |ui: &mut Ui| ui.leaving = false)),
        )
        .modal(true, |ui: &mut Ui| ui.leaving = false)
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

/// A card in the middle, with what's under it dimmed.
fn over(card: El, width: f32, height: f32) -> El {
    el().key("over")
        .absolute(0.0, 0.0)
        .size(width, height)
        .fill(Color::srgb(0x000000).alpha(0.7))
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
        .fill(Color::srgb(0x111111))
        .modal(false, |ui: &mut Ui| ui.send(Command::CancelTorrent));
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
    let rights = check_box(
        "I have the rights to share and watch this",
        ui.rights,
        |ui: &mut Ui| ui.rights = !ui.rights,
    );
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
