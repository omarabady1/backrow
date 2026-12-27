//! The movies and shows that were put aside for later, for a screen of their own. Kept in my_list.json.

use crate::addon_parse::Card;
use crate::addons::write_whole;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Newest first. It keeps what's shown of each, so it's there before any addon answers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MyList(Vec<Card>);

fn file(folder: &Path) -> PathBuf {
    folder.join("my_list.json")
}

fn is_same(one: &Card, other: &Card) -> bool {
    one.kind == other.kind && one.id == other.id
}

impl MyList {
    pub fn open_in(folder: &Path) -> MyList {
        let json = std::fs::read(file(folder)).ok();
        json.and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// Best effort: without it the list is as it was before, the next time.
    pub fn save_in(&self, folder: &Path) {
        let json = serde_json::to_vec_pretty(self).expect("only text");
        write_whole(&file(folder), &json).ok();
    }

    pub fn all(&self) -> &[Card] {
        &self.0
    }

    pub fn has(&self, card: &Card) -> bool {
        self.0.iter().any(|known| is_same(known, card))
    }

    /// Puts it in front, or takes it off. Whether that changed the list.
    pub fn set(&mut self, card: Card, on: bool) -> bool {
        if self.has(&card) == on {
            return false;
        }
        if on {
            self.0.insert(0, card);
        } else {
            self.0.retain(|known| !is_same(known, &card));
        }
        true
    }

    /// Takes in what's known of it now, when it's on the list. Whether that was news.
    pub fn learn(&mut self, mut card: Card) -> bool {
        let Some(known) = self.0.iter_mut().find(|known| is_same(known, &card)) else {
            return false;
        };
        // Another addon's list may say less of it.
        card.year = card.year.or_else(|| known.year.clone());
        card.poster = card.poster.or_else(|| known.poster.clone());
        card.background = card.background.or_else(|| known.background.clone());
        card.description = card.description.or_else(|| known.description.clone());
        let is_news = *known != card;
        *known = card;
        is_news
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(kind: &str, id: &str) -> Card {
        Card {
            kind: kind.into(),
            id: id.into(),
            name: format!("Name of {id}"),
            year: None,
            poster: None,
            background: None,
            description: None,
        }
    }

    fn ids(list: &MyList) -> Vec<&str> {
        list.all().iter().map(|card| card.id.as_str()).collect()
    }

    #[test]
    fn the_newest_comes_first_and_each_is_there_once() {
        let mut list = MyList::default();
        assert!(list.set(card("movie", "tt1"), true));
        assert!(list.set(card("series", "tt2"), true));
        assert!(!list.set(card("movie", "tt1"), true));
        assert_eq!(ids(&list), ["tt2", "tt1"]);
        assert!(list.has(&card("movie", "tt1")));
        // Another kind with the same id is something else.
        assert!(!list.has(&card("series", "tt1")));
        assert!(!list.set(card("series", "tt1"), false));
        assert!(list.set(card("movie", "tt1"), false));
        assert_eq!(ids(&list), ["tt2"]);
    }

    #[test]
    fn learns_more_of_what_is_on_it_where_it_is() {
        let mut list = MyList::default();
        list.set(card("movie", "tt1"), true);
        list.set(card("movie", "tt2"), true);
        let more = Card {
            year: Some("1963".into()),
            ..card("movie", "tt1")
        };
        assert!(list.learn(more.clone()));
        assert!(!list.learn(more.clone()));
        assert!(!list.learn(card("movie", "tt1")));
        assert!(!list.learn(card("movie", "tt3")));
        assert_eq!(ids(&list), ["tt2", "tt1"]);
        assert_eq!(list.all()[1], more);
    }

    #[test]
    fn is_there_the_next_time() {
        let folder = tempfile::tempdir().unwrap();
        assert!(MyList::open_in(folder.path()).all().is_empty());
        let mut list = MyList::default();
        list.set(card("movie", "tt1"), true);
        list.set(card("series", "kitsu:12"), true);
        list.save_in(folder.path());
        assert_eq!(MyList::open_in(folder.path()), list);
        // Only what a title can't do without has to be there.
        let little = br#"[{"kind": "movie", "id": "tt1", "name": "Charade"}]"#;
        std::fs::write(file(folder.path()), little).unwrap();
        assert_eq!(ids(&MyList::open_in(folder.path())), ["tt1"]);
        std::fs::write(file(folder.path()), b"[{").unwrap();
        assert!(MyList::open_in(folder.path()).all().is_empty());
    }
}
