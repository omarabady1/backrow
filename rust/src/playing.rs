//! Which title a room's movie is, kept on the PC that chose it, so the player can offer its other
//! sources and a show's other episodes. The room itself only knows the file or link.

use crate::addon_parse::{Stream, StreamSource, Streams};
use crate::protocol::Source;
use serde::{Deserialize, Serialize};

/// Rooms can be started again later, but not forever.
const MOST: usize = 200;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Show {
    pub id: String,
    pub name: String,
}

/// A movie or episode to watch: kind and id as addons know it, and the name to show.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Watch {
    pub kind: String,
    pub id: String,
    pub title: String,
    /// The show an episode belongs to.
    pub show: Option<Show>,
}

/// Where a source came from, to offer one like it for the next episode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickedFrom {
    pub addon_id: String,
    pub group: Option<String>,
    pub info_hash: Option<String>,
    pub name: String,
    /// What the addon said about it. Older versions did not keep it.
    #[serde(default)]
    pub description: Option<String>,
}

/// A source to point out among a title's sources: the one that's playing, or that was used last.
#[derive(Clone, Debug, PartialEq)]
pub struct Used {
    /// `Source::key` of it.
    key: String,
    pub from: Option<PickedFrom>,
}

impl Used {
    pub fn of(source: &Source, from: Option<PickedFrom>) -> Used {
        Used {
            key: source.key(),
            from,
        }
    }

    /// Which of an addon's sources it is.
    pub fn find(&self, addon_id: &str, streams: &[Stream]) -> Option<usize> {
        let same = streams.iter().position(|s| is_same(&s.from, &self.key));
        same.or_else(|| self.find_by_name(addon_id, streams))
    }

    /// Many addons make a new link each time they're asked, so the old one isn't there anymore.
    fn find_by_name(&self, addon_id: &str, streams: &[Stream]) -> Option<usize> {
        let from = self
            .from
            .as_ref()
            .filter(|from| from.addon_id == addon_id)?;
        let looks_same = |s: &Stream| {
            matches!(s.from, StreamSource::Url(_)) && s.name == from.name && s.group == from.group
        };
        if from.info_hash.is_some() {
            return None;
        }
        let mut found = (0..streams.len()).filter(|i| looks_same(&streams[*i]));
        if from.description.is_some() {
            let described = found
                .clone()
                .find(|i| streams[*i].description == from.description);
            if described.is_some() {
                return described;
            }
        }
        // With several of the same name there's no telling which it was.
        found.next().filter(|_| found.next().is_none())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayingTitle {
    pub kind: String,
    /// None for a file of the person's own from a show's page: it could be any of the episodes.
    pub id: Option<String>,
    pub title: String,
    pub show: Option<Show>,
    /// None for a file of the person's own.
    pub from: Option<PickedFrom>,
}

impl PlayingTitle {
    /// What to look for other sources of.
    pub fn watch(&self) -> Option<Watch> {
        Some(Watch {
            kind: self.kind.clone(),
            id: self.id.clone()?,
            title: self.title.clone(),
            show: self.show.clone(),
        })
    }
}

/// The titles of the movies played lately, by the source they were played from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Titles(Vec<(String, PlayingTitle)>);

impl Titles {
    pub fn of(&self, source: &Source) -> Option<&PlayingTitle> {
        let key = source.key();
        let found = self.0.iter().find(|(known, _)| *known == key);
        found.map(|(_, title)| title)
    }

    /// The source that's playing, to find it among the title's.
    pub fn used_now(&self, source: &Source) -> Used {
        Used {
            key: source.key(),
            from: self.of(source).and_then(|title| title.from.clone()),
        }
    }

    /// The addon's source that a movie or episode was played from last.
    pub fn used_last(&self, watch: &Watch) -> Option<Used> {
        let is_it = |title: &PlayingTitle| {
            title.kind == watch.kind && title.id.as_ref() == Some(&watch.id) && title.from.is_some()
        };
        let (key, title) = self.0.iter().find(|(_, title)| is_it(title))?;
        Some(Used {
            key: key.clone(),
            from: title.from.clone(),
        })
    }

    pub fn add(&mut self, source: &Source, title: PlayingTitle) {
        let key = source.key();
        self.0.retain(|(known, _)| *known != key);
        self.0.insert(0, (key, title));
        self.0.truncate(MOST);
    }

    /// Adds a movie played in the released app, by its key, unless it was played here since.
    pub fn add_older(&mut self, key: String, title: PlayingTitle) {
        if self.0.len() < MOST && !self.0.iter().any(|(known, _)| *known == key) {
            self.0.push((key, title));
        }
    }
}

pub fn info_hash(from: &StreamSource) -> Option<String> {
    let StreamSource::Torrent { magnet, .. } = from else {
        return None;
    };
    let (_, rest) = magnet.split_once("btih:")?;
    let hash = rest.get(..40)?.to_lowercase();
    hash.bytes().all(|b| b.is_ascii_hexdigit()).then_some(hash)
}

/// Whether an addon's source is the very one that's playing.
pub fn is_playing(from: &StreamSource, source: &Source) -> bool {
    is_same(from, &source.key())
}

/// Whether an addon's source is the one with this `Source::key`.
fn is_same(from: &StreamSource, key: &str) -> bool {
    match from {
        StreamSource::Url(url) => key.strip_prefix("u:") == Some(url),
        StreamSource::Torrent { file_index, .. } => {
            let Some((playing, file)) = key.split_once('/') else {
                return false;
            };
            info_hash(from).as_deref() == Some(playing)
                && file_index.is_none_or(|index| index.to_string() == file)
        }
    }
}

/// The source most like the last one: in the same torrent, else of the addon's same group, else
/// with the same name.
pub fn similar(streams: &Streams, last: &PickedFrom) -> Option<usize> {
    let at = |like: &dyn Fn(&Stream) -> bool| streams.streams.iter().position(like);
    let in_torrent = |s: &Stream| last.info_hash.is_some() && info_hash(&s.from) == last.info_hash;
    at(&in_torrent)
        .or_else(|| at(&|s| last.group.is_some() && s.group == last.group))
        .or_else(|| at(&|s| s.name == last.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(name: &str, group: Option<&str>, hash: char, file_index: Option<usize>) -> Stream {
        Stream {
            name: name.into(),
            description: None,
            group: group.map(Into::into),
            size: None,
            from: StreamSource::Torrent {
                magnet: format!("magnet:?xt=urn:btih:{}", hash.to_string().repeat(40)),
                file_index,
                file_name: None,
            },
        }
    }

    #[test]
    fn finds_the_source_most_like_the_last() {
        let streams = Streams {
            streams: vec![
                stream("1080p", None, 'a', None),
                stream("720p", Some("small"), 'b', None),
                stream("4K", None, 'c', None),
            ],
            unplayable: 0,
        };
        let last = |name: &str, group: Option<&str>, hash: char| PickedFrom {
            addon_id: "x".into(),
            group: group.map(Into::into),
            info_hash: Some(hash.to_string().repeat(40)),
            name: name.into(),
            description: None,
        };
        assert_eq!(
            similar(&streams, &last("1080p", Some("small"), 'c')),
            Some(2)
        );
        assert_eq!(
            similar(&streams, &last("1080p", Some("small"), 'f')),
            Some(1)
        );
        assert_eq!(similar(&streams, &last("1080p", None, 'f')), Some(0));
        assert_eq!(similar(&streams, &last("480p", None, 'f')), None);
    }

    #[test]
    fn knows_the_source_that_is_playing() {
        let source = Source::Torrent {
            magnet: String::new(),
            info_hash: "a".repeat(40),
            file_index: 2,
            file_name: "e.mkv".into(),
            file_size: 1,
            about: None,
        };
        assert!(is_playing(&stream("", None, 'A', None).from, &source));
        assert!(is_playing(&stream("", None, 'a', Some(2)).from, &source));
        assert!(!is_playing(&stream("", None, 'a', Some(1)).from, &source));
        assert!(!is_playing(&stream("", None, 'b', None).from, &source));
    }

    #[test]
    fn finds_the_source_used_last_though_its_link_is_new() {
        let link = |name: &str, about: &str, url: &str| Stream {
            name: name.into(),
            description: Some(about.into()),
            group: None,
            size: None,
            from: StreamSource::Url(url.into()),
        };
        let source = |url: &str| Source::Url {
            url: url.into(),
            title: None,
            about: None,
        };
        let watch = Watch {
            kind: "movie".into(),
            id: "tt1".into(),
            title: "Film".into(),
            show: None,
        };
        let title = |about: Option<&str>| PlayingTitle {
            kind: "movie".into(),
            id: Some("tt1".into()),
            title: "Film".into(),
            show: None,
            from: Some(PickedFrom {
                addon_id: "x".into(),
                group: None,
                info_hash: None,
                name: "1080p".into(),
                description: about.map(Into::into),
            }),
        };
        let streams = [
            link("1080p", "small", "https://x/1?new"),
            link("1080p", "big", "https://x/2?new"),
            link("720p", "small", "https://x/3?new"),
        ];
        let mut titles = Titles::default();
        assert_eq!(titles.used_last(&watch), None);
        titles.add(&source("https://x/2?old"), title(Some("big")));
        let used = titles.used_last(&watch).unwrap();
        assert_eq!(used.find("x", &streams), Some(1));
        assert_eq!(used.find("y", &streams), None, "another addon's");
        assert_eq!(used, titles.used_now(&source("https://x/2?old")));

        // The link itself is enough, whichever addon has it.
        titles.add(&source("https://x/3?new"), title(None));
        let used = titles.used_last(&watch).unwrap();
        assert_eq!(used.find("y", &streams), Some(2));

        // Kept without what the addon said about it: either of two could be it.
        titles.add(&source("https://x/2?old"), title(None));
        let used = titles.used_last(&watch).unwrap();
        assert_eq!(used.find("x", &streams), None);
        assert_eq!(used.find("x", &streams[1..]), Some(0));
    }

    #[test]
    fn remembers_titles_by_their_source() {
        let source = |url: &str| Source::Url {
            url: url.into(),
            title: None,
            about: None,
        };
        let title = |name: &str| PlayingTitle {
            kind: "movie".into(),
            id: Some("tt1".into()),
            title: name.into(),
            show: None,
            from: None,
        };
        let mut titles = Titles::default();
        titles.add(&source("https://x/a"), title("old"));
        titles.add(&source("https://x/b"), title("other"));
        titles.add(&source("https://x/a"), title("new"));
        assert_eq!(titles.of(&source("https://x/a")).unwrap().title, "new");
        assert_eq!(titles.0.len(), 2);
        assert_eq!(titles.of(&source("https://x/c")), None);
    }
}
