import type { CatalogRow, Episode } from "@backrow/shared";

/** What a kind of title is called, for headings: "Movies", "Shows", or the addon's own word. */
export function kindName(type: string): string {
  const known: Record<string, string> = { movie: "Movies", series: "Shows" };
  return known[type.toLowerCase()] ?? type.charAt(0).toUpperCase() + type.slice(1);
}

/** The app's browsing screens: everything, or one kind. */
export type Category = "home" | "movies" | "shows" | "anime";

const isAnime = (row: CatalogRow) => /^anime/i.test(row.type) || /\banime\b/i.test(row.name);

/**
 * The lists a screen shows. Movies and Shows add a row per genre, from the first list that knows
 * genres. Anime takes the addons' own anime lists, and the anime in the others.
 */
export function categoryRows(rows: CatalogRow[], category: Category): CatalogRow[] {
  if (category === "home") return rows;
  if (category === "anime") {
    const narrowed = ["series", "movie"].flatMap((type) =>
      rows.flatMap((row) => {
        const genre = row.type === type && !isAnime(row) && row.genres.find((g) => /^anime$/i.test(g));
        return genre ? [{ ...row, genre }] : [];
      }),
    );
    return [...rows.filter(isAnime), ...narrowed];
  }
  const own = rows.filter((row) => row.type === (category === "movies" ? "movie" : "series"));
  const byGenre = own.find((row) => row.genres.length > 0);
  // Anime has its own screen.
  const genres = byGenre?.genres.filter((g) => !/^anime$/i.test(g)) ?? [];
  return [...own, ...genres.map((genre) => ({ ...byGenre!, genre }))];
}

/** A list's heading. Addons often call the movie list and the show list both "Popular". */
export function rowTitle(row: Pick<CatalogRow, "name" | "type" | "genre">): string {
  const kind = kindName(row.type).toLowerCase();
  if (row.genre) return /^anime$/i.test(row.genre) ? `${row.name} anime ${kind}` : row.genre;
  const says = /\b(movies?|films?|shows?|series|tv|anime)\b/i.test(row.name) || row.name.toLowerCase().includes(kind);
  return says ? row.name : `${row.name} ${kind}`;
}

/** What a show's Play button plays: the episode played last on this PC, or the first one that is out. */
export function episodeToPlay(episodes: Episode[], lastId: string | null, now = Date.now()): Episode | null {
  const last = lastId !== null && episodes.find((e) => e.id === lastId);
  if (last) return last;
  const out = (e: Episode) => e.releasedAt === null || e.releasedAt <= now;
  // Season 0 is the specials.
  return episodes.find((e) => e.season > 0 && out(e)) ?? episodes.find(out) ?? episodes[0] ?? null;
}

const LAST_EPISODE = "backrow.episode.";

/** The id of the episode of a show played last on this PC. */
export const lastEpisode = (showId: string): string | null => localStorage.getItem(LAST_EPISODE + showId);

export function saveLastEpisode(showId: string, episodeId: string): void {
  try {
    localStorage.setItem(LAST_EPISODE + showId, episodeId);
  } catch {
    // Storage full or blocked: Play offers the first episode again.
  }
}
