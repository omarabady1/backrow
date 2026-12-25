//! Following the room's clock and position.

use crate::protocol::{LastAction, Playback, Status};
use std::collections::VecDeque;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Below this much drift, nothing is corrected.
pub const DRIFT_IGNORE_SEC: f64 = 0.3;
/// Beyond this much, the player seeks instead of changing speed.
pub const DRIFT_SEEK_SEC: f64 = 2.0;
const CATCH_UP_RATE: f64 = 1.05;
const SLOW_DOWN_RATE: f64 = 0.95;

/// This PC's clock, in ms.
pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Where the movie should be at `server_now` (ms on the room's clock).
pub fn expected_position(state: &Playback, server_now: f64) -> f64 {
    if state.status != Status::Playing {
        return state.position_sec;
    }
    state.position_sec + (server_now - state.updated_at).max(0.0) / 1000.0
}

/// How long ago a moment was, for people: "3 hours ago".
pub fn ago(at_ms: f64) -> String {
    let minutes = ((now_ms() - at_ms) / 60_000.0).max(0.0) as u64;
    let (n, what) = match minutes {
        0..=1 => return "just now".into(),
        2..60 => (minutes, "minute"),
        60..1440 => (minutes / 60, "hour"),
        _ => (minutes / 1440, "day"),
    };
    format!("{n} {what}{} ago", if n == 1 { "" } else { "s" })
}

/// How long the room gets to answer.
const PATIENCE: Duration = Duration::from_secs(3);

/// Where someone asked the room to go. The playhead stays there until the room answers, and a place
/// picked in the meantime is asked for after that.
pub struct Aim {
    pub to: f64,
    asked: f64,
    since: Instant,
}

impl Aim {
    pub fn new(to: f64) -> Self {
        Self {
            to,
            asked: to,
            since: Instant::now(),
        }
    }

    pub fn is_lost(&self) -> bool {
        self.since.elapsed() > PATIENCE
    }

    /// What's still to be asked for, once the room did `action`.
    pub fn left_over(self, action: Option<&LastAction>) -> Option<f64> {
        let kind = action.map_or("", |action| action.kind.as_str());
        let is_there = kind == "seek"
            && self.to == self.asked
            && action.is_some_and(|action| (action.position_sec - self.asked).abs() < 0.01);
        // Another movie has other places.
        (!is_there && kind != "source").then_some(self.to)
    }
}

/// What someone asked the room for with the play button. This PC does it at once, and keeps to it
/// until the room answers.
pub struct Wish {
    pub play: bool,
    since: Instant,
}

impl Wish {
    pub fn new(play: bool) -> Self {
        Self {
            play,
            since: Instant::now(),
        }
    }

    pub fn is_lost(&self) -> bool {
        self.since.elapsed() > PATIENCE
    }

    /// Whether it's still to be asked for, now that an action of this kind left the room at
    /// `status`.
    pub fn is_left(&self, status: Status, kind: &str) -> bool {
        // The movie it was about is over.
        if matches!(kind, "source" | "stop") {
            return false;
        }
        let is_on = matches!(status, Status::Playing | Status::Waiting);
        self.play != is_on
    }
}

/// How much of the movie has to be ready ahead before everyone goes on, after a copy ran out of it
/// once, twice and so on. One that arrives too slowly would else stop the room every few seconds.
const AHEAD_SEC: [f64; 4] = [5.0, 10.0, 20.0, 30.0];
/// A copy that didn't run out for this long keeps up.
const KEEPS_UP: Duration = Duration::from_secs(120);

/// How often the movie stopped here because the rest hadn't arrived.
#[derive(Default)]
pub struct RanOut {
    times: usize,
    last: Option<Instant>,
}

impl RanOut {
    pub fn again(&mut self) {
        if self.last.is_some_and(|last| last.elapsed() > KEEPS_UP) {
            self.times = 0;
        }
        self.times += 1;
        self.last = Some(Instant::now());
    }

    /// How many seconds have to be ready before going on. None for a copy that never ran out.
    pub fn needs(&self) -> Option<f64> {
        let last = self.times.checked_sub(1)?;
        Some(AHEAD_SEC[last.min(AHEAD_SEC.len() - 1)])
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Correction {
    None,
    Rate(f64),
    Seek,
}

pub fn drift_correction(expected: f64, actual: f64) -> Correction {
    let drift = expected - actual;
    if drift.abs() < DRIFT_IGNORE_SEC {
        Correction::None
    } else if drift.abs() > DRIFT_SEEK_SEC {
        Correction::Seek
    } else if drift > 0.0 {
        Correction::Rate(CATCH_UP_RATE)
    } else {
        Correction::Rate(SLOW_DOWN_RATE)
    }
}

/// Estimates how far the room's clock is from this PC's. The sample with the shortest round
/// trip is the most accurate one, so it's the one used.
pub struct ClockSync {
    samples: VecDeque<(f64, f64)>,
    keep: usize,
}

impl Default for ClockSync {
    fn default() -> Self {
        Self::new(8)
    }
}

impl ClockSync {
    pub fn new(keep: usize) -> Self {
        Self {
            samples: VecDeque::new(),
            keep,
        }
    }

    pub fn add_sample(&mut self, sent: f64, server: f64, received: f64) {
        self.samples
            .push_back((received - sent, server - (sent + received) / 2.0));
        if self.samples.len() > self.keep {
            self.samples.pop_front();
        }
    }

    fn best(&self) -> Option<(f64, f64)> {
        self.samples
            .iter()
            .copied()
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    pub fn offset(&self) -> f64 {
        self.best().map_or(0.0, |(_, offset)| offset)
    }

    pub fn round_trip(&self) -> Option<f64> {
        self.best().map(|(round_trip, _)| round_trip)
    }
}

pub fn format_time(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(status: Status) -> Playback {
        Playback {
            status,
            position_sec: 100.0,
            updated_at: 10_000.0,
            version: 3,
            source: None,
            last_action: None,
        }
    }

    #[test]
    fn position_advances_only_while_playing() {
        assert_eq!(expected_position(&state(Status::Playing), 12_500.0), 102.5);
        for status in [Status::Paused, Status::Waiting, Status::Idle] {
            assert_eq!(expected_position(&state(status), 99_999.0), 100.0);
        }
        // Never backwards when the clocks disagree slightly.
        assert_eq!(expected_position(&state(Status::Playing), 9_900.0), 100.0);
    }

    #[test]
    fn corrects_drift() {
        assert_eq!(drift_correction(100.0, 100.2), Correction::None);
        assert_eq!(drift_correction(100.0, 99.5), Correction::Rate(1.05));
        assert_eq!(drift_correction(100.0, 101.0), Correction::Rate(0.95));
        assert_eq!(drift_correction(100.0, 103.0), Correction::Seek);
        assert_eq!(drift_correction(100.0, 97.0), Correction::Seek);
    }

    #[test]
    fn waits_for_more_each_time_it_runs_out() {
        let mut ran_out = RanOut::default();
        assert_eq!(ran_out.needs(), None);
        let needs = [5.0, 10.0, 20.0, 30.0, 30.0].map(|needs| {
            ran_out.again();
            (ran_out.needs(), Some(needs))
        });
        assert!(needs.iter().all(|(is, should)| is == should), "{needs:?}");
        // It kept up for a while since.
        ran_out.last = Instant::now().checked_sub(KEEPS_UP + Duration::from_secs(1));
        ran_out.again();
        assert_eq!(ran_out.needs(), Some(5.0));
    }

    #[test]
    fn clock_uses_the_shortest_round_trip() {
        let mut clock = ClockSync::default();
        clock.add_sample(0.0, 5_050.0, 100.0);
        clock.add_sample(1_000.0, 6_030.0, 1_020.0);
        clock.add_sample(2_000.0, 7_500.0, 2_400.0);
        assert_eq!(clock.offset(), 5_020.0);
        assert_eq!(clock.round_trip(), Some(20.0));
    }

    #[test]
    fn clock_forgets_old_samples() {
        let mut clock = ClockSync::new(2);
        clock.add_sample(0.0, 0.0, 1.0);
        clock.add_sample(0.0, 100.0, 50.0);
        clock.add_sample(0.0, 200.0, 60.0);
        assert_eq!(clock.round_trip(), Some(50.0));
    }

    #[test]
    fn formats_movie_times() {
        assert_eq!(format_time(0.0), "0:00");
        assert_eq!(format_time(2470.9), "41:10");
        assert_eq!(format_time(3723.0), "1:02:03");
    }

    #[test]
    fn asks_again_for_a_place_the_room_did_not_go_to() {
        let did = |kind: &str, position_sec| LastAction {
            kind: kind.into(),
            name: None,
            position_sec,
        };
        assert_eq!(Aim::new(60.0).left_over(Some(&did("seek", 60.0))), None);
        // Someone paused first, so the room dropped it.
        let left = Aim::new(60.0).left_over(Some(&did("pause", 10.0)));
        assert_eq!(left, Some(60.0));
        // Picked another place before the answer to the first.
        let mut aim = Aim::new(60.0);
        aim.to = 90.0;
        assert_eq!(aim.left_over(Some(&did("seek", 60.0))), Some(90.0));
        // Another movie began.
        assert_eq!(Aim::new(60.0).left_over(Some(&did("source", 0.0))), None);
    }

    #[test]
    fn asks_again_to_play_or_pause_until_the_room_does() {
        let (play, pause) = (Wish::new(true), Wish::new(false));
        assert!(!play.is_left(Status::Playing, "play"));
        assert!(!pause.is_left(Status::Paused, "pause"));
        // The answer to a seek just before it.
        assert!(pause.is_left(Status::Playing, "seek"));
        assert!(play.is_left(Status::Paused, "pause"));
        // It plays once everyone has the movie.
        assert!(!play.is_left(Status::Waiting, "play"));
        assert!(pause.is_left(Status::Waiting, "wait"));
        // Another movie began, or this one was stopped.
        assert!(!pause.is_left(Status::Idle, "source"));
        assert!(!play.is_left(Status::Idle, "stop"));
    }
}
