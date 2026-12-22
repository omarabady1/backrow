// Browsing movies and shows: what the app's window gets from installed addons. Addons speak the
// Stremio addon protocol (JSON over https); the app's main process talks to them (desktop
// addons.ts) and hands the window only these checked shapes.

import { APP_ORIGIN } from "./desktop.js";

/** One installed addon: it may supply lists, details and search, video sources, or all of them. */
export interface AddonInfo {
  /** 40 hex digits, from its address. */
  id: string;
  name: string;
  description: string;
  version: string;
  logo: string | null;
  /** Its site, for the person to tell where it comes from. */
  host: string;
  /** Comes with BackRow: it can be turned off, not removed. */
  builtIn: boolean;
  enabled: boolean;
  /** It couldn't be reached and nothing is remembered about it. */
  problem: string | null;
  /** It supplies video sources for titles. */
  hasStreams: boolean;
}

/** One list an addon offers, shown as a row of posters. */
export interface CatalogRow {
  addonId: string;
  addonName: string;
  /** movie, series, or a type of the addon's own, such as anime. */
  type: string;
  id: string;
  name: string;
  /** Genres the list can be narrowed to, such as Comedy. */
  genres: string[];
  /** Set on a list narrowed to one of them. */
  genre?: string;
}

/** A movie or show in a list. */
export interface TitleCard {
  type: string;
  /** The addon's id for it: an IMDb id (tt0017136), or one like tmdb:19. */
  id: string;
  name: string;
  /** A year (1927) or years (2008-2013). */
  year: string | null;
  poster: string | null;
  background: string | null;
  logo: string | null;
  description: string | null;
}

export interface Episode {
  id: string;
  season: number;
  episode: number;
  name: string | null;
  /** When it came out or will (ms). */
  releasedAt: number | null;
  overview: string | null;
  thumbnail: string | null;
}

export interface TitleDetails extends TitleCard {
  /** As the addon writes it, such as "153 min". */
  runtime: string | null;
  imdbRating: string | null;
  genres: string[];
  directors: string[];
  cast: string[];
  /** In order; empty for a movie. */
  episodes: Episode[];
  /** Which addon the details came from. */
  addonName: string;
}

export interface CatalogPage {
  titles: TitleCard[];
  /** Where to ask from for more; null at the end of the list. */
  next: number | null;
}

export interface SearchGroup {
  type: string;
  titles: TitleCard[];
}

/** Search results; failed names the addons that didn't answer. */
export interface SearchResults {
  groups: SearchGroup[];
  failed: string[];
}

/** An addon that may have video for a title. */
export interface StreamAddon {
  id: string;
  name: string;
}

/** One way to watch a movie or episode, as an addon offers it. */
export interface TitleStream {
  /** What the addon calls it, often its quality. */
  name: string;
  description: string | null;
  /** The addon's name for alike sources, such as one release of a whole season. */
  group: string | null;
  source: StreamSource;
}

export type StreamSource =
  | { kind: "url"; url: string }
  | {
      kind: "torrent";
      magnet: string;
      /** Which file in the torrent; null when the addon doesn't say. */
      fileIndex: number | null;
      fileName: string | null;
    };

export interface TitleStreams {
  streams: TitleStream[];
  /** How many more the addon offered that BackRow can't play. */
  unplayable: number;
}

export const MAX_SEARCH_LENGTH = 100;

/** A picture from an addon, fetched and kept by the app (the window loads nothing from other sites). */
export function imageUrl(url: string): string {
  return `${APP_ORIGIN}/image?${new URLSearchParams({ url })}`;
}
