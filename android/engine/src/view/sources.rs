//! Choosing where to watch a title from: `Sources.kt`.

use crate::addon_parse::{Stream, StreamSource};
use crate::app::Glue;
use crate::browse::{SourceAddon, Sources};
use crate::library::size;
use crate::playing::is_playing;
use crate::release::sharpness;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

#[derive(Serialize)]
pub struct Sheet {
    title: String,
    /// Another source of what's playing.
    is_playing: bool,
    /// It's to have it on the phone, not to watch it now.
    is_download: bool,
    /// None until it's known which addons to ask.
    addons: Option<Vec<Addon>>,
    rights: bool,
    /// The box is for all of a show's episodes.
    is_show: bool,
    /// The try to play that's going on is a torrent's, which can take a while.
    is_slow: bool,
    /// It's a link's.
    is_asking: bool,
    problem: Option<String>,
    button: &'static str,
    ready: bool,
}

#[derive(Serialize)]
struct Addon {
    name: String,
    streams: Vec<Source>,
    /// What there is to say about its answer.
    note: Option<String>,
}

#[derive(Serialize)]
struct Source {
    name: String,
    about: Option<String>,
    /// "1080p"
    sharp: Option<&'static str>,
    /// "2.3 GB"
    size: Option<String>,
    /// What the video was made from: "BluRay"
    made_from: Option<&'static str>,
    /// How many people have all of a torrent, by the addon's words.
    seeders: Option<u32>,
    /// Where the addon found it.
    site: Option<String>,
    is_torrent: bool,
    on: bool,
    /// "Playing now"
    mark: Option<&'static str>,
}

/// None unless one is being chosen.
pub fn shows(app: &Glue) -> Option<Sheet> {
    let sources = app.browse.sources.as_ref()?;
    let chosen = sources.chosen_source();
    let torrent = matches!(chosen, Some(StreamSource::Torrent { .. }));
    let addons = sources.addons.as_ref();
    Some(Sheet {
        title: sources.watch.title.clone(),
        is_playing: sources.playing.is_some(),
        is_download: sources.download.is_some(),
        addons: addons.map(|addons| {
            let addons = addons.iter().enumerate();
            addons.map(|(at, one)| addon(sources, at, one)).collect()
        }),
        rights: sources.rights,
        is_show: sources.watch.show.is_some(),
        is_slow: sources.trying.is_some() && torrent,
        is_asking: sources.trying.is_some() && !torrent && chosen.is_some(),
        problem: sources.problem.clone(),
        button: match (chosen, sources.trying, torrent) {
            (None, ..) if sources.at_once => "Looking for a similar source…",
            (None, ..) if sources.playing.is_some() => "Choose another source",
            (None, ..) if sources.download.is_some() => "Choose a source to download",
            (None, ..) => "Choose a source to play",
            _ if sources.download.is_some() => "Download",
            (_, None, _) => "Play",
            (_, Some(_), true) => "Finding people sharing it…",
            (_, Some(_), false) => "Opening it…",
        },
        ready: chosen.is_some() && sources.rights && sources.trying.is_none(),
    })
}

fn addon(sources: &Sources, at: usize, addon: &SourceAddon) -> Addon {
    let (streams, note) = match &addon.answer {
        None => (&[][..], Some("Looking…".into())),
        Some(Err(problem)) => (&[][..], Some(problem.clone())),
        Some(Ok(answer)) => (
            &answer.streams[..],
            match (answer.unplayable, answer.streams.is_empty()) {
                (0, true) => Some("Nothing for this one.".into()),
                (0, false) => None,
                (count, none) => {
                    let more = if none { "" } else { "more " };
                    let what = if count == 1 {
                        "source isn't"
                    } else {
                        "sources aren't"
                    };
                    Some(format!("{count} {more}{what} in a form BackRow can play."))
                }
            },
        ),
    };
    let streams = streams.iter().enumerate();
    Addon {
        name: addon.name.clone(),
        streams: streams
            .map(|(i, stream)| source(sources, (at, i), stream))
            .collect(),
        note,
    }
}

/// The size that an addon writes in its words.
fn size_in(words: &str) -> Option<String> {
    static SIZE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(\d+(?:[.,]\d+)?) ?([GM])i?B\b(/s)?").expect("a valid pattern")
    });
    // Not how fast it is.
    let found = SIZE.captures_iter(words).find(|c| c.get(3).is_none())?;
    let number = found[1].replace(',', ".");
    Some(format!("{number} {}B", found[2].to_uppercase()))
}

/// What the video was made from, as such files are named.
fn made_from(words: &str) -> Option<&'static str> {
    static KINDS: LazyLock<[(Regex, &str); 5]> = LazyLock::new(|| {
        [
            (r"remux", "Remux"),
            (r"blu[-_. ]?ray|b[dr][-_. ]?rip", "BluRay"),
            (r"web[-_. ]?(?:dl|rip)|web", "Web"),
            (r"hdtv|pdtv", "TV"),
            (r"dvd(?:[-_. ]?rip)?", "DVD"),
        ]
        .map(|(kind, name)| {
            let whole = format!(r"(?i)(?:^|[^a-z0-9])(?:{kind})(?:$|[^a-z0-9])");
            (Regex::new(&whole).expect("a valid pattern"), name)
        })
    });
    let found = KINDS.iter().find(|(kind, _)| kind.is_match(words));
    found.map(|(_, name)| *name)
}

/// What an addon writes about a source besides its name, as in "👤 12 💾 2.1 GB ⚙️ Example" or
/// "Seeders: 12 | Site: Example".
#[derive(Debug, Default, PartialEq)]
struct Told {
    size: Option<String>,
    seeders: Option<u32>,
    site: Option<String>,
    /// The other words, without those.
    rest: String,
}

/// Whether it's a picture among letters, put before what it stands for. Flags are languages.
fn is_picture(c: char) -> bool {
    matches!(c, '\u{2190}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}')
        && !matches!(c, '\u{1f1e6}'..='\u{1f1ff}')
}

/// A line's parts: each picture with the words after it, and before those what comes first.
fn parts(line: &str) -> Vec<&str> {
    let mut starts = vec![0];
    let mut was_picture = false;
    for (at, c) in line.char_indices() {
        let is_one = is_picture(c);
        if (is_one && !was_picture) || matches!(c, '|' | '•') {
            starts.push(at);
        }
        // What joins or colors pictures belongs to them.
        was_picture = is_one || (was_picture && matches!(c, '\u{fe0f}' | '\u{200d}'));
    }
    starts.push(line.len());
    let all = starts.windows(2).map(|ends| &line[ends[0]..ends[1]]);
    all.filter(|part| !part.trim().is_empty()).collect()
}

fn told(words: &str) -> Told {
    static SEEDERS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:seed(?:er)?s?\s*[:=]?\s*(\d+)|(\d+)\s*seed(?:er)?s?)$")
            .expect("a valid pattern")
    });
    static SITE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:source|site|provider|indexer|tracker)\s*[:=]\s*(.+)$")
            .expect("a valid pattern")
    });
    static ABOUT_THE_VIDEO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:hevc|avc|av1|[xh][ .]?26[45]|hdr\w*|sdr|\d+[- ]?bits?|\d+p|atmos|dts\S*|aac|e?ac3|ddp?\S*|truehd|audio|subs?|subtitles?|dubbed|multi)\b",
        )
        .expect("a valid pattern")
    });
    const LONGEST_SITE: usize = 32;
    let mut told = Told::default();
    let mut rest = Vec::new();
    for line in words.lines() {
        let mut others = Vec::new();
        // Parts with a picture that aren't known by their words. The site is the last on a line that
        // has the numbers, so another picture isn't taken for one.
        let mut has_numbers = false;
        for part in parts(line) {
            let mut chars = part.chars();
            let picture = chars.next().filter(|c| is_picture(*c));
            let joins = |c: char| is_picture(c) || matches!(c, '\u{fe0f}' | '\u{200d}' | '|' | '•');
            let said = part.trim_start_matches(joins).trim();
            let number = || said.replace([',', '.'], "").parse::<u32>().ok();
            let seeders = match (SEEDERS.captures(said), picture) {
                (Some(found), _) => found
                    .get(1)
                    .or(found.get(2))
                    .and_then(|n| n.as_str().parse().ok()),
                (None, Some('👤' | '👥' | '🌱')) => number(),
                _ => None,
            };
            let is_size = || {
                let size = size_in(said)?;
                // Nothing but the size.
                said.trim_start_matches(|c: char| c.is_ascii_digit() || " .,".contains(c))
                    .chars()
                    .all(|c| c.is_ascii_alphabetic())
                    .then_some(size)
            };
            if let Some(seeders) = seeders {
                told.seeders.get_or_insert(seeders);
                has_numbers = true;
            } else if let Some(size) = is_size() {
                told.size.get_or_insert(size);
                has_numbers = true;
            } else if let Some(found) = SITE.captures(said) {
                told.site.get_or_insert(found[1].trim().to_string());
            } else {
                others.push((picture.is_some(), part, said));
            }
        }
        if told.site.is_none()
            && has_numbers
            && let Some((true, _, said)) = others.last()
            && said.chars().any(char::is_alphabetic)
            && said.chars().count() <= LONGEST_SITE
            && !ABOUT_THE_VIDEO.is_match(said)
        {
            told.site = Some(said.to_string());
            others.pop();
        }
        let others: String = others.iter().map(|(_, part, _)| *part).collect();
        let others = others.trim_matches(|c: char| c.is_whitespace() || matches!(c, '|' | '•'));
        if !others.is_empty() {
            rest.push(others.to_string());
        }
    }
    told.rest = rest.join("\n");
    told
}

fn source(sources: &Sources, at: (usize, usize), stream: &Stream) -> Source {
    // Until another is chosen, the one that's playing stands out as the chosen one does.
    let is_now = sources.chosen.is_none() && sources.playing.is_some();
    let playing = sources
        .playing
        .as_ref()
        .is_some_and(|source| is_playing(&stream.from, source));
    let about = stream.description.as_deref().unwrap_or_default();
    let told = told(about);
    // Addons break names over lines to fit a narrow list.
    let name: Vec<&str> = stream.name.lines().map(str::trim).collect();
    let file = match &stream.from {
        StreamSource::Torrent { file_name, .. } => file_name.as_deref().unwrap_or_default(),
        StreamSource::Url(_) => "",
    };
    Source {
        name: name.join(" "),
        about: (!told.rest.is_empty()).then_some(told.rest),
        sharp: sharpness(&stream.name).or_else(|| sharpness(about)),
        size: (stream.size.map(size))
            .or_else(|| size_in(&stream.name))
            .or(told.size)
            .or_else(|| size_in(about)),
        made_from: [&stream.name, about, file].into_iter().find_map(made_from),
        seeders: told.seeders,
        site: told.site,
        is_torrent: matches!(stream.from, StreamSource::Torrent { .. }),
        on: sources.chosen == Some(at) || (is_now && sources.used_at() == Some(at)),
        mark: (playing || sources.is_used(at)).then_some(if sources.playing.is_some() {
            "Playing now"
        } else {
            "Used last time"
        }),
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    Choose { addon: usize, stream: usize },
    ToggleRights,
    Play,
    Close,
}

pub fn take(app: &mut Glue, command: Command) {
    match command {
        Command::Choose { addon, stream } => app.choose_source((addon, stream)),
        Command::ToggleRights => app.browse.toggle_rights(),
        Command::Play => app.play_source(),
        Command::Close => app.close_sources(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_size_and_what_it_was_made_from() {
        let size = |words| size_in(words).unwrap_or_default();
        assert_eq!(size("Charade 1080p, 2.31 GB"), "2.31 GB");
        assert_eq!(size("up to 3 MB/s, 700MiB in all"), "700 MB");
        assert_eq!(size("1080p"), "");
        assert_eq!(made_from("Charade.1963.1080p.BluRay.x264"), Some("BluRay"));
        assert_eq!(made_from("Charade 2160p BluRay REMUX"), Some("Remux"));
        assert_eq!(made_from("Charade.720p.WEB-DL"), Some("Web"));
        assert_eq!(made_from("Charlotte's Webcam"), None);
    }

    #[test]
    fn reads_seeders_and_the_site_out_of_the_words() {
        let all = told("Charade.1963.1080p.BluRay.x264\n👤 89 💾 2.1 GB ⚙️ Example Site");
        assert_eq!(all.seeders, Some(89));
        assert_eq!(all.size.as_deref(), Some("2.1 GB"));
        assert_eq!(all.site.as_deref(), Some("Example Site"));
        assert_eq!(all.rest, "Charade.1963.1080p.BluRay.x264");

        // Languages stay, as does a picture that comes with neither a number nor a size.
        let all = told("🎬 Restored\n💾 700 MB 👥 1,204 🔎 films.test\nDual Audio / 🇬🇧 / 🇫🇷");
        assert_eq!(all.seeders, Some(1204));
        assert_eq!(all.site.as_deref(), Some("films.test"));
        assert_eq!(all.rest, "🎬 Restored\nDual Audio / 🇬🇧 / 🇫🇷");

        let all = told("Seeders: 12 | Site: Example | 1.4 GB");
        assert_eq!(all.seeders, Some(12));
        assert_eq!(all.site.as_deref(), Some("Example"));
        assert_eq!(all.rest, "");

        // Parts it doesn't know stay in the words.
        let all = told("🎥 HEVC 🔊 Atmos\n📅 2020 👤 0");
        assert_eq!((all.seeders, all.site), (Some(0), None));
        assert_eq!(all.rest, "🎥 HEVC 🔊 Atmos\n📅 2020");

        let all = told("👤 5 🔊 DTS-HD");
        assert_eq!((all.site, all.rest.as_str()), (None, "🔊 DTS-HD"));

        let plain = "A link, up to 3 MB/s, 2.31 GB in all";
        assert_eq!(told(plain).rest, plain);
        assert_eq!(told(""), Told::default());
    }
}
