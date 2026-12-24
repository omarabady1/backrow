//! What a person picked in one episode, to go on with in the show's others: the same kind of
//! subtitles and the same soundtrack. Another episode is another file, so it's all by likeness.

use crate::engine::Track;
use crate::release;
use crate::subtitle_search::Found;
use crate::subtitles::{Choice, Language};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ForShow {
    /// The last ones shown, also while they're off.
    pub subtitles: Option<LikeSubtitles>,
    pub subtitles_off: bool,
    pub sound: Option<LikeTrack>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum LikeSubtitles {
    /// The file's own.
    File(LikeTrack),
    /// Found online, or added from a PC.
    Online { language: Language, release: String },
}

/// What tells a file's track from its others.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LikeTrack {
    language: Option<String>,
    title: Option<String>,
    codec: Option<String>,
    forced: bool,
    hearing_impaired: bool,
    stream: Option<u32>,
}

impl ForShow {
    /// Takes in what's chosen in an episode with these tracks.
    pub fn take_subtitles(&mut self, choice: &Choice, tracks: &[Track]) {
        self.subtitles_off = *choice == Choice::Off;
        match choice {
            Choice::Off => {}
            Choice::File { stream } => {
                let mut tracks = tracks.iter();
                if let Some(track) = tracks.find(|track| track.is_stream(*stream)) {
                    self.subtitles = Some(LikeSubtitles::File(LikeTrack::of(track)));
                }
            }
            Choice::Online {
                language, release, ..
            } => {
                self.subtitles = Some(LikeSubtitles::Online {
                    language: *language,
                    release: release.clone(),
                });
            }
        }
    }
}

impl LikeSubtitles {
    /// The language they can be looked for in online.
    pub fn language(&self) -> Option<Language> {
        match self {
            LikeSubtitles::Online { language, .. } => Some(*language),
            LikeSubtitles::File(track) => Language::ALL
                .into_iter()
                .find(|language| track.language.as_deref() == Some(language.name())),
        }
    }

    /// The best of what was found online: made for the very file, or else named like the last ones.
    pub fn best<'a>(&self, found: &'a [Found]) -> Option<&'a Found> {
        let language = self.language()?;
        let last = match self {
            LikeSubtitles::Online { release, .. } => release.as_str(),
            LikeSubtitles::File(_) => "",
        };
        let found = found.iter().filter(|found| found.language == language);
        // The first of equals is the closest to the file.
        found.min_by_key(|found| {
            let fit = release::fit(last, &found.release);
            (!found.matches_file, found.filed_as.is_some(), -fit)
        })
    }
}

impl LikeTrack {
    pub fn of(track: &Track) -> LikeTrack {
        LikeTrack {
            language: track.language().map(Into::into),
            title: track.title.clone(),
            codec: track.codec.clone(),
            forced: track.forced,
            hearing_impaired: track.hearing_impaired,
            stream: track.stream,
        }
    }

    /// The one most like it, in the same language.
    pub fn closest<'a>(&self, tracks: impl Iterator<Item = &'a Track>) -> Option<&'a Track> {
        let is_like = |track: &&Track| {
            let is_named = self.language.is_some() || self.title.is_some();
            track.forced == self.forced
                && track.language() == self.language.as_deref()
                && match (is_named, &self.language) {
                    (_, Some(_)) => true,
                    // Nothing says its language, so its name has to be the same, or its place.
                    (true, None) => track.title == self.title,
                    (false, None) => track.title.is_none() && track.stream == self.stream,
                }
        };
        tracks.filter(is_like).min_by_key(|track| {
            (
                track.hearing_impaired != self.hearing_impaired,
                track.title != self.title,
                track.codec != self.codec,
                track.stream != self.stream,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(stream: u32, lang: Option<&str>, title: Option<&str>) -> Track {
        Track {
            id: i64::from(stream),
            kind: "audio".into(),
            title: title.map(Into::into),
            lang: lang.map(Into::into),
            codec: None,
            selected: false,
            stream: Some(stream),
            external: false,
            forced: false,
            hearing_impaired: false,
        }
    }

    fn closest(to: &Track, tracks: &[Track]) -> Option<u32> {
        LikeTrack::of(to).closest(tracks.iter())?.stream
    }

    #[test]
    fn goes_by_language_then_by_name() {
        let next = [
            track(1, Some("eng"), None),
            track(2, Some("jpn"), Some("Commentary")),
            track(3, Some("ja"), Some("Stereo")),
        ];
        assert_eq!(
            closest(&track(1, Some("jpn"), Some("Stereo")), &next),
            Some(3)
        );
        assert_eq!(closest(&track(1, Some("jpn"), None), &next), Some(2));
        assert_eq!(closest(&track(1, Some("fre"), None), &next), None);
    }

    #[test]
    fn a_track_without_a_language_goes_by_its_name_or_place() {
        let next = [track(1, None, None), track(2, None, Some("Dub"))];
        assert_eq!(closest(&track(5, None, Some("Dub")), &next), Some(2));
        assert_eq!(closest(&track(5, None, Some("Other")), &next), None);
        assert_eq!(closest(&track(1, None, None), &next), Some(1));
        assert_eq!(closest(&track(2, None, None), &next), None);
    }

    #[test]
    fn lines_for_foreign_parts_only_are_another_kind() {
        let mut forced = track(1, Some("eng"), None);
        forced.forced = true;
        let whole = track(2, Some("eng"), None);
        assert_eq!(closest(&whole, &[forced.clone()]), None);
        assert_eq!(closest(&whole, &[forced, whole.clone()]), Some(2));
    }

    #[test]
    fn picks_online_ones_for_the_file_then_named_like_the_last() {
        let found = |id: &str, language, release: &str, matches_file| Found {
            id: id.into(),
            language,
            release: release.into(),
            hearing_impaired: false,
            matches_file,
            filed_as: None,
        };
        let last = LikeSubtitles::Online {
            language: Language::Arabic,
            release: "Show.S01E01.720p.WEB.x264-GROUP".into(),
        };
        let mut list = vec![
            found("1", Language::English, "Show.S01E02.WEB.x264-GROUP", true),
            found(
                "2",
                Language::Arabic,
                "Show.S01E02.BluRay.x264-OTHER",
                false,
            ),
            found("3", Language::Arabic, "Show.S01E02.WEB.x264-GROUP", false),
        ];
        assert_eq!(last.best(&list).unwrap().id, "3");
        list.push(found("4", Language::Arabic, "Show 2", true));
        assert_eq!(last.best(&list).unwrap().id, "4");
        assert_eq!(last.best(&list[..1]), None);
    }

    #[test]
    fn turning_them_off_keeps_which_they_were() {
        let mut show = ForShow::default();
        let mut sub = track(3, Some("ara"), None);
        sub.kind = "sub".into();
        show.take_subtitles(&Choice::File { stream: 3 }, &[sub]);
        let shown = show.subtitles.clone();
        assert_eq!(shown.as_ref().unwrap().language(), Some(Language::Arabic));
        show.take_subtitles(&Choice::Off, &[]);
        assert!(show.subtitles_off);
        assert_eq!(show.subtitles, shown);
    }
}
