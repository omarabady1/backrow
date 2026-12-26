//! What the person asked to download, while something plays: a movie that's whole plays from its
//! file, and the others leave the connection to what's being watched.

use super::{Input, LINK_WAITS, LinkFor, Media, Playing, Worker};
use crate::downloads::Item;
use crate::links::Link;
use crate::own_files;
use crate::protocol::Source;
use crate::torrents::Torrents;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often it's looked at how far they are.
const EVERY: Duration = Duration::from_millis(900);
/// Downloads wait when a link has less than this ahead, until it has this much.
const LITTLE_AHEAD_SEC: f64 = 15.0;
const ENOUGH_AHEAD_SEC: f64 = 60.0;

impl Media {
    /// The movie's file, when all of it is on this PC.
    pub(super) fn on_disk(&self) -> Option<PathBuf> {
        self.own_file.clone().or_else(|| self.saved.clone())
    }
}

impl Worker {
    /// Whether there's something new to show.
    pub(super) fn follow_downloads(&mut self) -> bool {
        if self.downloads_seen.elapsed() < EVERY {
            return false;
        }
        self.downloads_seen = Instant::now();
        if self.downloads.needs_torrents() {
            self.torrents();
        }
        self.downloads_wait = self.are_downloads_in_the_way();
        let playing = self.media.source.clone();
        let torrents = self.torrents.as_ref();
        let news = self
            .downloads
            .follow(torrents, self.downloads_wait, playing.as_ref());
        if let Some(problem) = self.downloads.problem() {
            self.notice(problem);
        }
        if news {
            self.show_downloads();
        }
        news
    }

    pub(super) fn show_downloads(&mut self) {
        self.view.downloads = Arc::new(self.downloads.shown());
    }

    /// Whether what's playing needs the whole connection.
    fn are_downloads_in_the_way(&self) -> bool {
        if self.media.on_disk().is_some() || self.media.failed {
            return false;
        }
        match &self.media.source {
            Some(Source::Torrent { .. }) => {
                let progress = self.torrents.as_ref().and_then(Torrents::progress);
                progress.is_none_or(|progress| progress.part < 1.0 && !progress.paused)
            }
            Some(Source::Url { .. }) => {
                let enough = if self.downloads_wait {
                    ENOUGH_AHEAD_SEC
                } else {
                    LITTLE_AHEAD_SEC
                };
                // mpv reads no further once it holds all it can.
                let is_full = || self.mpv.text("demuxer-cache-idle").as_deref() == Some("yes");
                let ahead = self.mpv.double("demuxer-cache-duration").unwrap_or(0.0);
                ahead < enough && !is_full()
            }
            _ => false,
        }
    }

    /// The link that's playing from now on. What was saved of it already is read from there.
    pub(super) fn set_link(&mut self, mut link: Link) {
        link.saved = self.downloads.saved_link(&link.url);
        *self.link.lock().unwrap() = Some(link);
    }

    /// Plays a download that's whole, from its file. Friends still get the link or the torrent.
    pub(super) fn play_item(&mut self, number: u32, item: &Item, playing: Playing) {
        let Some(source) = item.source.clone() else {
            return;
        };
        self.link_number += 1;
        self.link_for = Some(LinkFor::Playing {
            number: Some(number),
            source: source.clone(),
            playing: Box::new(playing),
        });
        if matches!(source, Source::Torrent { .. }) {
            return self.link_checked(&item.key(), None);
        }
        let (number, key) = (self.link_number, item.key());
        let check = self.downloads.freshen(item);
        let (input, late) = (self.input.clone(), self.input.clone());
        let same = key.clone();
        std::thread::spawn(move || {
            input.send(Input::LinkChecked(number, key, check())).ok();
        });
        // Without the internet it plays all the same.
        std::thread::spawn(move || {
            std::thread::sleep(LINK_WAITS);
            late.send(Input::LinkChecked(number, same, None)).ok();
        });
    }

    /// The download can be played. `url` is a new link for it, if it needed one.
    pub(super) fn link_checked(&mut self, key: &str, url: Option<String>) {
        self.link_number += 1;
        let Some(LinkFor::Playing {
            number,
            mut source,
            playing,
        }) = self.link_for.take()
        else {
            return;
        };
        if let Some(url) = url
            && let Some(item) = self.downloads.use_url(key, url)
            && let Some(new) = item.source
        {
            source = new;
        }
        let mut answer = Err("Its file isn't there anymore.".to_string());
        if let Some(path) = self.downloads.whole(&source) {
            let spot = self.spot(&playing);
            self.play_saved(source.clone(), path);
            self.begin_playing(*playing, spot);
            self.offer_movie();
            answer = Ok(source);
        }
        if let Some(number) = number {
            self.view.answer = Some((number, answer));
        }
    }

    /// Opens a movie that's whole on this PC.
    pub(super) fn play_saved(&mut self, source: Source, path: PathBuf) {
        let in_room = self
            .playback()
            .and_then(|p| p.source.as_ref())
            .is_some_and(|room| room.same(&source));
        *self.link.lock().unwrap() = None;
        self.load(
            &own_files::address(&path),
            Media {
                source: Some(source.clone()),
                stands_for: in_room.then(|| source.clone()),
                saved: Some(path.clone()),
                ..Media::default()
            },
        );
        // Friends who are still downloading it get it from here too.
        let size = own_files::about(&path).map_or(0, |file| file.len());
        self.share_copy(&source, size, path);
    }
}
