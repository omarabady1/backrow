//! The addons this PC uses for browsing, listed in addons.json in the data folder, and everything
//! asked of them: lists, search, details, and where a title can be watched. BackRow comes with no
//! addon that supplies video; those are the ones the person adds.
//!
//! Everything here waits for disk and network, so the window asks from other threads.

use crate::addon_parse::{self as parse, Card, Details, Extra, Manifest, Streams};
use crate::disk_cache::{DiskCache, name_of};
use crate::web::{self, Fetch, Limits};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use url::Url;

/// Stremio's own catalog of movies and shows. It needs no key or account.
pub const CINEMETA_URL: &str = "https://v3-cinemeta.strem.io/manifest.json";

const HOUR: Duration = Duration::from_secs(60 * 60);
/// How long an answer is used before asking again. Older ones still serve when the addon is down.
const MANIFEST_FRESH: Duration = HOUR.saturating_mul(24);
const CATALOG_FRESH: Duration = HOUR.saturating_mul(3);
const DETAILS_FRESH: Duration = HOUR.saturating_mul(24);
const SEARCH_FRESH: Duration = HOUR.saturating_mul(3);
const TIMEOUT: Duration = Duration::from_secs(15);
/// Search waits for every addon, so a slow one gets less time.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(8);
/// An addon may ask other servers before it answers with sources.
const STREAMS_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_JSON_BYTES: usize = 16 * 1024 * 1024;
const IMAGE_LIMITS: Limits = Limits {
    timeout: Duration::from_secs(20),
    max_bytes: 12 * 1024 * 1024,
    allow_private: false,
};
const JSON_CACHE_BYTES: u64 = 60 * 1024 * 1024;
const IMAGE_CACHE_BYTES: u64 = 300 * 1024 * 1024;
const MAX_ADDONS: usize = 30;
const MAX_SEARCH_TITLES: usize = 40;
pub const MAX_SEARCH_LENGTH: usize = 100;

#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    url: String,
    enabled: bool,
}

/// An addon as its settings show it.
#[derive(Clone, Debug)]
pub struct AddonInfo {
    pub id: String,
    pub host: String,
    pub built_in: bool,
    pub enabled: bool,
    pub name: String,
    pub description: String,
    pub logo: Option<String>,
    /// Why it isn't working.
    pub problem: Option<String>,
    pub has_streams: bool,
}

/// A list of titles an addon offers.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub addon_id: String,
    pub addon_name: String,
    pub kind: String,
    pub id: String,
    pub name: String,
    pub genres: Vec<String>,
    /// The one genre this row is narrowed to.
    pub genre: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Rows {
    pub rows: Vec<Row>,
    /// The addons that couldn't be reached.
    pub failed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub titles: Vec<Card>,
    /// Where the next page starts.
    pub next: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Found {
    /// By kind.
    pub groups: Vec<(String, Vec<Card>)>,
    pub failed: Vec<String>,
}

struct InUse {
    id: String,
    url: Url,
    manifest: Manifest,
}

pub struct Addons {
    file: PathBuf,
    /// Added ones in order, then Cinemeta: what the person added comes first.
    saved: Mutex<Vec<Saved>>,
    answers: DiskCache,
    images: DiskCache,
    fetch: Fetch,
}

impl Addons {
    pub fn open(folder: &Path, fetch: Fetch) -> Addons {
        let file = folder.join("addons.json");
        let mut saved: Vec<Saved> = std::fs::read(&file)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default();
        saved.retain(|a| Url::parse(&a.url).is_ok());
        if !saved.iter().any(|a| a.url == CINEMETA_URL) {
            saved.push(Saved {
                url: CINEMETA_URL.into(),
                enabled: true,
            });
        }
        Addons {
            file,
            saved: Mutex::new(saved),
            answers: DiskCache::open(&folder.join("cache/addons"), JSON_CACHE_BYTES),
            images: DiskCache::open(&folder.join("cache/images"), IMAGE_CACHE_BYTES),
            fetch,
        }
    }

    /// Clears old answers and pictures off the disk.
    pub fn tidy(&self) {
        self.answers.prune();
        self.images.prune();
    }

    pub fn list(&self) -> Vec<AddonInfo> {
        let saved = self.saved.lock().unwrap().clone();
        at_once(&saved, |a| {
            let url = Url::parse(&a.url).expect("checked when it was added or read");
            let built_in = a.url == CINEMETA_URL;
            let host = host(&url);
            let mut info = AddonInfo {
                id: name_of(&a.url),
                name: if built_in {
                    "Cinemeta".into()
                } else {
                    host.clone()
                },
                host,
                built_in,
                enabled: a.enabled,
                description: String::new(),
                logo: None,
                problem: None,
                has_streams: false,
            };
            match self.manifest(&url, MANIFEST_FRESH) {
                Ok(manifest) => {
                    info.has_streams = manifest.offers("stream");
                    (info.name, info.description) = (manifest.name, manifest.description);
                    info.logo = manifest.logo;
                }
                Err(e) => info.problem = Some(e),
            }
            info
        })
    }

    /// Adds the addon at an address the person pasted.
    pub fn add(&self, input: &str) -> Result<(), String> {
        let url = manifest_url(input)?;
        let has = |saved: &[Saved]| saved.iter().any(|a| a.url == url.as_str());
        {
            let saved = self.saved.lock().unwrap();
            if has(&saved) {
                return Err("You already have that addon".into());
            }
            if saved.len() >= MAX_ADDONS {
                return Err("That's as many addons as BackRow keeps. Remove one first.".into());
            }
        }
        let manifest = self
            .manifest(&url, Duration::ZERO)
            .map_err(|e| format!("Couldn't add that addon: {e}"))?;
        let name = &manifest.name;
        if manifest.needs_setup {
            return Err(format!(
                "{name} has to be set up on its own site first. Then paste the link it gives you."
            ));
        }
        if !["catalog", "meta", "stream"]
            .iter()
            .any(|resource| manifest.offers(resource))
        {
            return Err(format!(
                "{name} has no movie lists, details or video, so BackRow can't use it yet."
            ));
        }
        let mut saved = self.saved.lock().unwrap();
        // Two clicks in a row may both have got this far.
        if !has(&saved) {
            let end = saved
                .iter()
                .position(|a| a.url == CINEMETA_URL)
                .unwrap_or(saved.len());
            saved.insert(
                end,
                Saved {
                    url: url.to_string(),
                    enabled: true,
                },
            );
            self.save(&saved)?;
        }
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        let mut saved = self.saved.lock().unwrap();
        if name_of(CINEMETA_URL) == id {
            return Err("Cinemeta comes with BackRow. You can turn it off instead.".into());
        }
        saved.retain(|a| name_of(&a.url) != id);
        self.save(&saved)
    }

    pub fn set_enabled(&self, id: &str, enabled: bool) -> Result<(), String> {
        let mut saved = self.saved.lock().unwrap();
        for addon in saved.iter_mut().filter(|a| name_of(&a.url) == id) {
            addon.enabled = enabled;
        }
        self.save(&saved)
    }

    /// Every list the addons in use offer.
    pub fn rows(&self) -> Rows {
        let (addons, failed) = self.in_use();
        let rows = addons.iter().flat_map(|addon| {
            let lists = addon.manifest.catalogs.iter().filter(|c| c.browsable);
            lists.map(|c| {
                let mut genres = c.genres.clone();
                // Cinemeta answers for anime too, though it doesn't list it.
                if addon.url.as_str() == CINEMETA_URL && !genres.is_empty() {
                    genres.push("Anime".into());
                }
                Row {
                    addon_id: addon.id.clone(),
                    addon_name: addon.manifest.name.clone(),
                    kind: c.kind.clone(),
                    id: c.id.clone(),
                    name: c.name.clone(),
                    genres,
                    genre: None,
                }
            })
        });
        Rows {
            rows: rows.collect(),
            failed,
        }
    }

    /// One list's titles from number `skip` on.
    pub fn page(&self, row: &Row, skip: usize) -> Result<Page, String> {
        let url = self.find(&row.addon_id)?;
        let manifest = self.manifest(&url, MANIFEST_FRESH)?;
        let catalog = manifest
            .catalogs
            .iter()
            .find(|c| c.kind == row.kind && c.id == row.id && c.browsable)
            .ok_or("That addon no longer has this list")?;
        if skip > 0 && !catalog.can_skip {
            return Ok(Page {
                titles: Vec::new(),
                next: None,
            });
        }
        let mut extra: Extra = catalog.required.clone();
        if let Some(genre) = &row.genre {
            extra.retain(|(name, _)| name != "genre");
            extra.push(("genre".into(), genre.clone()));
        }
        if skip > 0 {
            extra.push(("skip".into(), skip.to_string()));
        }
        let address = parse::resource_url(&url, "catalog", &row.kind, &row.id, &extra);
        let answer = self.json(&url, &address, CATALOG_FRESH, TIMEOUT)?;
        // Counted as the addon sent them: it doesn't know which ones BackRow left out.
        let sent = parse::count_cards(&answer);
        Ok(Page {
            titles: parse::cards(&answer),
            next: (catalog.can_skip && sent > 0).then_some(skip + sent),
        })
    }

    /// Asks every addon that can search, and merges what they find by kind.
    pub fn search(&self, input: &str) -> Found {
        let query: String = input.trim().chars().take(MAX_SEARCH_LENGTH).collect();
        if query.is_empty() {
            return Found::default();
        }
        let (addons, mut failed) = self.in_use();
        let asks: Vec<(&InUse, String)> = addons
            .iter()
            .flat_map(|addon| {
                let lists = addon.manifest.catalogs.iter().filter(|c| c.can_search);
                let query = query.clone();
                lists.map(move |c| {
                    let extra = vec![("search".to_string(), query.clone())];
                    let address =
                        parse::resource_url(&addon.url, "catalog", &c.kind, &c.id, &extra);
                    (addon, address)
                })
            })
            .collect();
        let answers = at_once(&asks, |(addon, address)| {
            self.json(&addon.url, address, SEARCH_FRESH, SEARCH_TIMEOUT)
                .map(|answer| parse::cards(&answer))
        });
        let mut groups: Vec<(String, Vec<Card>)> = Vec::new();
        let mut seen = HashSet::new();
        for ((addon, _), answer) in asks.iter().zip(answers) {
            let Ok(cards) = answer else {
                if !failed.contains(&addon.manifest.name) {
                    failed.push(addon.manifest.name.clone());
                }
                continue;
            };
            for card in cards {
                // Addons number the same movie differently, so its name and first year count as
                // the same too.
                let year = card
                    .year
                    .as_ref()
                    .map(|year| year.chars().take(4).collect());
                let same = [
                    (card.kind.clone(), card.id.clone(), String::new()),
                    (
                        card.kind.clone(),
                        card.name.to_lowercase(),
                        year.unwrap_or_else(|| card.id.clone()),
                    ),
                ];
                if same.iter().any(|key| seen.contains(key)) {
                    continue;
                }
                seen.extend(same);
                let at = groups
                    .iter()
                    .position(|(kind, _)| *kind == card.kind)
                    .unwrap_or_else(|| {
                        groups.push((card.kind.clone(), Vec::new()));
                        groups.len() - 1
                    });
                if groups[at].1.len() < MAX_SEARCH_TITLES {
                    groups[at].1.push(card);
                }
            }
        }
        Found { groups, failed }
    }

    /// A title's details, from the first addon that has them.
    pub fn details(&self, kind: &str, id: &str) -> Result<Details, String> {
        let (addons, _) = self.in_use();
        let mut problem = "None of your addons has details for this title".to_string();
        for addon in addons
            .iter()
            .filter(|a| a.manifest.answers("meta", kind, id))
        {
            let address = parse::resource_url(&addon.url, "meta", kind, id, &Extra::new());
            match self.json(&addon.url, &address, DETAILS_FRESH, TIMEOUT) {
                Ok(answer) => {
                    if let Some(details) = parse::details(&answer, &addon.manifest.name) {
                        return Ok(details);
                    }
                }
                Err(e) => problem = format!("{} didn't answer: {e}", addon.manifest.name),
            }
        }
        Err(problem)
    }

    /// The addons in use that may have video for a movie or episode, by id and name.
    pub fn stream_addons(&self, kind: &str, id: &str) -> Vec<(String, String)> {
        let (addons, _) = self.in_use();
        addons
            .into_iter()
            .filter(|a| a.manifest.answers("stream", kind, id))
            .map(|a| (a.id, a.manifest.name))
            .collect()
    }

    /// Where one addon says it can be watched. Asked anew each time, since links stop working
    /// after a while.
    pub fn streams(&self, addon_id: &str, kind: &str, id: &str) -> Result<Streams, String> {
        let url = self.find(addon_id)?;
        let name = self.manifest(&url, MANIFEST_FRESH)?.name;
        let address = parse::resource_url(&url, "stream", kind, id, &Extra::new());
        self.ask(&url, &address, STREAMS_TIMEOUT)
            .and_then(|bytes| read_json(&bytes))
            .map(|answer| parse::streams(&answer, &name))
            .map_err(|e| format!("{name} didn't answer: {e}"))
    }

    /// Whether video at this address may be played: anything public over https, and what an addon
    /// on the person's own network has there too.
    pub fn may_play(&self, address: &str) -> Result<(), String> {
        let own = |url: &Url| {
            let saved = self.saved.lock().unwrap();
            saved
                .iter()
                .filter(|a| a.enabled)
                .filter_map(|a| Url::parse(&a.url).ok())
                .any(|addon| addon.host() == url.host())
        };
        let is_own = Url::parse(address).is_ok_and(|url| web::is_private(&url) && own(&url));
        web::check(address, is_own).map(|_| ())
    }

    /// A poster or backdrop.
    pub fn image(&self, address: &str) -> Result<Vec<u8>, String> {
        let kept = self.images.get(address);
        if let Some((bytes, _)) = kept {
            return Ok(bytes);
        }
        let bytes = web::fetch(address, IMAGE_LIMITS, &self.fetch)?;
        // Trust the picture's first bytes, not what the server calls it.
        if !is_picture(&bytes) {
            return Err("That isn't a picture".into());
        }
        self.images.set(address, &bytes);
        Ok(bytes)
    }

    fn in_use(&self) -> (Vec<InUse>, Vec<String>) {
        let mut saved = self.saved.lock().unwrap().clone();
        saved.retain(|a| a.enabled);
        let mut failed = Vec::new();
        let mut addons = Vec::new();
        let manifests = at_once(&saved, |a| {
            let url = Url::parse(&a.url).expect("checked when it was added or read");
            let manifest = self.manifest(&url, MANIFEST_FRESH);
            (url, manifest)
        });
        for (saved, (url, manifest)) in saved.iter().zip(manifests) {
            match manifest {
                Ok(manifest) => addons.push(InUse {
                    id: name_of(&saved.url),
                    url,
                    manifest,
                }),
                Err(_) if saved.url == CINEMETA_URL => failed.push("Cinemeta".into()),
                Err(_) => failed.push(host(&url)),
            }
        }
        (addons, failed)
    }

    fn manifest(&self, url: &Url, fresh: Duration) -> Result<Manifest, String> {
        parse::manifest(&self.json(url, url.as_str(), fresh, TIMEOUT)?)
    }

    /// An addon's answer: a recent one from disk, else a new one, else an old one from disk.
    fn json(
        &self,
        addon: &Url,
        address: &str,
        fresh: Duration,
        timeout: Duration,
    ) -> Result<Value, String> {
        let kept = self
            .answers
            .get(address)
            .and_then(|(bytes, age)| Some((read_json(&bytes).ok()?, age)));
        let old = match kept {
            Some((answer, age)) if age < fresh => return Ok(answer),
            Some((answer, _)) => Some(answer),
            None => None,
        };
        let new = self.ask(addon, address, timeout).and_then(|bytes| {
            let answer = read_json(&bytes)?;
            self.answers.set(address, &bytes);
            Ok(answer)
        });
        match (new, old) {
            (Err(_), Some(old)) => Ok(old),
            (new, _) => new,
        }
    }

    fn ask(&self, addon: &Url, address: &str, timeout: Duration) -> Result<Vec<u8>, String> {
        let limits = Limits {
            timeout,
            max_bytes: MAX_JSON_BYTES,
            allow_private: web::is_private(addon),
        };
        web::fetch(address, limits, &self.fetch)
    }

    fn find(&self, id: &str) -> Result<Url, String> {
        let saved = self.saved.lock().unwrap();
        saved
            .iter()
            .find(|a| name_of(&a.url) == id)
            .and_then(|a| Url::parse(&a.url).ok())
            .ok_or_else(|| "That addon isn't installed".into())
    }

    fn save(&self, saved: &[Saved]) -> Result<(), String> {
        let json = serde_json::to_vec_pretty(saved).expect("only text and flags");
        write_whole(&self.file, &json).map_err(|e| format!("Couldn't save that: {e}"))
    }
}

/// Writes a file so that it's never seen half written.
pub fn write_whole(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = file.with_extension("tmp");
    std::fs::write(&part, bytes)?;
    std::fs::rename(&part, file)
}

/// Does the same with each, all at the same time.
fn at_once<T: Sync, R: Send>(all: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    if let [one] = all {
        return vec![work(one)];
    }
    std::thread::scope(|scope| {
        let work = &work;
        let started: Vec<_> = all
            .iter()
            .map(|each| scope.spawn(move || work(each)))
            .collect();
        started
            .into_iter()
            .map(|thread| {
                thread
                    .join()
                    .unwrap_or_else(|e| std::panic::resume_unwind(e))
            })
            .collect()
    })
}

/// The address of an addon's manifest, from whatever form of its link the person pasted.
fn manifest_url(input: &str) -> Result<Url, String> {
    let link = input.trim();
    if link.is_empty() {
        return Err("Paste the addon's link first".into());
    }
    let link = match link.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("stremio") => format!("https://{rest}"),
        Some(_) => link.to_string(),
        None => format!("https://{link}"),
    };
    // Checked first as the person typed it; an addon on their own PC or network is theirs to add.
    let mut url = web::check(&link, true)?;
    url.set_fragment(None);
    let path = url.path().trim_end_matches('/').to_string();
    if path.ends_with("/configure") {
        return Err(
            "That's the addon's settings page. Finish there, then paste the link it gives you."
                .into(),
        );
    }
    if !path.ends_with("/manifest.json") {
        url.set_path(&format!("{path}/manifest.json"));
    }
    Ok(url)
}

fn host(url: &Url) -> String {
    match (url.host_str(), url.port()) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        (host, _) => host.unwrap_or_default().to_string(),
    }
}

fn read_json(bytes: &[u8]) -> Result<Value, String> {
    serde_json::from_slice(bytes).map_err(|_| "There's no addon at that address".into())
}

fn is_picture(bytes: &[u8]) -> bool {
    let at = |start: usize, what: &[u8]| bytes.get(start..start + what.len()) == Some(what);
    at(0, &[0xff, 0xd8, 0xff])
        || at(1, b"PNG")
        || (at(0, b"RIFF") && at(8, b"WEBP"))
        || at(0, b"GIF8")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::tests::answer;
    use serde_json::json;
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::time::SystemTime;

    const OTHER_URL: &str = "https://other.test/me/manifest.json";
    const TOP: &str = "https://v3-cinemeta.strem.io/catalog/movie/top";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

    type Pages = HashMap<String, Vec<u8>>;

    /// A pretend internet, and what was asked of it.
    #[derive(Clone, Default)]
    struct Web(Arc<Mutex<(Pages, Vec<String>)>>);

    impl Web {
        fn put(&self, url: &str, json: Value) {
            self.put_bytes(url, &serde_json::to_vec(&json).unwrap());
        }
        fn put_bytes(&self, url: &str, bytes: &[u8]) {
            self.0.lock().unwrap().0.insert(url.into(), bytes.into());
        }
        fn take(&self, url: &str) {
            self.0.lock().unwrap().0.remove(url);
        }
        fn asked(&self) -> usize {
            self.0.lock().unwrap().1.len()
        }
        fn open(&self, dir: &Path) -> Addons {
            let web = self.0.clone();
            let fetch: Fetch = Arc::new(move |url, _| {
                let mut web = web.lock().unwrap();
                web.1.push(url.to_string());
                let body = web.0.get(url.as_str()).ok_or(web::UNREACHABLE)?;
                Ok(answer(200, None, body.clone()))
            });
            Addons::open(dir, fetch)
        }
    }

    fn manifest(name: &str, prefixes: &[&str]) -> Value {
        json!({
            "id": name, "version": "1", "name": name, "resources": ["catalog", "meta"], "types": ["movie"],
            "idPrefixes": prefixes,
            "catalogs": [{ "type": "movie", "id": "top", "name": "Popular", "extra": [{ "name": "search" }, { "name": "skip" }] }],
        })
    }

    fn film(id: &str, name: &str, year: &str) -> Value {
        json!({ "id": id, "type": "movie", "name": name, "releaseInfo": year })
    }

    fn start() -> (tempfile::TempDir, Web) {
        let web = Web::default();
        web.put(CINEMETA_URL, manifest("Cinemeta", &["tt"]));
        web.put(OTHER_URL, manifest("Other", &["tt", "tmdb:"]));
        web.put(
            &format!("{TOP}.json"),
            json!({ "metas": [film("tt1", "One", "2001"), null] }),
        );
        web.put(
            &format!("{TOP}/search=one.json"),
            json!({ "metas": [film("tt1", "One", "2001")] }),
        );
        web.put(
            "https://other.test/me/catalog/movie/top/search=one.json",
            json!({ "metas": [film("tmdb:9", "one", "2001"), film("tmdb:8", "One More", "2002")] }),
        );
        (tempfile::tempdir().unwrap(), web)
    }

    fn names(addons: &Addons) -> Vec<String> {
        addons.list().into_iter().map(|a| a.name).collect()
    }

    #[test]
    fn starts_with_cinemeta_which_can_be_turned_off_but_not_removed() {
        let (dir, web) = start();
        let addons = web.open(dir.path());
        let cinemeta = &addons.list()[0];
        assert!(cinemeta.built_in && cinemeta.enabled && cinemeta.problem.is_none());
        assert!(
            addons
                .remove(&cinemeta.id)
                .unwrap_err()
                .contains("comes with")
        );
        addons.set_enabled(&cinemeta.id, false).unwrap();
        assert!(web.open(dir.path()).rows().rows.is_empty());
    }

    #[test]
    fn adds_an_addon_by_its_link_puts_it_first_and_remembers_it() {
        let (dir, web) = start();
        let addons = web.open(dir.path());
        addons.add("stremio://other.test/me/manifest.json").unwrap();
        assert!(addons.add(OTHER_URL).unwrap_err().contains("already"));
        assert_eq!(names(&web.open(dir.path())), ["Other", "Cinemeta"]);
        addons.remove(&addons.list()[0].id).unwrap();
        assert_eq!(names(&web.open(dir.path())), ["Cinemeta"]);
    }

    #[test]
    fn turns_away_addons_it_cant_use() {
        let (dir, web) = start();
        let addons = web.open(dir.path());
        let mut subtitles = manifest("Subs", &[]);
        subtitles["resources"] = json!(["subtitles"]);
        web.put("https://subs.test/manifest.json", subtitles);
        let mut setup = manifest("Setup", &[]);
        setup["behaviorHints"] = json!({ "configurationRequired": true });
        web.put("https://setup.test/manifest.json", setup);
        for (link, problem) in [
            (
                "https://subs.test/manifest.json",
                "no movie lists, details or video",
            ),
            ("https://setup.test/manifest.json", "set up"),
            ("https://nowhere.test/manifest.json", "Couldn't reach"),
        ] {
            assert!(addons.add(link).unwrap_err().contains(problem), "{link}");
        }
        assert_eq!(addons.list().len(), 1);
    }

    #[test]
    fn pages_through_a_list_by_what_the_addon_sent() {
        let (dir, web) = start();
        let addons = web.open(dir.path());
        let row = &addons.rows().rows[0];
        let page = addons.page(row, 0).unwrap();
        assert_eq!(
            (page.titles[0].name.as_str(), page.titles.len()),
            ("One", 1)
        );
        assert_eq!(page.next, Some(2));
        web.put(&format!("{TOP}/skip=2.json"), json!({ "metas": [] }));
        assert_eq!(
            addons.page(row, 2).unwrap(),
            Page {
                titles: vec![],
                next: None
            }
        );
    }

    #[test]
    fn narrows_a_list_to_one_genre() {
        let (dir, web) = start();
        let mut cinemeta = manifest("Cinemeta", &["tt"]);
        cinemeta["catalogs"] = json!([
            { "type": "movie", "id": "top", "name": "Popular",
              "extra": [{ "name": "genre", "options": ["None", "Drama"] }, { "name": "skip" }] },
            { "type": "movie", "id": "year", "name": "New",
              "extra": [{ "name": "genre", "options": ["2026", "2025"], "isRequired": true }] },
        ]);
        web.put(CINEMETA_URL, cinemeta);
        web.put(
            &format!("{TOP}/genre=Drama&skip=1.json"),
            json!({ "metas": [film("tt2", "Two", "2002")] }),
        );
        let addons = web.open(dir.path());
        let rows = addons.rows().rows;
        assert_eq!(rows[0].genres, ["Drama", "Anime"]);
        assert!(rows[1].genres.is_empty());
        let drama = Row {
            genre: Some("Drama".into()),
            ..rows[0].clone()
        };
        let page = addons.page(&drama, 1).unwrap();
        assert_eq!((page.titles[0].name.as_str(), page.next), ("Two", Some(2)));
    }

    #[test]
    fn answers_from_disk_and_with_an_old_answer_when_the_addon_is_down() {
        let (dir, web) = start();
        web.open(dir.path()).rows();
        let before = web.asked();
        web.take(CINEMETA_URL);
        let addons = web.open(dir.path());
        assert_eq!(addons.rows().rows.len(), 1);
        assert_eq!(web.asked(), before);
        // A week later it's asked again, and the old answer serves.
        let file = dir.path().join("cache/addons").join(name_of(CINEMETA_URL));
        let week_ago = SystemTime::now() - 24 * 7 * HOUR;
        std::fs::File::options()
            .append(true)
            .open(file)
            .unwrap()
            .set_modified(week_ago)
            .unwrap();
        assert_eq!(addons.rows().rows.len(), 1);
        assert_eq!(web.asked(), before + 1);
    }

    #[test]
    fn merges_search_results_and_names_addons_that_didnt_answer() {
        let (dir, web) = start();
        let addons = web.open(dir.path());
        addons.add(OTHER_URL).unwrap();
        let found = addons.search(" one ");
        assert_eq!(found.groups.len(), 1);
        let ids: Vec<_> = found.groups[0].1.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["tmdb:9", "tmdb:8"]);
        assert_eq!(addons.search("two").failed, ["Other", "Cinemeta"]);
    }

    #[test]
    fn gets_details_from_the_next_addon_when_the_first_has_none() {
        let (dir, web) = start();
        let addons = web.open(dir.path());
        addons.add(OTHER_URL).unwrap();
        web.put(
            "https://v3-cinemeta.strem.io/meta/movie/tt1.json",
            json!({ "meta": film("tt1", "One", "2001") }),
        );
        assert_eq!(
            addons.details("movie", "tt1").unwrap().addon_name,
            "Cinemeta"
        );
        assert!(
            addons
                .details("movie", "tmdb:8")
                .unwrap_err()
                .contains("Other didn't answer")
        );
    }

    #[test]
    fn asks_addons_that_supply_video_where_a_title_can_be_watched() {
        let (dir, web) = start();
        let url = "https://films.test/manifest.json";
        web.put(
            url,
            json!({ "id": "films", "name": "Films", "resources": ["stream"], "types": ["movie"], "idPrefixes": ["tt"] }),
        );
        let addons = web.open(dir.path());
        addons.add(url).unwrap();
        let sources = addons.stream_addons("movie", "tt1");
        assert_eq!((sources.len(), sources[0].1.as_str()), (1, "Films"));
        assert!(addons.stream_addons("series", "tt1:1:1").is_empty());
        let address = "https://films.test/stream/movie/tt1.json";
        web.put(
            address,
            json!({ "streams": [{ "name": "HD", "url": "https://films.test/one.mp4" }] }),
        );
        let ask = || addons.streams(&sources[0].0, "movie", "tt1");
        assert_eq!(ask().unwrap().streams[0].name, "HD");
        // Links expire, so an old answer never stands in for a new one.
        web.take(address);
        assert!(ask().unwrap_err().contains("Films didn't answer"));
    }

    #[test]
    fn plays_from_the_home_network_only_for_the_persons_own_addon() {
        let (dir, web) = start();
        web.put(
            "http://192.168.1.5:7000/manifest.json",
            manifest("Home", &[]),
        );
        let addons = web.open(dir.path());
        addons.add("http://192.168.1.5:7000/manifest.json").unwrap();
        assert!(addons.may_play("http://192.168.1.5:8080/a.mkv").is_ok());
        assert!(addons.may_play("http://192.168.1.1/a.mkv").is_err());
        assert!(addons.may_play("https://films.test/a.mkv").is_ok());
        assert!(addons.may_play("file:///c:/secret.mp4").is_err());
    }

    #[test]
    fn keeps_pictures_only_and_only_from_the_web() {
        let (dir, web) = start();
        let addons = web.open(dir.path());
        web.put_bytes("https://img.test/a", PNG);
        web.put("https://img.test/b", json!({ "not": "a picture" }));
        assert_eq!(addons.image("https://img.test/a").unwrap(), PNG);
        web.take("https://img.test/a");
        assert_eq!(addons.image("https://img.test/a").unwrap(), PNG);
        assert!(
            addons
                .image("https://img.test/b")
                .unwrap_err()
                .contains("picture")
        );
        assert!(
            addons
                .image("http://192.168.1.1/a.png")
                .unwrap_err()
                .contains("private")
        );
    }

    #[test]
    fn understands_the_forms_a_link_comes_in() {
        for link in [
            "stremio://a.test/x/manifest.json",
            "a.test/x",
            "https://a.test/x/",
            " https://a.test/x/manifest.json ",
        ] {
            assert_eq!(
                manifest_url(link).unwrap().as_str(),
                "https://a.test/x/manifest.json",
                "{link}"
            );
        }
        for (link, problem) in [
            ("https://a.test/configure", "settings page"),
            ("http://a.test/manifest.json", "https"),
            ("  ", "Paste"),
        ] {
            assert!(manifest_url(link).unwrap_err().contains(problem), "{link}");
        }
    }
}
