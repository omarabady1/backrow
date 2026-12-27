//! A picture that fills a screen of another shape than its own, as a phone's: its edges are cut
//! off. Subtitles stay on screen, whatever kind they are.

use super::{Track, Worker};

/// Whether the chosen subtitles are pictures. mpv places those by the movie's picture only, never
/// by the window.
fn are_pictures(tracks: &[Track]) -> bool {
    let shown = tracks.iter().find(|t| t.kind == "sub" && t.selected);
    let codec = shown.and_then(|track| track.codec.as_deref());
    codec.is_some_and(|codec| {
        ["pgs", "dvd", "dvb", "xsub"]
            .iter()
            .any(|kind| codec.contains(kind))
    })
}

/// Where subtitles go, in percent of the way down, when they'd be at `place` in a picture that's
/// whole. `below` is the part of the picture that's cut off under the screen.
fn place_in(place: f64, below: Option<f64>, tracks: &[Track]) -> f64 {
    match below {
        Some(below) if are_pictures(tracks) => (place - below * 100.0).max(0.0),
        _ => place,
    }
}

impl Worker {
    /// Fills the screen, which cuts off this part of the picture at the bottom and as much at the
    /// top. `Some(0.0)` cuts off its sides instead, and None shows all of it.
    pub(super) fn fill(&mut self, below: Option<f64>) {
        let below = below.map(|part| part.clamp(0.0, 0.5));
        if self.filled == below {
            return;
        }
        self.filled = below;
        let part = if below.is_some() { "1" } else { "0" };
        self.mpv.set("panscan", part).ok();
        // Subtitles in the movie's file can have places of their own, by the picture.
        let by_window = if below.is_some() { "yes" } else { "no" };
        self.mpv.set("sub-ass-force-margins", by_window).ok();
        self.apply_look();
    }

    /// The same, for how the subtitles look now.
    pub(super) fn place_filled(&self, place: f64) -> f64 {
        place_in(place, self.filled, &self.view.tracks)
    }

    /// Its width by its height came, or changed.
    pub(super) fn take_size(&mut self, wide: bool, pixels: i64) {
        let size = &mut self.picture;
        *(if wide { &mut size.0 } else { &mut size.1 }) = pixels;
        if size.0 > 0 && size.1 > 0 {
            self.view.shape = Some(size.0 as f64 / size.1 as f64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tracks(codec: &str) -> Vec<Track> {
        serde_json::from_value(json!([
            { "id": 1, "type": "video", "codec": "h264", "selected": true },
            { "id": 1, "type": "sub", "codec": "dvd_subtitle" },
            { "id": 2, "type": "sub", "codec": codec, "selected": true },
        ]))
        .unwrap()
    }

    #[test]
    fn subtitles_that_are_pictures_come_up_by_what_is_cut_off() {
        let pictures = tracks("hdmv_pgs_subtitle");
        assert_eq!(place_in(100.0, Some(0.1), &pictures), 90.0);
        assert_eq!(place_in(100.0, None, &pictures), 100.0);
        // Text goes by the window already.
        assert_eq!(place_in(100.0, Some(0.1), &tracks("subrip")), 100.0);
        assert_eq!(place_in(100.0, Some(0.1), &[]), 100.0);
    }
}
