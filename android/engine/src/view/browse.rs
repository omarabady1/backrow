//! Home and the other lists, search, a title's page and a show's episodes: `Browse.kt`.

use crate::addon_parse::{self as parse, Day, Details};
use crate::app::{Glue, Question};
use crate::browse::{Browse, row_key};
use crate::catalog::{Category, kind_name, row_title, season_name, seasons};
use crate::playing::Watch;
use crate::watching::{Offer, Watched};
use serde::{Deserialize, Serialize};

/// A title as a list shows it.
#[derive(Serialize)]
pub struct Card<'a> {
    kind: &'a str,
    id: &'a str,
    name: &'a str,
    year: Option<&'a str>,
    poster: Option<&'a str>,
}

impl<'a> From<&'a parse::Card> for Card<'a> {
    fn from(card: &'a parse::Card) -> Card<'a> {
        Card {
            kind: &card.kind,
            id: &card.id,
            name: &card.name,
            year: card.year.as_deref(),
            poster: card.poster.as_deref(),
        }
    }
}

// ---- the lists ----

#[derive(Serialize)]
pub struct Home<'a> {
    category: &'static str,
    /// The addons haven't said what lists they have.
    loading: bool,
    /// The addons that couldn't be reached.
    failed: &'a [String],
    /// What to say when there's nothing to browse.
    nothing: Option<&'static str>,
    watching: Vec<Started>,
    my_list: Vec<Card<'a>>,
    featured: Option<Featured<'a>>,
    rows: Vec<Row<'a>>,
    question: Option<Asks<'a>>,
}

/// Something to be sure about first.
#[derive(Serialize)]
struct Asks<'a> {
    title: &'a str,
}

#[derive(Serialize)]
struct Featured<'a> {
    card: Card<'a>,
    background: Option<&'a str>,
    description: Option<&'a str>,
}

/// Its titles come by themselves, as the area "row" and this key.
#[derive(Serialize)]
struct Row<'a> {
    key: String,
    title: String,
    /// Named when the lists are of more than one.
    addon: Option<&'a str>,
}

/// Something to carry on with.
#[derive(Serialize)]
struct Started {
    key: String,
    name: String,
    /// "S1 E2 · 12 min left · with Sara"
    line: String,
    picture: Option<String>,
    /// For when there's none of the episode, whatever the addon says.
    wide: Option<String>,
    part: Option<f64>,
}

pub fn home(app: &Glue) -> Home<'_> {
    let browse = &app.browse;
    let first = browse.rows.first().map(|row| &row.addon_id);
    let several = browse.rows.iter().any(|row| Some(&row.addon_id) != first);
    let failed = browse.lists.as_ref().map_or(&[][..], |lists| &lists.failed);
    let is_my_list = browse.category == Category::MyList;
    let (loading, failed, nothing) = if is_my_list {
        // No addon has a say in it.
        (false, &[][..], browse.my_list.all().is_empty())
    } else {
        let nothing = browse.lists.is_some() && browse.rows.is_empty() && failed.is_empty();
        (browse.lists.is_none(), failed, nothing)
    };
    let watching = browse.watching.all().iter();
    let my_list = browse.my_list.all().iter();
    Home {
        category: browse.category.name(),
        loading,
        failed,
        nothing: nothing.then(|| browse.category.none()),
        watching: watching
            .filter(|_| browse.category == Category::Home)
            .filter_map(|watched| Some(started(app, watched, watched.offer()?)))
            .collect(),
        my_list: my_list.filter(|_| is_my_list).map(Into::into).collect(),
        featured: browse.featured().map(|card| Featured {
            card: card.into(),
            background: card.background.as_deref(),
            description: card.description.as_deref(),
        }),
        rows: (browse.rows.iter())
            .map(|row| Row {
                key: row_key(row),
                title: row_title(row),
                addon: several.then_some(&row.addon_name),
            })
            .collect(),
        question: app.question.as_ref().map(|question| match question {
            Question::StartAgain { title, .. } => Asks { title },
        }),
    }
}

/// "1 h 12 min left"
fn time_left(seconds: f64) -> String {
    let minutes = (seconds / 60.0).ceil().max(1.0) as u64;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{minutes} min left"),
        (hours, 0) => format!("{hours} h left"),
        (hours, minutes) => format!("{hours} h {minutes} min left"),
    }
}

fn started(app: &Glue, watched: &Watched, offer: Offer) -> Started {
    let key = watched.key();
    let is_opening = app.s.opening_room && app.browse.carrying_on.as_ref() == Some(&key);
    let what = match offer {
        _ if is_opening => "Opening…".into(),
        Offer::Rest(_, left) => time_left(left),
        Offer::Next(_) => "Next episode".into(),
    };
    let friends = match &watched.friends[..] {
        [] => None,
        [one] => Some(format!("with {one}")),
        [one, others @ ..] => Some(format!("with {one} and {} more", others.len())),
    };
    let line = [watched.number(), Some(what), friends];
    Started {
        name: watched.name(),
        line: line.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        picture: watched.picture().map(Into::into),
        wide: watched.known.wide.clone(),
        part: match offer {
            Offer::Rest(part, _) => Some(part),
            Offer::Next(_) => None,
        },
        key,
    }
}

#[derive(Serialize)]
pub struct Titles<'a> {
    titles: Vec<Card<'a>>,
    failed: bool,
    /// There's nothing in it, and there won't be.
    empty: bool,
}

/// The titles of each row that's shown and has been asked for.
pub fn rows(app: &Glue) -> impl Iterator<Item = (String, Titles<'_>)> {
    app.browse.rows.iter().filter_map(|row| {
        let key = row_key(row);
        let shelf = app.browse.shelves.get(&key)?;
        let titles = Titles {
            titles: shelf.titles.iter().map(Into::into).collect(),
            failed: shelf.failed,
            empty: shelf.is_empty(),
        };
        Some((format!("row:{key}"), titles))
    })
}

// ---- search ----

#[derive(Serialize)]
pub struct Search<'a> {
    query: &'a str,
    /// None while the addons are being asked.
    groups: Option<Vec<Group<'a>>>,
    failed: &'a [String],
}

#[derive(Serialize)]
struct Group<'a> {
    name: String,
    titles: Vec<Card<'a>>,
}

/// None while nothing is typed.
pub fn search(app: &Glue) -> Option<Search<'_>> {
    let browse = &app.browse;
    let query = browse.query();
    let found = browse.found.1.as_ref().filter(|_| browse.found.0 == query);
    (!query.is_empty()).then(|| Search {
        query,
        groups: found.map(|found| {
            let groups = found.groups.iter();
            groups
                .map(|(kind, titles)| Group {
                    name: kind_name(kind),
                    titles: titles.iter().map(Into::into).collect(),
                })
                .collect()
        }),
        failed: found.map_or(&[], |found| &found.failed),
    })
}

// ---- a title's page ----

#[derive(Serialize)]
pub struct Title {
    kind: String,
    id: String,
    name: String,
    poster: Option<String>,
    background: Option<String>,
    description: Option<String>,
    /// "2019 · 1 h 53 min · Comedy, Drama"
    facts: String,
    rating: Option<String>,
    directors: Vec<String>,
    cast: Vec<String>,
    /// The details are here.
    ready: bool,
    problem: Option<String>,
    /// It's on My List.
    listed: bool,
    /// "Play S1 E2"
    play: String,
    /// "Download S1 E2"
    download: String,
    /// The movie or the episode that these are for.
    next: String,
    episodes: Option<Episodes>,
    /// Which addon the details are from.
    from: Option<String>,
}

#[derive(Serialize)]
pub struct Episodes {
    seasons: Vec<Season>,
    season: u32,
    /// This season's.
    episodes: Vec<Episode>,
}

#[derive(Serialize)]
struct Season {
    number: u32,
    name: String,
}

#[derive(Serialize)]
struct Episode {
    id: String,
    number: u32,
    name: String,
    released: Option<String>,
    /// It isn't out yet.
    to_come: bool,
    overview: Option<String>,
    picture: Option<String>,
}

fn list(all: &[parse::Episode], season: u32) -> Episodes {
    let today = Day::today();
    let seasons = seasons(all).into_iter().map(|number| Season {
        number,
        name: season_name(number),
    });
    let shown = all.iter().filter(|episode| episode.season == season);
    Episodes {
        seasons: seasons.collect(),
        season,
        episodes: shown
            .map(|episode| Episode {
                id: episode.id.clone(),
                number: episode.episode,
                name: (episode.name.clone())
                    .unwrap_or_else(|| format!("Episode {}", episode.episode)),
                released: episode.released.map(Day::name),
                to_come: episode.released.is_some_and(|day| day > today),
                overview: episode.overview.clone(),
                picture: episode.thumbnail.clone(),
            })
            .collect(),
    }
}

/// None unless one is open.
pub fn title(app: &Glue) -> Option<Title> {
    let browse = &app.browse;
    let open = browse.open.as_ref()?;
    let card = open.shown();
    let details = open.details.as_ref();
    let problem = details.and_then(|details| details.as_ref().err());
    let details: Option<&Details> = details.and_then(|details| details.as_ref().ok());
    let genres = details.map(|details| details.genres.join(", "));
    let facts = [
        card.year,
        details.and_then(|details| details.runtime.clone()),
        genres.filter(|genres| !genres.is_empty()),
    ];
    let next = browse.next_episode();
    let named = |what: &str| match next {
        Some(episode) => format!("{what} S{} E{}", episode.season, episode.episode),
        None => what.into(),
    };
    Some(Title {
        listed: browse.is_listed(),
        play: named("Play"),
        download: named("Download"),
        next: next.map_or(&card.id, |episode| &episode.id).clone(),
        kind: card.kind,
        id: card.id,
        name: card.name,
        poster: card.poster,
        background: card.background,
        description: card.description,
        facts: facts.into_iter().flatten().collect::<Vec<_>>().join(" · "),
        rating: details.and_then(|details| details.imdb_rating.clone()),
        directors: details.map_or(Vec::new(), |details| details.directors.clone()),
        cast: details.map_or(Vec::new(), |details| details.cast.clone()),
        ready: details.is_some(),
        problem: problem.cloned(),
        episodes: details
            .filter(|details| !details.episodes.is_empty())
            .map(|details| list(&details.episodes, open.season)),
        from: details.map(|details| details.addon_name.clone()),
    })
}

// ---- the episodes over the player ----

#[derive(Serialize)]
pub struct Panel {
    show: String,
    /// The one that's playing, when it's known.
    current: Option<String>,
    /// None while they're on their way, or when they can't be had.
    list: Option<Episodes>,
    problem: Option<String>,
}

/// None unless it's open.
pub fn episodes(app: &Glue) -> Option<Panel> {
    let panel = app.browse.panel.as_ref()?;
    let answer = panel.episodes.as_ref();
    let none = "Your addons list no episodes for this show.";
    Some(Panel {
        show: panel.show.name.clone(),
        current: panel.current.clone(),
        list: answer
            .and_then(|answer| answer.as_ref().ok())
            .filter(|all| !all.is_empty())
            .map(|all| list(all, panel.season)),
        problem: match answer {
            Some(Err(problem)) => Some(problem.clone()),
            Some(Ok(all)) if all.is_empty() => Some(none.into()),
            _ => None,
        },
    })
}

// ---- what the person does ----

#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase")]
pub enum Command {
    Show {
        category: String,
    },
    /// Asks the addons for their lists again.
    Again,
    /// A row came on screen, or is to be tried again.
    More {
        row: String,
    },
    /// The row shows its titles up to this one.
    RowShows {
        row: String,
        to: usize,
    },
    Search {
        words: String,
    },
    Open {
        kind: String,
        id: String,
        name: String,
        poster: Option<String>,
    },
    Close,
    Season {
        season: u32,
    },
    /// The open title, or one of its episodes.
    Play {
        episode: Option<String>,
    },
    /// The same, to have it on the phone.
    Download {
        episode: Option<String>,
    },
    /// Puts the open title on My List, or takes it off.
    List {
        on: bool,
    },
    CarryOn {
        key: String,
    },
    Forget {
        key: String,
    },
    /// The answer to the question.
    Answer {
        yes: bool,
    },
    /// These three are for the episodes over the player.
    PanelSeason {
        season: u32,
    },
    PlayEpisode {
        episode: String,
    },
    ClosePanel,
}

/// The title a list has, with everything the list says of it.
fn known(browse: &Browse, kind: &str, id: &str) -> Option<parse::Card> {
    let on_shelves = browse.shelves.values().flat_map(|shelf| &shelf.titles);
    let found = browse.found.1.iter().flat_map(|found| &found.groups);
    let found = found.flat_map(|(_, titles)| titles);
    let mut all = on_shelves.chain(found).chain(browse.my_list.all());
    all.find(|card| card.kind == kind && card.id == id).cloned()
}

/// Asks once more for what couldn't be reached, on every page that's open.
fn ask_again(app: &mut Glue) {
    let browse = &mut app.browse;
    let missed = browse
        .lists
        .as_ref()
        .is_some_and(|lists| !lists.failed.is_empty());
    if missed {
        if browse.rows.is_empty() {
            // It says that it's loading then.
            browse.lists = None;
        }
        browse.load_lists();
    }
    for row in browse.rows.clone() {
        if browse
            .shelves
            .get(&row_key(&row))
            .is_some_and(|shelf| shelf.failed)
        {
            browse.more(&row);
        }
    }
    if browse
        .found
        .1
        .as_ref()
        .is_some_and(|found| !found.failed.is_empty())
    {
        browse.found = Default::default();
        browse.typed();
    }
    let title = browse
        .open
        .as_ref()
        .filter(|open| matches!(open.details, Some(Err(_))));
    if let Some((card, from)) = title.map(|open| (open.card.clone(), open.from.clone())) {
        browse.open_title(card, from);
    }
    if browse
        .panel
        .as_ref()
        .is_some_and(|panel| matches!(panel.episodes, Some(Err(_))))
    {
        app.open_episodes();
    }
}

/// The open title, or this episode of it.
fn meant(browse: &Browse, episode: Option<String>) -> Option<Watch> {
    let episode = match episode {
        None => browse.next_episode(),
        Some(id) => {
            let details = browse.open.as_ref().and_then(|open| open.details.as_ref());
            let details = details.and_then(|details| details.as_ref().ok());
            let all = details.map_or(&[][..], |details| &details.episodes);
            all.iter().find(|episode| episode.id == id)
        }
    };
    browse.watch(episode)
}

pub fn take(app: &mut Glue, command: Command) {
    let row = |browse: &Browse, key: &str| {
        let mut rows = browse.rows.iter();
        rows.find(|row| row_key(row) == key).cloned()
    };
    match command {
        Command::Show { category } => {
            let mut all = Category::ALL.into_iter();
            if let Some(category) = all.find(|known| known.name() == category) {
                app.show(category);
            }
        }
        Command::Again => ask_again(app),
        Command::More { row: key } => {
            if let Some(row) = row(&app.browse, &key) {
                app.browse.more(&row);
            }
        }
        Command::RowShows { row: key, to } => {
            if let Some(row) = row(&app.browse, &key) {
                app.browse.row_shows(&row, to);
            }
        }
        Command::Search { words } => app.search(&words),
        Command::Open {
            kind,
            id,
            name,
            poster,
        } => {
            let card = known(&app.browse, &kind, &id).unwrap_or(parse::Card {
                kind,
                id,
                name,
                year: None,
                poster,
                background: None,
                description: None,
            });
            app.browse.open_title(card, None);
        }
        Command::Close => app.browse.open = None,
        Command::Season { season } => {
            if let Some(open) = &mut app.browse.open {
                open.season = season;
            }
        }
        Command::Play { episode } => {
            if let Some(watch) = meant(&app.browse, episode) {
                app.watch(watch);
            }
        }
        Command::Download { episode } => {
            if let Some(watch) = meant(&app.browse, episode) {
                app.choose_download(watch);
            }
        }
        Command::List { on } => app.browse.list_open(on),
        Command::CarryOn { key } => app.carry_on(&key),
        Command::Forget { key } => app.browse.forget_watching(&key),
        Command::Answer { yes } => app.answer(yes),
        Command::PanelSeason { season } => {
            if let Some(panel) = &mut app.browse.panel {
                panel.season = season;
            }
        }
        Command::PlayEpisode { episode } => {
            let panel = app.browse.panel.as_ref();
            let watch = panel.and_then(|panel| {
                let all = panel.episodes.as_ref()?.as_ref().ok()?;
                let episode = all.iter().find(|known| known.id == episode)?;
                Some(crate::browse::watch_episode(
                    &panel.kind,
                    &panel.show,
                    episode,
                ))
            });
            if let Some(watch) = watch
                && !app.play_download(&watch)
            {
                app.change_to(watch);
            }
        }
        Command::ClosePanel => app.browse.panel = None,
    }
}
