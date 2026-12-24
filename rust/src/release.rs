//! What a video or subtitle file's name says: the title, the year or episode, and which release
//! it is.

use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReleaseName {
    pub title: String,
    pub year: Option<u32>,
    pub season: Option<u32>,
    /// The episode within its season; within the whole show when no season is named, as anime
    /// files count.
    pub episode: Option<u32>,
    /// "Attack on Titan The Final Season": the last one there is.
    pub is_final: bool,
    /// Named the way anime releases are: "[Group] Title - 05".
    pub is_anime: bool,
}

macro_rules! patterns {
    ($($name:ident = $pattern:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pattern).expect("a valid pattern"));)*
    };
}

patterns! {
    ENDING = r"(?i)\.([a-z0-9]{2,4})$";
    GROUP = r"^\s*\[([^\]]*)\]";
    QUALITY = r"(?i)\b(2160p|1080p|720p|576p|540p|480p|4k|uhd|web[- ]?dl|web[- ]?rip|web|blu[- ]?ray|bd[- ]?rip|br[- ]?rip|hd[- ]?rip|hdtv|dvd[- ]?rip|remux|x264|x265|h ?264|h ?265|hevc)\b";
    SHARPNESS = r"(?i)\b(2160p|4k|uhd|1440p|1080p|720p|576p|540p|480p|360p)\b";
    SEASON_EPISODE = r"(?i)\bS(\d{1,2}) ?-? ?E(\d{1,4})(?:\D|$)";
    CROSS = r"(?i)\b(\d{1,2})x(\d{2,4})\b";
    IN_WORDS = r"(?i)\bSeason (\d{1,2}) ?-? ?Episode (\d{1,4})\b";
    // "- 05", "- 05v2", "E1071", "EP 12", "Episode 12", "#12"
    NUMBER_ALONE = r"(?i)(?:(?:^| )- ?|\bEp?(?:isode)? ?|#)(\d{1,4})(?:v\d)?(?: |$)";
    NUMBER_LAST = r" (\d{2,4})(?:v\d)?$";
    YEAR = r"\b(19\d\d|20\d\d)\b";
    YEAR_LAST = r"^(.+?) (19\d\d|20\d\d)[ -]*$";
    SEASON_LAST = r"(?i)^(.+?) (?:(\d{1,2})(?:st|nd|rd|th) Season|Season (\d{1,2})|S(\d{1,2}))[ -]*$";
    FINAL_LAST = r"(?i)^(.+?)[ -]+(?:The )?Final Season(?: Part \d)?[ -]*$";
    DISC = r"(?i)\b(blu[- ]?ray|bd[- ]?rip|br[- ]?rip|bd[- ]?remux|bd)\b";
    WEB = r"(?i)\b(web[- ]?dl|web[- ]?rip|web|amzn|atvp|dsnp|hmax|crunchyroll|subsplease|horriblesubs|erai[- ]raws)\b";
    TV = r"(?i)\b(hdtv|pdtv|dsr)\b";
    DVD = r"(?i)\bdvd([- ]?rip)?\b";
    GROUP_LAST = r"(?i)[^\s-]-([a-z0-9]{2,20})(?:\[[^\]]*\])?(?:\.[a-z0-9]{2,4})?$";
}

/// How sharp the picture is, from what an addon or a file name says: "4K", "1080p".
pub fn sharpness(words: &str) -> Option<&'static str> {
    let found = SHARPNESS.find(words)?.as_str().to_lowercase();
    ["1440p", "1080p", "720p", "576p", "540p", "480p", "360p"]
        .into_iter()
        .find(|known| *known == found)
        .or(Some("4K"))
}

fn number(text: &str) -> Option<u32> {
    text.parse().ok()
}

/// Reads a file name:
/// "Dune.Part.Two.2024.2160p.WEB-DL.mkv" is Dune Part Two (2024),
/// "[SubsPlease] Sousou no Frieren - 05 (1080p) [A1B2C3D4].mkv" is Sousou no Frieren, episode 5.
pub fn parse(file_name: &str) -> ReleaseName {
    let base = file_name.rsplit(['/', '\\']).next().unwrap_or(file_name);
    let base = match ENDING.captures(base) {
        // ".1080" isn't an ending.
        Some(end) if !end[1].bytes().all(|b| b.is_ascii_digit()) => {
            &base[..end.get_match().start()]
        }
        _ => base,
    };
    let group = GROUP.find(base).map_or(0, |group| group.end());
    let is_anime = group > 0 && base.len() > group;
    let words = if is_anime { &base[group..] } else { base };
    let words = words.replace(['.', '_', '[', ']', '(', ')', '{', '}'], " ");
    let words = tidy(&words);

    for mark in [&SEASON_EPISODE, &CROSS, &IN_WORDS] {
        if let Some(found) = mark.captures(&words) {
            let (title, year) = title_and_year(&words[..found.get_match().start()]);
            return ReleaseName {
                title,
                year,
                season: number(&found[1]),
                episode: number(&found[2]),
                is_final: false,
                is_anime,
            };
        }
    }

    // The year is the last 19xx or 20xx that isn't the first word (a film may be called "1917").
    let year = YEAR
        .find_iter(&words)
        .filter(|year| year.start() > 0)
        .last();
    let quality = QUALITY.find(&words);
    let end = [year, quality]
        .into_iter()
        .flatten()
        .map(|m| m.start())
        .min();
    let before = words[..end.unwrap_or(words.len())].trim_end();
    let episode = NUMBER_ALONE
        .captures(before)
        .or_else(|| NUMBER_LAST.captures(before).filter(|_| is_anime));
    if let Some(found) = episode {
        let before = &before[..found.get_match().start()];
        let last = FINAL_LAST.captures(before);
        let before = last
            .as_ref()
            .and_then(|last| last.get(1))
            .map_or(before, |title| title.as_str());
        let (title, year, season) = title_and_season(before);
        return ReleaseName {
            is_final: last.is_some(),
            title,
            year,
            season,
            episode: number(&found[1]),
            is_anime,
        };
    }
    ReleaseName {
        title: tidy(year.map_or(before, |year| &words[..year.start()])),
        year: year.and_then(|year| number(year.as_str())),
        season: None,
        episode: None,
        is_final: false,
        is_anime,
    }
}

/// "The Last of Us 2023" → The Last of Us (2023).
fn title_and_year(text: &str) -> (String, Option<u32>) {
    match YEAR_LAST.captures(text) {
        Some(found) => (tidy(&found[1]), number(&found[2])),
        None => (tidy(text), None),
    }
}

/// "Jujutsu Kaisen 2nd Season" → Jujutsu Kaisen, season 2.
fn title_and_season(text: &str) -> (String, Option<u32>, Option<u32>) {
    let found = SEASON_LAST.captures(text);
    let season = found.as_ref().and_then(|found| {
        let season = (2..=4).find_map(|i| found.get(i))?;
        number(season.as_str())
    });
    let (title, year) = title_and_year(found.as_ref().map_or(text, |found| {
        found.get(1).map_or(text, |title| title.as_str())
    }));
    (title, year, season)
}

fn tidy(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    line.trim_end_matches([' ', '-']).to_string()
}

impl ReleaseName {
    /// "Severance S02E04", "Frieren episode 5", "Dune Part Two (2024)"
    pub fn label(&self) -> String {
        let title = &self.title;
        let line = match (self.season, self.episode, self.year) {
            (Some(season), Some(episode), _) => format!("{title} {}", code(season, episode)),
            (None, Some(episode), _) => format!("{title} episode {episode}"),
            (_, None, Some(year)) => format!("{title} ({year})"),
            (_, None, None) => title.clone(),
        };
        line.trim().to_string()
    }
}

pub fn code(season: u32, episode: u32) -> String {
    format!("S{season:02}E{episode:02}")
}

fn source_of(name: &str) -> Option<usize> {
    [&DISC, &WEB, &TV, &DVD]
        .iter()
        .position(|kind| kind.is_match(name))
}

/// "[Group] …" in front, or "…-GROUP" at the end.
fn group_of(name: &str) -> Option<String> {
    let found = GROUP
        .captures(name)
        .filter(|group| !group[1].is_empty())
        .or_else(|| GROUP_LAST.captures(name))?;
    let group = found[1].trim().to_lowercase();
    (!group.is_empty() && !["dl", "rip", "ray"].contains(&group.as_str())).then_some(group)
}

/// How likely subtitles timed for one release fit another: the same group is best, then the same
/// kind of source, since a disc and a TV recording start and break at different moments.
pub fn fit(video: &str, subtitles: &str) -> i32 {
    let clean = |name: &str| name.replace(['.', '_'], " ");
    // Its letters and digits as words, with a space on both sides to look for whole ones.
    let words = |name: &str| {
        let lower = name.to_lowercase();
        let words = lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|word| !word.is_empty());
        format!(" {} ", words.collect::<Vec<_>>().join(" "))
    };
    let mut fit = 0;
    if group_of(video).is_some_and(|group| words(subtitles).contains(&words(&group))) {
        fit += 4;
    }
    if let (Some(a), Some(b)) = (source_of(&clean(video)), source_of(&clean(subtitles))) {
        fit += if a == b { 2 } else { -1 };
    }
    fit
}

#[cfg(test)]
mod tests {
    use super::*;

    type Read = (&'static str, Option<u32>, Option<u32>, Option<u32>);

    fn check(names: &[(&str, Read)]) {
        for (name, (title, year, season, episode)) in names {
            let read = parse(name);
            assert_eq!(
                (read.title.as_str(), read.year, read.season, read.episode),
                (*title, *year, *season, *episode),
                "{name}"
            );
        }
    }

    #[test]
    fn sharpness_is_read_from_names() {
        assert_eq!(sharpness("Films\n1080P | Restored"), Some("1080p"));
        assert_eq!(sharpness("Charade.1963.2160p.UHD.mkv"), Some("4K"));
        assert_eq!(sharpness("Films 4k HDR"), Some("4K"));
        assert_eq!(sharpness("Charade (1963)"), None);
    }

    #[test]
    fn reads_movies() {
        check(&[
            (
                "Dune.Part.Two.2024.2160p.WEB-DL.DDP5.1.mkv",
                ("Dune Part Two", Some(2024), None, None),
            ),
            (
                "Movies/The Matrix (1999) [1080p]/The.Matrix.1999.mp4",
                ("The Matrix", Some(1999), None, None),
            ),
            (
                "1917.2019.1080p.BluRay.x264.mkv",
                ("1917", Some(2019), None, None),
            ),
            (
                "Big_Buck_Bunny_1080p_h264.mov",
                ("Big Buck Bunny", None, None, None),
            ),
            ("Charade (1963)", ("Charade", Some(1963), None, None)),
        ]);
    }

    #[test]
    fn reads_episodes_of_shows() {
        check(&[
            (
                "Severance S02E04 1080p WEB h264.mkv",
                ("Severance", None, Some(2), Some(4)),
            ),
            (
                "The.Last.of.Us.2023.S01E03.1080p.WEB.mkv",
                ("The Last of Us", Some(2023), Some(1), Some(3)),
            ),
            (
                "Breaking Bad - 03x07 - One Minute.avi",
                ("Breaking Bad", None, Some(3), Some(7)),
            ),
            (
                "Naruto Shippuden Season 1 Episode 12.mkv",
                ("Naruto Shippuden", None, Some(1), Some(12)),
            ),
        ]);
    }

    #[test]
    fn reads_anime_with_the_group_in_front_and_numbers_of_their_own() {
        check(&[
            (
                "[SubsPlease] Sousou no Frieren - 05 (1080p) [A1B2C3D4].mkv",
                ("Sousou no Frieren", None, None, Some(5)),
            ),
            (
                "[Erai-raws] Jujutsu Kaisen 2nd Season - 13 [1080p][Multiple Subtitle].mkv",
                ("Jujutsu Kaisen", None, Some(2), Some(13)),
            ),
            (
                "[Group] Some Show S2 - 03v2 [720p].mkv",
                ("Some Show", None, Some(2), Some(3)),
            ),
            (
                "[Group] Death Note 25 [720p].mkv",
                ("Death Note", None, None, Some(25)),
            ),
            (
                "One.Piece.E1071.1080p.WEB.mkv",
                ("One Piece", None, None, Some(1071)),
            ),
            (
                "Attack on Titan - 87.mkv",
                ("Attack on Titan", None, None, Some(87)),
            ),
        ]);
    }

    #[test]
    fn knows_a_final_season() {
        for name in [
            "[Erai-raws] Shingeki no Kyojin - The Final Season - 05 [1080p].mkv",
            "[SubsPlease] Shingeki no Kyojin The Final Season Part 2 - 05 (1080p).mkv",
        ] {
            let read = parse(name);
            assert!(read.is_final, "{name}");
            assert_eq!(
                (read.title.as_str(), read.episode),
                ("Shingeki no Kyojin", Some(5))
            );
        }
        assert!(!parse("[X] Frieren - 05.mkv").is_final);
    }

    #[test]
    fn labels_what_it_read() {
        assert_eq!(parse("Severance.S02E04.mkv").label(), "Severance S02E04");
        assert_eq!(parse("[X] Frieren - 05.mkv").label(), "Frieren episode 5");
        assert_eq!(parse("Charade (1963)").label(), "Charade (1963)");
    }

    #[test]
    fn puts_the_same_group_first_then_the_same_kind_of_source() {
        let fits = |subtitles| {
            fit(
                "Severance.S02E04.1080p.WEB.H264-SuccessfulCrab.mkv",
                subtitles,
            )
        };
        let group = fits("Severance.S02E04.720p.WEB.H264-SuccessfulCrab");
        let web = fits("Severance.S02E04.720p.ATVP.WEB-DL.DDP5.1.H.264-NTb");
        let unknown = fits("Severance 2x04");
        let disc = fits("Severance.S02E04.1080p.BluRay.x264-GRP");
        assert!(group > web && web > unknown && unknown > disc);
    }

    #[test]
    fn knows_an_anime_group_in_front_of_the_name() {
        let video = "[HorribleSubs] Naruto - 167 [720p].mkv";
        assert!(fit(video, "[HorribleSubs] Naruto - 167") > fit(video, "Naruto 167 WEB-DL"));
    }
}
