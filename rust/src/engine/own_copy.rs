//! Playing a file of the person's own for the room's movie: choosing it, lining it up with the
//! room, and sharing it with friends who are downloading the very same one.

use super::{Input, Media, Worker};
use crate::copies::{Copy, DELAY_STEP_SEC, MAX_DELAY_SEC, Match};
use crate::protocol::Source;
use std::path::{Path, PathBuf};

/// The person's own copy, for its card.
#[derive(Clone, Debug, PartialEq)]
pub struct CopyView {
    pub name: String,
    pub size: u64,
    pub delay_sec: f64,
    /// How it compares with the room's, once both lengths are known.
    pub compared: Option<Match>,
    /// Only for a torrent's movie.
    pub sharing: Option<Sharing>,
}

/// Whether an own copy is the torrent's very file, which goes to friends still downloading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sharing {
    Checking,
    Shares,
    No,
}

/// A file as the room would describe it.
pub fn file_source(path: &Path, size: u64, like: Option<&Source>) -> Source {
    let name = path.file_name().unwrap_or_default();
    Source::File {
        file_name: name.to_string_lossy().into_owned(),
        file_size: size,
        duration_sec: None,
        about: like.and_then(Source::about).cloned(),
    }
}

impl Worker {
    /// What this PC is playing a copy of, as the room calls it.
    pub(super) fn movie(&self) -> Option<&Source> {
        let media = &self.media;
        let room = self.playback().and_then(|p| p.source.as_ref());
        room.or(media.offer.as_ref()).or(media.source.as_ref())
    }

    /// The person picked a file to watch instead of the room's.
    pub(super) fn use_copy(&mut self, path: &Path) {
        self.view.notice = None;
        let movie = self.movie().cloned();
        let Some(movie @ (Source::Torrent { .. } | Source::File { .. })) = movie else {
            return self.notice("This movie plays from a link, so there's no copy to pick.");
        };
        let copy = match Copy::of(path) {
            Ok(copy) => copy,
            Err(problem) => return self.notice(problem),
        };
        let spot = self.view.room.is_none().then(|| self.time());
        if let Source::Torrent { info_hash, .. } = &movie {
            let info_hash = info_hash.clone();
            // The new movie takes the place of the one that's being deleted.
            self.mpv.command(&["stop"]).ok();
            self.forget_torrent();
            if let Some(torrents) = &mut self.torrents {
                torrents.stop_for_copy(&info_hash, path);
            }
            self.send_stats();
        }
        self.copies.set(&movie.key(), Some(copy.clone()));
        let name = self.media.name.take();
        self.play_copy(movie, &copy);
        (self.media.name, self.media.start_at) = (name, spot);
        self.start_alone();
    }

    /// Back to downloading what the room plays.
    pub(super) fn use_room_copy(&mut self) {
        let Some(movie @ Source::Torrent { .. }) = self.movie().cloned() else {
            return;
        };
        let spot = self.view.room.is_none().then(|| self.time());
        self.view.copy_missing = false;
        self.copies.set(&movie.key(), None);
        if self.media.own_file.is_none() {
            return;
        }
        let name = self.media.name.take();
        self.follow_torrent(movie);
        (self.media.name, self.media.start_at) = (name, spot);
    }

    /// The file this person picked for a movie before, if it's still there.
    pub(super) fn known_copy(&mut self, movie: &Source) -> Option<Copy> {
        let copy = self.copies.of(&movie.key())?.clone();
        let there = copy.is_there();
        self.view.copy_missing = !there;
        there.then_some(copy)
    }

    pub(super) fn play_copy(&mut self, movie: Source, copy: &Copy) {
        let in_room = self
            .playback()
            .and_then(|p| p.source.as_ref())
            .is_some_and(|room| room.same(&movie));
        let size = std::fs::metadata(&copy.path).map_or(0, |file| file.len());
        self.load(
            &copy.path.to_string_lossy(),
            Media {
                source: Some(file_source(&copy.path, size, Some(&movie))),
                stands_for: in_room.then(|| movie.clone()),
                offer: Some(movie.clone()),
                own_file: Some(copy.path.clone()),
                ..Media::default()
            },
        );
        self.media.timing.delay_sec = copy.delay_sec;
        self.view.copy_missing = false;
        self.share_copy(&movie, size, copy.path.clone());
    }

    /// Checks whether it's the torrent's very file, and shares it if so.
    fn share_copy(&mut self, movie: &Source, size: u64, path: PathBuf) {
        let Source::Torrent {
            magnet,
            file_index,
            file_size,
            ..
        } = movie
        else {
            return;
        };
        self.media.sharing = Some(Sharing::No);
        if *file_size != size {
            return;
        }
        let (number, input) = (self.torrent_number, self.input.clone());
        let done = move |shares| {
            input.send(Input::CopyChecked(number, shares)).ok();
        };
        if let Some(torrents) = self.torrents() {
            torrents.share(magnet.clone(), *file_index as usize, path, done);
            self.media.sharing = Some(Sharing::Checking);
        }
    }

    pub(super) fn copy_checked(&mut self, number: u32, shares: bool) {
        if number == self.torrent_number && self.media.sharing.is_some() {
            self.media.sharing = Some(if shares { Sharing::Shares } else { Sharing::No });
        }
    }

    /// The copy an own one is measured against: whoever plays the torrent's, else the host's.
    fn measured_against(&self) -> Option<(String, f64)> {
        let room = self.view.room.as_ref()?;
        let host = room.members.iter().find(|member| member.is_host);
        match self.media.stands_for.as_ref()? {
            Source::Url { .. } => None,
            Source::File { duration_sec, .. } if !room.is_host => {
                let name = host.map_or("the host".into(), |host| host.name.clone());
                Some((name, (*duration_sec)?))
            }
            Source::File { .. } => None,
            Source::Torrent { .. } => {
                let others = room.members.iter().filter(|m| m.id != room.member_id);
                let lengths: Vec<_> = others
                    .filter_map(|member| {
                        let copy = member.copy?;
                        Some((member, copy.own, copy.duration_sec?))
                    })
                    .collect();
                let torrents = lengths.iter().find(|(_, own, _)| !own);
                let hosts = lengths.iter().find(|(member, ..)| member.is_host);
                torrents
                    .map(|(.., length)| ("the torrent".to_string(), *length))
                    .or(hosts.map(|(member, _, length)| (member.name.clone(), *length)))
            }
        }
    }

    /// Compares an own copy with the room's, and plays a sped-up one at the film's own speed.
    pub(super) fn line_up(&mut self) {
        self.view.copy = None;
        let (Some(path), Some(Source::File { file_size, .. })) =
            (&self.media.own_file, &self.media.source)
        else {
            return;
        };
        // The host's file is what the others go by.
        let hosts = matches!(self.movie(), Some(Source::File { .. }))
            && self.view.room.as_ref().is_none_or(|room| room.is_host);
        if hosts {
            return;
        }
        let name = path.file_name().unwrap_or_default();
        let length = self.media.length;
        let compared = self
            .measured_against()
            .filter(|(_, theirs)| length > 0.0 && *theirs > 0.0)
            .map(|(who, theirs)| Match::new(length, who, theirs));
        let scale = compared.as_ref().map_or(1.0, |compared| compared.scale);
        self.view.copy = Some(CopyView {
            name: name.to_string_lossy().into_owned(),
            size: *file_size,
            delay_sec: self.media.timing.delay_sec,
            compared,
            sharing: self.media.sharing,
        });
        if self.media.timing.scale != scale {
            self.media.timing.scale = scale;
            self.retime();
        }
    }

    /// Moves this person's copy by a step, `way` times.
    pub(super) fn shift_copy(&mut self, way: f64) {
        let Some(movie) = self.movie().map(Source::key) else {
            return;
        };
        let Some(mut copy) = self.copies.of(&movie).cloned() else {
            return;
        };
        let to = (copy.delay_sec + way * DELAY_STEP_SEC).clamp(-MAX_DELAY_SEC, MAX_DELAY_SEC);
        copy.delay_sec = (to * 10.0).round() / 10.0;
        self.media.timing.delay_sec = copy.delay_sec;
        self.copies.set(&movie, Some(copy));
        self.retime();
    }

    fn retime(&mut self) {
        self.view.duration = self.media.timing.to_room(self.media.length);
        self.apply_rate();
        self.retime_subtitles();
        self.apply(false);
    }
}
