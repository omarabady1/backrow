//! Works out how subtitles made for another copy of a movie go with this one, by comparing when
//! their lines are said with a reference that fits: the movie's own subtitles, or where speech is
//! heard in its sound. Handles a late start, another frame rate, and scenes that were cut.

use crate::subtitles::Cue;
use serde::{Deserialize, Serialize};
use std::ops::Range;

/// From when to when, in seconds.
pub type Span = (f64, f64);

/// Places in the movie are told apart this finely.
const GRID: f64 = 0.01;
/// The first look tries offsets this far apart, in places on the grid.
const COARSE: i64 = 5;
/// Subtitles are at most this far off.
const FARTHEST_SEC: f64 = 300.0;
/// Starts this far apart have nothing to do with each other.
const NEAR_SEC: f64 = 0.4;
/// Lines looked at together to find where a part of the movie is.
const GROUP: usize = 60;
/// Fewer lines than this aren't believed to be further than this from the ones beside them.
const FEW: usize = 25;
const FAR_SEC: f64 = 5.0;
/// A line is pressed at most this long after it began, or this long before.
const LATE_SEC: f64 = 6.0;
const EARLY_SEC: f64 = 1.0;
/// Lines this far from the pressed one are compared with what's said there.
const AROUND_SEC: f64 = 150.0;
/// What chance gives is seen by moving them up to this far.
const CHANCE_SEC: f64 = 60.0;
/// The place of a pressed line has to stand out this much. Right ones were all right from 2 on,
/// and a press on some other line gets this far one time in forty.
const CLEAR: f64 = 3.0;
/// Pictures per second movies are released with. Subtitles made at one and played at another
/// drift further off all the time.
const RATES: [f64; 3] = [24000.0 / 1001.0, 24.0, 25.0];

/// What subtitles are compared with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Lines of subtitles that fit.
    Lines,
    /// Moments when a line comes up or goes away, whichever it is.
    Moments,
    /// Stretches of speech.
    Speech,
}

/// What fits the movie, and which parts of the movie it was gathered from.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub kind: Kind,
    pub spans: Vec<Span>,
    pub covers: Vec<Span>,
}

/// From this moment on, in the subtitles' own time sped up or slowed down, lines move this far.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub from: f64,
    pub offset: f64,
    /// Lines from here to the next piece are of a scene this movie doesn't have.
    pub until: Option<f64>,
}

/// How to retime subtitles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alignment {
    /// Times are multiplied by this first.
    pub speed: f64,
    /// Never empty, in order.
    pub pieces: Vec<Piece>,
    /// How far this stands out from what chance gives.
    pub certainty: f64,
}

impl Alignment {
    /// Whether it can be trusted. Subtitles of another movie stay below 11, and right ones are
    /// nearly always above 20 when most of the movie is known.
    pub fn is_certain(&self) -> bool {
        self.certainty >= 12.0
    }

    /// Whether the lines were right already.
    pub fn changes_nothing(&self) -> bool {
        self.speed == 1.0 && self.pieces.iter().all(|piece| piece.offset.abs() < 0.1)
    }

    /// The biggest difference between how far lines move.
    pub fn spread(&self) -> f64 {
        let offsets = self.pieces.iter().map(|piece| piece.offset);
        let highest = offsets.clone().fold(f64::MIN, f64::max);
        highest - offsets.fold(f64::MAX, f64::min)
    }

    /// Where this moment of the subtitles goes.
    pub fn at(&self, moment: f64) -> f64 {
        let moment = moment * self.speed;
        let piece = self.pieces.iter().rev().find(|piece| piece.from <= moment);
        moment
            + piece
                .or(self.pieces.first())
                .map_or(0.0, |piece| piece.offset)
    }

    /// Whether some of these lines go somewhere else than by the other one.
    pub fn differs(&self, other: &Alignment, lines: &[Span]) -> bool {
        lines
            .iter()
            .any(|(from, _)| (self.at(*from) - other.at(*from)).abs() > 0.1)
    }

    /// The lines at their new times. Lines of scenes this movie doesn't have are left out.
    pub fn apply(&self, cues: &[Cue]) -> Vec<Cue> {
        let spans: Vec<Span> = cues.iter().map(|cue| (cue.start, cue.end)).collect();
        let moved = self.moved(&spans).into_iter();
        moved
            .map(|(line, (start, end))| Cue {
                start,
                end,
                ..cues[line].clone()
            })
            .collect()
    }

    /// The same for when lines are said alone.
    pub fn apply_to(&self, lines: &[Span]) -> Vec<Span> {
        self.moved(lines)
            .into_iter()
            .map(|(_, span)| span)
            .collect()
    }

    /// Which lines stay, and when they're said now.
    fn moved(&self, lines: &[Span]) -> Vec<(usize, Span)> {
        let mut moved: Vec<(usize, Span)> = Vec::new();
        for (i, piece) in self.pieces.iter().enumerate() {
            let next = self.pieces.get(i + 1).map(|next| next.from);
            let until = piece.until.or(next).unwrap_or(f64::MAX);
            let part = lines.iter().enumerate().filter(|(_, line)| {
                let start = line.0 * self.speed;
                (i == 0 || start >= piece.from) && start < until
            });
            let before = moved.len();
            let to = |at: f64| at * self.speed + piece.offset;
            moved.extend(part.map(|(line, (from, end))| (line, (to(*from), to(*end)))));
            // One that would still be showing makes room for the next piece.
            if let Some(first) = moved.get(before).map(|(_, span)| span.0)
                && let Some(last) = before.checked_sub(1)
            {
                let end = &mut moved[last].1.1;
                *end = end.min(first);
            }
        }
        moved.retain(|(_, span)| span.1 > span.0.max(0.0));
        for (_, span) in &mut moved {
            span.0 = span.0.max(0.0);
        }
        moved
    }
}

/// How well something said at each moment goes with the reference, evened out so that chance
/// gives 0.
struct Track {
    starts: Vec<f32>,
    ends: Vec<f32>,
    /// Added up from the start, to know any stretch at once.
    inside: Vec<f64>,
    weights: [f64; 3],
}

fn place(at: f64) -> i64 {
    (at / GRID).round() as i64
}

impl Track {
    fn new(reference: &Reference) -> Track {
        let all = reference.spans.iter().chain(&reference.covers);
        let end = all.fold(0.0, |end: f64, span| end.max(span.1));
        let length = place(end) as usize + 1;
        let mut covered = vec![false; length];
        for (from, to) in &reference.covers {
            let (from, to) = (place(*from).max(0) as usize, place(*to).max(0) as usize);
            covered[from.min(length)..to.min(length)].fill(true);
        }
        let mut starts = vec![0f32; length];
        let mut ends = vec![0f32; length];
        let mut said = vec![0f32; length];
        let near = place(NEAR_SEC);
        let peak = |track: &mut Vec<f32>, at: f64| {
            let at = place(at);
            for step in -near..=near {
                if let Some(value) = usize::try_from(at + step)
                    .ok()
                    .and_then(|i| track.get_mut(i))
                {
                    *value = value.max(1.0 - step.abs() as f32 / near as f32);
                }
            }
        };
        for (from, to) in &reference.spans {
            peak(&mut starts, *from);
            peak(&mut ends, *to);
            let (from, to) = (place(*from).max(0) as usize, place(*to).max(0) as usize);
            said[from.min(length)..to.min(length)].fill(1.0);
        }
        for track in [&mut starts, &mut ends, &mut said] {
            let known = || {
                covered
                    .iter()
                    .zip(track.iter())
                    .filter(|(covered, _)| **covered)
            };
            let mean = known().map(|(_, value)| f64::from(*value)).sum::<f64>()
                / known().count().max(1) as f64;
            for (value, covered) in track.iter_mut().zip(&covered) {
                *value = if *covered { *value - mean as f32 } else { 0.0 };
            }
        }
        let mut sum = 0.0;
        let mut inside = vec![0.0];
        inside.extend(said.iter().map(|value| {
            sum += f64::from(*value);
            sum
        }));
        Track {
            starts,
            ends,
            inside,
            weights: match reference.kind {
                Kind::Lines => [0.6, 0.3, 0.3],
                Kind::Moments => [0.6, 0.4, 0.0],
                Kind::Speech => [0.3, 0.2, 1.0],
            },
        }
    }

    /// How well a line from `from` to `to` goes here.
    fn fits(&self, from: i64, to: i64) -> f64 {
        let at = |track: &[f32], i: i64| {
            let value = usize::try_from(i).ok().and_then(|i| track.get(i));
            value.map_or(0.0, |value| f64::from(*value))
        };
        let last = self.inside.len() as i64 - 1;
        let sum = |i: i64| self.inside[i.clamp(0, last) as usize];
        let inside = (sum(to) - sum(from)) / (to - from).max(1) as f64;
        self.weights[0] * at(&self.starts, from)
            + self.weights[1] * at(&self.ends, to)
            + self.weights[2] * inside
    }

    /// Whether the reference says anything about this moment.
    fn knows(&self, at: i64) -> bool {
        usize::try_from(at)
            .ok()
            .and_then(|at| self.starts.get(at))
            .is_some_and(|v| *v != 0.0)
    }

    fn all_fit(&self, lines: &[(i64, i64)], offset: i64) -> f64 {
        let fits = |(from, to): &(i64, i64)| self.fits(from + offset, to + offset);
        lines.iter().map(fits).sum()
    }
}

/// None first, then every way from one of the rates to another.
fn speeds() -> Vec<f64> {
    let mut speeds = vec![1.0];
    for made in RATES {
        speeds.extend(
            RATES
                .iter()
                .filter(|rate| **rate != made)
                .map(|rate| made / rate),
        );
    }
    speeds
}

/// How `lines` go with the reference, or None when there's too little to compare.
pub fn align(lines: &[Span], reference: &Reference) -> Option<Alignment> {
    if lines.len() < 10 || reference.spans.len() < 10 {
        return None;
    }
    let track = Track::new(reference);
    let speeds = speeds();
    let tries: Vec<(f64, Alignment)> = std::thread::scope(|scope| {
        let tries: Vec<_> = speeds
            .into_iter()
            .map(|speed| {
                scope.spawn({
                    let track = &track;
                    move || at_speed(lines, track, speed)
                })
            })
            .collect();
        tries.into_iter().filter_map(|t| t.join().ok()).collect()
    });
    let as_is = tries.first()?.0;
    let best = tries.into_iter().reduce(|best, other| {
        // Another speed has to be clearly better than none.
        let margin = if best.0 == as_is { 1.03 } else { 1.0 };
        if other.0 > best.0 * margin {
            other
        } else {
            best
        }
    });
    best.map(|(_, alignment)| alignment)
}

fn at_speed(lines: &[Span], track: &Track, speed: f64) -> (f64, Alignment) {
    let lines: Vec<(i64, i64)> = lines
        .iter()
        .map(|(from, to)| (place(from * speed), place(to * speed)))
        .collect();
    let farthest = place(FARTHEST_SEC) / COARSE;
    let offsets: Vec<i64> = (-farthest..=farthest).map(|step| step * COARSE).collect();
    let mut whole = vec![0.0; offsets.len()];
    let mut places: Vec<i64> = Vec::new();
    for group in lines.chunks(GROUP) {
        let fits: Vec<f64> = offsets.iter().map(|o| track.all_fit(group, *o)).collect();
        for (sum, fit) in whole.iter_mut().zip(&fits) {
            *sum += fit;
        }
        places.extend(peaks(&fits, 2).iter().map(|i| offsets[*i]));
    }
    let best = peaks(&whole, 4);
    places.extend(best.iter().map(|i| offsets[*i]));
    places.sort_unstable();
    places.dedup_by(|a, b| *a - *b <= COARSE);

    let mut path = best_path(&lines, track, &places);
    leave_out_strays(&mut path);
    let mut total = 0.0;
    let mut runs: Vec<Run> = Vec::new();
    while let from = runs.last().map_or(0, |run| run.lines.end)
        && from < lines.len()
    {
        let rough = path[from];
        let same = path[from..].iter().take_while(|offset| **offset == rough);
        let run = from..from + same.count();
        let near = rough - 2 * COARSE..=rough + 2 * COARSE;
        let fits = near.map(|offset| (track.all_fit(&lines[run.clone()], offset), offset));
        let best = fits.max_by(|a, b| a.0.total_cmp(&b.0));
        let (fit, offset) = best.unwrap_or((0.0, rough));
        total += fit;
        if from > 0 {
            total -= cost(path[from - 1], rough);
        }
        runs.push(Run { lines: run, offset });
    }
    let compared = runs.iter().flat_map(|run| {
        let offset = run.offset;
        lines[run.lines.clone()]
            .iter()
            .filter(move |line| track.knows(line.0 + offset))
    });
    let compared = compared.count() as f64;
    for i in 1..runs.len() {
        let (before, after) = runs.split_at_mut(i);
        clear_up(&lines, track, &mut before[i - 1], &mut after[0]);
    }
    runs.retain(|run| !run.lines.is_empty());
    let at = |line: usize| lines[line].0 as f64 * GRID;
    let pieces = runs.iter().enumerate().map(|(i, run)| Piece {
        from: at(run.lines.start),
        offset: run.offset as f64 * GRID,
        until: runs
            .get(i + 1)
            .filter(|next| next.lines.start > run.lines.end)
            .map(|_| at(run.lines.end)),
    });
    let pieces = pieces.collect();
    let spread = whole.iter().map(|fit| fit * fit).sum::<f64>() / whole.len() as f64;
    // How the lines go together compared with other offsets, times how well each one goes.
    let certainty = total.max(0.0).powi(2) / (spread.sqrt() * compared.sqrt()).max(1e-9);
    (
        total,
        Alignment {
            speed,
            pieces,
            certainty,
        },
    )
}

/// A line the person heard, and pressed in the list.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HeardLine {
    /// When it starts in the subtitles, as they came.
    pub line: f64,
    /// Where the movie's file was when they pressed it.
    pub at: f64,
}

impl HeardLine {
    /// Whether the line begins close enough to the press by this alignment.
    pub fn allows(&self, found: &Alignment) -> bool {
        (-LATE_SEC..=EARLY_SEC).contains(&(found.at(self.line) - self.at))
    }

    /// How `lines` go with what's said around the press, or None when that isn't clear. The press
    /// itself says so much that a few minutes are nearly always enough.
    pub fn align(&self, lines: &[Span], reference: &Reference) -> Option<Alignment> {
        let track = Track::new(reference);
        let mut best: Option<Alignment> = None;
        for speed in speeds() {
            let Some(found) = self.at_speed(lines, &track, speed) else {
                continue;
            };
            // Another speed has to be clearly better than none.
            let margin = if speed == 1.0 { 1.0 } else { 1.1 };
            let most = best.as_ref().map_or(CLEAR, |best| best.certainty * margin);
            if found.certainty >= most {
                best = Some(found);
            }
        }
        best
    }

    /// Its certainty is how far the place stands out from what chance gives there.
    fn at_speed(&self, lines: &[Span], track: &Track, speed: f64) -> Option<Alignment> {
        let by = self.at - self.line * speed;
        let to_place = |at: f64| place(at * speed + by);
        let near = lines
            .iter()
            .map(|(from, to)| (to_place(*from), to_place(*to)))
            .filter(|(from, _)| (from - place(self.at)).abs() < place(AROUND_SEC))
            .filter(|(from, _)| track.knows(*from));
        let near: Vec<(i64, i64)> = near.collect();
        if near.len() < 10 {
            return None;
        }
        let farthest = place(CHANCE_SEC) / COARSE;
        let steps = (-farthest..=farthest).map(|step| step * COARSE);
        let fits: Vec<(i64, f64)> = steps.map(|by| (by, track.all_fit(&near, by))).collect();
        let spread = fits.iter().map(|(_, fit)| fit * fit).sum::<f64>() / fits.len() as f64;
        let in_reach = place(-LATE_SEC)..=place(EARLY_SEC);
        let (more, fit) = fits
            .into_iter()
            .filter(|(by, _)| in_reach.contains(by))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(Alignment {
            speed,
            pieces: vec![Piece {
                from: 0.0,
                offset: by + more as f64 * GRID,
                until: None,
            }],
            certainty: fit / spread.sqrt().max(1e-9),
        })
    }
}

/// The places of the highest values that aren't beside each other.
fn peaks(values: &[f64], most: usize) -> Vec<usize> {
    let mut found: Vec<usize> = Vec::new();
    let apart = place(NEAR_SEC) / COARSE;
    for _ in 0..most {
        let free = (0..values.len())
            .filter(|i| found.iter().all(|f| (*f as i64 - *i as i64).abs() > apart));
        found.extend(free.max_by(|a, b| values[*a].total_cmp(&values[*b])));
    }
    found
}

/// Lines that go together, by their numbers.
struct Run {
    lines: Range<usize>,
    offset: i64,
}

/// Where a scene is missing here, its lines would be said over those of the scenes around it.
/// Leaves out the ones that go with the reference the least, until none are out of order.
fn clear_up(lines: &[(i64, i64)], track: &Track, before: &mut Run, after: &mut Run) {
    let fit = |part: Range<usize>, offset: i64| {
        track.all_fit(&lines[part.clone()], offset) / part.len() as f64
    };
    while !before.lines.is_empty()
        && !after.lines.is_empty()
        && lines[before.lines.end - 1].0 + before.offset
            >= lines[after.lines.start].0 + after.offset
    {
        // A few lines together tell more than one.
        let (first, last) = (after.lines.start, before.lines.end);
        let lasts = last.saturating_sub(4).max(before.lines.start)..last;
        let firsts = first..(first + 4).min(after.lines.end);
        if fit(lasts, before.offset) < fit(firsts, after.offset) {
            before.lines.end -= 1;
        } else {
            after.lines.start += 1;
        }
    }
}

/// A few lines that would go somewhere far from the rest are credits or a sign, which go with
/// nothing here, or a chance likeness. They stay with the lines beside them.
fn leave_out_strays(path: &mut [i64]) {
    let mut from = 0;
    while from < path.len() {
        let same = path[from..]
            .iter()
            .take_while(|p| **p == path[from])
            .count();
        let to = from + same;
        let before = from.checked_sub(1).map(|i| path[i]);
        let beside = before.or(path.get(to).copied());
        if let Some(beside) = beside
            && same < FEW
            && (beside - path[from]).abs() > place(FAR_SEC)
        {
            path[from..to].fill(beside);
        }
        from = to;
    }
}

/// What a change of offset has to be worth. Scenes are cut now and then, and few are long.
fn cost(from: i64, to: i64) -> f64 {
    if from == to {
        return 0.0;
    }
    10.0 + (to - from).abs() as f64 * GRID / 10.0
}

/// The offset for each line that fits best, all changes of offset considered.
fn best_path(lines: &[(i64, i64)], track: &Track, places: &[i64]) -> Vec<i64> {
    let mut sums = vec![0.0; places.len()];
    let mut came_from: Vec<Vec<usize>> = Vec::with_capacity(lines.len());
    let highest = |sums: &[f64]| {
        let all = 0..sums.len();
        all.max_by(|a, b| sums[*a].total_cmp(&sums[*b]))
            .unwrap_or(0)
    };
    for (from, to) in lines {
        let before = sums.clone();
        let mut steps = Vec::with_capacity(places.len());
        for (i, place) in places.iter().enumerate() {
            let from_there = |j: usize| before[j] - cost(places[j], *place);
            let all = 0..places.len();
            let best = all.max_by(|a, b| from_there(*a).total_cmp(&from_there(*b)));
            let best = best
                .filter(|best| from_there(*best) > before[i])
                .unwrap_or(i);
            steps.push(best);
            sums[i] = from_there(best) + track.fits(from + place, to + place);
        }
        came_from.push(steps);
    }
    let mut at = highest(&sums);
    let mut path: Vec<i64> = Vec::with_capacity(lines.len());
    for steps in came_from.iter().rev() {
        path.push(places[at]);
        at = steps[at];
    }
    path.reverse();
    path
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Lines at uneven times, the same for the same seed.
    pub fn movie(seed: u64, count: usize) -> Vec<Span> {
        let mut random = seed;
        let mut next = |most: f64| {
            random = random
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (random >> 33) as f64 / (1u64 << 31) as f64 * most
        };
        let mut at = 30.0;
        let line = |_| {
            at += 0.3 + next(2.0) + if next(1.0) < 0.1 { next(40.0) } else { 0.0 };
            let from = at;
            at += 1.0 + next(3.0);
            (from, at)
        };
        (0..count).map(line).collect()
    }

    fn reference(kind: Kind, spans: Vec<Span>) -> Reference {
        let end = spans.last().map_or(0.0, |last| last.1);
        Reference {
            kind,
            spans,
            covers: vec![(0.0, end + 60.0)],
        }
    }

    pub fn moved(lines: &[Span], speed: f64, by: f64) -> Vec<Span> {
        lines
            .iter()
            .map(|(from, to)| (from * speed + by, to * speed + by))
            .collect()
    }

    fn cues(lines: &[Span]) -> Vec<Cue> {
        let cue = |(start, end): &Span| Cue {
            start: *start,
            end: *end,
            lines: Vec::new(),
            top: false,
        };
        lines.iter().map(cue).collect()
    }

    #[test]
    fn finds_a_late_start_and_another_speed() {
        let lines = movie(1, 500);
        for kind in [Kind::Lines, Kind::Speech] {
            for (speed, by) in [
                (1.0, 0.0),
                (1.0, 12.4),
                (25.0 / RATES[0], -7.3),
                (RATES[0] / 24.0, 100.0),
            ] {
                let found = align(&lines, &reference(kind, moved(&lines, speed, by))).unwrap();
                assert!(found.is_certain(), "{kind:?} {speed} {by}: {found:?}");
                assert!((found.speed - speed).abs() < 1e-9 && found.pieces.len() == 1);
                assert!((found.pieces[0].offset - by).abs() < 0.03, "{found:?}");
                assert_eq!(found.changes_nothing(), (speed, by) == (1.0, 0.0));
            }
        }
    }

    #[test]
    fn finds_what_was_cut() {
        let lines = movie(2, 600);
        // This copy misses the scene of lines 200 to 230, and has an ad after line 400.
        let gone = lines[230].0 - lines[200].0;
        let mut here = lines[..200].to_vec();
        here.extend(moved(&lines[230..400], 1.0, -gone));
        here.extend(moved(&lines[400..], 1.0, 90.0 - gone));
        let found = align(&lines, &reference(Kind::Lines, here.clone())).unwrap();
        assert!(found.is_certain());
        assert_eq!(found.pieces.len(), 3, "{found:?}");
        let timed = found.apply(&cues(&lines));
        assert!(timed.is_sorted_by(|a, b| a.start <= b.start));
        let fits = |span: &&Span| timed.iter().any(|cue| (cue.start - span.0).abs() < 0.05);
        assert!(here.iter().filter(fits).count() > here.len() - 5);
        // The missing scene's lines aren't said over the next one.
        assert!(
            timed.len() < here.len() + 10,
            "{} {}",
            timed.len(),
            here.len()
        );
    }

    #[test]
    fn goes_by_moments_alone() {
        let lines = movie(3, 400);
        let here = moved(&lines, 1.0, 5.0);
        let moments = here
            .iter()
            .flat_map(|(from, to)| [(*from, *from), (*to, *to)]);
        let found = align(&lines, &reference(Kind::Moments, moments.collect())).unwrap();
        assert!(found.is_certain());
        assert!((found.pieces[0].offset - 5.0).abs() < 0.03, "{found:?}");
    }

    #[test]
    fn goes_by_a_part_of_the_movie() {
        let lines = movie(4, 900);
        let here = moved(&lines, 1.0, -3.0);
        let covers = vec![(600.0, 780.0), (1500.0, 1680.0), (2400.0, 2580.0)];
        let known = |span: &Span| {
            covers
                .iter()
                .any(|part| span.0 >= part.0 && span.1 <= part.1)
        };
        let spans = here.into_iter().filter(known).collect();
        let found = align(
            &lines,
            &Reference {
                kind: Kind::Speech,
                spans,
                covers,
            },
        )
        .unwrap();
        assert!(found.is_certain(), "{found:?}");
        assert!((found.at(100.0) - 97.0).abs() < 0.05, "{found:?}");
    }

    #[test]
    fn goes_by_a_line_that_was_heard() {
        let lines = movie(6, 900);
        for (speed, by) in [(1.0, -40.0), (25.0 / RATES[0], 7.0)] {
            // Two parts of the movie were listened to, and that's too little by itself.
            let covers = vec![(1080.0, 1440.0)];
            let known = |span: &Span| span.0 >= 1080.0 && span.1 <= 1440.0;
            let spans = moved(&lines, speed, by).into_iter().filter(known);
            let reference = Reference {
                kind: Kind::Speech,
                spans: spans.collect(),
                covers,
            };
            let real = |line: f64| line * speed + by;
            let line = lines.iter().find(|line| real(line.0) > 1300.0).unwrap().0;
            for late in [-0.5, 0.2, 1.0, 5.0] {
                let heard = HeardLine {
                    line,
                    at: real(line) + late,
                };
                let found = heard.align(&lines, &reference).unwrap();
                assert_eq!(found.speed, speed);
                let off = found.at(line) - real(line);
                assert!(off.abs() < 0.05 && heard.allows(&found), "{late}: {off}");
            }
            // Another line than the one that was said.
            let heard = HeardLine {
                line: lines[100].0,
                at: real(line),
            };
            assert_eq!(heard.align(&lines, &reference), None);
            let found = align(&lines, &reference).unwrap();
            assert!(!heard.allows(&found));
        }
    }

    #[test]
    fn makes_nothing_of_another_movie() {
        for seed in 10..14 {
            let found = align(&movie(5, 700), &reference(Kind::Lines, movie(seed, 650)));
            assert!(!found.unwrap().is_certain());
            let found = align(&movie(5, 700), &reference(Kind::Speech, movie(seed, 650)));
            assert!(!found.unwrap().is_certain());
        }
        assert_eq!(
            align(&movie(5, 5), &reference(Kind::Lines, movie(5, 5))),
            None
        );
        assert_eq!(
            align(&movie(5, 50), &reference(Kind::Lines, Vec::new())),
            None
        );
    }

    #[test]
    fn tells_which_timings_differ() {
        let one = |offset, from| Alignment {
            speed: 1.0,
            pieces: vec![
                Piece {
                    from: 0.0,
                    offset: 1.0,
                    until: None,
                },
                Piece {
                    from,
                    offset,
                    until: None,
                },
            ],
            certainty: 50.0,
        };
        let lines = [(10.0, 11.0), (20.0, 21.0)];
        assert!(!one(1.05, 15.0).differs(&one(1.0, 15.0), &lines));
        assert!(one(1.5, 15.0).differs(&one(1.0, 15.0), &lines));
        assert!(!one(1.5, 25.0).differs(&one(1.0, 25.0), &lines));
        assert_eq!(one(3.0, 15.0).spread(), 2.0);
    }
}
