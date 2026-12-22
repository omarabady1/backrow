import { isMagnet, isPlayableUrl, type Episode, type StreamSource, type TitleCard, type TitleDetails, type TitleStreams } from "@backrow/shared";
import { HttpError } from "./errors.js";

// Turns what addons send (JSON in the shapes of the Stremio addon protocol, from anyone's server)
// into the app's own shapes. Anything missing or odd is dropped; text and lists are cut to size.

export interface ManifestCatalog {
  type: string;
  id: string;
  name: string;
  canSearch: boolean;
  canSkip: boolean;
  /** What must be asked for with this list, with the value BackRow uses: "New" needs a year, say. */
  required: Record<string, string>;
  genres: string[];
  /** It needs something BackRow can't fill in (a search, or ids of shows), so it isn't a row. */
  browsable: boolean;
}

interface Resource {
  name: string;
  types: string[];
  idPrefixes: string[];
}

export interface Manifest {
  id: string;
  name: string;
  description: string;
  version: string;
  logo: string | null;
  catalogs: ManifestCatalog[];
  resources: Resource[];
  needsSetup: boolean;
}

type Json = Record<string, unknown>;

const MAX_CATALOGS = 100;
const MAX_CARDS = 200;
const MAX_EPISODES = 5000;
const MAX_STREAMS = 200;
const MAX_TRACKERS = 30;
/** Live TV and channels aren't something to watch together from a start. */
const SKIPPED_TYPES = new Set(["tv", "channel", "events"]);

const isObject = (v: unknown): v is Json => typeof v === "object" && v !== null && !Array.isArray(v);
const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);

function text(v: unknown, max: number): string | null {
  const s = typeof v === "string" ? v.trim() : typeof v === "number" && Number.isFinite(v) ? String(v) : "";
  return s ? plain(s).slice(0, max) : null;
}

const ENTITIES: Record<string, string> = { amp: "&", apos: "'", quot: '"', lt: "<", gt: ">", nbsp: " " };

/** Some addons pass on text written for web pages: "O&apos;Dea". The window shows it all as plain text. */
function plain(s: string): string {
  return s.replace(/&(?:#(\d{1,6})|#x([0-9a-f]{1,5})|(amp|apos|quot|lt|gt|nbsp));/gi, (all, dec?: string, hex?: string, name?: string) => {
    if (name) return ENTITIES[name.toLowerCase()]!;
    const code = dec ? Number(dec) : parseInt(hex!, 16);
    return code >= 32 && code <= 0x10ffff ? String.fromCodePoint(code) : all;
  });
}

/** Names from a list, or from one string with commas (older addons). */
function names(v: unknown, max: number): string[] {
  const all = typeof v === "string" ? v.split(",") : list(v);
  return [...new Set(all.map((n) => text(n, 100)).filter((n) => n !== null))].slice(0, max);
}

function image(v: unknown): string | null {
  const s = typeof v === "string" && v.length <= 2048 ? v.trim() : "";
  const url = s.replace(/^http:\/\//i, "https://").replace(/^\/\//, "https://");
  return url.startsWith("https://") && URL.canParse(url) ? url : null;
}

function whole(v: unknown): number | null {
  const n = typeof v === "string" && v.trim() ? Number(v) : v;
  return typeof n === "number" && Number.isInteger(n) && n >= 0 && n < 100_000 ? n : null;
}

/** An addon's own name for a kind or a thing, as it goes back in its addresses. */
const token = (v: unknown): string | null => (typeof v === "string" && v.length > 0 && v.length <= 300 ? v : null);

export function parseManifest(json: unknown): Manifest {
  const m = isObject(json) ? json : {};
  const id = text(m.id, 200);
  const name = text(m.name, 80);
  if (!id || !name || !Array.isArray(m.resources)) throw new HttpError(400, "There's no addon at that address");
  const types = names(m.types, 50);
  const prefixes = names(m.idPrefixes, 50);
  return {
    id,
    name,
    description: text(m.description, 500) ?? "",
    version: text(m.version, 40) ?? "",
    logo: image(m.logo),
    needsSetup: isObject(m.behaviorHints) && m.behaviorHints.configurationRequired === true,
    resources: m.resources.flatMap((r): Resource[] => {
      if (typeof r === "string") return [{ name: r, types, idPrefixes: prefixes }];
      const resource = isObject(r) ? text(r.name, 50) : null;
      if (!isObject(r) || !resource) return [];
      return [
        {
          name: resource,
          types: Array.isArray(r.types) ? names(r.types, 50) : types,
          idPrefixes: Array.isArray(r.idPrefixes) ? names(r.idPrefixes, 50) : prefixes,
        },
      ];
    }),
    catalogs: list(m.catalogs)
      .flatMap((c): ManifestCatalog[] => {
        const catalog = parseCatalog(c);
        return catalog ? [catalog] : [];
      })
      .slice(0, MAX_CATALOGS),
  };
}

function parseCatalog(c: unknown): ManifestCatalog | null {
  if (!isObject(c)) return null;
  const type = token(c.type);
  const id = token(c.id);
  if (!type || !id || SKIPPED_TYPES.has(type.toLowerCase())) return null;
  const extras = list(c.extra).filter(isObject);
  const supported = new Set([...names(c.extraSupported, 50), ...extras.map((e) => text(e.name, 50) ?? "")]);
  const needed = new Set([
    ...names(c.extraRequired, 50),
    ...extras.filter((e) => e.isRequired === true).map((e) => text(e.name, 50) ?? ""),
  ]);
  const required: Record<string, string> = {};
  let browsable = true;
  for (const name of needed) {
    const first = extras.find((e) => e.name === name);
    const value = text(first?.default, 100) ?? names(first?.options, 1)[0];
    if (value && name !== "search") required[name] = value;
    else browsable = false;
  }
  return {
    type,
    id,
    name: text(c.name, 80) ?? id.slice(0, 80),
    canSearch: supported.has("search") && [...needed].every((n) => n === "search"),
    canSkip: supported.has("skip"),
    required,
    // "New" lists use the genre for years, and some lists start theirs with "None" or "All".
    genres: names(extras.find((e) => e.name === "genre")?.options, 60).filter((g) => !/^(\d.*|none|all)$/i.test(g)),
    browsable,
  };
}

/** Whether an addon answers this kind of question about this title. */
export function answers(manifest: Manifest, resource: string, type: string, id: string): boolean {
  return manifest.resources.some(
    (r) =>
      r.name === resource &&
      r.types.includes(type) &&
      (r.idPrefixes.length === 0 || r.idPrefixes.some((p) => id.startsWith(p))),
  );
}

/** <addon>/<resource>/<type>/<id>[/<name=value&…>].json, keeping a ?query the addon's address has. */
export function resourceUrl(
  manifestUrl: string,
  resource: string,
  type: string,
  id: string,
  extra: Record<string, string> = {},
): string {
  const url = new URL(manifestUrl);
  const base = url.pathname.replace(/\/manifest\.json$/, "");
  const extras = Object.entries(extra).map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`);
  const path = [resource, encodeURIComponent(type), encodeURIComponent(id), ...(extras.length ? [extras.join("&")] : [])];
  return `${url.origin}${base}/${path.join("/")}.json${url.search}`;
}

function parseCard(value: unknown): TitleCard | null {
  if (!isObject(value)) return null;
  const type = token(value.type);
  const id = token(value.id);
  const name = text(value.name, 300);
  if (!type || !id || !name || SKIPPED_TYPES.has(type.toLowerCase())) return null;
  const years = text(value.releaseInfo, 20) ?? text(value.year, 20) ?? text(value.released, 4);
  return {
    type,
    id,
    name,
    // "2008–" is a show still running.
    year: years?.replace(/\s*[–—-]\s*/, "–") ?? null,
    poster: image(value.poster),
    background: image(value.background),
    logo: image(value.logo),
    description: text(value.description, 3000),
  };
}

/** How many titles an addon's list answer holds. */
export function countCards(json: unknown): number {
  return isObject(json) ? list(json.metas).length : 0;
}

export function parseCards(json: unknown): TitleCard[] {
  const metas = isObject(json) ? list(json.metas) : [];
  return metas
    .slice(0, MAX_CARDS)
    .map(parseCard)
    .filter((c) => c !== null);
}

export function parseDetails(json: unknown, addonName: string): TitleDetails | null {
  const meta = isObject(json) ? json.meta : null;
  const card = parseCard(meta);
  if (!card || !isObject(meta)) return null;
  // Newer addons list people and genres as links, by category.
  const links = list(meta.links).filter(isObject);
  const linked = (category: RegExp) => links.filter((l) => category.test(String(l.category))).map((l) => l.name);
  const pick = (own: unknown, category: RegExp, max: number) => {
    const found = names(own, max);
    return found.length ? found : names(linked(category), max);
  };
  const rating = Number(text(meta.imdbRating, 10) ?? linked(/^imdb$/i)[0]);
  return {
    ...card,
    runtime: text(meta.runtime, 30),
    imdbRating: rating > 0 && rating <= 10 ? rating.toFixed(1) : null,
    genres: pick(meta.genres ?? meta.genre, /^genres?$/i, 6),
    directors: pick(meta.director, /^directors?$/i, 4),
    cast: pick(meta.cast, /^(cast|actors?)$/i, 12),
    // Some addons list a movie itself as its one video.
    episodes: card.type === "movie" ? [] : parseEpisodes(meta.videos),
    addonName,
  };
}

function parseEpisodes(videos: unknown): Episode[] {
  const episodes: Episode[] = [];
  const seen = new Set<string>();
  for (const v of list(videos).slice(0, MAX_EPISODES)) {
    if (!isObject(v)) continue;
    const id = token(v.id);
    const season = whole(v.season);
    const episode = whole(v.episode) ?? whole(v.number);
    if (!id || season === null || episode === null || seen.has(id)) continue;
    seen.add(id);
    const released = Date.parse(text(v.released, 40) ?? text(v.firstAired, 40) ?? "");
    episodes.push({
      id,
      season,
      episode,
      name: text(v.title, 300) ?? text(v.name, 300),
      releasedAt: Number.isFinite(released) ? released : null,
      overview: text(v.overview, 1000) ?? text(v.description, 1000),
      thumbnail: image(v.thumbnail),
    });
  }
  return episodes.sort((a, b) => a.season - b.season || a.episode - b.episode);
}

/** An addon's answer about where to watch a title. What BackRow can't play is only counted. */
export function parseStreams(json: unknown, addonName: string): TitleStreams {
  const sent = isObject(json) ? list(json.streams) : [];
  const streams = sent.flatMap((s) => {
    const source = isObject(s) ? streamSource(s) : null;
    if (!isObject(s) || !source) return [];
    return [
      {
        name: text(s.name, 200) ?? addonName,
        // "title" is the older name for it.
        description: text(s.description, 1000) ?? text(s.title, 1000),
        group: isObject(s.behaviorHints) ? text(s.behaviorHints.bingeGroup, 200) : null,
        source,
      },
    ];
  });
  return { streams: streams.slice(0, MAX_STREAMS), unplayable: sent.length - streams.length };
}

function streamSource(s: Json): StreamSource | null {
  const hints = isObject(s.behaviorHints) ? s.behaviorHints : {};
  const infoHash = text(s.infoHash, 40)?.toLowerCase();
  if (infoHash) {
    if (!/^[0-9a-f]{40}$/.test(infoHash)) return null;
    const trackers = list(s.sources)
      .filter((t): t is string => typeof t === "string" && t.length <= 500)
      .filter((t) => /^tracker:(https?|udp|wss?):\/\//i.test(t))
      .map((t) => t.slice("tracker:".length))
      .slice(0, MAX_TRACKERS);
    const magnet = `magnet:?xt=urn:btih:${infoHash}${trackers.map((t) => `&tr=${encodeURIComponent(t)}`).join("")}`;
    if (!isMagnet(magnet)) return null;
    return { kind: "torrent", magnet, fileIndex: whole(s.fileIdx), fileName: text(hints.filename, 512) };
  }
  const url = typeof s.url === "string" ? s.url : null;
  if (!url || !isPlayableUrl(url) || isPlaylist(url)) return null;
  // The room shares only the link, so one that needs its own headers wouldn't open for friends.
  if (isObject(hints.proxyHeaders) && Object.keys(hints.proxyHeaders).length > 0) return null;
  return { kind: "url", url };
}

/** HLS and DASH: lists of many small files, which BackRow can't play. */
export function isPlaylist(url: string): boolean {
  return /\.(m3u8?|mpd)$/i.test(new URL(url).pathname);
}
