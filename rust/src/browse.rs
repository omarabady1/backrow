//! What browsing shows and does: the addons' lists, search, a title's page, choosing a source and
//! managing addons. `browse_view.rs` draws it. Addons are asked on other threads, and what they
//! say is taken in by `Browse::take_in`.

use crate::addon_parse::{Card, Day, Details, Episode, StreamSource, Streams};
use crate::addons::{AddonInfo, Addons, Found, Row, Rows, write_whole};
use crate::catalog::{
    Category, category_rows, episode_after, episode_before, episode_to_play, seasons,
};
use crate::engine::Command;
use crate::my_list::MyList;
use crate::pictures::Pictures;
use crate::playing::{PickedFrom, PlayingTitle, Show, Titles, Used, Watch, info_hash, similar};
use crate::protocol::Source;
use crate::shell::{TextEdit, Waker};
use crate::watching::{Offer, Watched, Watching};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Search runs once typing rests this long.
pub const SEARCH_WAIT: Duration = Duration::from_millis(350);
/// The big picture on top is one of this many titles from the first list.
const FEATURED_FROM: usize = 10;
/// A row brings more once this few titles are left to scroll to.
const KEEP_AHEAD: usize = 8;

/// What another thread finished. It says whether there's something new to show.
type Update = Box<dyn FnOnce(&mut Browse) -> bool + Send>;

pub struct Browse {
    addons: Arc<Addons>,
    updates: (Sender<Update>, Receiver<Update>),
    waker: Option<Waker>,
    pub pictures: Option<Pictures>,
    /// Pixels per point of the window, which pictures are decoded for.
    pub scale: f32,
    pub category: Category,
    /// How far down each screen, and the open title's page, is scrolled.
    pub tops: HashMap<&'static str, f32>,
    /// Every list the addons offer, once they've said.
    pub lists: Option<Rows>,
    /// The ones this screen shows.
    pub rows: Vec<Arc<Row>>,
    pub shelves: HashMap<String, Shelf>,
    featured: HashMap<(Category, String), Option<Card>>,
    pub search: TextEdit,
    typed: Option<Instant>,
    /// What was searched for last, and what came of it.
    pub found: (String, Option<Found>),
    /// What the search before that found, while this one's answer is on its way.
    found_before: Option<(String, Found)>,
    pub open: Option<OpenTitle>,
    pub sources: Option<Sources>,
    /// How many times sources were looked for. Each time gets a panel of its own.
    pub sources_shown: u32,
    /// The episodes of the show that's playing, over the player.
    pub panel: Option<Panel>,
    /// What comes before and after the episode that's playing.
    pub beside: Option<Beside>,
    pub managing: Option<Managing>,
    pub remembered: Remembered,
    /// What was started and not finished, for the top of Home.
    pub watching: Watching,
    /// The one of them that was pressed last.
    pub carrying_on: Option<String>,
    /// What was put aside for later.
    pub my_list: MyList,
}

/// The titles of a row, as far as they've been asked for.
pub struct Shelf {
    pub titles: Vec<Card>,
    /// Where the next page starts; None at the end of the list.
    pub next: Option<usize>,
    loading: bool,
    pub failed: bool,
    /// How far along it's scrolled, and up to which title it shows.
    pub left: f32,
    shows_to: usize,
}

pub struct OpenTitle {
    pub card: Card,
    /// The poster it was opened from, which goes up to the page and comes back.
    pub from: Option<String>,
    /// None while they're on their way.
    pub details: Option<Result<Details, String>>,
    pub season: u32,
}

/// A show's episodes over the player, to switch without leaving.
pub struct Panel {
    pub kind: String,
    pub show: Show,
    /// The episode that's playing, when it's known.
    pub current: Option<String>,
    /// None while they're on their way.
    pub episodes: Option<Result<Vec<Episode>, String>>,
    pub season: u32,
    /// The list has been moved to the current episode.
    pub placed: bool,
}

/// The episodes before and after the one that's playing.
pub struct Beside {
    pub playing: String,
    /// None until it's known, and when there is none.
    pub before: Option<Watch>,
    pub after: Option<Watch>,
}

/// Where a movie or episode can be watched, as the person's addons say.
pub struct Sources {
    pub watch: Watch,
    /// None until it's known which addons to ask.
    pub addons: Option<Vec<SourceAddon>>,
    /// Which addon's which source.
    pub chosen: Option<(usize, usize)>,
    /// Where the episode before came from: a source like it is chosen to begin with.
    like: Option<PickedFrom>,
    /// What's playing now, when that's this movie or episode.
    pub playing: Option<Source>,
    /// The source to point out: the one that's playing, else the one it was played from last.
    used: Option<Used>,
    pub rights: bool,
    /// Plays the source like the last one as soon as it's found.
    pub at_once: bool,
    /// The try to play that's going on, by its number.
    pub trying: Option<u32>,
    pub problem: Option<String>,
    pub opened: Instant,
    /// The source is to be downloaded, not played, with this poster in the list.
    pub download: Option<Option<String>>,
}

/// A line in the list of sources.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SourceRow {
    Name,
    Stream(usize),
    /// What there is to say about the addon's answer, at its end.
    Note,
}

impl SourceAddon {
    fn rows(&self) -> usize {
        match &self.answer {
            Some(Ok(answer)) if !answer.streams.is_empty() => {
                1 + answer.streams.len() + usize::from(answer.unplayable > 0)
            }
            _ => 2,
        }
    }
}

impl Sources {
    /// How many lines the list of sources has.
    pub fn rows(&self) -> usize {
        let addons = self.addons.iter().flatten();
        addons.map(SourceAddon::rows).sum()
    }

    /// The line at `at`, with the addon it belongs to.
    pub fn row(&self, mut at: usize) -> Option<(usize, &SourceAddon, SourceRow)> {
        for (i, addon) in self.addons.iter().flatten().enumerate() {
            let rows = addon.rows();
            if at >= rows {
                at -= rows;
                continue;
            }
            let streams = match &addon.answer {
                Some(Ok(answer)) => answer.streams.len(),
                _ => 0,
            };
            let row = match at.checked_sub(1) {
                None => SourceRow::Name,
                Some(stream) if stream < streams => SourceRow::Stream(stream),
                Some(_) => SourceRow::Note,
            };
            return Some((i, addon, row));
        }
        None
    }

    pub fn row_key(&self, at: usize) -> String {
        match self.row(at) {
            None => String::new(),
            Some((addon, _, SourceRow::Name)) => format!("addon-{addon}"),
            Some((addon, _, SourceRow::Stream(i))) => format!("source-{addon}-{i}"),
            Some((addon, _, SourceRow::Note)) => format!("note-{addon}"),
        }
    }
}

pub struct SourceAddon {
    id: String,
    pub name: String,
    /// None while it's thinking.
    pub answer: Option<Result<Streams, String>>,
    /// Its first source is the one to point out.
    has_used: bool,
}

/// The addons, to turn on and off, remove or add.
pub struct Managing {
    pub link: TextEdit,
    pub addons: Option<Vec<AddonInfo>>,
    pub busy: bool,
    pub problem: Option<String>,
}

/// What's kept between starts, in remembered.json.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Remembered {
    pub name: String,
    /// By show, the episode played last on this PC.
    pub episodes: BTreeMap<String, String>,
    pub titles: Titles,
    /// The shows the person said they have the rights to.
    pub shows_with_rights: BTreeSet<String>,
}

impl Remembered {
    fn file(folder: &Path) -> PathBuf {
        folder.join("remembered.json")
    }

    pub fn open_in(folder: &Path) -> Remembered {
        let json = std::fs::read(Remembered::file(folder)).ok();
        json.and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default()
    }

    /// Best effort: without it Play offers the first episode again.
    pub fn save_in(&self, folder: &Path) {
        let json = serde_json::to_vec_pretty(self).expect("only text");
        write_whole(&Remembered::file(folder), &json).ok();
    }
}

pub fn row_key(row: &Row) -> String {
    let genre = row.genre.as_deref().unwrap_or_default();
    format!("{}|{}|{}|{genre}", row.addon_id, row.kind, row.id)
}

impl Browse {
    pub fn new() -> Browse {
        Browse::open_in(&crate::folders::data())
    }

    fn open_in(folder: &Path) -> Browse {
        let remembered = Remembered::open_in(folder);
        let watching = Watching::open_in(folder, &remembered.titles, crate::parties::all);
        Browse {
            addons: Arc::new(Addons::open(folder, crate::web::fetcher())),
            updates: channel(),
            waker: None,
            pictures: None,
            scale: 1.0,
            category: Category::Home,
            tops: HashMap::new(),
            lists: None,
            rows: Vec::new(),
            shelves: HashMap::new(),
            featured: HashMap::new(),
            search: TextEdit::new(""),
            typed: None,
            found: (String::new(), None),
            found_before: None,
            open: None,
            sources: None,
            sources_shown: 0,
            panel: None,
            beside: None,
            managing: None,
            remembered,
            watching,
            carrying_on: None,
            my_list: MyList::open_in(folder),
        }
    }

    /// For whatever else looks things up in them.
    pub fn addons(&self) -> Arc<Addons> {
        self.addons.clone()
    }

    pub fn start(&mut self, waker: Waker) {
        self.waker = Some(waker.clone());
        let (updates, wake) = (self.updates.0.clone(), waker.clone());
        let arrived = move |arrived| {
            let update: Update = Box::new(move |browse| {
                if let Some(pictures) = &browse.pictures {
                    pictures.arrived(arrived, browse.scale);
                }
                // There's nothing to see until it's decoded: `pictures_came` says when.
                false
            });
            updates.send(update).ok();
            wake();
        };
        self.pictures = Some(Pictures::new(&self.addons, waker, arrived));
        let addons = self.addons.clone();
        std::thread::spawn(move || addons.tidy());
        self.load_lists();
        self.learn_watching();
    }

    /// Does something slow with the addons on another thread, then takes in what came of it.
    fn ask<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Addons) -> T + Send + 'static,
        then: impl FnOnce(&mut Browse, T) + Send + 'static,
    ) {
        let (addons, updates) = (self.addons.clone(), self.updates.0.clone());
        let Some(waker) = self.waker.clone() else {
            return;
        };
        std::thread::spawn(move || {
            let result = work(&addons);
            let update: Update = Box::new(move |browse| {
                then(browse, result);
                true
            });
            updates.send(update).ok();
            waker();
        });
    }

    /// Takes in what other threads have finished. Whether there was anything.
    pub fn take_in(&mut self) -> bool {
        let updates: Vec<Update> = self.updates.1.try_iter().collect();
        let mut any = false;
        for update in updates {
            any |= update(self);
        }
        any
    }

    /// Whether pictures came since the last time this was asked.
    pub fn pictures_came(&self) -> bool {
        self.pictures.as_ref().is_some_and(Pictures::any_new)
    }

    // ---- the lists ----

    pub fn load_lists(&mut self) {
        self.ask(Addons::rows, |browse, lists| {
            browse.lists = Some(lists);
            browse.lay_out();
        });
    }

    fn lay_out(&mut self) {
        let lists = self.lists.as_ref().map_or(&[][..], |lists| &lists.rows);
        self.rows = category_rows(lists, self.category)
            .into_iter()
            .map(Arc::new)
            .collect();
        self.feature();
    }

    pub fn show(&mut self, category: Category) {
        self.clear_search();
        self.category = category;
        self.tops.insert(category.name(), 0.0);
        self.lay_out();
    }

    /// The first page of a row, or its next one.
    pub fn more(&mut self, row: &Arc<Row>) {
        let key = row_key(row);
        let shelf = self.shelves.entry(key.clone()).or_default();
        let (false, Some(from)) = (shelf.loading, shelf.next) else {
            return;
        };
        (shelf.loading, shelf.failed) = (true, false);
        let (asked, row) = (row.clone(), row.clone());
        self.ask(
            move |addons| addons.page(&asked, from),
            move |browse, page| {
                let shelf = browse.shelves.entry(key).or_default();
                shelf.loading = false;
                let Ok(page) = page else {
                    shelf.failed = true;
                    return;
                };
                let before = shelf.titles.len();
                for card in page.titles {
                    let is_new = |t: &Card| t.id != card.id || t.kind != card.kind;
                    if shelf.titles.iter().all(is_new) {
                        shelf.titles.push(card);
                    }
                }
                // An addon that ignores "from number N on" sends the same titles forever.
                shelf.next = page.next.filter(|_| shelf.titles.len() > before);
                if before == 0 {
                    browse.feature();
                } else {
                    browse.keep_ahead(&row);
                }
            },
        );
    }

    /// The row shows its titles up to this one.
    pub fn row_shows(&mut self, row: &Arc<Row>, to: usize) {
        if let Some(shelf) = self.shelves.get_mut(&row_key(row)) {
            shelf.shows_to = to;
        }
        self.keep_ahead(row);
    }

    fn keep_ahead(&mut self, row: &Arc<Row>) {
        let ends_soon = self.shelves.get(&row_key(row)).is_some_and(|shelf| {
            !shelf.failed
                && !shelf.titles.is_empty()
                && shelf.shows_to + KEEP_AHEAD > shelf.titles.len()
        });
        if ends_soon {
            self.more(row);
        }
    }

    /// Chooses the big picture on top, once the first list is here.
    fn feature(&mut self) {
        let Some(key) = self.rows.first().map(|row| row_key(row)) else {
            return;
        };
        let Some(shelf) = self.shelves.get(&key).filter(|s| !s.titles.is_empty()) else {
            return;
        };
        self.featured
            .entry((self.category, key))
            .or_insert_with(|| {
                let good: Vec<&Card> = shelf
                    .titles
                    .iter()
                    .take(FEATURED_FROM)
                    .filter(|card| card.background.is_some() && card.description.is_some())
                    .collect();
                let any = getrandom::u32().unwrap_or_default() as usize;
                good.get(any % good.len().max(1))
                    .map(|card| (*card).clone())
            });
    }

    pub fn featured(&self) -> Option<&Card> {
        let key = row_key(self.rows.first()?);
        self.featured.get(&(self.category, key))?.as_ref()
    }

    // ---- search ----

    pub fn query(&self) -> &str {
        self.search.text.trim()
    }

    pub fn typed(&mut self) {
        self.typed = Some(Instant::now());
        if self.query().is_empty() {
            self.forget_found();
        }
    }

    pub fn clear_search(&mut self) {
        self.search.replace_text("");
        self.forget_found();
    }

    /// The next search starts from an empty page.
    fn forget_found(&mut self) {
        (self.found, self.found_before) = Default::default();
    }

    /// What the search shows, and what was typed for it. The last letters' titles stay until the
    /// next ones' are here.
    pub fn results(&self) -> Option<(&str, &Found)> {
        let (query, found) = &self.found;
        let now = found.as_ref().map(|found| (query.as_str(), found));
        now.or_else(|| {
            let (query, found) = self.found_before.as_ref()?;
            Some((query.as_str(), found))
        })
    }

    /// Searches once typing has rested. Returns how long to wait until then.
    pub fn search_when_rested(&mut self) -> Option<Duration> {
        let since = self.typed?;
        if let Some(left) = SEARCH_WAIT
            .checked_sub(since.elapsed())
            .filter(|left| !left.is_zero())
        {
            return Some(left);
        }
        self.typed = None;
        let query = self.query().to_string();
        if query.is_empty() || query == self.found.0 {
            return None;
        }
        let (before, found) = std::mem::replace(&mut self.found, (query.clone(), None));
        if let Some(found) = found {
            self.found_before = Some((before, found));
        }
        self.tops.insert(SEARCH, 0.0);
        self.ask(
            {
                let query = query.clone();
                move |addons| addons.search(&query)
            },
            move |browse, found| {
                if browse.found.0 == query {
                    browse.found.1 = Some(found);
                    browse.found_before = None;
                }
            },
        );
        None
    }

    // ---- a title's page ----

    /// `from`: the poster that was pressed, if it was one.
    pub fn open_title(&mut self, card: Card, from: Option<String>) {
        let (kind, id) = (card.kind.clone(), card.id.clone());
        self.tops.insert(TITLE, 0.0);
        self.open = Some(OpenTitle {
            card,
            from,
            details: None,
            season: 1,
        });
        let asked = (kind.clone(), id.clone());
        self.ask(
            move |addons| addons.details(&asked.0, &asked.1),
            move |browse, details| {
                let season = details.as_ref().ok().and_then(|details| {
                    let next = browse.episode_for(&id, &details.episodes);
                    let first = seasons(&details.episodes).first().copied();
                    next.map(|e| e.season).or(first)
                });
                let Some(open) = &mut browse.open else { return };
                if open.card.id != id || open.card.kind != kind {
                    return;
                }
                open.season = season.unwrap_or(1);
                open.details = Some(details);
                browse.learn_listed();
            },
        );
    }

    /// What the open title's Play button plays, if it's a show.
    pub fn next_episode(&self) -> Option<&Episode> {
        let open = self.open.as_ref()?;
        let details = open.details.as_ref()?.as_ref().ok()?;
        self.episode_for(&open.card.id, &details.episodes)
    }

    /// The episode played last, or the one after it once that was watched to its end.
    fn episode_for<'a>(&self, show: &str, episodes: &'a [Episode]) -> Option<&'a Episode> {
        let last = self.remembered.episodes.get(show).map(String::as_str);
        let today = Day::today();
        last.filter(|last| self.watching.has_finished(last))
            .and_then(|last| episode_after(episodes, last, today))
            .or_else(|| episode_to_play(episodes, last, today))
    }

    /// The open title, or an episode of it, as something to watch.
    pub fn watch(&self, episode: Option<&Episode>) -> Option<Watch> {
        let card = self.open.as_ref()?.shown();
        Some(match episode {
            Some(episode) => {
                let (id, name) = (card.id, card.name);
                watch_episode(&card.kind, &Show { id, name }, episode)
            }
            None => Watch {
                kind: card.kind,
                id: card.id,
                title: match &card.year {
                    Some(year) => {
                        let first: String = year.chars().take(4).collect();
                        format!("{} ({first})", card.name)
                    }
                    None => card.name,
                },
                show: None,
            },
        })
    }

    /// The open title, for a file of the person's own that they play from its page.
    pub fn own_title(&self) -> Option<PlayingTitle> {
        let watch = self.watch(None)?;
        let details = self.open.as_ref()?.details.as_ref();
        let is_show = matches!(details, Some(Ok(details)) if !details.episodes.is_empty());
        let show = is_show.then(|| Show {
            id: watch.id.clone(),
            name: self
                .open
                .as_ref()
                .map(|open| open.shown().name)
                .unwrap_or_default(),
        });
        Some(PlayingTitle {
            // It could be any of a show's episodes.
            id: (!is_show).then_some(watch.id),
            kind: watch.kind,
            title: watch.title,
            show,
            from: None,
        })
    }

    // ---- the episodes over the player ----

    pub fn open_panel(&mut self, title: &PlayingTitle) {
        let Some(show) = title.show.clone() else {
            return;
        };
        let asked = (title.kind.clone(), show.id.clone());
        let id = show.id.clone();
        self.panel = Some(Panel {
            kind: title.kind.clone(),
            show,
            current: title.id.clone(),
            episodes: None,
            season: 1,
            placed: false,
        });
        self.ask(
            move |addons| addons.details(&asked.0, &asked.1),
            move |browse, details| {
                let Some(panel) = browse.panel.as_mut().filter(|p| p.show.id == id) else {
                    return;
                };
                let episodes = details.map(|details| details.episodes);
                if let Ok(episodes) = &episodes {
                    let playing = episodes
                        .iter()
                        .find(|e| Some(&e.id) == panel.current.as_ref());
                    let first = seasons(episodes).first().copied();
                    panel.season = playing.map(|e| e.season).or(first).unwrap_or(1);
                }
                panel.episodes = Some(episodes);
            },
        );
    }

    /// Finds out what comes before and after the episode that's playing, if one is.
    pub fn look_beside(&mut self, playing: Option<PlayingTitle>) {
        self.beside = None;
        let Some(PlayingTitle {
            kind,
            id: Some(id),
            show: Some(show),
            ..
        }) = playing
        else {
            return;
        };
        self.beside = Some(Beside {
            playing: id.clone(),
            before: None,
            after: None,
        });
        let asked = (kind.clone(), show.id.clone());
        self.ask(
            move |addons| addons.details(&asked.0, &asked.1),
            move |browse, details| {
                let beside = browse.beside.as_mut().filter(|b| b.playing == id);
                if let (Some(beside), Ok(details)) = (beside, details) {
                    let (all, today) = (&details.episodes, Day::today());
                    let watch = |episode| watch_episode(&kind, &show, episode);
                    beside.before = episode_before(all, &id, today).map(watch);
                    beside.after = episode_after(all, &id, today).map(watch);
                }
            },
        );
    }

    // ---- choosing a source ----

    /// `like` is where the last one came from, and `playing` what's playing if it's the same title.
    pub fn find_sources(
        &mut self,
        watch: Watch,
        like: Option<PickedFrom>,
        playing: Option<Source>,
    ) {
        self.sources_shown += 1;
        let rights = watch.show.as_ref().is_some_and(|show| {
            let known = &self.remembered.shows_with_rights;
            known.contains(&show.id)
        });
        let titles = &self.remembered.titles;
        let used = match &playing {
            Some(source) => Some(titles.used_now(source)),
            None => titles.used_last(&watch),
        };
        self.sources = Some(Sources {
            watch: watch.clone(),
            addons: None,
            chosen: None,
            like,
            playing,
            used,
            rights,
            at_once: false,
            trying: None,
            problem: None,
            opened: Instant::now(),
            download: None,
        });
        let asked = watch.clone();
        self.ask(
            move |addons| addons.stream_addons(&asked.kind, &asked.id),
            move |browse, addons| {
                let Some(sources) = browse.sources.as_mut().filter(|s| s.watch == watch) else {
                    return;
                };
                let addon = |(id, name)| SourceAddon {
                    id,
                    name,
                    answer: None,
                    has_used: false,
                };
                let mut addons: Vec<SourceAddon> = addons.into_iter().map(addon).collect();
                let used = sources.used.as_ref().and_then(|used| used.from.as_ref());
                if let Some(used) = used {
                    // It shows without scrolling.
                    addons.sort_by_key(|addon| addon.id != used.addon_id);
                }
                let ids: Vec<String> = addons.iter().map(|addon| addon.id.clone()).collect();
                let like = sources.like.as_ref();
                sources.at_once &= like.is_some_and(|like| ids.contains(&like.addon_id));
                sources.addons = Some(addons);
                // Each addon's sources show as soon as it answers.
                for id in ids {
                    let (asked, watch) = (watch.clone(), watch.clone());
                    let addon_id = id.clone();
                    browse.ask(
                        move |addons| addons.streams(&addon_id, &asked.kind, &asked.id),
                        move |browse, answer| {
                            let sources = browse.sources.as_mut().filter(|s| s.watch == watch);
                            if let Some(sources) = sources {
                                sources.answered(&id, answer);
                            }
                        },
                    );
                }
            },
        );
    }

    /// Has the source like the last one play as soon as it's found, for a show whose rights are
    /// already confirmed.
    pub fn play_at_once(&mut self) {
        if let Some(sources) = &mut self.sources {
            sources.at_once = sources.rights && sources.like.is_some();
        }
    }

    /// Ticks or unticks that the person has the rights to what they're choosing a source for.
    pub fn toggle_rights(&mut self) {
        let Some(sources) = &mut self.sources else {
            return;
        };
        (sources.rights, sources.at_once) = (!sources.rights, false);
        if !sources.rights {
            self.keep_rights();
        }
    }

    /// Remembers for a whole show whether the box is ticked, so its next episode doesn't ask again.
    pub fn keep_rights(&mut self) {
        let Some(sources) = &self.sources else { return };
        let Some(show) = &sources.watch.show else {
            return;
        };
        let known = &mut self.remembered.shows_with_rights;
        let changed = if sources.rights {
            known.insert(show.id.clone())
        } else {
            known.remove(&show.id)
        };
        if changed {
            self.remember();
        }
    }

    /// Looks for sources of something to download. It's of the title that's open, unless it has a
    /// poster already.
    pub fn find_to_download(&mut self, watch: Watch, poster: Option<String>) {
        let open = self.open.as_ref().map(OpenTitle::shown);
        let poster = poster.or(open.and_then(|card| card.poster));
        self.find_sources(watch, None, None);
        if let Some(sources) = &mut self.sources {
            sources.download = Some(poster);
        }
    }

    /// Downloads the chosen source, if the person has the rights to it.
    pub fn download_chosen(&mut self) -> Option<Command> {
        let sources = self.sources.as_ref().filter(|sources| sources.rights)?;
        let download = Command::Download {
            watch: sources.watch.clone(),
            poster: sources.download.clone()?,
            from: sources.chosen_source()?.clone(),
            picked: sources.picked_from(),
        };
        self.keep_rights();
        self.sources = None;
        Some(download)
    }

    /// The chosen source is what's playing now.
    pub fn plays(&mut self, source: &Source) {
        if let Some(sources) = self.sources.take() {
            let from = sources.picked_from();
            self.plays_from(source, sources.watch, from);
        }
    }

    /// The same for one that was chosen before.
    pub fn plays_from(&mut self, source: &Source, watch: Watch, from: Option<PickedFrom>) {
        self.panel = None;
        if let Some(show) = &watch.show {
            let episodes = &mut self.remembered.episodes;
            episodes.insert(show.id.clone(), watch.id.clone());
        }
        let title = PlayingTitle {
            kind: watch.kind,
            id: Some(watch.id),
            title: watch.title,
            show: watch.show,
            from,
        };
        self.remembered.titles.add(source, title);
        self.remember();
    }

    pub fn remember(&self) {
        self.remembered.save_in(&crate::folders::data());
    }

    // ---- carrying on ----

    /// How far the movie that's open got.
    pub fn note_watching(&mut self, watched: Watched) {
        if self.watching.note(watched) {
            self.watching.save_in(&crate::folders::data());
        }
    }

    /// Asks the addons about what was started: its picture, and the episode after it.
    pub fn learn_watching(&mut self) {
        for watched in self.watching.all() {
            let Some((kind, id)) = watched.whole() else {
                continue;
            };
            let key = watched.key();
            self.ask(
                move |addons| addons.details(&kind, &id),
                move |browse, details| {
                    // What was known before stays when the addons can't be reached.
                    if let Ok(details) = details
                        && browse.watching.learn(&key, &details, Day::today())
                    {
                        browse.watching.save_in(&crate::folders::data());
                    }
                },
            );
        }
    }

    pub fn forget_watching(&mut self, key: &str) {
        self.watching.remove(key);
        self.watching.save_in(&crate::folders::data());
    }

    /// The next episode of a show that was started.
    pub fn next_of(&self, key: &str) -> Option<Watch> {
        match self.watching.get(key)?.offer() {
            Some(Offer::Next(next)) => Some(next.watch.clone()),
            _ => None,
        }
    }

    /// Looks for sources of the next episode, one like the last chosen to begin with.
    pub fn watch_next(&mut self, key: &str) {
        let Some(watched) = self.watching.get(key) else {
            return;
        };
        let like = watched.title.as_ref().and_then(|title| title.from.clone());
        if let Some(Offer::Next(next)) = watched.offer() {
            let watch = next.watch.clone();
            self.find_sources(watch, like, None);
        }
    }

    // ---- My List ----

    /// Whether the open title is on it.
    pub fn is_listed(&self) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|open| self.my_list.has(&open.card))
    }

    /// Puts a title on it, or takes it off.
    pub fn list(&mut self, card: Card, on: bool) {
        if self.my_list.set(card, on) {
            self.my_list.save_in(&crate::folders::data());
        }
    }

    /// The same for the title that's open.
    pub fn list_open(&mut self, on: bool) {
        if let Some(card) = self.open.as_ref().map(OpenTitle::to_keep) {
            self.list(card, on);
        }
    }

    /// The open title's details came. When it's on the list, they're for there too.
    fn learn_listed(&mut self) {
        if let Some(card) = self.open.as_ref().map(OpenTitle::to_keep)
            && self.my_list.learn(card)
        {
            self.my_list.save_in(&crate::folders::data());
        }
    }

    // ---- managing addons ----

    pub fn manage(&mut self) {
        self.managing = Some(Managing {
            link: TextEdit::new(""),
            addons: None,
            busy: false,
            problem: None,
        });
        self.ask(Addons::list, |browse, addons| {
            if let Some(managing) = &mut browse.managing {
                managing.addons = Some(addons);
            }
        });
    }

    fn change_addons(
        &mut self,
        change: impl FnOnce(&Addons) -> Result<(), String> + Send + 'static,
        then: impl FnOnce(&mut Managing) + Send + 'static,
    ) {
        let Some(managing) = self.managing.as_mut().filter(|m| !m.busy) else {
            return;
        };
        (managing.busy, managing.problem) = (true, None);
        self.ask(
            |addons| (change(addons), addons.list()),
            |browse, (changed, addons)| {
                if let Some(managing) = &mut browse.managing {
                    managing.busy = false;
                    managing.addons = Some(addons);
                    match &changed {
                        Ok(()) => then(managing),
                        Err(e) => managing.problem = Some(e.clone()),
                    }
                }
                if changed.is_ok() {
                    // What was found before may be missing the new addon, or have the old one's.
                    browse.found = (String::new(), None);
                    browse.typed = Some(Instant::now());
                    browse.load_lists();
                }
            },
        );
    }

    pub fn add_addon(&mut self) {
        let Some(managing) = &self.managing else {
            return;
        };
        let link = managing.link.text.clone();
        self.change_addons(
            move |addons| addons.add(&link),
            |managing| managing.link.replace_text(""),
        );
    }

    pub fn remove_addon(&mut self, id: String) {
        self.change_addons(move |addons| addons.remove(&id), |_| ());
    }

    pub fn set_addon(&mut self, id: String, enabled: bool) {
        // Shown at once. The list that comes back says how it went.
        let managing = self.managing.as_mut().filter(|managing| !managing.busy);
        let shown = managing.and_then(|managing| {
            let addons = managing.addons.as_mut()?;
            addons.iter_mut().find(|addon| addon.id == id)
        });
        if let Some(addon) = shown {
            addon.enabled = enabled;
        }
        self.change_addons(move |addons| addons.set_enabled(&id, enabled), |_| ());
    }
}

/// The names of the scrolling pages that aren't a category's.
pub const SEARCH: &str = "Search";
pub const TITLE: &str = "Title";
/// The row on Home of what was started.
pub const WATCHING: &str = "Continue watching";
/// The one of what was put aside for later.
pub const MY_LIST: &str = "My List";

impl Default for Shelf {
    fn default() -> Shelf {
        Shelf {
            titles: Vec::new(),
            next: Some(0),
            loading: false,
            failed: false,
            left: 0.0,
            shows_to: 0,
        }
    }
}

impl Shelf {
    /// A list with nothing in it isn't worth a row.
    pub fn is_empty(&self) -> bool {
        self.titles.is_empty() && self.next.is_none()
    }
}

impl OpenTitle {
    /// What the list already said shows at once; the details fill in the rest.
    pub fn shown(&self) -> Card {
        let mut card = self.card.clone();
        if let Some(Ok(details)) = &self.details {
            let more = details.card.clone();
            card.background = more.background.or(card.background);
            card.year = more.year.or(card.year);
            card.description = more.description.or(card.description);
        }
        card
    }

    /// The same for My List, which has nothing else to find a missing poster with.
    fn to_keep(&self) -> Card {
        let mut card = self.shown();
        if let Some(Ok(details)) = &self.details {
            card.poster = card.poster.or_else(|| details.card.poster.clone());
        }
        card
    }
}

pub fn watch_episode(kind: &str, show: &Show, episode: &Episode) -> Watch {
    Watch {
        kind: kind.into(),
        id: episode.id.clone(),
        title: episode_title(&show.name, episode),
        show: Some(show.clone()),
    }
}

/// "Severance S01E02"
fn episode_title(show: &str, episode: &Episode) -> String {
    format!("{show} S{:02}E{:02}", episode.season, episode.episode)
}

impl Sources {
    fn answered(&mut self, addon_id: &str, mut answer: Result<Streams, String>) {
        let mut addons = self.addons.iter_mut().flatten().enumerate();
        let Some((addon_at, addon)) = addons.find(|(_, addon)| addon.id == addon_id) else {
            return;
        };
        if let (Some(used), Ok(answer)) = (&self.used, &mut answer)
            && let Some(at) = used.find(addon_id, &answer.streams)
        {
            answer.streams[..=at].rotate_right(1);
            addon.has_used = true;
            if self.playing.is_none() && self.like.is_none() && self.chosen.is_none() {
                self.chosen = Some((addon_at, 0));
            }
        }
        if let (None, Some(like), Ok(streams)) = (self.chosen, &self.like, &answer)
            && like.addon_id == addon_id
        {
            self.chosen = similar(streams, like).map(|stream| (addon_at, stream));
        }
        let was_like = self.like.as_ref().is_some_and(|l| l.addon_id == addon_id);
        if was_like && self.chosen.is_none() {
            // The person chooses, then.
            self.at_once = false;
        }
        addon.answer = Some(answer);
    }

    /// Where the source to point out is. The same one can be in other addons too.
    pub fn used_at(&self) -> Option<(usize, usize)> {
        let at = self.addons.as_ref()?.iter().position(|a| a.has_used)?;
        Some((at, 0))
    }

    /// Whether this is the source to point out.
    pub fn is_used(&self, (addon, stream): (usize, usize)) -> bool {
        let addon = self.addons.as_ref().and_then(|addons| addons.get(addon));
        stream == 0 && addon.is_some_and(|addon| addon.has_used)
    }

    fn picked_from(&self) -> Option<PickedFrom> {
        let (addon, stream) = self.chosen?;
        let addon = self.addons.as_ref()?.get(addon)?;
        let stream = addon.answer.as_ref()?.as_ref().ok()?.streams.get(stream)?;
        Some(PickedFrom {
            addon_id: addon.id.clone(),
            group: stream.group.clone(),
            info_hash: info_hash(&stream.from),
            name: stream.name.clone(),
            description: stream.description.clone(),
        })
    }

    pub fn chosen_source(&self) -> Option<&StreamSource> {
        let (addon, stream) = self.chosen?;
        let answer = self.addons.as_ref()?.get(addon)?.answer.as_ref()?;
        Some(&answer.as_ref().ok()?.streams.get(stream)?.from)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addon_parse::{Stream, StreamSource};

    #[test]
    fn the_list_of_sources_has_a_line_for_everything() {
        let stream = |name: &str| Stream {
            name: name.into(),
            description: None,
            group: None,
            size: None,
            from: StreamSource::Url(format!("https://films.test/{name}")),
        };
        let addon = |id: &str, answer| SourceAddon {
            id: id.into(),
            name: id.into(),
            answer,
            has_used: false,
        };
        let some = |streams, unplayable| {
            Some(Ok(Streams {
                streams,
                unplayable,
            }))
        };
        let sources = Sources {
            watch: Watch {
                kind: "movie".into(),
                id: "tt1".into(),
                title: "Charade".into(),
                show: None,
            },
            addons: Some(vec![
                addon("two", some(vec![stream("a"), stream("b")], 0)),
                addon("odd", some(vec![stream("c")], 3)),
                addon("empty", some(vec![], 0)),
                addon("asking", None),
                addon("down", Some(Err("Didn't answer.".into()))),
            ]),
            chosen: None,
            like: None,
            playing: None,
            used: None,
            rights: false,
            at_once: false,
            trying: None,
            problem: None,
            opened: Instant::now(),
            download: None,
        };
        let keys: Vec<_> = (0..sources.rows()).map(|i| sources.row_key(i)).collect();
        assert_eq!(
            keys,
            [
                "addon-0",
                "source-0-0",
                "source-0-1",
                "addon-1",
                "source-1-0",
                "note-1",
                "addon-2",
                "note-2",
                "addon-3",
                "note-3",
                "addon-4",
                "note-4",
            ]
        );
        assert!(sources.row(sources.rows()).is_none());
    }

    #[test]
    fn search_results_stay_until_the_next_ones_are_here() {
        let shown = |browse: &Browse| browse.results().map(|(query, _)| query.to_string());
        let folder = tempfile::tempdir().unwrap();
        // Otherwise it's made from this PC's parties.
        Watching::default().save_in(folder.path());
        let mut browse = Browse::open_in(folder.path());
        let search = |browse: &mut Browse, query: &str| {
            browse.search.replace_text(query);
            browse.typed = Instant::now().checked_sub(SEARCH_WAIT);
            browse.search_when_rested();
        };
        search(&mut browse, "dune");
        assert_eq!(shown(&browse), None);
        browse.found.1 = Some(Found::default());
        assert_eq!(shown(&browse).as_deref(), Some("dune"));
        search(&mut browse, "dune p");
        search(&mut browse, "dune part");
        assert_eq!(shown(&browse).as_deref(), Some("dune"));
        browse.found.1 = Some(Found::default());
        assert_eq!(shown(&browse).as_deref(), Some("dune part"));
        search(&mut browse, "alien");
        browse.clear_search();
        assert_eq!(shown(&browse), None);
    }

    #[test]
    fn plays_the_next_episode_at_once_only_from_a_source_like_the_last() {
        let answer = |name: &str| {
            Ok(Streams {
                streams: vec![Stream {
                    name: name.into(),
                    description: None,
                    group: None,
                    size: None,
                    from: StreamSource::Url(format!("https://films.test/{name}")),
                }],
                unplayable: 0,
            })
        };
        let looking = || Sources {
            watch: Watch {
                kind: "series".into(),
                id: "tt1:1:2".into(),
                title: "Show S01E02".into(),
                show: None,
            },
            addons: Some(
                ["other", "last"]
                    .map(|id| SourceAddon {
                        id: id.into(),
                        name: id.into(),
                        answer: None,
                        has_used: false,
                    })
                    .into(),
            ),
            chosen: None,
            like: Some(PickedFrom {
                addon_id: "last".into(),
                group: None,
                info_hash: None,
                name: "720p".into(),
                description: None,
            }),
            playing: None,
            used: None,
            rights: true,
            at_once: true,
            trying: None,
            problem: None,
            opened: Instant::now(),
            download: None,
        };
        let mut sources = looking();
        sources.answered("other", answer("720p"));
        assert_eq!((sources.chosen, sources.at_once), (None, true));
        sources.answered("last", answer("720p"));
        assert_eq!((sources.chosen, sources.at_once), (Some((1, 0)), true));

        let mut sources = looking();
        sources.answered("last", answer("1080p"));
        assert_eq!((sources.chosen, sources.at_once), (None, false));
        let mut sources = looking();
        sources.answered("last", Err("Didn't answer.".into()));
        assert_eq!((sources.chosen, sources.at_once), (None, false));
    }
}
