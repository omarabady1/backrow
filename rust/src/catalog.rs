//! Which of the addons' lists a screen shows, and what they're called.

use crate::addon_parse::{Day, Episode};
use crate::addons::Row;

/// The browsing screens: everything, one kind, or what was put aside for later.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Home,
    Movies,
    Shows,
    Anime,
    MyList,
}

impl Category {
    /// The ones that show the addons' lists.
    pub const ALL: [Category; 4] = [
        Category::Home,
        Category::Movies,
        Category::Shows,
        Category::Anime,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Category::Home => "Home",
            Category::Movies => "Movies",
            Category::Shows => "Shows",
            Category::Anime => "Anime",
            Category::MyList => "My List",
        }
    }

    /// What to say when there's nothing to show.
    pub fn none(self) -> &'static str {
        match self {
            Category::Home => {
                "There's nothing to browse yet. Turn on Cinemeta or add another addon."
            }
            Category::Movies => "None of your addons has movie lists.",
            Category::Shows => "None of your addons has show lists.",
            Category::Anime => "None of your addons has anime lists.",
            Category::MyList => {
                "Nothing here yet. Press My List on the page of a movie or show to keep it here for later."
            }
        }
    }
}

/// What a kind of title is called, for headings: "Movies", "Shows", or the addon's own word.
pub fn kind_name(kind: &str) -> String {
    match kind.to_lowercase().as_str() {
        "movie" => "Movies".into(),
        "series" => "Shows".into(),
        _ => {
            let mut letters = kind.chars();
            let first = letters.next().map(|c| c.to_uppercase().to_string());
            first.unwrap_or_default() + letters.as_str()
        }
    }
}

fn words(text: &str) -> impl Iterator<Item = String> {
    text.split(|c: char| !c.is_alphanumeric())
        .map(str::to_lowercase)
}

fn is_anime_list(row: &Row) -> bool {
    row.kind.to_lowercase().starts_with("anime") || words(&row.name).any(|word| word == "anime")
}

fn is_anime(genre: &str) -> bool {
    genre.eq_ignore_ascii_case("anime")
}

/// The lists a screen shows. Movies and Shows add a row per genre, from the first list that knows
/// genres. Anime takes the addons' own anime lists, and the anime in the others.
pub fn category_rows(rows: &[Row], category: Category) -> Vec<Row> {
    let narrowed = |row: &Row, genre: &str| Row {
        genre: Some(genre.to_string()),
        ..row.clone()
    };
    let kind = match category {
        Category::Home => return rows.to_vec(),
        Category::MyList => return Vec::new(),
        Category::Anime => {
            let own = rows.iter().filter(|row| is_anime_list(row)).cloned();
            let others = ["series", "movie"].into_iter().flat_map(|kind| {
                rows.iter()
                    .filter(move |row| row.kind == kind && !is_anime_list(row))
                    .filter_map(|row| {
                        let genre = row.genres.iter().find(|genre| is_anime(genre))?;
                        Some(narrowed(row, genre))
                    })
            });
            return own.chain(others).collect();
        }
        Category::Movies => "movie",
        Category::Shows => "series",
    };
    let mut own: Vec<Row> = rows.iter().filter(|r| r.kind == kind).cloned().collect();
    if let Some(row) = own.iter().find(|row| !row.genres.is_empty()).cloned() {
        // Anime has its own screen.
        let genres = row.genres.iter().filter(|genre| !is_anime(genre));
        own.extend(genres.map(|genre| narrowed(&row, genre)));
    }
    own
}

/// A list's heading. Addons often call the movie list and the show list both "Popular".
pub fn row_title(row: &Row) -> String {
    let kind = kind_name(&row.kind).to_lowercase();
    match &row.genre {
        Some(genre) if is_anime(genre) => return format!("{} anime {kind}", row.name),
        Some(genre) => return genre.clone(),
        None => {}
    }
    const KINDS: [&str; 9] = [
        "movie", "movies", "film", "films", "show", "shows", "series", "tv", "anime",
    ];
    let says = words(&row.name).any(|word| KINDS.contains(&word.as_str()))
        || row.name.to_lowercase().contains(&kind);
    if says {
        row.name.clone()
    } else {
        format!("{} {kind}", row.name)
    }
}

/// What a show's Play button plays: the episode played last on this PC, or the first one that's out.
pub fn episode_to_play<'a>(
    episodes: &'a [Episode],
    last: Option<&str>,
    today: Day,
) -> Option<&'a Episode> {
    let out = |e: &&Episode| e.released.is_none_or(|day| day <= today);
    let mut found = episodes.iter();
    last.and_then(|last| episodes.iter().find(|e| e.id == last))
        // Season 0 is the specials.
        .or_else(|| found.find(|e| e.season > 0 && out(e)))
        .or_else(|| episodes.iter().find(out))
        .or_else(|| episodes.first())
}

/// The episode after this one, if it's out. A season's last one leads to the next season; the
/// specials lead only to each other. `episodes` are in order, as `addon_parse` leaves them.
pub fn episode_after<'a>(episodes: &'a [Episode], id: &str, today: Day) -> Option<&'a Episode> {
    let at = episodes.iter().position(|e| e.id == id)?;
    let next = episodes.get(at + 1)?;
    let is_special = |e: &Episode| e.season == 0;
    let out = next.released.is_none_or(|day| day <= today);
    (out && is_special(next) == is_special(&episodes[at])).then_some(next)
}

/// The episode before this one, by the same rules.
pub fn episode_before<'a>(episodes: &'a [Episode], id: &str, today: Day) -> Option<&'a Episode> {
    let at = episodes.iter().position(|e| e.id == id)?;
    let before = episodes[..at].last()?;
    let follows = episode_after(episodes, &before.id, Day(i64::MAX)).is_some();
    let out = before.released.is_none_or(|day| day <= today);
    (out && follows).then_some(before)
}

/// The seasons there are. The specials, season 0, go last.
pub fn seasons(episodes: &[Episode]) -> Vec<u32> {
    let mut seasons: Vec<u32> = episodes.iter().map(|e| e.season).collect();
    seasons.sort_unstable_by_key(|season| (*season == 0, *season));
    seasons.dedup();
    seasons
}

pub fn season_name(season: u32) -> String {
    if season == 0 {
        "Specials".into()
    } else {
        format!("Season {season}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(kind: &str, name: &str, genres: &[&str]) -> Row {
        Row {
            addon_id: "a".into(),
            addon_name: "A".into(),
            kind: kind.into(),
            id: name.into(),
            name: name.into(),
            genres: genres.iter().map(|g| g.to_string()).collect(),
            genre: None,
        }
    }

    #[test]
    fn adds_the_kind_only_when_the_name_doesnt_say_it() {
        for (kind, name, title) in [
            ("movie", "Popular", "Popular movies"),
            ("series", "Popular", "Popular shows"),
            ("movie", "Trending Movies", "Trending Movies"),
            ("anime", "Airing now", "Airing now anime"),
        ] {
            assert_eq!(row_title(&row(kind, name, &[])), title);
        }
        assert_eq!(kind_name("anime"), "Anime");
    }

    #[test]
    fn gives_each_screen_its_lists() {
        let rows = [
            row("movie", "New", &[]),
            row("movie", "Popular", &["Action", "Anime"]),
            row("series", "Popular", &["Drama", "Anime"]),
            row("anime", "Airing now", &[]),
        ];
        let titles = |category| -> Vec<String> {
            category_rows(&rows, category)
                .iter()
                .map(row_title)
                .collect()
        };
        assert_eq!(category_rows(&rows, Category::Home), rows);
        assert_eq!(
            titles(Category::Movies),
            ["New movies", "Popular movies", "Action"]
        );
        assert_eq!(titles(Category::Shows), ["Popular shows", "Drama"]);
        assert_eq!(
            titles(Category::Anime),
            [
                "Airing now anime",
                "Popular anime shows",
                "Popular anime movies"
            ]
        );
        assert!(category_rows(&rows[..1], Category::Anime).is_empty());
    }

    #[test]
    fn starts_a_show_at_its_first_episode_or_the_last_one_played() {
        let episode = |season: u32, episode: u32, day: i64| Episode {
            id: format!("tt1:{season}:{episode}"),
            season,
            episode,
            name: None,
            released: Some(Day(day)),
            overview: None,
            thumbnail: None,
        };
        let show = [
            episode(0, 1, 0),
            episode(1, 1, 0),
            episode(1, 2, 0),
            episode(2, 1, 900),
        ];
        let play = |episodes: &[Episode], last: Option<&str>| {
            episode_to_play(episodes, last, Day(500)).map(|e| e.id.clone())
        };
        assert_eq!(play(&show, None).as_deref(), Some("tt1:1:1"));
        assert_eq!(
            play(&[episode(0, 1, 0), episode(1, 1, 900)], None).as_deref(),
            Some("tt1:0:1")
        );
        assert_eq!(play(&[], None), None);
        assert_eq!(play(&show, Some("tt1:1:2")).as_deref(), Some("tt1:1:2"));
        assert_eq!(play(&show, Some("gone")).as_deref(), Some("tt1:1:1"));
        assert_eq!(seasons(&show), [1, 2, 0]);

        let after = |id: &str, today: i64| {
            episode_after(&show, id, Day(today)).map(|e| (e.season, e.episode))
        };
        assert_eq!(after("tt1:1:1", 500), Some((1, 2)));
        assert_eq!(after("tt1:1:2", 500), None, "not out yet");
        assert_eq!(after("tt1:1:2", 900), Some((2, 1)));
        assert_eq!(after("tt1:2:1", 900), None, "the last one");
        assert_eq!(after("tt1:0:1", 500), None, "a special");
        assert_eq!(after("gone", 500), None);

        let before = |id: &str| episode_before(&show, id, Day(900)).map(|e| (e.season, e.episode));
        assert_eq!(before("tt1:2:1"), Some((1, 2)));
        assert_eq!(before("tt1:1:2"), Some((1, 1)));
        assert_eq!(before("tt1:1:1"), None, "only a special is before it");
        assert_eq!(before("tt1:0:1"), None, "the first one");
        assert_eq!(before("gone"), None);
    }
}
