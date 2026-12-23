//! Following the room's clock and position: the same rules as `shared/src/playback.ts`.

use crate::protocol::{Playback, Status};
use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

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
}
