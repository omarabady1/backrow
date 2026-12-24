//! What was started on this PC and not finished, for the top of Home: a movie to carry on with, or
//! the next episode of a show. Kept in watching.json.

use crate::addon_parse::{Card, Day, Details, Episode};
use crate::addons::write_whole;
use crate::browse::watch_episode;
use crate::catalog::episode_after;
use crate::parties::Party;
use crate::playing::{PlayingTitle, Show, Titles, Watch};
use crate::protocol::Source;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const MOST: usize = 40;
/// Something that was only looked at isn't worth carrying on with.
const STARTED_SEC: f64 = 60.0;
/// The same for a party from before this was kept. Many of those were only tries.
const OLD_PARTY_STARTED_SEC: f64 = 5.0 * 60.0;
/// Past this part of it only the credits are left.
const FINISHED: f64 = 0.92;

/// The episode after a finished one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Next {
    pub watch: Watch,
    pub season: u32,
    pub episode: u32,
    pub picture: Option<String>,
}

/// What an addon said about it, kept so that Home opens with it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Known {
    pub name: Option<String>,
    pub picture: Option<String>,
    /// The movie's or show's own, for when there's none of the episode.
    pub wide: Option<String>,
    /// Season and episode.
    pub number: Option<(u32, u32)>,
    pub next: Option<Next>,
}

/// A movie, or the episode of a show that was watched last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Watched {
    pub source: Source,
    /// What it was chosen as. None when that happened on another PC, or it's only a file or link.
    pub title: Option<PlayingTitle>,
    pub position_sec: f64,
    /// None until it's known, for a party from before this was kept.
    pub length_sec: Option<f64>,
    /// The party it was watched in, whether this PC hosted that, and who else was there.
    pub party: Option<String>,
    pub hosted: bool,
    pub friends: Vec<String>,
    #[serde(default)]
    pub known: Known,
}

/// What there's to do with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer<'a> {
    /// Carry on: this part of it is behind, and this many seconds are left.
    Rest(f64, f64),
    Next(&'a Next),
}

impl Watched {
    /// Its kind and id, as addons know them.
    fn reference(&self) -> Option<(&str, &str)> {
        let own = self.title.as_ref();
        let own = own.and_then(|title| Some((title.kind.as_str(), title.id.as_deref()?)));
        own.or_else(|| {
            let about = self.source.about()?;
            Some((&about.kind, &about.id))
        })
    }

    fn episode_id(&self) -> Option<&str> {
        self.reference().map(|(_, id)| id)
    }

    /// The movie or the show, by the kind and id that addons have details for.
    pub fn whole(&self) -> Option<(String, String)> {
        if let Some(title) = &self.title
            && let Some(show) = &title.show
        {
            return Some((title.kind.clone(), show.id.clone()));
        }
        let (kind, id) = self.reference()?;
        Some((kind.into(), show_of(id).unwrap_or(id).into()))
    }

    /// The same for all the episodes of a show.
    pub fn key(&self) -> String {
        self.whole()
            .map_or_else(|| self.source.key(), |(kind, id)| format!("{kind}/{id}"))
    }

    /// What to look for sources of.
    pub fn watch(&self) -> Option<Watch> {
        if let Some(title) = &self.title {
            return title.watch();
        }
        let (kind, id) = self.reference()?;
        let (_, whole) = self.whole()?;
        Some(Watch {
            kind: kind.into(),
            id: id.into(),
            title: match self.known.number {
                Some((season, episode)) => format!("{} S{season:02}E{episode:02}", self.name()),
                None => self.name(),
            },
            show: (whole != id).then(|| Show {
                id: whole,
                name: self.name(),
            }),
        })
    }

    fn is_finished(&self) -> bool {
        self.length_sec
            .is_some_and(|length| self.position_sec >= length * FINISHED)
    }

    pub fn offer(&self) -> Option<Offer<'_>> {
        let length = self.length_sec.filter(|length| *length > 0.0)?;
        if self.is_finished() {
            return self.known.next.as_ref().map(Offer::Next);
        }
        let at = self.position_sec.max(0.0);
        Some(Offer::Rest(at / length, length - at))
    }

    pub fn name(&self) -> String {
        let show = || Some(self.title.as_ref()?.show.as_ref()?.name.clone());
        let title = || {
            let title = self.title.as_ref()?;
            title.id.is_some().then(|| title.title.clone())
        };
        let known = self.known.name.clone();
        known
            .or_else(show)
            .or_else(title)
            .unwrap_or_else(|| self.source.movie_name())
    }

    /// "S1 E2", for an episode.
    pub fn number(&self) -> Option<String> {
        let (season, episode) = match self.offer() {
            Some(Offer::Next(next)) => (next.season, next.episode),
            _ => self.known.number?,
        };
        Some(format!("S{season} E{episode}"))
    }

    pub fn picture(&self) -> Option<&str> {
        let next = match self.offer() {
            Some(Offer::Next(next)) => next.picture.as_deref(),
            _ => None,
        };
        next.or(self.known.picture.as_deref())
    }

    fn learn(&mut self, details: &Details, today: Day) {
        let (card, episodes) = (&details.card, &details.episodes);
        let id = self.episode_id().map(str::to_string);
        let of = |id: &str| episodes.iter().find(|episode| episode.id == id);
        let episode = id.as_deref().and_then(of);
        let show = Show {
            id: card.id.clone(),
            name: card.name.clone(),
        };
        self.known = Known {
            name: Some(card.name.clone()),
            picture: picture(card, episode),
            wide: picture(card, None),
            number: episode.map(|episode| (episode.season, episode.episode)),
            next: episode
                .and_then(|episode| episode_after(episodes, &episode.id, today))
                .map(|next| Next {
                    watch: watch_episode(&card.kind, &show, next),
                    season: next.season,
                    episode: next.episode,
                    picture: picture(card, Some(next)),
                }),
        };
        if self.length_sec.is_none() {
            self.length_sec = details.runtime.as_deref().and_then(seconds);
        }
    }
}

fn picture(card: &Card, episode: Option<&Episode>) -> Option<String> {
    let still = episode.and_then(|episode| episode.thumbnail.clone());
    still
        .or_else(|| card.background.clone())
        .or_else(|| card.poster.clone())
}

/// The show an episode's id is from: "tt0903747:1:2" is of tt0903747, "kitsu:12:5" of kitsu:12.
pub fn show_of(id: &str) -> Option<&str> {
    if id.starts_with("tt") {
        return id.split_once(':').map(|(show, _)| show);
    }
    let (show, _) = id.rsplit_once(':')?;
    show.contains(':').then_some(show)
}

/// How long "1h 53min" or "113 min" is.
fn seconds(runtime: &str) -> Option<f64> {
    let mut total = 0;
    let mut number = String::new();
    for c in runtime.chars() {
        if c.is_ascii_digit() {
            number.push(c);
        } else if c.is_alphabetic() && !number.is_empty() {
            let each = if c.eq_ignore_ascii_case(&'h') { 60 } else { 1 };
            total += number.parse::<u32>().ok()?.checked_mul(each)?;
            number.clear();
        }
    }
    let minutes = total + number.parse::<u32>().unwrap_or_default();
    (minutes > 0).then(|| f64::from(minutes) * 60.0)
}

/// Newest first.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Watching(Vec<Watched>);

fn file(folder: &Path) -> PathBuf {
    folder.join("watching.json")
}

impl Watching {
    /// The first time, it starts with what the parties this PC was in say.
    pub fn open_in(folder: &Path, titles: &Titles, parties: impl FnOnce() -> Vec<Party>) -> Self {
        match std::fs::read(file(folder)) {
            Ok(json) => serde_json::from_slice(&json).unwrap_or_default(),
            Err(_) => Watching::from_parties(parties(), titles),
        }
    }

    /// Best effort: without it Home forgets how far the last movie got.
    pub fn save_in(&self, folder: &Path) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            write_whole(&file(folder), &json).ok();
        }
    }

    /// `parties` come newest first.
    fn from_parties(parties: Vec<Party>, titles: &Titles) -> Watching {
        let mut all = Watching::default();
        for party in parties {
            let friends = party.others().into_iter().map(Into::into).collect();
            let Some(source) = party.source else { continue };
            let length_sec = match &source {
                Source::File { duration_sec, .. } => *duration_sec,
                _ => None,
            };
            let watched = Watched {
                title: titles.of(&source).cloned(),
                source,
                position_sec: party.position_sec,
                length_sec,
                party: Some(party.code),
                hosted: party.hosted,
                friends,
                known: Known::default(),
            };
            // Without an id there's no telling how long it is.
            let tells = length_sec.is_some() || watched.whole().is_some();
            let is_new = all.get(&watched.key()).is_none();
            if tells && is_new && watched.position_sec >= OLD_PARTY_STARTED_SEC {
                all.0.push(watched);
            }
        }
        all.0.truncate(MOST);
        all
    }

    pub fn all(&self) -> &[Watched] {
        &self.0
    }

    pub fn get(&self, key: &str) -> Option<&Watched> {
        self.0.iter().find(|watched| watched.key() == key)
    }

    pub fn remove(&mut self, key: &str) {
        self.0.retain(|watched| watched.key() != key);
    }

    /// How far something got. Whether that changed the list.
    pub fn note(&mut self, mut watched: Watched) -> bool {
        let key = watched.key();
        let before = self.get(&key);
        let is_same = before.is_some_and(|before| {
            before.source.same(&watched.source)
                || (before.episode_id().is_some() && before.episode_id() == watched.episode_id())
        });
        // The next episode counts from its start: the one before is finished.
        let begins = before.is_none() || is_same;
        if begins && watched.position_sec < STARTED_SEC {
            return false;
        }
        if let Some(before) = before {
            if before.source == watched.source && before.position_sec == watched.position_sec {
                return false;
            }
            watched.known = if is_same {
                before.known.clone()
            } else {
                Known {
                    name: before.known.name.clone(),
                    ..Known::default()
                }
            };
        }
        let is_episode = watched.title.as_ref().is_some_and(|t| t.show.is_some())
            || watched.episode_id().is_some_and(|id| show_of(id).is_some());
        self.remove(&key);
        // A finished show waits for its next episode.
        if is_episode || !watched.is_finished() {
            self.0.insert(0, watched);
            self.0.truncate(MOST);
        }
        true
    }

    /// Takes in what an addon says of the movie or show with this key.
    pub fn learn(&mut self, key: &str, details: &Details, today: Day) -> bool {
        let Some(watched) = self.0.iter_mut().find(|watched| watched.key() == key) else {
            return false;
        };
        let before = watched.clone();
        watched.learn(details, today);
        *watched != before
    }

    /// Whether this episode of a show was watched to its end.
    pub fn has_finished(&self, episode: &str) -> bool {
        self.0
            .iter()
            .any(|watched| watched.episode_id() == Some(episode) && watched.is_finished())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::TitleRef;

    const TODAY: Day = Day(500);

    fn link(name: &str, about: Option<(&str, &str)>) -> Source {
        Source::Url {
            url: format!("https://films.test/{name}"),
            title: Some(name.into()),
            about: about.map(|(kind, id)| TitleRef {
                kind: kind.into(),
                id: id.into(),
            }),
        }
    }

    fn watched(source: Source, position_sec: f64) -> Watched {
        Watched {
            source,
            title: None,
            position_sec,
            length_sec: Some(1000.0),
            party: None,
            hosted: true,
            friends: Vec::new(),
            known: Known::default(),
        }
    }

    fn episode(number: u32, position_sec: f64) -> Watched {
        let id = format!("tt1:1:{number}");
        let source = link(&format!("e{number}"), Some(("series", &id)));
        watched(source, position_sec)
    }

    fn details(runtime: Option<&str>, episodes: u32) -> Details {
        let episode = |number| Episode {
            id: format!("tt1:1:{number}"),
            season: 1,
            episode: number,
            name: None,
            released: Some(Day(100)),
            overview: None,
            thumbnail: Some(format!("https://films.test/{number}.jpg")),
        };
        Details {
            card: Card {
                kind: "series".into(),
                id: "tt1".into(),
                name: "Severance".into(),
                year: None,
                poster: None,
                background: Some("https://films.test/wide.jpg".into()),
                description: None,
            },
            runtime: runtime.map(Into::into),
            imdb_rating: None,
            genres: vec![],
            directors: vec![],
            cast: vec![],
            episodes: (1..=episodes).map(episode).collect(),
            addon_name: "A".into(),
        }
    }

    #[test]
    fn a_movie_is_offered_until_its_credits() {
        let movie = |at| watched(link("a", Some(("movie", "tt9"))), at);
        let mut all = Watching::default();
        assert!(!all.note(movie(20.0)));
        assert!(all.note(movie(250.0)));
        assert_eq!(all.0[0].offer(), Some(Offer::Rest(0.25, 750.0)));
        // Opening it, before it's back where it was, doesn't lose the place.
        assert!(!all.note(movie(0.0)));
        assert_eq!(all.0[0].position_sec, 250.0);
        assert!(all.note(movie(930.0)));
        assert!(all.all().is_empty());
    }

    #[test]
    fn a_show_goes_on_to_its_next_episode() {
        let mut all = Watching::default();
        all.note(episode(1, 500.0));
        assert!(all.learn("series/tt1", &details(None, 2), TODAY));
        assert_eq!(all.0[0].number().as_deref(), Some("S1 E1"));
        assert_eq!(all.0[0].picture(), Some("https://films.test/1.jpg"));
        assert!(!all.has_finished("tt1:1:1"));

        all.note(episode(1, 950.0));
        assert!(all.has_finished("tt1:1:1"));
        assert_eq!(all.0[0].number().as_deref(), Some("S1 E2"));
        assert_eq!(all.0[0].picture(), Some("https://films.test/2.jpg"));
        let Some(Offer::Next(next)) = all.0[0].offer() else {
            panic!("there's another");
        };
        assert_eq!(next.watch.title, "Severance S01E02");

        // It counts from its start, and takes the place of the first.
        assert!(all.note(episode(2, 3.0)));
        assert_eq!(all.all().len(), 1);
        assert_eq!(all.0[0].name(), "Severance");
        all.learn("series/tt1", &details(None, 2), TODAY);
        all.note(episode(2, 950.0));
        // Nothing to offer until there's a third.
        assert_eq!(all.0[0].offer(), None);
        all.learn("series/tt1", &details(None, 3), TODAY);
        assert!(matches!(all.0[0].offer(), Some(Offer::Next(_))));
    }

    #[test]
    fn starts_with_the_parties_there_were() {
        let party = |code: &str, source, position_sec| Party {
            code: code.into(),
            source: Some(source),
            position_sec,
            ..Party::default()
        };
        let show = |id| Some(("series", id));
        let parties = vec![
            party("AAAAA1", link("e2", show("tt1:1:2")), 1300.0),
            party("AAAAA2", link("e1", show("tt1:1:1")), 2000.0),
            party("AAAAA3", link("a", Some(("movie", "tt9"))), 100.0),
            party("AAAAA4", link("b", None), 1500.0),
        ];
        let mut all = Watching::from_parties(parties, &Titles::default());
        assert_eq!(all.all().len(), 1);
        // How long it is comes from the addon.
        assert_eq!(all.0[0].offer(), None);
        all.learn("series/tt1", &details(Some("45 min"), 3), TODAY);
        assert_eq!(all.0[0].offer(), Some(Offer::Rest(1300.0 / 2700.0, 1400.0)));
    }

    #[test]
    fn reads_ids_and_runtimes() {
        assert_eq!(show_of("tt0903747:3:7"), Some("tt0903747"));
        assert_eq!(show_of("kitsu:12:5"), Some("kitsu:12"));
        assert_eq!(show_of("kitsu:12"), None);
        assert_eq!(show_of("tt0056923"), None);
        for (runtime, minutes) in [
            ("113 min", 113),
            ("1h 53min", 113),
            ("2 h", 120),
            ("45", 45),
        ] {
            assert_eq!(seconds(runtime), Some(f64::from(minutes) * 60.0));
        }
        assert_eq!(seconds("N/A"), None);
    }
}
