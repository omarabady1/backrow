//! Turns what addons send (JSON in the shapes of the Stremio addon protocol, from anyone's server)
//! into BackRow's own shapes. Anything missing or odd is dropped; text and lists are cut to size.

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashSet;
use url::Url;

/// Names and values for an addon's address, in the order they're sent.
pub type Extra = Vec<(String, String)>;

#[derive(Clone, Debug)]
pub struct Manifest {
    pub name: String,
    pub description: String,
    pub logo: Option<String>,
    pub catalogs: Vec<Catalog>,
    resources: Vec<Resource>,
    pub needs_setup: bool,
}

#[derive(Clone, Debug)]
pub struct Catalog {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub can_search: bool,
    pub can_skip: bool,
    /// What must be asked for with this list, with the value BackRow uses: "New" needs a year, say.
    pub required: Extra,
    pub genres: Vec<String>,
    /// Without this it needs something BackRow can't fill in (a search, or ids of shows), so it
    /// isn't a row.
    pub browsable: bool,
}

#[derive(Clone, Debug)]
struct Resource {
    name: String,
    kinds: Vec<String>,
    id_prefixes: Vec<String>,
}

/// A movie or show as a list has it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Card {
    /// The addon's word for what it is: "movie", "series" or its own.
    pub kind: String,
    pub id: String,
    pub name: String,
    pub year: Option<String>,
    pub poster: Option<String>,
    pub background: Option<String>,
    pub description: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Details {
    pub card: Card,
    pub runtime: Option<String>,
    pub imdb_rating: Option<String>,
    pub genres: Vec<String>,
    pub directors: Vec<String>,
    pub cast: Vec<String>,
    pub episodes: Vec<Episode>,
    pub addon_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Episode {
    pub id: String,
    pub season: u32,
    pub episode: u32,
    pub name: Option<String>,
    pub released: Option<Day>,
    pub overview: Option<String>,
    pub thumbnail: Option<String>,
}

/// Days since 1 January 1970.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(pub i64);

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub name: String,
    pub description: Option<String>,
    /// What the addon calls sources of the same kind, for the next episode.
    pub group: Option<String>,
    /// How large the video is, in bytes. Only the phone shows it.
    #[allow(dead_code)]
    pub size: Option<u64>,
    pub from: StreamSource,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StreamSource {
    Url(String),
    Torrent {
        magnet: String,
        file_index: Option<usize>,
        file_name: Option<String>,
    },
}

/// Where a title can be watched.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Streams {
    pub streams: Vec<Stream>,
    /// How many more there are that BackRow can't play.
    pub unplayable: usize,
}

const MAX_CATALOGS: usize = 100;
const MAX_CARDS: usize = 200;
const MAX_EPISODES: usize = 5000;
const MAX_STREAMS: usize = 200;
const MAX_TRACKERS: usize = 30;
const MAX_URL_LENGTH: usize = 2048;
const MAX_MAGNET_LENGTH: usize = 8192;
/// Live TV and channels aren't something to watch together from a start.
const SKIPPED_KINDS: [&str; 3] = ["tv", "channel", "events"];

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value, max: usize) -> Option<String> {
    let s = match v {
        Value::String(s) => plain(s.trim()),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let s: String = s.chars().take(max).collect();
    (!s.is_empty()).then_some(s)
}

/// Some addons pass on text written for web pages: "O&apos;Dea". The window shows it as plain text.
fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let code = rest[1..]
            .find(';')
            .filter(|end| *end <= 8)
            .map(|end| &rest[1..=end]);
        match code.and_then(|code| Some((letter(code)?, code.len() + 2))) {
            Some((letter, length)) => {
                out.push(letter);
                rest = &rest[length..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The letter a web-page code stands for: "amp", "#39" or "#x27".
fn letter(code: &str) -> Option<char> {
    let code = code.to_ascii_lowercase();
    let number = match code.as_str() {
        "amp" => return Some('&'),
        "apos" => return Some('\''),
        "quot" => return Some('"'),
        "lt" => return Some('<'),
        "gt" => return Some('>'),
        "nbsp" => return Some(' '),
        code => {
            let digits = code.strip_prefix('#')?;
            match digits.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            }
        }
    };
    char::from_u32(number).filter(|c| *c >= ' ')
}

/// Names from a list, or from one string with commas (older addons).
fn names(v: &Value, max: usize) -> Vec<String> {
    let all: Vec<Option<String>> = match v {
        Value::String(s) => s
            .split(',')
            .map(|name| text(&Value::from(name), 100))
            .collect(),
        v => list(v).iter().map(|name| text(name, 100)).collect(),
    };
    let mut seen = HashSet::new();
    all.into_iter()
        .flatten()
        .filter(|name| seen.insert(name.clone()))
        .take(max)
        .collect()
}

fn image(v: &Value) -> Option<String> {
    let s = v.as_str().filter(|s| s.len() <= MAX_URL_LENGTH)?.trim();
    let bare = match s.get(..7) {
        Some(start) if start.eq_ignore_ascii_case("http://") => &s[7..],
        _ => s
            .strip_prefix("//")
            .or_else(|| s.strip_prefix("https://"))?,
    };
    let url = format!("https://{bare}");
    Url::parse(&url).is_ok().then_some(url)
}

fn whole(v: &Value) -> Option<u32> {
    let n = match v {
        Value::String(s) => s.trim().parse::<f64>().ok()?,
        v => v.as_f64()?,
    };
    (n.fract() == 0.0 && (0.0..100_000.0).contains(&n)).then_some(n as u32)
}

/// An addon's own name for a kind or a thing, as it goes back in its addresses.
fn token(v: &Value) -> Option<String> {
    v.as_str()
        .filter(|s| !s.is_empty() && s.len() <= 300)
        .map(str::to_string)
}

fn is_skipped(kind: &str) -> bool {
    SKIPPED_KINDS.contains(&kind.to_lowercase().as_str())
}

pub fn manifest(json: &Value) -> Result<Manifest, String> {
    let (Some(_), Some(name), Some(resources)) = (
        text(&json["id"], 200),
        text(&json["name"], 80),
        json["resources"].as_array(),
    ) else {
        return Err("There's no addon at that address".into());
    };
    let kinds = names(&json["types"], 50);
    let prefixes = names(&json["idPrefixes"], 50);
    let own = |v: &Value, all: &[String]| {
        if v.is_array() {
            names(v, 50)
        } else {
            all.to_vec()
        }
    };
    let resources = resources
        .iter()
        .filter_map(|r| {
            Some(match r {
                Value::String(name) => Resource {
                    name: name.clone(),
                    kinds: kinds.clone(),
                    id_prefixes: prefixes.clone(),
                },
                r => Resource {
                    name: text(&r["name"], 50)?,
                    kinds: own(&r["types"], &kinds),
                    id_prefixes: own(&r["idPrefixes"], &prefixes),
                },
            })
        })
        .collect();
    Ok(Manifest {
        name,
        description: text(&json["description"], 500).unwrap_or_default(),
        logo: image(&json["logo"]),
        needs_setup: json["behaviorHints"]["configurationRequired"] == true,
        resources,
        catalogs: list(&json["catalogs"])
            .iter()
            .filter_map(catalog)
            .take(MAX_CATALOGS)
            .collect(),
    })
}

fn catalog(c: &Value) -> Option<Catalog> {
    let kind = token(&c["type"])?;
    let id = token(&c["id"])?;
    if is_skipped(&kind) {
        return None;
    }
    let extras = list(&c["extra"]);
    let extra = |name: &str| extras.iter().find(|e| e["name"] == name);
    let mut supported = names(&c["extraSupported"], 50);
    supported.extend(extras.iter().filter_map(|e| text(&e["name"], 50)));
    let mut needed = names(&c["extraRequired"], 50);
    for e in extras.iter().filter(|e| e["isRequired"] == true) {
        // One without a name can't be filled in.
        let name = text(&e["name"], 50).unwrap_or_default();
        if !needed.contains(&name) {
            needed.push(name);
        }
    }
    let mut required = Extra::new();
    let mut browsable = true;
    for name in &needed {
        let value = extra(name).and_then(|e| {
            text(&e["default"], 100).or_else(|| names(&e["options"], 1).into_iter().next())
        });
        match value {
            Some(value) if name != "search" => required.push((name.clone(), value)),
            _ => browsable = false,
        }
    }
    let supports = |name: &str| supported.iter().any(|s| s == name);
    Some(Catalog {
        name: text(&c["name"], 80).unwrap_or_else(|| id.chars().take(80).collect()),
        can_search: supports("search") && needed.iter().all(|n| n == "search"),
        can_skip: supports("skip"),
        required,
        // "New" lists use the genre for years, and some lists start theirs with "None" or "All".
        genres: extra("genre")
            .map(|e| names(&e["options"], 60))
            .unwrap_or_default()
            .into_iter()
            .filter(|genre| {
                !genre.starts_with(|c: char| c.is_ascii_digit())
                    && !genre.eq_ignore_ascii_case("none")
                    && !genre.eq_ignore_ascii_case("all")
            })
            .collect(),
        browsable,
        kind,
        id,
    })
}

impl Manifest {
    /// Whether the addon answers this kind of question about this title.
    pub fn answers(&self, resource: &str, kind: &str, id: &str) -> bool {
        self.resources.iter().any(|r| {
            r.name == resource
                && r.kinds.iter().any(|k| k == kind)
                && (r.id_prefixes.is_empty() || r.id_prefixes.iter().any(|p| id.starts_with(p)))
        })
    }

    pub fn offers(&self, resource: &str) -> bool {
        self.resources.iter().any(|r| r.name == resource)
    }
}

/// What JavaScript's `encodeURIComponent` leaves as it is, which is what addons expect.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

fn encode(s: &str) -> String {
    utf8_percent_encode(s, COMPONENT).to_string()
}

/// `<addon>/<resource>/<kind>/<id>[/<name=value&…>].json`, keeping a `?query` the addon's address has.
pub fn resource_url(manifest: &Url, resource: &str, kind: &str, id: &str, extra: &Extra) -> String {
    let base = manifest
        .path()
        .strip_suffix("/manifest.json")
        .unwrap_or(manifest.path());
    let mut address = format!(
        "{}{base}/{resource}/{}/{}",
        manifest.origin().ascii_serialization(),
        encode(kind),
        encode(id),
    );
    let extra: Vec<String> = extra
        .iter()
        .map(|(name, value)| format!("{}={}", encode(name), encode(value)))
        .collect();
    if !extra.is_empty() {
        address.push('/');
        address.push_str(&extra.join("&"));
    }
    address.push_str(".json");
    if let Some(query) = manifest.query() {
        address.push('?');
        address.push_str(query);
    }
    address
}

fn card(v: &Value) -> Option<Card> {
    let kind = token(&v["type"]).filter(|kind| !is_skipped(kind))?;
    let year = text(&v["releaseInfo"], 20)
        .or_else(|| text(&v["year"], 20))
        .or_else(|| text(&v["released"], 4));
    Some(Card {
        kind,
        id: token(&v["id"])?,
        name: text(&v["name"], 300)?,
        year: year.map(|year| tidy_years(&year)),
        poster: image(&v["poster"]),
        background: image(&v["background"]),
        description: text(&v["description"], 3000),
    })
}

/// "2008-2013" reads "2008–2013". "2008–" is a show still running.
fn tidy_years(year: &str) -> String {
    match year.split_once(['–', '—', '-']) {
        Some((from, to)) => format!("{}–{}", from.trim_end(), to.trim_start()),
        None => year.to_string(),
    }
}

/// How many titles an addon's list answer holds.
pub fn count_cards(json: &Value) -> usize {
    list(&json["metas"]).len()
}

pub fn cards(json: &Value) -> Vec<Card> {
    list(&json["metas"])
        .iter()
        .take(MAX_CARDS)
        .filter_map(card)
        .collect()
}

pub fn details(json: &Value, addon_name: &str) -> Option<Details> {
    let meta = &json["meta"];
    let card = card(meta)?;
    // Newer addons list people and genres as links, by category.
    let linked = |categories: &[&str]| -> Value {
        let is_in = |link: &&Value| {
            link["category"]
                .as_str()
                .is_some_and(|c| categories.contains(&c.to_lowercase().as_str()))
        };
        let links = list(&meta["links"]).iter().filter(is_in);
        links
            .map(|link| link["name"].clone())
            .collect::<Vec<_>>()
            .into()
    };
    let pick = |own: &Value, categories: &[&str], max: usize| {
        let found = names(own, max);
        if found.is_empty() {
            names(&linked(categories), max)
        } else {
            found
        }
    };
    let rating = text(&meta["imdbRating"], 10)
        .or_else(|| text(&linked(&["imdb"])[0], 10))
        .and_then(|rating| rating.parse::<f64>().ok())
        .filter(|rating| *rating > 0.0 && *rating <= 10.0);
    let genres = if meta["genres"].is_null() {
        &meta["genre"]
    } else {
        &meta["genres"]
    };
    Some(Details {
        runtime: text(&meta["runtime"], 30),
        imdb_rating: rating.map(|rating| format!("{rating:.1}")),
        genres: pick(genres, &["genre", "genres"], 6),
        directors: pick(&meta["director"], &["director", "directors"], 4),
        cast: pick(&meta["cast"], &["cast", "actor", "actors"], 12),
        // Some addons list a movie itself as its one video.
        episodes: if card.kind == "movie" {
            Vec::new()
        } else {
            episodes(&meta["videos"])
        },
        addon_name: addon_name.to_string(),
        card,
    })
}

fn episodes(videos: &Value) -> Vec<Episode> {
    let mut seen = HashSet::new();
    let mut episodes: Vec<Episode> = list(videos)
        .iter()
        .take(MAX_EPISODES)
        .filter_map(|v| {
            Some(Episode {
                id: token(&v["id"])?,
                season: whole(&v["season"])?,
                episode: whole(&v["episode"]).or_else(|| whole(&v["number"]))?,
                name: text(&v["title"], 300).or_else(|| text(&v["name"], 300)),
                released: text(&v["released"], 40)
                    .or_else(|| text(&v["firstAired"], 40))
                    .and_then(|date| Day::parse(&date)),
                overview: text(&v["overview"], 1000).or_else(|| text(&v["description"], 1000)),
                thumbnail: image(&v["thumbnail"]),
            })
        })
        .filter(|episode| seen.insert(episode.id.clone()))
        .collect();
    episodes.sort_by_key(|e| (e.season, e.episode));
    episodes
}

impl Day {
    /// Today, by this PC's clock.
    pub fn today() -> Day {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        Day((now.as_secs() / 86_400) as i64)
    }

    /// The day in "2020-01-08" or "2020-01-08T00:00:00.000Z".
    fn parse(date: &str) -> Option<Day> {
        let mut parts = date.get(..10)?.splitn(3, '-');
        let mut number = || parts.next()?.parse::<i64>().ok();
        let (year, month, day) = (number()?, number()?, number()?);
        if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
            return None;
        }
        // The year starts in March here, so the odd-sized February comes last.
        let year = if month <= 2 { year - 1 } else { year };
        let era = year.div_euclid(400);
        let year_of_era = year - era * 400;
        let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        Some(Day(era * 146_097 + day_of_era - 719_468))
    }

    /// "8 January 2020"
    pub fn name(self) -> String {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let days = self.0 + 719_468;
        let era = days.div_euclid(146_097);
        let day_of_era = days - era * 146_097;
        let year_of_era =
            (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let month = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * month + 2) / 5 + 1;
        let month = (month + 2) % 12;
        let year = year_of_era + era * 400 + i64::from(month < 2);
        format!("{day} {} {year}", MONTHS[month as usize])
    }
}

/// An addon's answer about where to watch a title. What BackRow can't play is only counted.
pub fn streams(json: &Value, addon_name: &str) -> Streams {
    let sent = list(&json["streams"]);
    let mut streams: Vec<Stream> = sent
        .iter()
        .filter_map(|s| {
            Some(Stream {
                from: stream_source(s.as_object()?)?,
                name: text(&s["name"], 200).unwrap_or_else(|| addon_name.to_string()),
                // "title" is the older name for it.
                description: text(&s["description"], 1000).or_else(|| text(&s["title"], 1000)),
                group: text(&s["behaviorHints"]["bingeGroup"], 200),
                size: s["behaviorHints"]["videoSize"].as_u64(),
            })
        })
        .collect();
    let unplayable = sent.len() - streams.len();
    streams.truncate(MAX_STREAMS);
    Streams {
        streams,
        unplayable,
    }
}

fn stream_source(s: &Map<String, Value>) -> Option<StreamSource> {
    let get = |name: &str| s.get(name).unwrap_or(&Value::Null);
    let hints = get("behaviorHints");
    if let Some(hash) = text(get("infoHash"), 41) {
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let trackers = list(get("sources"))
            .iter()
            .filter_map(|t| t.as_str().filter(|t| t.len() <= 500))
            .filter_map(|t| {
                let (word, address) = t.split_once(':')?;
                let (scheme, _) = address.split_once("://")?;
                let known = ["http", "https", "udp", "ws", "wss"];
                let is_known = known.contains(&scheme.to_lowercase().as_str());
                (word.eq_ignore_ascii_case("tracker") && is_known).then_some(address)
            })
            .take(MAX_TRACKERS);
        let mut magnet = format!("magnet:?xt=urn:btih:{}", hash.to_lowercase());
        for tracker in trackers {
            magnet.push_str("&tr=");
            magnet.push_str(&encode(tracker));
        }
        return (magnet.len() <= MAX_MAGNET_LENGTH).then(|| StreamSource::Torrent {
            magnet,
            file_index: whole(get("fileIdx")).map(|index| index as usize),
            file_name: text(&hints["filename"], 512),
        });
    }
    let address = get("url").as_str().filter(|u| u.len() <= MAX_URL_LENGTH)?;
    let url = Url::parse(address).ok()?;
    if !["http", "https"].contains(&url.scheme()) || is_playlist(&url) {
        return None;
    }
    // The room shares only the link, so one that needs its own headers wouldn't open for friends.
    let headers = hints["proxyHeaders"].as_object();
    if headers.is_some_and(|headers| !headers.is_empty()) {
        return None;
    }
    Some(StreamSource::Url(address.to_string()))
}

/// HLS and DASH: lists of many small files, which BackRow doesn't play.
pub fn is_playlist(url: &Url) -> bool {
    let path = url.path().to_lowercase();
    [".m3u", ".m3u8", ".mpd"]
        .iter()
        .any(|end| path.ends_with(end))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Cut down from Cinemeta's real manifest.
    fn cinemeta() -> Manifest {
        manifest(&json!({
            "id": "com.linvo.cinemeta",
            "version": "3.0.14",
            "name": "Cinemeta",
            "resources": ["catalog", "meta", "addon_catalog"],
            "types": ["movie", "series"],
            "idPrefixes": ["tt"],
            "catalogs": [
                { "type": "movie", "id": "top", "name": "Popular",
                  "extra": [{ "name": "genre", "options": ["Action"] }, { "name": "search" }, { "name": "skip" }] },
                { "type": "movie", "id": "year", "name": "New",
                  "extra": [{ "name": "genre", "options": ["2026", "2025"], "isRequired": true }, { "name": "skip" }],
                  "extraSupported": ["genre", "skip"], "extraRequired": ["genre"] },
                { "type": "series", "id": "last-videos", "name": "Last videos",
                  "extra": [{ "name": "lastVideosIds", "isRequired": true }] },
                { "type": "movie", "id": "find", "name": "Search", "extra": [{ "name": "search", "isRequired": true }] },
                { "type": "tv", "id": "live", "name": "Live TV" },
            ],
        }))
        .unwrap()
    }

    #[test]
    fn knows_which_lists_can_be_rows_and_which_can_search() {
        let manifest = cinemeta();
        let rows: Vec<_> = manifest.catalogs.iter().filter(|c| c.browsable).collect();
        assert_eq!(
            rows.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["top", "year"]
        );
        assert!(rows[0].required.is_empty() && rows[0].can_skip);
        assert_eq!(
            rows[1].required,
            [("genre".to_string(), "2026".to_string())]
        );
        assert_eq!(rows[0].genres, ["Action"]);
        assert!(rows[1].genres.is_empty());
        let search = manifest.catalogs.iter().filter(|c| c.can_search);
        assert_eq!(
            search.map(|c| c.id.as_str()).collect::<Vec<_>>(),
            ["top", "find"]
        );
        assert!(manifest.catalogs.iter().all(|c| c.kind != "tv"));
    }

    #[test]
    fn uses_the_manifests_kinds_and_prefixes_for_plain_resources() {
        let manifest = cinemeta();
        assert!(manifest.answers("meta", "movie", "tt0017136"));
        assert!(!manifest.answers("meta", "movie", "tmdb:19"));
        assert!(!manifest.answers("stream", "movie", "tt0017136"));
    }

    #[test]
    fn rejects_anything_that_isnt_an_addon() {
        for bad in [
            json!(null),
            json!([]),
            json!("x"),
            json!({}),
            json!({ "id": "a", "name": "b" }),
        ] {
            assert!(manifest(&bad).unwrap_err().contains("no addon"), "{bad}");
        }
    }

    #[test]
    fn builds_addresses_keeping_the_addons_settings() {
        let address = |manifest: &str, resource, kind, id, extra: &[(&str, &str)]| {
            let extra = extra
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect();
            resource_url(&Url::parse(manifest).unwrap(), resource, kind, id, &extra)
        };
        assert_eq!(
            address(
                "https://a.test/u1/conf/manifest.json?k=1",
                "meta",
                "series",
                "tmdb:19",
                &[]
            ),
            "https://a.test/u1/conf/meta/series/tmdb%3A19.json?k=1"
        );
        assert_eq!(
            address(
                "https://a.test/manifest.json",
                "catalog",
                "movie",
                "top",
                &[("search", "a/b & c"), ("skip", "50")]
            ),
            "https://a.test/catalog/movie/top/search=a%2Fb%20%26%20c&skip=50.json"
        );
    }

    #[test]
    fn keeps_good_titles_and_drops_broken_ones() {
        let found = cards(&json!({ "metas": [
            { "id": "tt1", "type": "series", "name": " Show ", "releaseInfo": "2008-2013", "poster": "http://img.test/a.jpg" },
            { "id": "tt2", "type": "movie", "name": "Film", "year": 1927, "poster": "javascript:alert(1)" },
            { "id": "tt3", "type": "movie" },
            null,
        ] }));
        let found: Vec<_> = found
            .iter()
            .map(|c| (c.name.as_str(), c.year.as_deref(), c.poster.as_deref()))
            .collect();
        assert_eq!(
            found,
            [
                ("Show", Some("2008–2013"), Some("https://img.test/a.jpg")),
                ("Film", Some("1927"), None),
            ]
        );
        assert!(cards(&json!({ "metas": "no" })).is_empty());
    }

    #[test]
    fn reads_a_movie() {
        let film = details(
            &json!({ "meta": {
                "id": "tt0017136", "type": "movie", "name": "Metropolis", "runtime": "153 min", "imdbRating": "8.3",
                "genre": ["Drama", "Sci-Fi"], "director": ["Fritz Lang"], "cast": ["Brigitte Helm", "Alfred Abel"],
                "videos": [{ "id": "tt0017136", "season": 1, "episode": 1 }],
            } }),
            "Cinemeta",
        )
        .unwrap();
        assert_eq!(film.runtime.as_deref(), Some("153 min"));
        assert_eq!(film.imdb_rating.as_deref(), Some("8.3"));
        assert_eq!(film.genres, ["Drama", "Sci-Fi"]);
        assert_eq!(film.directors, ["Fritz Lang"]);
        assert!(film.episodes.is_empty());
    }

    #[test]
    fn orders_episodes_and_reads_both_ways_of_writing_them() {
        let show = details(
            &json!({ "meta": { "id": "tt1", "type": "series", "name": "Show", "imdbRating": "", "videos": [
                { "id": "tt1:1:2", "season": 1, "number": 2, "name": "Two", "firstAired": "2020-01-08T00:00:00.000Z" },
                { "id": "tt1:1:1", "season": 1, "episode": 1, "title": "One", "overview": "It starts." },
                { "id": "tt1:1:1", "season": 1, "episode": 1 },
                { "id": "x" },
            ] } }),
            "A",
        )
        .unwrap();
        assert_eq!(show.imdb_rating, None);
        let episodes: Vec<_> = show
            .episodes
            .iter()
            .map(|e| {
                (
                    e.episode,
                    e.name.as_deref().unwrap(),
                    e.released.map(Day::name),
                )
            })
            .collect();
        assert_eq!(
            episodes,
            [
                (1, "One", None),
                (2, "Two", Some("8 January 2020".to_string()))
            ]
        );
    }

    #[test]
    fn counts_days() {
        assert_eq!(Day::parse("1970-01-01"), Some(Day(0)));
        assert_eq!(Day::parse("2000-03-01"), Some(Day(11_017)));
        for date in ["1927-01-10", "2024-02-29", "2026-12-31"] {
            let next = Day(Day::parse(date).unwrap().0 + 1).name();
            let expected = match date {
                "1927-01-10" => "11 January 1927",
                "2024-02-29" => "1 March 2024",
                _ => "1 January 2027",
            };
            assert_eq!(next, expected);
        }
        assert_eq!(Day::parse("soon"), None);
        assert_eq!(Day::parse("2020-13-01"), None);
    }

    #[test]
    fn reads_people_and_genres_listed_as_links() {
        let film = details(
            &json!({ "meta": { "id": "tmdb:1", "type": "movie", "name": "Film", "links": [
                { "name": "7.5", "category": "imdb" },
                { "name": "Drama", "category": "Genres" },
                { "name": "Someone", "category": "Cast" },
                { "name": "Them", "category": "Directors" },
            ] } }),
            "A",
        )
        .unwrap();
        assert_eq!(film.imdb_rating.as_deref(), Some("7.5"));
        assert_eq!(
            (film.genres, film.cast),
            (vec!["Drama".into()], vec!["Someone".into()])
        );
        assert_eq!(film.directors, ["Them"]);
    }

    #[test]
    fn reads_web_page_codes_as_the_letters_they_stand_for() {
        let film = details(
            &json!({ "meta": { "id": "tt1", "type": "movie", "name": "Tom &amp; Jerry",
                "cast": ["Judith O&apos;Dea", "Andr&#233;", "a &unknown; b", "&#x27;é&"] } }),
            "A",
        )
        .unwrap();
        assert_eq!(film.card.name, "Tom & Jerry");
        assert_eq!(film.cast, ["Judith O'Dea", "André", "a &unknown; b", "'é&"]);
    }

    #[test]
    fn reads_links_and_torrents() {
        let hash = "0123456789ABCDEF0123456789abcdef01234567";
        let found = streams(
            &json!({ "streams": [
                { "name": "1080p", "title": "Restored", "url": "https://films.test/charade.mkv" },
                { "infoHash": hash, "fileIdx": 2,
                  "sources": ["tracker:udp://tracker.test:80/announce", "dht:abc", "tracker:file:///c:/x"],
                  "behaviorHints": { "filename": "Charade.mkv", "bingeGroup": "films|1080p",
                                     "videoSize": 1_500_000_000 } },
            ] }),
            "Films",
        );
        assert_eq!(found.unplayable, 0);
        assert_eq!(
            found.streams,
            [
                Stream {
                    name: "1080p".into(),
                    description: Some("Restored".into()),
                    group: None,
                    size: None,
                    from: StreamSource::Url("https://films.test/charade.mkv".into()),
                },
                Stream {
                    name: "Films".into(),
                    description: None,
                    group: Some("films|1080p".into()),
                    size: Some(1_500_000_000),
                    from: StreamSource::Torrent {
                        magnet: format!(
                            "magnet:?xt=urn:btih:{}&tr=udp%3A%2F%2Ftracker.test%3A80%2Fannounce",
                            hash.to_lowercase()
                        ),
                        file_index: Some(2),
                        file_name: Some("Charade.mkv".into()),
                    },
                },
            ]
        );
    }

    #[test]
    fn counts_what_it_cant_play() {
        let sent = json!({ "streams": [
            { "externalUrl": "https://shop.test/charade" },
            { "ytId": "abc" },
            { "url": "https://films.test/live.m3u8?x=1" },
            { "url": "file:///c:/secret.mp4" },
            { "url": "https://films.test/a.mp4", "behaviorHints": { "proxyHeaders": { "request": { "referer": "x" } } } },
            { "infoHash": "nope" },
            null,
        ] });
        assert_eq!(
            streams(&sent, "Films"),
            Streams {
                streams: vec![],
                unplayable: 7
            }
        );
        assert_eq!(streams(&json!("nonsense"), "Films"), Streams::default());
    }
}
