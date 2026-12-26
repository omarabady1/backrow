//! Times subtitles through others for the same movie. A few minutes of sound are often too little
//! to place one file, while another file, whose lines go better with the speech, is placed already.
//! The same lines are said in both, whatever the language, so the one leads to the other.

use crate::align::{Alignment, Kind, Reference, Span, align};
use crate::subtitles::Language;

/// So many that are placed already are compared with at most.
const MOST_COMPARED: usize = 4;
/// Two ways to place the same lines agree when they're this close.
const AGREES_SEC: f64 = 0.35;
/// One that goes this well with the speech can be trusted without a second one.
pub const SURE: f64 = 25.0;
/// Lines of the same version of the movie go together at least this well. With less, it may be a
/// version that was cut anew, where only some parts go together.
const CLOSE: f64 = 30.0;
/// What the sound itself says about the chosen ones counts from here on.
const HINT: f64 = 5.0;

/// Other subtitles for the movie, in any language.
#[derive(Clone, Debug, PartialEq)]
pub struct Other {
    pub id: String,
    /// One in the same language could be shown instead of the chosen ones.
    pub language: Option<Language>,
    pub lines: Vec<Span>,
}

/// What the others say about the chosen ones.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Fits(Alignment),
    /// Others fit the movie, and these go with none of them.
    FitsNot,
    Unsure,
}

struct Placed {
    other: Other,
    /// How it goes with the speech, if that's certain.
    by_sound: Option<Alignment>,
    /// How many parts of the movie had been listened to for that.
    heard: usize,
}

#[derive(Default)]
pub struct Others(Vec<Placed>);

impl Others {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Takes in more of them. The same lines under another name say nothing new.
    pub fn add(&mut self, others: Vec<Other>) {
        for other in others {
            let is_known = |known: &Placed| {
                known.other.id == other.id
                    || known.other.language == other.language
                        && is_same(&known.other.lines, &other.lines)
            };
            if !self.0.iter().any(is_known) {
                self.0.push(Placed {
                    other,
                    by_sound: None,
                    heard: 0,
                });
            }
        }
    }

    /// Places each by the speech heard so far.
    pub fn listen(&mut self, speech: &Reference) {
        let heard = speech.covers.len();
        for placed in self.0.iter_mut().filter(|placed| placed.heard != heard) {
            placed.heard = heard;
            let found = align(&placed.other.lines, speech);
            placed.by_sound = found.filter(Alignment::is_certain);
        }
    }

    /// The ones that go best with the speech, first the best.
    fn best(&self, but: &str) -> Vec<(&Placed, &Alignment)> {
        let placed = self.0.iter().filter(|placed| placed.other.id != but);
        let mut placed: Vec<_> = placed
            .filter_map(|placed| Some((placed, placed.by_sound.as_ref()?)))
            .collect();
        placed.sort_by(|a, b| b.1.certainty.total_cmp(&a.1.certainty));
        placed.truncate(MOST_COMPARED);
        placed
    }

    /// Times the chosen `lines` through the others. `by_sound` is what the speech says about them,
    /// even if that's not certain, and `heard` the parts of the movie that were listened to.
    pub fn judge(
        &self,
        id: &str,
        lines: &[Span],
        by_sound: Option<&Alignment>,
        heard: &[Span],
    ) -> Verdict {
        let best = self.best(id);
        // How these go with the movie by each of them, and how sure that one is.
        let through: Vec<Option<(Alignment, f64)>> = best
            .iter()
            .map(|(placed, alignment)| {
                let found = align(lines, &as_reference(&placed.other.lines, alignment));
                let found = found.filter(Alignment::is_certain);
                found.map(|found| (found, alignment.certainty))
            })
            .collect();
        let hint = by_sound.filter(|hint| hint.certainty >= HINT);
        let votes = |found: &Alignment| {
            let others = through.iter().flatten().map(|(other, _)| other);
            // It agrees with itself.
            others
                .chain(hint)
                .filter(|other| agree(found, other, lines, heard))
                .count()
        };
        let found: Vec<&(Alignment, f64)> = through.iter().flatten().collect();
        // The others may be of another cut, in parts of the movie that nobody heard yet. The one
        // that goes best with these is the likeliest to be of the same.
        let trusted = found
            .iter()
            .filter(|(found, _)| found.certainty >= CLOSE)
            .filter(|(found, certainty)| *certainty >= SURE || votes(found) >= 2);
        let closest = trusted.max_by(|a, b| a.0.certainty.total_cmp(&b.0.certainty));
        if let Some((found, _)) = closest {
            return Verdict::Fits(found.clone());
        }
        if !found.is_empty() {
            return Verdict::Unsure;
        }
        // Two that go together, and not with these.
        let agreed = best.iter().enumerate().any(|(i, (placed, alignment))| {
            best[..i].iter().any(|(other, others)| {
                let reference = as_reference(&other.other.lines, others);
                let through = align(&placed.other.lines, &reference);
                through
                    .filter(Alignment::is_certain)
                    .is_some_and(|through| agree(&through, alignment, &placed.other.lines, heard))
            })
        });
        if agreed {
            Verdict::FitsNot
        } else {
            Verdict::Unsure
        }
    }
}

impl Others {
    /// One in this language that fits the movie.
    pub fn instead_of(&self, id: &str, language: Language, heard: &[Span]) -> Option<String> {
        let mut same = self
            .0
            .iter()
            .filter(|placed| placed.other.id != id && placed.other.language == Some(language));
        let fits = same.find(|placed| {
            let Other { id, lines, .. } = &placed.other;
            placed.by_sound.is_some()
                || matches!(self.judge(id, lines, None, heard), Verdict::Fits(_))
        });
        fits.map(|placed| placed.other.id.clone())
    }
}

/// These lines at their right times, to compare others with.
fn as_reference(lines: &[Span], alignment: &Alignment) -> Reference {
    let spans = alignment.apply_to(lines);
    let end = spans.last().map_or(0.0, |last| last.1);
    Reference {
        kind: Kind::Lines,
        spans,
        covers: vec![(0.0, end + 60.0)],
    }
}

/// Whether both put most lines that are said in the parts listened to at the same time. What they
/// say about the rest of the movie is a guess still.
fn agree(a: &Alignment, b: &Alignment, lines: &[Span], heard: &[Span]) -> bool {
    let is_heard = |at: f64| heard.iter().any(|(from, to)| (*from..=*to).contains(&at));
    let mut near = 0;
    let mut all = 0;
    for (from, _) in lines {
        let (a, b) = (a.at(*from), b.at(*from));
        if is_heard(a) || is_heard(b) {
            all += 1;
            near += usize::from((a - b).abs() < AGREES_SEC);
        }
    }
    all > 0 && near * 2 > all
}

/// Whether the lines come at the same times, or all as much later.
fn is_same(a: &[Span], b: &[Span]) -> bool {
    let (Some(first), Some(other)) = (a.first(), b.first()) else {
        return a.is_empty() && b.is_empty();
    };
    let apart = other.0 - first.0;
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(a, b)| (b.0 - a.0 - apart).abs() < 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::align::tests::{moved, movie};

    fn other(id: &str, language: Option<Language>, lines: Vec<Span>) -> Other {
        Other {
            id: id.into(),
            language,
            lines,
        }
    }

    /// What's heard of these lines from one moment to another. Speech comes a little earlier or
    /// later than the lines, and in other pieces.
    fn heard(lines: &[Span], from: f64, to: f64) -> Reference {
        Reference {
            kind: Kind::Speech,
            spans: lines
                .iter()
                .copied()
                .filter(|line| line.0 >= from && line.1 <= to)
                .collect(),
            covers: vec![(from, to)],
        }
    }

    /// Someone else's lines for the same movie: some said as one, some left out.
    fn retold(lines: &[Span], every: usize) -> Vec<Span> {
        let mut told: Vec<Span> = Vec::new();
        for (i, line) in lines.iter().enumerate() {
            match i % every {
                0 => {}
                1 if !told.is_empty() => told.last_mut().unwrap().1 = line.1,
                _ => told.push(*line),
            }
        }
        told
    }

    #[test]
    fn times_the_chosen_ones_through_others() {
        let said = movie(21, 700);
        let speech = heard(&said, 0.0, 400.0);
        let chosen = moved(&retold(&said, 7), 1.0, -9.0);
        let mut others = Others::default();
        assert_eq!(
            others.judge("mine", &chosen, None, &speech.covers),
            Verdict::Unsure
        );
        others.add(vec![
            other("a", Some(Language::English), moved(&said, 1.0, 4.0)),
            other("b", None, moved(&retold(&said, 9), 1.0, -31.5)),
        ]);
        others.listen(&speech);
        let verdict = others.judge("mine", &chosen, None, &speech.covers);
        let Verdict::Fits(found) = verdict else {
            panic!("{verdict:?}");
        };
        // In the parts nobody heard yet too.
        for at in [100.0, 1500.0] {
            assert!((found.at(at) - at - 9.0).abs() < 0.1, "{found:?}");
        }
    }

    #[test]
    fn changes_to_others_for_the_same_movie() {
        let said = movie(22, 700);
        let speech = heard(&said, 0.0, 900.0);
        let chosen = movie(23, 650);
        let mut others = Others::default();
        others.add(vec![
            other("a", Some(Language::English), moved(&said, 1.0, 4.0)),
            other("b", None, retold(&said, 9)),
            other("wrong too", Some(Language::Arabic), movie(24, 650)),
            other("right", Some(Language::Arabic), retold(&said, 8)),
        ]);
        others.listen(&speech);
        let covers = &speech.covers;
        assert_eq!(
            others.judge("mine", &chosen, None, covers),
            Verdict::FitsNot
        );
        let instead = |language| others.instead_of("mine", language, covers);
        assert_eq!(instead(Language::Arabic), Some("right".into()));
        assert_eq!(others.instead_of("a", Language::English, covers), None);
    }

    #[test]
    fn needs_a_second_one_that_agrees() {
        let said = movie(25, 700);
        let chosen = moved(&retold(&said, 7), 1.0, -9.0);
        let covers = [(0.0, 400.0)];
        let mut others = Others::default();
        others.add(vec![other("a", None, said)]);
        let by_sound = |offset, certainty| Alignment {
            speed: 1.0,
            pieces: vec![crate::align::Piece {
                from: 0.0,
                offset,
                until: None,
            }],
            certainty,
        };
        others.0[0].by_sound = Some(by_sound(0.0, 14.0));
        let judge = |others: &Others, hint: Option<Alignment>| {
            others.judge("mine", &chosen, hint.as_ref(), &covers)
        };
        assert_eq!(judge(&others, None), Verdict::Unsure);
        assert_eq!(judge(&others, Some(by_sound(140.0, 8.0))), Verdict::Unsure);
        // What the sound says about the chosen ones is no proof, but here it's the same.
        let agrees = judge(&others, Some(by_sound(9.0, 8.0)));
        assert!(matches!(agrees, Verdict::Fits(_)));
        others.0[0].by_sound = Some(by_sound(0.0, 40.0));
        assert!(matches!(judge(&others, None), Verdict::Fits(_)));
    }

    #[test]
    fn takes_the_same_lines_in_once() {
        let lines = movie(26, 50);
        let mut others = Others::default();
        others.add(vec![
            other("a", None, lines.clone()),
            other("b", None, moved(&lines, 1.0, 12.0)),
            other("a", None, movie(27, 50)),
            other("c", Some(Language::Arabic), lines.clone()),
            other("d", None, movie(28, 50)),
        ]);
        let ids: Vec<_> = others.0.iter().map(|placed| &*placed.other.id).collect();
        assert_eq!(ids, ["a", "c", "d"]);
    }
}
