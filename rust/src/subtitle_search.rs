//! Arabic and English subtitles from OpenSubtitles for exactly the movie or episode that's
//! playing, through Stremio's addon for it, which needs no key. Downloads are kept on this PC, and
//! so are files a person adds.

use crate::addon_parse::{Card, Details, Episode};
use crate::addons::{Addons, at_once, write_whole};
use crate::mpv::ByteStream;
use crate::own_files;
use crate::protocol::TitleRef;
use crate::release::{self, ReleaseName};
use crate::subtitles::{self, Language, MAX_FILE_BYTES};
use crate::web::{self, Fetch, Limits};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const SITE: &str = "https://opensubtitles-v3.strem.io";
const RESULTS_PER_LANGUAGE: usize = 25;
const TIMEOUT: Duration = Duration::from_secs(20);
/// The longest name of a release the room passes on.
const MAX_RELEASE_LENGTH: usize = 300;
/// Shows with the same or a similar name to look through for the one that has the episode.
const MAX_CANDIDATES: usize = 5;
/// Around an episode, how many on each side to compare names of, and how far off the count may be.
const SHIFT_SAMPLE: i64 = 4;
const MAX_SHIFT: i64 = 3;
/// Details lag a little behind a show that's still running.
const NEW_EPISODES: u32 = 5;
/// The start and the end of a video file that tell it from every other.
const HASHED: usize = 64 * 1024;

/// Where titles are looked up: the app's addons.
pub trait Titles: Send + Sync {
    fn find(&self, kind: &str, name: &str) -> Vec<Card>;
    fn details(&self, kind: &str, id: &str) -> Result<Details, String>;
}

impl Titles for Addons {
    fn find(&self, kind: &str, name: &str) -> Vec<Card> {
        let groups = self.search(name).groups.into_iter();
        let of_kind = groups.filter(|(found, _)| found == kind);
        of_kind.flat_map(|(_, cards)| cards).collect()
    }

    fn details(&self, kind: &str, id: &str) -> Result<Details, String> {
        Addons::details(self, kind, id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Number {
    season: u32,
    episode: u32,
}

/// The movie or episode subtitles are wanted for.
#[derive(Clone, Debug, PartialEq)]
struct Wanted {
    imdb_id: String,
    /// None for a movie.
    episode: Option<Number>,
    /// The same episode by the other way of counting: long anime are split into seasons in one
    /// place and counted straight through, as season 1, in another.
    other: Option<Number>,
    /// Every episode's name in full-count order, when `other` was worked out by counting. Lists
    /// differ on what counts (recaps, crossovers), so it may be a few off; names show by how many.
    counted_names: Option<Vec<String>>,
}

/// Subtitles to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub id: String,
    pub language: Language,
    pub release: String,
    pub hearing_impaired: bool,
    /// Made for this very video file.
    pub matches_file: bool,
    /// The episode it's listed as, when that's another number than the one playing.
    pub filed_as: Option<String>,
}

/// A file in any language, to time others through. Nobody has to read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Listed {
    pub id: String,
    /// As the site writes it: "ara", "fre".
    pub language: String,
    pub release: String,
    matches_file: bool,
}

impl Listed {
    /// Its language, if that's one to choose from.
    pub fn to_choose(&self) -> Option<Language> {
        listed_as(&self.language)
    }
}

fn listed_as(language: &str) -> Option<Language> {
    match language {
        "ara" => Some(Language::Arabic),
        "eng" => Some(Language::English),
        _ => None,
    }
}

/// What a search found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Results {
    /// To choose from.
    pub found: Vec<Found>,
    /// Every file for the movie or episode, the closest first.
    pub others: Vec<Listed>,
}

/// Tells one video file from every other.
#[derive(Clone, Debug, PartialEq)]
pub struct Fingerprint {
    hash: u64,
    size: u64,
}

type Link = (String, Option<Language>);

pub struct SubtitleSearch {
    titles: Arc<dyn Titles>,
    folder: PathBuf,
    fetch: Fetch,
    /// Where the results found so far are, by id, and the language they're listed under, if it's one
    /// to choose from.
    links: Mutex<HashMap<String, Link>>,
    /// Ids of files that came, but can't be read or are in another language.
    unusable: Mutex<HashSet<String>>,
}

impl SubtitleSearch {
    pub fn new(titles: Arc<dyn Titles>, folder: &Path, fetch: Fetch) -> SubtitleSearch {
        SubtitleSearch {
            titles,
            folder: folder.join("cache/subtitles"),
            fetch,
            links: Mutex::default(),
            unusable: Mutex::default(),
        }
    }

    /// `about` is what was picked while browsing; without it the names have to tell. An own copy
    /// can be called anything, so `room_name`, the room's name for the movie, goes first.
    /// `fingerprint` may take a while, so it's asked for at the same time.
    pub fn search(
        &self,
        file_name: &str,
        room_name: Option<&str>,
        about: Option<&TitleRef>,
        fingerprint: impl FnOnce() -> Option<Fingerprint> + Send,
    ) -> Result<Results, String> {
        let names = room_name.filter(|name| *name != file_name);
        let names = names.into_iter().chain([file_name]);
        let (wanted, fingerprint) = std::thread::scope(|scope| {
            let fingerprint = scope.spawn(fingerprint);
            let mut names = names.map(release::parse);
            let wanted = names.find_map(|name| identify(&*self.titles, &name, about));
            (wanted, fingerprint.join().ok().flatten())
        });
        let Some(wanted) = wanted else {
            return Ok(Results::default());
        };
        let results = self.ask(&wanted, fingerprint.as_ref())?;
        Ok(Results {
            found: rank(results.found, file_name, &wanted),
            others: rank_others(results.others, file_name, &wanted),
        })
    }

    /// Subtitles by id that are on this PC already.
    pub fn kept(&self, id: &str) -> Option<String> {
        std::fs::read_to_string(self.file(id)?).ok()
    }

    /// Keeps subtitles on this PC, for the next time and for mpv.
    pub fn keep(&self, id: &str, text: &str) -> Result<(), String> {
        let file = self.file(id).ok_or("Bad subtitle id")?;
        write_whole(&file, text.as_bytes()).map_err(|e| format!("Couldn't save the subtitles: {e}"))
    }

    pub fn download(&self, id: &str) -> Result<String, String> {
        if let Some(kept) = self.kept(id) {
            return Ok(kept);
        }
        if id.starts_with('u') {
            return Err("That subtitle file isn't here anymore. Add it again.".into());
        }
        let link = self.links.lock().unwrap().get(id).cloned();
        let (link, language) = link.ok_or("Pick those subtitles again from the list")?;
        let bytes = web::fetch(&link, limits(MAX_FILE_BYTES), &self.fetch)
            .map_err(|e| format!("Couldn't download that subtitle file: {e}"))?;
        let text = subtitles::decode(&bytes);
        let cues = subtitles::parse(&text);
        let is_as_listed = language.is_none_or(|language| subtitles::has_language(&cues, language));
        if !is_as_listed {
            self.unusable.lock().unwrap().insert(id.into());
        }
        if cues.is_empty() {
            return Err("BackRow can't read that subtitle file. Try another one.".into());
        }
        if let Some(language) = language.filter(|_| !is_as_listed) {
            let language = language.name();
            return Err(format!(
                "Those aren't in {language}, though they're listed as that. Try others."
            ));
        }
        self.keep(id, &text)?;
        Ok(text)
    }

    /// Whether trying it again is of no use.
    pub fn is_unusable(&self, id: &str) -> bool {
        self.unusable.lock().unwrap().contains(id)
    }

    /// Takes in a file from this PC: its id, language and name.
    pub fn add(&self, path: &Path) -> Result<(String, Language, String), String> {
        let (text, language) = subtitles::read_file(path)?;
        let id = id_of(&text);
        self.keep(&id, &text)?;
        let name = own_files::name(path);
        let name = name.rsplit_once('.').map_or(&*name, |(name, _)| name);
        let name = cut(name.trim());
        let name = if name.is_empty() {
            "Subtitle file".into()
        } else {
            name
        };
        Ok((id, language, name))
    }

    /// Where the lines as mpv should draw them go.
    pub fn file_for_player(&self) -> PathBuf {
        self.folder.join("showing.srt")
    }

    /// Where the sound goes while a movie is listened to.
    pub fn scratch(&self) -> PathBuf {
        self.folder.join("listening.pcm")
    }

    fn file(&self, id: &str) -> Option<PathBuf> {
        is_id(id).then(|| self.folder.join(format!("{id}.srt")))
    }

    /// The episode as it's numbered where it was picked, and by the other count for a language
    /// that has none.
    fn ask(&self, wanted: &Wanted, print: Option<&Fingerprint>) -> Result<Results, String> {
        let answer = self.files(&wanted.imdb_id, wanted.episode, print)?;
        let (mut found, mut others) = (answer.results, answer.others);
        let mut missing = Language::ALL.to_vec();
        missing.retain(|language| found.iter().all(|f| f.language != *language));
        let Some(other) = wanted.other.filter(|_| !missing.is_empty()) else {
            return Ok(Results { found, others });
        };
        let shifted = i64::from(other.episode) + self.count_shift(wanted, other);
        let number = Number {
            season: other.season,
            episode: shifted.max(1) as u32,
        };
        let filed_as = if number.season == 1 {
            format!("episode {}", number.episode)
        } else {
            release::code(number.season, number.episode)
        };
        let more = self.files(&wanted.imdb_id, Some(number), print);
        let more = more.unwrap_or_default();
        // Some files are under the wrong number; here nothing else would tell the person.
        let is_right = |matches_file: bool, release: &str| {
            matches_file || named_as(release, &[number], 0).is_none()
        };
        let right = more.others.into_iter();
        others.extend(right.filter(|other| is_right(other.matches_file, &other.release)));
        for mut result in more.results {
            if is_right(result.matches_file, &result.release) && missing.contains(&result.language)
            {
                result.filed_as = Some(filed_as.clone());
                found.push(result);
            }
        }
        Ok(Results { found, others })
    }

    /// How many episodes ahead of BackRow's count the site's is around this one, going by files
    /// that name their episode.
    fn count_shift(&self, wanted: &Wanted, other: Number) -> i64 {
        let Some(names) = &wanted.counted_names else {
            return 0;
        };
        let middle = i64::from(other.episode);
        let numbers: Vec<i64> = (middle - SHIFT_SAMPLE..=middle + SHIFT_SAMPLE)
            .filter(|number| *number > 0)
            .collect();
        let filed = at_once(&numbers, |number| {
            let number = Number {
                season: 1,
                episode: *number as u32,
            };
            let answer = self.files(&wanted.imdb_id, Some(number), None);
            answer.map(|answer| answer.names).unwrap_or_default()
        });
        let filed: Vec<_> = numbers.into_iter().zip(filed).collect();
        counting_shift(&filed, names)
    }

    fn files(
        &self,
        imdb_id: &str,
        episode: Option<Number>,
        print: Option<&Fingerprint>,
    ) -> Result<Answer, String> {
        let what = match episode {
            Some(number) => format!("series/{imdb_id}:{}:{}", number.season, number.episode),
            None => format!("movie/{imdb_id}"),
        };
        let extra = print.map_or(String::new(), |print| {
            format!("/videoHash={:016x}&videoSize={}", print.hash, print.size)
        });
        let address = format!("{SITE}/subtitles/{what}{extra}.json");
        let answer = web::fetch(&address, limits(4 * 1024 * 1024), &self.fetch)
            .and_then(|bytes| {
                serde_json::from_slice(&bytes).map_err(|_| "it gave a strange answer".to_string())
            })
            .map_err(|e| format!("Subtitle search failed: {e}"))?;
        let answer = read_answer(&answer);
        let mut links = self.links.lock().unwrap();
        links.extend(answer.links.iter().cloned());
        Ok(answer)
    }
}

fn limits(max_bytes: usize) -> Limits {
    Limits {
        timeout: TIMEOUT,
        max_bytes,
        allow_private: false,
    }
}

/// As the room takes them: a number at OpenSubtitles, "s" and twelve hex digits for a file from
/// Stremio's addon, "u" and twelve for one that someone added.
pub fn is_id(id: &str) -> bool {
    match id.as_bytes() {
        [b's' | b'u', rest @ ..] => {
            rest.len() == 12 && rest.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        }
        digits => (1..=12).contains(&digits.len()) && digits.iter().all(u8::is_ascii_digit),
    }
}

/// The id of subtitles that aren't online as they are.
pub fn id_of(text: &str) -> String {
    format!("u{}", short_hash(text))
}

fn short_hash(text: &str) -> String {
    let hash = Sha256::digest(text.as_bytes());
    hash.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// To the length the room allows, which counts as JavaScript does.
fn cut(text: &str) -> String {
    let mut length = 0;
    text.chars()
        .take_while(|c| {
            length += c.len_utf16();
            length <= MAX_RELEASE_LENGTH
        })
        .collect()
}

// ---- which movie or episode ----

/// Works out which movie or episode is playing, from what was picked while browsing or else the
/// file's name.
fn identify(titles: &dyn Titles, name: &ReleaseName, about: Option<&TitleRef>) -> Option<Wanted> {
    if let Some(about) = about
        && let Some((imdb_id, number)) = imdb_parts(&about.id)
    {
        if about.kind == "movie" {
            return Some(movie(imdb_id));
        }
        if number.is_none() && name.episode.is_none() {
            return None;
        }
        let details = titles.details(&about.kind, &imdb_id);
        let episodes = details.map(|details| details.episodes).unwrap_or_default();
        let numbers = match number {
            Some(number) => by_season(&episodes, number, name),
            None => by_name(&episodes, name).unwrap_or_else(|| Numbers {
                // A show whose episodes couldn't be looked up: go by the file's own numbers.
                episode: Number {
                    season: name.season.unwrap_or(1),
                    episode: name.episode.unwrap_or(1),
                },
                other: None,
                counted_names: None,
            }),
        };
        return Some(numbers.of(imdb_id));
    }

    if name.title.is_empty() {
        return None;
    }
    let kind = if name.episode.is_none() {
        "movie"
    } else {
        "series"
    };
    let same_year = |card: &Card| match (name.year, &card.year) {
        (Some(year), Some(card)) => card.starts_with(&year.to_string()),
        _ => true,
    };
    let mut cards = titles.find(kind, &name.title);
    cards.retain(|card| matches!(imdb_parts(&card.id), Some((_, None))) && same_year(card));
    if kind == "movie" {
        let named = |card: &&Card| plain(&card.name) == plain(&name.title);
        let guess = || cards.first().filter(|_| name.year.is_some());
        let card = cards.iter().find(named).or_else(guess)?;
        return Some(movie(card.id.clone()));
    }
    cards.truncate(MAX_CANDIDATES);
    let shows = at_once(&cards, |card| titles.details(kind, &card.id));
    let is_named = |card: &Card| plain(&card.name) == plain(&name.title);
    // The very show, when its details couldn't be had: better than another one with details.
    let unknown = cards.iter().zip(&shows).find(|(card, _)| is_named(card));
    if let Some((card, Err(_))) = unknown
        && let (Some(season), Some(episode)) = (name.season, name.episode)
    {
        let episode = Number { season, episode };
        let numbers = Numbers {
            episode,
            other: None,
            counted_names: None,
        };
        return Some(numbers.of(card.id.clone()));
    }
    let fits: Vec<(Details, Numbers)> = shows
        .into_iter()
        .flatten()
        .filter_map(|show| {
            let numbers = by_name(&show.episodes, name)?;
            Some((show, numbers))
        })
        .collect();
    // Several shows share a name: "[Group] One Piece - 05" is the anime, not the live-action one.
    let animated = |(show, _): &&(Details, Numbers)| {
        let mut genres = show.genres.iter();
        genres.any(|genre| genre.to_lowercase().contains("anim"))
    };
    // "Money Heist" isn't "Money Heist: Korea".
    let named = |(show, _): &&(Details, Numbers)| is_named(&show.card);
    let best = fits
        .iter()
        .find(animated)
        .filter(|_| name.is_anime)
        .or_else(|| fits.iter().find(named))
        .or(fits.first())?;
    Some(best.1.clone().of(best.0.card.id.clone()))
}

/// "tt0903747:3:7" is season 3, episode 7 of tt0903747.
fn imdb_parts(id: &str) -> Option<(String, Option<Number>)> {
    let mut parts = id.split(':');
    let title = parts.next()?;
    let digits = title.strip_prefix("tt")?;
    if !(5..=10).contains(&digits.len()) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let number = match (parts.next(), parts.next(), parts.next()) {
        (None, ..) => None,
        (Some(season), Some(episode), None) => Some(Number {
            season: season.parse().ok()?,
            episode: episode.parse().ok()?,
        }),
        _ => return None,
    };
    Some((title.into(), number))
}

#[derive(Clone, Debug, PartialEq)]
struct Numbers {
    episode: Number,
    other: Option<Number>,
    counted_names: Option<Vec<String>>,
}

impl Numbers {
    fn of(self, imdb_id: String) -> Wanted {
        Wanted {
            imdb_id,
            episode: Some(self.episode),
            other: self.other,
            counted_names: self.counted_names,
        }
    }
}

fn movie(imdb_id: String) -> Wanted {
    Wanted {
        imdb_id,
        episode: None,
        other: None,
        counted_names: None,
    }
}

fn regular(episodes: &[Episode]) -> Vec<&Episode> {
    episodes.iter().filter(|e| e.season > 0).collect()
}

/// The episode's own season and number, and how a site that counts straight through would number
/// it.
fn by_season(all: &[Episode], number: Number, name: &ReleaseName) -> Numbers {
    let episodes = regular(all);
    let earlier = episodes.iter().filter(|e| e.season < number.season);
    let before = earlier.count() as u32;
    let mut numbers = Numbers {
        episode: number,
        other: None,
        counted_names: None,
    };
    if number.season <= 1 || before == 0 {
        return numbers;
    }
    // The file's own name may say the full count ("One Piece - 1071"), which is surer than
    // counting.
    let said = name
        .episode
        .filter(|n| name.season.is_none() && *n > before);
    numbers.other = Some(Number {
        season: 1,
        episode: said.unwrap_or(before + number.episode),
    });
    if said.is_none() {
        let names = episodes.iter().map(|e| e.name.clone().unwrap_or_default());
        numbers.counted_names = Some(names.collect());
    }
    numbers
}

/// The episode a file name's numbers mean in this show; None when the show has no such episode.
fn by_name(all: &[Episode], name: &ReleaseName) -> Option<Numbers> {
    let episode = name.episode?;
    let episodes = regular(all);
    let last = || episodes.iter().map(|e| e.season).max();
    let season = name.season.or_else(|| last().filter(|_| name.is_final));
    if let Some(season) = season {
        let has = |e: &Episode| e.season == season && e.episode == episode;
        if all.iter().any(has) {
            return Some(by_season(all, Number { season, episode }, name));
        }
        // "S08E167" goes on counting from the seasons before it.
        let own = episodes.iter().filter(|e| e.season == season).count() as u32;
        let counted = episodes.get((episode as usize).wrapping_sub(1));
        let counts_on = episode > own + NEW_EPISODES
            && counted.is_some_and(|counted| counted.season.abs_diff(season) <= 1);
        if season != 1 && !counts_on {
            return None;
        }
    }
    if episode == 0 || episode > episodes.len() as u32 + NEW_EPISODES {
        return None;
    }
    let number = Number { season: 1, episode };
    let counted = episodes.get(episode as usize - 1).map(|e| Number {
        season: e.season,
        episode: e.episode,
    });
    Some(Numbers {
        episode: number,
        other: counted.filter(|counted| *counted != number),
        counted_names: None,
    })
}

/// The shift most files agree on. `filed` holds what the site has under each full-count number;
/// `episode_names` are this app's, in the same order from 1.
fn counting_shift(filed: &[(i64, Vec<String>)], episode_names: &[String]) -> i64 {
    let long_words = |name: &String| -> Vec<String> {
        let plain = plain(name);
        let words = plain.split(' ').filter(|word| word.chars().count() > 3);
        words.map(str::to_string).collect()
    };
    let words: Vec<Vec<String>> = episode_names.iter().map(long_words).collect();
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for (number, names) in filed {
        // Copies of one release in many languages have one say.
        let names: HashSet<String> = names.iter().map(|name| plain(name)).collect();
        for name in names {
            let said: HashSet<&str> = name.split(' ').collect();
            for shift in -MAX_SHIFT..=MAX_SHIFT {
                let at = usize::try_from(number - shift - 1).ok();
                let Some(named) = at.and_then(|at| words.get(at)).filter(|w| w.len() >= 2) else {
                    continue;
                };
                let hits = named.iter().filter(|word| said.contains(word.as_str()));
                if hits.count() as f64 >= named.len() as f64 * 0.6 {
                    *votes.entry(shift).or_default() += 1;
                }
            }
        }
    }
    let mut best = (0, votes.get(&0).copied().unwrap_or(0));
    for shift in -MAX_SHIFT..=MAX_SHIFT {
        let count = votes.get(&shift).copied().unwrap_or(0);
        if count >= 2 && count > best.1 {
            best = (shift, count);
        }
    }
    best.0
}

// ---- what the site says ----

#[derive(Default)]
struct Answer {
    results: Vec<Found>,
    others: Vec<Listed>,
    /// Where each file is, by its id, and its language.
    links: Vec<(String, Link)>,
    /// What the files in every language are called.
    names: Vec<String>,
}

fn read_answer(json: &Value) -> Answer {
    let mut answer = Answer::default();
    for file in json["subtitles"].as_array().into_iter().flatten() {
        let text = |name: &str| file[name].as_str().unwrap_or_default();
        let (release, file_name) = (text("movieReleaseName"), text("subtitleFileName"));
        answer.names.push(format!("{release} {file_name}"));
        let language = listed_as(text("lang"));
        let lower = file_name.to_lowercase();
        let unreadable = [".ass", ".ssa", ".sub", ".txt", ".smi", ".idx", ".sup"];
        let url = text("url");
        if url.is_empty() || unreadable.iter().any(|end| lower.ends_with(end)) {
            continue;
        }
        let id = format!("s{}", short_hash(url));
        if answer.links.iter().any(|(known, _)| *known == id) {
            continue;
        }
        answer.links.push((id.clone(), (url.into(), language)));
        let release = release.split_whitespace().collect::<Vec<_>>().join(" ");
        let plain_name = [".srt", ".vtt"]
            .iter()
            .find(|end| lower.ends_with(*end))
            .map_or(file_name, |end| &file_name[..file_name.len() - end.len()]);
        let release = [release.as_str(), plain_name, "Untitled release"]
            .into_iter()
            .find(|name| !name.is_empty())
            .map(cut)
            .unwrap_or_default();
        let matches_file = text("m") == "h";
        answer.others.push(Listed {
            id: id.clone(),
            language: text("lang").into(),
            release: release.clone(),
            matches_file,
        });
        let Some(language) = language else { continue };
        let mut words = lower.split(|c: char| !c.is_alphanumeric());
        answer.results.push(Found {
            id,
            language,
            release,
            hearing_impaired: words.any(|word| word == "sdh" || word == "hi"),
            matches_file,
            filed_as: None,
        });
    }
    answer
}

/// A count worked out here may be a few off, so it's no proof against a file.
fn tolerance(wanted: &Wanted) -> u32 {
    if wanted.counted_names.is_some() {
        MAX_SHIFT as u32
    } else {
        0
    }
}

/// Best first: made for this very file, then the right episode, then the closest release.
fn rank(mut results: Vec<Found>, file_name: &str, wanted: &Wanted) -> Vec<Found> {
    let numbers = [wanted.episode, wanted.other];
    let playing: Vec<Number> = numbers.into_iter().flatten().collect();
    let tolerance = tolerance(wanted);
    for result in &mut results {
        if result.filed_as.is_none() && !result.matches_file {
            result.filed_as = named_as(&result.release, &playing, tolerance);
        }
    }
    results.sort_by_cached_key(|result| {
        let fit = release::fit(file_name, &result.release);
        (!result.matches_file, result.filed_as.is_some(), -fit)
    });
    Language::ALL
        .into_iter()
        .flat_map(|language| {
            let of_it = results.iter().filter(move |r| r.language == language);
            of_it.take(RESULTS_PER_LANGUAGE).cloned()
        })
        .collect()
}

/// The closest first, without those for another episode.
fn rank_others(mut others: Vec<Listed>, file_name: &str, wanted: &Wanted) -> Vec<Listed> {
    let numbers = [wanted.episode, wanted.other];
    let playing: Vec<Number> = numbers.into_iter().flatten().collect();
    let tolerance = tolerance(wanted);
    others.retain(|other| {
        other.matches_file || named_as(&other.release, &playing, tolerance).is_none()
    });
    others.sort_by_cached_key(|other| {
        let fit = release::fit(file_name, &other.release);
        (!other.matches_file, -fit)
    });
    others
}

/// The order to compare files in with one in this language: English ones,
/// ones in the same language, which could take its place, and other languages, in turn.
pub fn in_turn(others: Vec<Listed>, language: Language) -> Vec<Listed> {
    let mut groups: [VecDeque<Listed>; 3] = Default::default();
    let mut met: HashMap<String, usize> = HashMap::new();
    let mut rest = Vec::new();
    for other in others {
        if other.to_choose() == Some(language) {
            groups[1].push_back(other);
        } else if other.to_choose() == Some(Language::English) {
            groups[0].push_back(other);
        } else {
            // The best in each language, then the next best.
            let place = met.entry(other.language.clone()).or_default();
            *place += 1;
            rest.push((*place, other));
        }
    }
    rest.sort_by_key(|(place, _)| *place);
    groups[2].extend(rest.into_iter().map(|(_, other)| other));
    let mut order = Vec::new();
    while groups.iter().any(|group| !group.is_empty()) {
        order.extend(groups.iter_mut().filter_map(VecDeque::pop_front));
    }
    order
}

/// The episode a release's name says it's for, when that's none of these (some are filed under
/// the wrong one). `tolerance` is for the full count, which is given as season 1 after the
/// season's own number.
fn named_as(release: &str, playing: &[Number], tolerance: u32) -> Option<String> {
    if playing.is_empty() {
        return None;
    }
    let only_number = release.len() <= 4 && release.bytes().all(|b| b.is_ascii_digit());
    let (season, episode) = match release.parse() {
        Ok(number) if only_number => (None, number),
        _ => {
            let name = release::parse(release);
            (name.season, name.episode?)
        }
    };
    // A number over 99 is a full count, whatever season stands next to it ("S14E1071").
    let is_it = playing.iter().enumerate().any(|(i, number)| {
        let far = if i > 0 { tolerance } else { 0 };
        number.episode.abs_diff(episode) <= far
            && (season.is_none_or(|season| season == number.season) || episode > 99)
    });
    (!is_it).then(|| match season {
        Some(season) => release::code(season, episode),
        None => format!("episode {episode}"),
    })
}

/// For comparing names: letters and digits only, without accents.
fn plain(text: &str) -> String {
    let apart = icu_normalizer::DecomposingNormalizerBorrowed::new_nfkd().normalize(text);
    let is_accent = |c: &char| matches!(*c, '\u{300}'..='\u{36f}' | '\u{610}'..='\u{61a}' | '\u{64b}'..='\u{65f}' | '\u{670}');
    let lower: String = apart
        .chars()
        .filter(|c| !is_accent(c))
        .flat_map(char::to_lowercase)
        .collect();
    let words = lower.split(|c: char| !c.is_alphanumeric());
    let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// OpenSubtitles' fingerprint of a video file: its size plus the sums of the 64-bit words of its
/// first and last 64 KB.
pub fn fingerprint(movie: &mut dyn ByteStream) -> Option<Fingerprint> {
    let size = movie.size();
    if size < 2 * HASHED as u64 {
        return None;
    }
    let mut hash = size;
    for start in [0, size - HASHED as u64] {
        let mut part = vec![0; HASHED];
        let mut here = 0;
        if !movie.seek(start) {
            return None;
        }
        while here < HASHED {
            match movie.read(&mut part[here..])? {
                0 => return None,
                read => here += read,
            }
        }
        for word in part.as_chunks().0 {
            hash = hash.wrapping_add(u64::from_le_bytes(*word));
        }
    }
    Some(Fingerprint { hash, size })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::tests::answer;
    use serde_json::json;

    fn card(id: &str, name: &str, year: &str, kind: &str) -> Card {
        Card {
            kind: kind.into(),
            id: id.into(),
            name: name.into(),
            year: Some(year.into()),
            poster: None,
            background: None,
            description: None,
        }
    }

    const LIVE: &str = "tt11737520";
    const ANIME: &str = "tt0388629";

    /// `seasons`: how many episodes each has, from season 1.
    fn show(card: Card, genre: &str, seasons: &[u32], names: &[(u32, u32, &str)]) -> Details {
        let episode = |season: u32, episode: u32| {
            let named = names.iter().find(|(s, e, _)| (*s, *e) == (season, episode));
            Episode {
                id: format!("{}:{season}:{episode}", card.id),
                season,
                episode,
                name: named.map(|(_, _, name)| name.to_string()),
                released: None,
                overview: None,
                thumbnail: None,
            }
        };
        let mut episodes = vec![episode(0, 1)];
        for (i, count) in seasons.iter().enumerate() {
            episodes.extend((1..=*count).map(|e| episode(i as u32 + 1, e)));
        }
        Details {
            card,
            runtime: None,
            imdb_rating: None,
            genres: vec![genre.into()],
            directors: Vec::new(),
            cast: Vec::new(),
            episodes,
            addon_name: "Cinemeta".into(),
        }
    }

    struct Library;

    impl Titles for Library {
        fn find(&self, kind: &str, name: &str) -> Vec<Card> {
            let cards = match kind {
                "movie" => vec![
                    card("tt0056923", "Charade", "1963", kind),
                    card("tt0000002", "Charade", "1953", kind),
                ],
                _ => vec![
                    card("tt0000005", "Dark", "2017", kind),
                    card("tt0000004", "Money Heist: Korea", "2022", kind),
                    card("tt0000003", "Money Heist", "2017", kind),
                    card(LIVE, "One Piece", "2023", kind),
                    card(ANIME, "One Piece", "1999", kind),
                ],
            };
            let same = |card: &Card| card.name.to_lowercase().starts_with(&name.to_lowercase());
            cards.into_iter().filter(same).collect()
        }

        fn details(&self, kind: &str, id: &str) -> Result<Details, String> {
            match id {
                LIVE => Ok(show(
                    card(id, "One Piece", "2023", kind),
                    "Adventure",
                    &[8, 8],
                    &[],
                )),
                "tt0000003" => Ok(show(
                    card(id, "Money Heist", "2017", kind),
                    "Crime",
                    &[9],
                    &[],
                )),
                "tt0000004" => Ok(show(
                    card(id, "Money Heist: Korea", "2022", kind),
                    "Crime",
                    &[12],
                    &[],
                )),
                // 100 episodes in all; the site's own count is one ahead from season 2 on.
                ANIME => Ok(show(
                    card(id, "One Piece", "1999", kind),
                    "Animation",
                    &[8, 22, 70],
                    &[
                        (3, 39, "Punch Forward - Warriors Return"),
                        (3, 40, "Luffy's Peak - Attained! Gear Five!"),
                    ],
                )),
                _ => Err("no such title".into()),
            }
        }
    }

    fn about(kind: &str, id: &str) -> TitleRef {
        TitleRef {
            kind: kind.into(),
            id: id.into(),
        }
    }

    /// The title, and the episode by both counts.
    fn find(file: &str, about: Option<TitleRef>) -> Option<(String, String, String)> {
        let wanted = identify(&Library, &release::parse(file), about.as_ref())?;
        let number =
            |n: Option<Number>| n.map_or("-".into(), |n| format!("{}:{}", n.season, n.episode));
        Some((
            wanted.imdb_id.clone(),
            number(wanted.episode),
            number(wanted.other),
        ))
    }

    fn is(id: &str, episode: &str, other: &str) -> Option<(String, String, String)> {
        Some((id.into(), episode.into(), other.into()))
    }

    #[test]
    fn goes_by_what_was_picked_while_browsing() {
        let series = |id: &str| Some(about("series", id));
        let movie = Some(about("movie", "tt0056923"));
        assert_eq!(find("anything.mkv", movie), is("tt0056923", "-", "-"));
        assert_eq!(
            find("anything.mkv", series("tt0388629:1:5")),
            is(ANIME, "1:5", "-")
        );
        assert_eq!(
            find("x.mkv", series("tt0388629:2:3")),
            is(ANIME, "2:3", "1:11")
        );
        // The full count in the file's name is surer than counting.
        assert_eq!(
            find("[X] One Piece - 71 [1080p].mkv", series("tt0388629:3:40")),
            is(ANIME, "3:40", "1:71")
        );
    }

    #[test]
    fn takes_the_episode_from_the_name_when_only_the_show_is_known() {
        let series = || Some(about("series", ANIME));
        assert_eq!(
            find("One Piece S02E03.mkv", series()),
            is(ANIME, "2:3", "1:11")
        );
        assert_eq!(
            find("One.Piece.E31.mkv", series()),
            is(ANIME, "1:31", "3:1")
        );
        assert_eq!(find("no numbers.mkv", series()), None);
    }

    #[test]
    fn finds_a_title_from_the_name_alone() {
        let id = |file| find(file, None).map(|(id, ..)| id);
        assert_eq!(id("Charade.1953.1080p.mkv").as_deref(), Some("tt0000002"));
        // Only the anime has that many episodes, and only it is released by "[Group]".
        assert_eq!(id("One.Piece.E60.mkv").as_deref(), Some(ANIME));
        assert_eq!(id("[X] One Piece - 05.mkv").as_deref(), Some(ANIME));
        assert_eq!(id("One.Piece.S01E05.mkv").as_deref(), Some(LIVE));
        assert_eq!(id("Unheard Of S01E01.mkv"), None);
        // One whose name goes on is another show.
        assert_eq!(id("Money.Heist.S01E02.mkv").as_deref(), Some("tt0000003"));
        assert_eq!(id("Money.Heist.S01E16.mkv").as_deref(), Some("tt0000004"));
        // Its details can't be had.
        assert_eq!(find("Dark.S02E03.mkv", None), is("tt0000005", "2:3", "-"));
    }

    #[test]
    fn understands_episodes_counted_in_other_ways() {
        // Within a season, but counted over the whole show.
        assert_eq!(
            find("One.Piece.S02E60.mkv", None),
            is(ANIME, "1:60", "3:30")
        );
        // One that's just too new to be known.
        assert_eq!(find("One.Piece.S02E24.mkv", None), None);
        let last = find("[X] One Piece - The Final Season - 05.mkv", None);
        assert_eq!(last, is(ANIME, "3:5", "1:35"));
    }

    #[test]
    fn a_file_in_another_language_than_listed_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let address = at("movie/tt0056923");
        let files = [file(1, "ara", "Charade"), file(2, "eng", "Charade")];
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nHello there\n";
        let (search, _) = search(
            folder.path(),
            &[
                (&address, page(&files)),
                ("https://files.test/1", srt.into()),
                ("https://files.test/2", srt.into()),
            ],
        );
        let found = search
            .search("Charade.1963.mkv", None, None, || None)
            .unwrap()
            .found;
        let get = |of: Language| {
            let found = found.iter().find(|found| found.language == of).unwrap();
            search.download(&found.id)
        };
        assert!(get(Arabic).unwrap_err().contains("aren't in Arabic"));
        let is_unusable: Vec<_> = found.iter().map(|f| search.is_unusable(&f.id)).collect();
        assert_eq!(is_unusable, [true, false]);
        assert_eq!(get(English), Ok(srt.into()));
    }

    type Pages = HashMap<String, Vec<u8>>;

    /// A search over a pretend internet, and what was asked of it.
    fn search(
        folder: &Path,
        pages: &[(&str, Vec<u8>)],
    ) -> (SubtitleSearch, Arc<Mutex<Vec<String>>>) {
        let asked: Arc<Mutex<Vec<String>>> = Arc::default();
        let pages: Pages = pages
            .iter()
            .map(|(address, page)| (address.to_string(), page.clone()))
            .collect();
        let log = asked.clone();
        let fetch: Fetch = Arc::new(move |url, _| {
            log.lock().unwrap().push(url.to_string());
            let page = pages.get(url.as_str());
            page.map(|page| answer(200, None, page.clone()))
                .ok_or_else(|| web::UNREACHABLE.to_string())
        });
        (SubtitleSearch::new(Arc::new(Library), folder, fetch), asked)
    }

    fn file(n: u32, lang: &str, release: &str) -> Value {
        json!({ "id": n.to_string(), "url": format!("https://files.test/{n}"), "lang": lang,
            "m": "i", "movieReleaseName": release, "subtitleFileName": format!("{n}.srt") })
    }

    fn page(files: &[Value]) -> Vec<u8> {
        json!({ "subtitles": files }).to_string().into_bytes()
    }

    fn at(what: &str) -> String {
        format!("{SITE}/subtitles/{what}.json")
    }

    fn listed(found: &[Found]) -> Vec<(Language, &str, Option<&str>)> {
        found
            .iter()
            .map(|f| (f.language, f.release.as_str(), f.filed_as.as_deref()))
            .collect()
    }

    use Language::{Arabic, English};

    #[test]
    fn goes_by_the_rooms_name_for_an_own_copy() {
        let folder = tempfile::tempdir().unwrap();
        let address = at("movie/tt0056923");
        let files = [file(1, "ara", "Charade")];
        let (search, _) = search(folder.path(), &[(&address, page(&files))]);
        let from = |room_name| search.search("my copy.mkv", room_name, None, || None);
        assert_eq!(
            from(Some("Charade (1963) 1080p.mkv")).unwrap().found.len(),
            1
        );
        assert_eq!(from(None), Ok(Results::default()));
    }

    #[test]
    fn puts_the_closest_release_first_and_wrongly_named_episodes_last() {
        let folder = tempfile::tempdir().unwrap();
        let mut styled = file(6, "eng", "Styled");
        styled["subtitleFileName"] = json!("6.ass");
        let files = [
            file(1, "eng", "Show.S01E06.WEB-GRP"),
            file(2, "eng", "Show.S01E05.BluRay.x264-OTHER"),
            file(3, "eng", "Show.S01E05.WEB.x264-GRP"),
            file(4, "ara", "Show S01E05"),
            file(5, "fre", "Show.S01E05.WEB.x264-GRP"),
            styled,
            Value::Null,
        ];
        let address = at("series/tt0388629:1:5");
        let (search, _) = search(folder.path(), &[(&address, page(&files))]);
        let about = about("series", "tt0388629:1:5");
        let name = "Show.S01E05.1080p.WEB.H264-GRP.mkv";
        let found = search
            .search(name, None, Some(&about), || None)
            .unwrap()
            .found;
        assert_eq!(
            listed(&found),
            [
                (Arabic, "Show S01E05", None),
                (English, "Show.S01E05.WEB.x264-GRP", None),
                (English, "Show.S01E05.BluRay.x264-OTHER", None),
                (English, "Show.S01E06.WEB-GRP", Some("S01E06")),
            ]
        );
    }

    #[test]
    fn asks_by_the_full_count_for_a_language_that_has_none() {
        let folder = tempfile::tempdir().unwrap();
        // Counting gives 70, but the site is one ahead there: its episode 71 is this one.
        let own = page(&[file(1, "ara", "One Piece")]);
        let before = page(&[
            file(2, "eng", "One Piece 70"),
            file(3, "fre", "One.Piece.70.Punch.Forward.Warriors.Return"),
        ]);
        let right = page(&[
            file(4, "eng", "One.Piece.71.Luffy's.Peak.Attained!.Gear.Five"),
            file(5, "ara", "One Piece 71"),
            file(6, "eng", "One Piece - 171"),
        ]);
        let (search, _) = search(
            folder.path(),
            &[
                (&at("series/tt0388629:3:40"), own),
                (&at("series/tt0388629:1:70"), before),
                (&at("series/tt0388629:1:71"), right),
            ],
        );
        let about = about("series", "tt0388629:3:40");
        let found = search
            .search("x.mkv", None, Some(&about), || None)
            .unwrap()
            .found;
        assert_eq!(
            listed(&found),
            [
                (Arabic, "One Piece", None),
                (
                    English,
                    "One.Piece.71.Luffy's.Peak.Attained!.Gear.Five",
                    Some("episode 71")
                ),
            ]
        );
    }

    #[test]
    fn keeps_its_own_count_unless_two_files_disagree() {
        let names: Vec<String> = ["Alpha Bravo", "Charlie Delta", "Echo Foxtrot", ""]
            .map(String::from)
            .to_vec();
        let shift = |number, files: &[&str]| {
            let files = files.iter().map(|name| name.to_string()).collect();
            counting_shift(&[(number, files)], &names)
        };
        assert_eq!(shift(2, &["Show 2 Charlie Delta"]), 0);
        assert_eq!(shift(3, &["Show 3 Charlie Delta"]), 0);
        assert_eq!(shift(3, &["Show 3 Charlie Delta", "charlie.delta"]), 1);
        assert_eq!(shift(3, &[]), 0);
    }

    struct Zeros(u64);

    impl ByteStream for Zeros {
        fn read(&mut self, buffer: &mut [u8]) -> Option<usize> {
            let read = buffer.len().min(1000);
            buffer[..read].fill(0);
            Some(read)
        }
        fn seek(&mut self, _: u64) -> bool {
            true
        }
        fn size(&self) -> u64 {
            self.0
        }
    }

    #[test]
    fn sends_the_fingerprint_and_marks_files_made_for_it() {
        assert_eq!(fingerprint(&mut Zeros(1000)), None);
        let folder = tempfile::tempdir().unwrap();
        let mut made_for_it = file(2, "eng", "Charade");
        made_for_it["m"] = json!("h");
        let address = at("movie/tt0056923/videoHash=00000000000f4240&videoSize=1000000");
        let files = [file(1, "eng", "Charade 1963 WEB"), made_for_it];
        let (search, _) = search(folder.path(), &[(&address, page(&files))]);
        let about = about("movie", "tt0056923");
        let print = || fingerprint(&mut Zeros(1_000_000));
        let found = search
            .search("Charade.WEB.mkv", None, Some(&about), print)
            .unwrap()
            .found;
        let made: Vec<bool> = found.iter().map(|found| found.matches_file).collect();
        assert_eq!(made, [true, false]);
    }

    #[test]
    fn says_what_went_wrong_only_when_something_did() {
        let folder = tempfile::tempdir().unwrap();
        let about = about("movie", "tt0056923");
        let (offline, _) = search(folder.path(), &[]);
        let problem = offline
            .search("x.mkv", None, Some(&about), || None)
            .unwrap_err();
        assert!(problem.contains("Subtitle search failed"), "{problem}");
        let (empty, _) = search(folder.path(), &[(&at("movie/tt0056923"), page(&[]))]);
        assert_eq!(
            empty.search("x.mkv", None, Some(&about), || None),
            Ok(Results::default())
        );
    }

    #[test]
    fn downloads_a_result_once_and_keeps_it() {
        const SRT: &str = "1\n00:00:01,000 --> 00:00:02,000\nHello\n";
        let folder = tempfile::tempdir().unwrap();
        let address = at("movie/tt0056923");
        let files = page(&[file(1, "eng", "Charade"), file(2, "eng", "Broken")]);
        let pages = [
            (address.as_str(), files),
            ("https://files.test/1", SRT.into()),
            ("https://files.test/2", "<html>Sorry</html>".into()),
        ];
        let (first, asked) = search(folder.path(), &pages);
        let about = about("movie", "tt0056923");
        let found = first
            .search("x.mkv", None, Some(&about), || None)
            .unwrap()
            .found;
        assert!(found.iter().all(|found| is_id(&found.id)));
        let (good, broken) = (&found[0].id, &found[1].id);
        assert_eq!(first.download(good).as_deref(), Ok(SRT));
        assert_eq!(first.download(good).as_deref(), Ok(SRT));
        let (later, _) = search(folder.path(), &[]);
        assert_eq!(later.download(good).as_deref(), Ok(SRT));
        let asked = asked.lock().unwrap();
        let downloads = asked
            .iter()
            .filter(|a| a.starts_with("https://files.test/"));
        assert_eq!(downloads.count(), 1);
        drop(asked);
        assert!(first.download(broken).unwrap_err().contains("can't read"));
        let unknown = later.download("s000000000000").unwrap_err();
        assert!(unknown.contains("again"), "{unknown}");
    }

    #[test]
    fn takes_in_a_file_from_this_pc() {
        let folder = tempfile::tempdir().unwrap();
        let (search, _) = search(folder.path(), &[]);
        let path = folder.path().join("Charade.ar.srt");
        std::fs::write(&path, "1\n00:00:01,000 --> 00:00:02,000\nمرحبا\n").unwrap();
        let (id, language, name) = search.add(&path).unwrap();
        assert_eq!((language, name.as_str()), (Arabic, "Charade.ar"));
        assert!(is_id(&id) && search.kept(&id).unwrap().contains("مرحبا"));
        std::fs::write(&path, "nothing").unwrap();
        assert!(search.add(&path).is_err());
        assert!(!is_id("../x") && !is_id("s12") && !is_id(""));
    }

    #[test]
    fn compares_names_without_accents() {
        assert_eq!(plain("Pokémon: L'Été"), "pokemon l ete");
        assert_eq!(plain("  One--Piece!  "), "one piece");
    }

    #[test]
    fn lists_every_language_to_compare_with() {
        let folder = tempfile::tempdir().unwrap();
        let files = [
            file(1, "spa", "Show.S01E05.BluRay"),
            file(2, "fre", "Show.S01E05.WEB.x264-GRP"),
            file(3, "eng", "Show.S01E05.WEB"),
            file(4, "ara", "Show.S01E05"),
            file(5, "spa", "Show.S01E06.WEB.x264-GRP"),
            file(6, "fre", "Show.S01E05"),
        ];
        let address = at("series/tt0388629:1:5");
        let srt = "1\n00:00:01,000 --> 00:00:02,000\nHola\n";
        let pages = [
            (&*address, page(&files)),
            ("https://files.test/1", srt.into()),
        ];
        let (search, _) = search(folder.path(), &pages);
        let about = about("series", "tt0388629:1:5");
        let name = "Show.S01E05.1080p.WEB.H264-GRP.mkv";
        let results = search.search(name, None, Some(&about), || None).unwrap();
        assert_eq!(results.found.len(), 2);
        let order = |language| -> Vec<_> {
            let others = in_turn(results.others.clone(), language);
            let name = |other: &Listed| format!("{} {}", other.language, other.release);
            others.iter().map(name).collect()
        };
        assert_eq!(
            order(Arabic),
            [
                "eng Show.S01E05.WEB",
                "ara Show.S01E05",
                "fre Show.S01E05.WEB.x264-GRP",
                "spa Show.S01E05.BluRay",
                "fre Show.S01E05",
            ]
        );
        assert!(order(English)[1].starts_with("fre"));
        // Nobody reads it, so it can be in any language.
        let spanish = results.others.iter().find(|other| other.language == "spa");
        assert_eq!(search.download(&spanish.unwrap().id), Ok(srt.into()));
    }
}
