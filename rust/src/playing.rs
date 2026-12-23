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
    match (from, source) {
        (StreamSource::Url(url), Source::Url { url: playing, .. }) => url == playing,
        (
            StreamSource::Torrent { file_index, .. },
            Source::Torrent {
                info_hash: playing,
                file_index: file,
                ..
            },
        ) => {
            info_hash(from).as_ref() == Some(playing)
                && file_index.is_none_or(|index| index == *file as usize)
        }
        _ => false,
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
