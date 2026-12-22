import { createHash } from "node:crypto";
import { readFile, rename, writeFile } from "node:fs/promises";
import { join } from "node:path";
import {
  MAX_SEARCH_LENGTH,
  type AddonInfo,
  type CatalogPage,
  type CatalogRow,
  type SearchResults,
  type StreamAddon,
  type TitleCard,
  type TitleDetails,
  type TitleStreams,
} from "@backrow/shared";
import { answers, countCards, parseCards, parseDetails, parseManifest, parseStreams, resourceUrl, type Manifest } from "./addon-parse.js";
import { DiskCache } from "./disk-cache.js";
import { HttpError } from "./errors.js";
import { checkUrl, isPrivateHost, safeFetch, type Fetch } from "./safe-fetch.js";

/** Stremio's own catalog of movies and shows. It needs no key or account. */
export const CINEMETA_URL = "https://v3-cinemeta.strem.io/manifest.json";

const HOUR = 60 * 60_000;
/** How long an answer is used before asking again. Older ones still serve when the addon is down. */
const FRESH = { manifest: 24 * HOUR, catalog: 3 * HOUR, details: 24 * HOUR, search: 3 * HOUR };
const JSON_LIMITS = { timeoutMs: 15_000, maxBytes: 16 * 1024 * 1024 };
/** Search waits for every addon, so a slow one gets less time. */
const SEARCH_TIMEOUT_MS = 8_000;
/** An addon may ask other servers before it answers with sources. */
const STREAMS_TIMEOUT_MS = 30_000;
const IMAGE_LIMITS = { timeoutMs: 20_000, maxBytes: 12 * 1024 * 1024 };
const JSON_CACHE_BYTES = 60 * 1024 * 1024;
const IMAGE_CACHE_BYTES = 300 * 1024 * 1024;
const MAX_ADDONS = 30;
const MAX_SEARCH_TITLES = 40;

interface SavedAddon {
  url: string;
  enabled: boolean;
}

/**
 * The addons this PC uses for browsing, listed in addons.json in the data folder, and everything
 * asked of them: lists, search, details, and where a title can be watched. BackRow comes with no
 * addon that supplies video; those are the ones the person adds.
 */
export class Addons {
  private constructor(
    private readonly file: string,
    /** Added ones in order, then Cinemeta: what the person added comes first. */
    private saved: SavedAddon[],
    private readonly answersCache: DiskCache,
    private readonly images: DiskCache,
    private readonly fetchFn: Fetch,
  ) {}

  static async open(dataDir: string, fetchFn: Fetch = fetch): Promise<Addons> {
    let saved: SavedAddon[] = [];
    const file = join(dataDir, "addons.json");
    try {
      const list = JSON.parse(await readFile(file, "utf8")) as SavedAddon[];
      saved = list.filter((a) => typeof a?.url === "string" && URL.canParse(a.url) && typeof a.enabled === "boolean");
    } catch {
      // First run.
    }
    if (!saved.some((a) => a.url === CINEMETA_URL)) saved.push({ url: CINEMETA_URL, enabled: true });
    return new Addons(
      file,
      saved,
      await DiskCache.open(join(dataDir, "cache", "addons"), JSON_CACHE_BYTES),
      await DiskCache.open(join(dataDir, "cache", "images"), IMAGE_CACHE_BYTES),
      fetchFn,
    );
  }

  list(): Promise<AddonInfo[]> {
    return Promise.all(
      this.saved.map(async ({ url, enabled }) => {
        const builtIn = url === CINEMETA_URL;
        const base = { id: idOf(url), host: new URL(url).host, builtIn, enabled };
        try {
          const m = await this.manifest(url);
          const { name, description, version, logo } = m;
          return { ...base, name, description, version, logo, problem: null, hasStreams: offers(m, "stream") };
        } catch (error) {
          const name = builtIn ? "Cinemeta" : base.host;
          return { ...base, name, description: "", version: "", logo: null, problem: reason(error), hasStreams: false };
        }
      }),
    );
  }

  /** Adds the addon at an address the person pasted. */
  async add(input: string): Promise<AddonInfo[]> {
    const url = manifestUrl(input);
    if (this.saved.some((a) => a.url === url)) throw new HttpError(409, "You already have that addon");
    if (this.saved.length >= MAX_ADDONS) throw new HttpError(409, "That's as many addons as BackRow keeps. Remove one first.");
    let manifest: Manifest;
    try {
      manifest = await this.manifest(url, true);
    } catch (error) {
      throw new HttpError(502, `Couldn't add that addon: ${reason(error)}`);
    }
    if (manifest.needsSetup) {
      throw new HttpError(400, `${manifest.name} has to be set up on its own site first. Then paste the link it gives you.`);
    }
    if (!["catalog", "meta", "stream"].some((resource) => offers(manifest, resource))) {
      throw new HttpError(400, `${manifest.name} has no movie lists, details or video, so BackRow can't use it yet.`);
    }
    // Two clicks in a row may both have got this far.
    if (!this.saved.some((a) => a.url === url)) {
      this.saved = [...this.saved.filter((a) => a.url !== CINEMETA_URL), { url, enabled: true }, ...this.saved.filter((a) => a.url === CINEMETA_URL)];
      await this.save();
    }
    return this.list();
  }

  async remove(id: string): Promise<AddonInfo[]> {
    if (this.find(id).url === CINEMETA_URL) throw new HttpError(400, "Cinemeta comes with BackRow. You can turn it off instead.");
    this.saved = this.saved.filter((a) => idOf(a.url) !== id);
    await this.save();
    return this.list();
  }

  async setEnabled(id: string, enabled: boolean): Promise<AddonInfo[]> {
    this.find(id).enabled = enabled;
    await this.save();
    return this.list();
  }

  /** Every list the addons in use offer. failed names the ones that couldn't be reached. */
  async catalogs(): Promise<{ rows: CatalogRow[]; failed: string[] }> {
    const { addons, failed } = await this.inUse();
    const rows = addons.flatMap(({ id, url, manifest }) =>
      manifest.catalogs
        .filter((c) => c.browsable)
        .map((c) => ({
          addonId: id,
          addonName: manifest.name,
          type: c.type,
          id: c.id,
          name: c.name,
          // Cinemeta answers for anime too, though it doesn't list it.
          genres: url === CINEMETA_URL && c.genres.length > 0 ? [...c.genres, "Anime"] : c.genres,
        })),
    );
    return { rows, failed };
  }

  /** One list's titles from number skip on, of one genre or of any. */
  async catalogPage(addonId: string, type: string, catalogId: string, skip: number, genre: string | null = null): Promise<CatalogPage> {
    const { url } = this.find(addonId);
    const catalog = (await this.manifest(url)).catalogs.find((c) => c.type === type && c.id === catalogId && c.browsable);
    if (!catalog) throw new HttpError(404, "That addon no longer has this list");
    if (skip > 0 && !catalog.canSkip) return { titles: [], next: null };
    const extra = { ...catalog.required, ...(genre && { genre }), ...(skip > 0 && { skip: String(skip) }) };
    const answer = await this.json(url, resourceUrl(url, "catalog", type, catalogId, extra), FRESH.catalog);
    // Counted as the addon sent them: it doesn't know which ones BackRow left out.
    const sent = countCards(answer);
    return { titles: parseCards(answer), next: catalog.canSkip && sent > 0 ? skip + sent : null };
  }

  /** Asks every addon that can search, and merges what they find by kind. */
  async search(input: string): Promise<SearchResults> {
    const query = input.trim().slice(0, MAX_SEARCH_LENGTH);
    if (!query) return { groups: [], failed: [] };
    const { addons, failed } = await this.inUse();
    const asked = addons.flatMap(({ url, manifest }) =>
      manifest.catalogs
        .filter((c) => c.canSearch)
        .map(async (c) => {
          const address = resourceUrl(url, "catalog", c.type, c.id, { search: query });
          try {
            return parseCards(await this.json(url, address, FRESH.search, SEARCH_TIMEOUT_MS));
          } catch {
            failed.push(manifest.name);
            return [];
          }
        }),
    );
    const groups = new Map<string, TitleCard[]>();
    const seen = new Set<string>();
    for (const card of (await Promise.all(asked)).flat()) {
      // Addons number the same movie differently, so its name and first year count as the same too.
      const same = [`${card.type}|${card.id}`, `${card.type}|${card.name.toLowerCase()}|${card.year?.slice(0, 4) ?? card.id}`];
      if (same.some((key) => seen.has(key))) continue;
      for (const key of same) seen.add(key);
      const group = groups.get(card.type) ?? [];
      if (group.length < MAX_SEARCH_TITLES) group.push(card);
      groups.set(card.type, group);
    }
    return { groups: [...groups].map(([type, titles]) => ({ type, titles })), failed: [...new Set(failed)] };
  }

  /** Movies or shows by name from Cinemeta, which knows them by their IMDb ids; none while it's turned off. */
  async findTitles(type: "movie" | "series", name: string): Promise<TitleCard[]> {
    const search = name.trim().slice(0, MAX_SEARCH_LENGTH);
    if (!search || !this.saved.some((a) => a.url === CINEMETA_URL && a.enabled)) return [];
    const address = resourceUrl(CINEMETA_URL, "catalog", type, "top", { search });
    return parseCards(await this.json(CINEMETA_URL, address, FRESH.search, SEARCH_TIMEOUT_MS));
  }

  /** A title's details, from the first addon that has them. */
  async details(type: string, id: string): Promise<TitleDetails> {
    const { addons } = await this.inUse();
    let problem = "None of your addons has details for this title";
    for (const { url, manifest } of addons.filter((a) => answers(a.manifest, "meta", type, id))) {
      try {
        const details = parseDetails(await this.json(url, resourceUrl(url, "meta", type, id), FRESH.details), manifest.name);
        if (details) return details;
      } catch (error) {
        problem = `${manifest.name} didn't answer: ${reason(error)}`;
      }
    }
    throw new HttpError(404, problem);
  }

  /** The addons in use that may have video for a movie or episode. */
  async streamAddons(type: string, id: string): Promise<StreamAddon[]> {
    const { addons } = await this.inUse();
    return addons.filter((a) => answers(a.manifest, "stream", type, id)).map((a) => ({ id: a.id, name: a.manifest.name }));
  }

  /** Where one addon says it can be watched. Asked anew each time, since links stop working after a while. */
  async streams(addonId: string, type: string, id: string): Promise<TitleStreams> {
    const { url } = this.find(addonId);
    const { name } = await this.manifest(url);
    try {
      return parseStreams(parseJson(await this.fetch(url, resourceUrl(url, "stream", type, id), STREAMS_TIMEOUT_MS)), name);
    } catch (error) {
      throw new HttpError(502, `${name} didn't answer: ${reason(error)}`);
    }
  }

  /** Whether an addon in use runs on this very PC or home server, so its video may come from there too. */
  isOwnServer(hostname: string): boolean {
    return isPrivateHost(hostname) && this.saved.some((a) => a.enabled && new URL(a.url).hostname === hostname);
  }

  /** A poster or backdrop, for app://backrow/image. */
  async image(url: string): Promise<{ bytes: Buffer; type: string }> {
    const cached = await this.images.get(url);
    const bytes = cached?.bytes ?? (await safeFetch(url, IMAGE_LIMITS, this.fetchFn));
    // Trust the picture's first bytes, not what the server calls it.
    const type = imageType(bytes);
    if (!type) throw new HttpError(415, "That isn't a picture");
    if (!cached) await this.images.set(url, bytes);
    return { bytes, type };
  }

  private async inUse(): Promise<{ addons: { id: string; url: string; manifest: Manifest }[]; failed: string[] }> {
    const failed: string[] = [];
    const addons = await Promise.all(
      this.saved
        .filter((a) => a.enabled)
        .map(async ({ url }) => {
          try {
            return { id: idOf(url), url, manifest: await this.manifest(url) };
          } catch {
            failed.push(url === CINEMETA_URL ? "Cinemeta" : new URL(url).host);
            return null;
          }
        }),
    );
    return { addons: addons.filter((a) => a !== null), failed };
  }

  private async manifest(url: string, now = false): Promise<Manifest> {
    return parseManifest(await this.json(url, url, now ? 0 : FRESH.manifest));
  }

  /** An addon's answer: a recent one from disk, else a new one, else an old one from disk. */
  private async json(addonUrl: string, url: string, freshMs: number, timeoutMs = JSON_LIMITS.timeoutMs): Promise<unknown> {
    const cached = await this.answersCache.get(url);
    if (cached && cached.ageMs < freshMs) return JSON.parse(cached.bytes.toString("utf8"));
    try {
      const bytes = await this.fetch(addonUrl, url, timeoutMs);
      const json = parseJson(bytes);
      await this.answersCache.set(url, bytes);
      return json;
    } catch (error) {
      if (cached) return JSON.parse(cached.bytes.toString("utf8"));
      throw error;
    }
  }

  private fetch(addonUrl: string, url: string, timeoutMs: number): Promise<Buffer> {
    const allowPrivate = isPrivateHost(new URL(addonUrl).hostname);
    return safeFetch(url, { ...JSON_LIMITS, timeoutMs, allowPrivate }, this.fetchFn);
  }

  private find(id: string): SavedAddon {
    const addon = this.saved.find((a) => idOf(a.url) === id);
    if (!addon) throw new HttpError(404, "That addon isn't installed");
    return addon;
  }

  private async save(): Promise<void> {
    await writeFile(`${this.file}.tmp`, JSON.stringify(this.saved, null, 2));
    await rename(`${this.file}.tmp`, this.file);
  }
}

/** The address of an addon's manifest, from whatever form of its link the person pasted. */
export function manifestUrl(input: string): string {
  let link = input.trim().replace(/^stremio:\/\//i, "https://");
  if (!link) throw new HttpError(400, "Paste the addon's link first");
  if (!/^[a-z][a-z0-9+.-]*:\/\//i.test(link)) link = `https://${link}`;
  // Checked first as the person typed it; an addon on their own PC or network is theirs to add.
  const url = checkUrl(link, true);
  url.hash = "";
  if (/\/configure\/?$/.test(url.pathname)) {
    throw new HttpError(400, "That's the addon's settings page. Finish there, then paste the link it gives you.");
  }
  if (!url.pathname.endsWith("/manifest.json")) url.pathname = `${url.pathname.replace(/\/$/, "")}/manifest.json`;
  return url.href;
}

function idOf(url: string): string {
  return createHash("sha1").update(url).digest("hex");
}

function offers(manifest: Manifest, resource: string): boolean {
  return manifest.resources.some((r) => r.name === resource);
}

function parseJson(bytes: Buffer): unknown {
  try {
    return JSON.parse(bytes.toString("utf8"));
  } catch {
    throw new HttpError(502, "There's no addon at that address");
  }
}

function reason(error: unknown): string {
  if (error instanceof HttpError) return error.message;
  if (error instanceof Error && error.name === "TimeoutError") return "It took too long to answer";
  return "Couldn't reach it. Check your internet, and the link if you just added it.";
}

function imageType(bytes: Buffer): string | null {
  const ascii = (start: number, end: number) => bytes.subarray(start, end).toString("latin1");
  if (bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return "image/jpeg";
  if (ascii(1, 4) === "PNG") return "image/png";
  if (ascii(0, 4) === "RIFF" && ascii(8, 12) === "WEBP") return "image/webp";
  if (ascii(0, 4) === "GIF8") return "image/gif";
  if (ascii(4, 12) === "ftypavif") return "image/avif";
  return null;
}
