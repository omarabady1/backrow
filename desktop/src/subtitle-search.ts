import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import {
  MAX_RELEASE_LENGTH,
  episodeLabel,
  guessLanguage,
  parseReleaseName,
  parseSubtitles,
  releaseFit,
  type AddedSubtitle,
  type Episode,
  type ReleaseName,
  type SubtitleLanguage,
  type SubtitleResult,
  type TitleCard,
  type TitleDetails,
  type TitleRef,
} from "@backrow/shared";
import { HttpError } from "./errors.js";
import { safeFetch, type Fetch } from "./safe-fetch.js";
import { decodeText, movieHash, type Fingerprint, type OpenSubtitles, type ReadBytes } from "./subtitles.js";

/** Stremio's addon for OpenSubtitles: finds files by IMDb id and episode, with no key or daily limit of its own. */
const STREMIO_URL = "https://opensubtitles-v3.strem.io";
const STREMIO_LANGUAGES: Record<string, SubtitleLanguage> = { ara: "ar", eng: "en" };
const LANGUAGES: SubtitleLanguage[] = ["ar", "en"];
const RESULTS_PER_LANGUAGE = 25;
const TIMEOUT_MS = 20_000;
/** Reading a torrent file's last 64 KB can wait on peers; search without the fingerprint after this. */
const FINGERPRINT_TIMEOUT_MS = 15_000;
/** A subtitle file is well under this; anything bigger is something else. */
const MAX_FILE_BYTES = 2 * 1024 * 1024;
/** Shows with the same or a similar name to look through for the one that has the episode. */
const MAX_CANDIDATES = 5;
/** Around an episode, how many on each side to compare names of, and how far off the count may be. */
const SHIFT_SAMPLE = 4;
const MAX_SHIFT = 3;
/** Details lag a little behind a show that's still running. */
const NEW_EPISODES = 5;

/** Where titles are looked up: the app's addons. */
export interface TitleLookup {
  findTitles(type: "movie" | "series", name: string): Promise<TitleCard[]>;
  details(type: string, id: string): Promise<TitleDetails>;
}

export interface EpisodeNumber {
  season: number;
  episode: number;
}

/** The movie or episode subtitles are wanted for. */
export interface Wanted {
  imdbId: string;
  /** Null for a movie. */
  episode: EpisodeNumber | null;
  /**
   * The same episode by the other way of counting: long anime are split into seasons in one place
   * and counted straight through, as season 1, in another.
   */
  other: EpisodeNumber | null;
  /**
   * Every episode's name in full-count order, when other was worked out by counting. Lists differ
   * on what counts (recaps, crossovers), so it may be a few off; names show by how many.
   */
  countedNames: (string | null)[] | null;
}

/**
 * Arabic and English subtitles from OpenSubtitles for exactly the movie or episode that's playing:
 * through Stremio's addon, and through OpenSubtitles' own API when this copy of the app has a key.
 * Downloads are kept on this PC, and so are files a person adds.
 */
export class SubtitleSearch {
  /** Where the results found so far are, by id. */
  private readonly links = new Map<string, string>();

  constructor(
    private readonly titles: TitleLookup,
    private readonly openSubtitles: OpenSubtitles,
    private readonly cacheDir: string,
    private readonly readBytes: ReadBytes,
    private readonly fetchFn: Fetch = fetch,
  ) {}

  async search(
    fileName: string,
    file: { infoHash: string; fileIndex: number } | null,
    about: TitleRef | null,
  ): Promise<SubtitleResult[]> {
    const name = parseReleaseName(fileName);
    const [wanted, fingerprint] = await Promise.all([
      identify(this.titles, name, about).catch(() => null),
      file ? withTimeout(movieHash(this.readBytes, file.infoHash, file.fileIndex), FINGERPRINT_TIMEOUT_MS).catch(() => null) : null,
    ]);
    const [stremio, own] = await Promise.allSettled([
      wanted ? this.askStremio(wanted, fingerprint) : Promise.resolve([]),
      this.openSubtitles.search(name, wanted, fingerprint),
    ]);
    const answers = [stremio, own].flatMap((a) => (a.status === "fulfilled" ? [a.value] : []));
    const found = mergeResults(answers);
    // Say what went wrong only when it's why there's nothing.
    const failed = [stremio, own].find((a) => a.status === "rejected");
    if (found.length === 0 && failed) throw failed.reason;
    return rankResults(found, fileName, wanted);
  }

  async download(id: string): Promise<string> {
    if (!/^(\d{1,12}|[su][0-9a-f]{12})$/.test(id)) throw new HttpError(400, "Bad subtitle id");
    const cached = join(this.cacheDir, `${id}.srt`);
    const kept = await readFile(cached, "utf8").catch(() => null);
    if (kept !== null) return kept;
    if (id.startsWith("u")) throw new HttpError(404, "That subtitle file isn't on this PC anymore. Add it again.");
    const text = id.startsWith("s") ? await this.downloadLink(id) : await this.openSubtitles.download(id);
    await mkdir(this.cacheDir, { recursive: true });
    await writeFile(cached, text);
    return text;
  }

  async add(bytes: Uint8Array, fileName: string): Promise<AddedSubtitle> {
    if (bytes.length > MAX_FILE_BYTES) throw new HttpError(413, "That file is too big to be subtitles");
    const text = decodeText(bytes);
    const cues = parseSubtitles(text);
    if (cues.length === 0) throw new HttpError(400, "BackRow can't read subtitles in that file. Use an .srt or .vtt file.");
    const id = `u${shortHash(text)}`;
    await mkdir(this.cacheDir, { recursive: true });
    await writeFile(join(this.cacheDir, `${id}.srt`), text);
    const release = basename(fileName).replace(/\.(srt|vtt)$/i, "").trim().slice(0, MAX_RELEASE_LENGTH);
    return { id, language: guessLanguage(cues), release: release || "Subtitle file" };
  }

  private async downloadLink(id: string): Promise<string> {
    const link = this.links.get(id);
    if (!link) throw new HttpError(404, "Pick those subtitles again from the list");
    const bytes = await safeFetch(link, { timeoutMs: TIMEOUT_MS, maxBytes: MAX_FILE_BYTES }, this.fetchFn).catch((error: unknown) => {
      throw new HttpError(502, `Couldn't download that subtitle file: ${reason(error)}`);
    });
    const text = decodeText(bytes);
    if (parseSubtitles(text).length === 0) throw new HttpError(502, "BackRow can't read that subtitle file. Try another one.");
    return text;
  }

  /** The episode as it's numbered where it was picked, and by the other count for a language that has none. */
  private async askStremio(wanted: Wanted, fingerprint: Fingerprint | null): Promise<SubtitleResult[]> {
    const { imdbId, episode, other } = wanted;
    const found = (await this.stremioFiles(imdbId, episode, fingerprint)).results;
    const missing = LANGUAGES.filter((language) => !found.some((r) => r.language === language));
    if (!other || missing.length === 0) return found;
    const number = { ...other, episode: other.episode + (await this.countShift(wanted)) };
    const filedAs = number.season === 1 ? `episode ${number.episode}` : episodeLabel(number.season, number.episode);
    const { results } = await this.stremioFiles(imdbId, number, fingerprint).catch(() => ({ results: [] }));
    // Some files are under the wrong number; here nothing else would tell the person.
    const right = results.filter((r) => missing.includes(r.language) && (r.matchesFile || namedAs(r.release, [number]) === null));
    return [...found, ...right.map((r) => ({ ...r, filedAs }))];
  }

  /** How many episodes ahead of BackRow's count the site's is around this one, going by files that name their episode. */
  private async countShift({ imdbId, other, countedNames }: Wanted): Promise<number> {
    if (!other || !countedNames) return 0;
    const numbers = Array.from({ length: 2 * SHIFT_SAMPLE + 1 }, (_, i) => other.episode - SHIFT_SAMPLE + i).filter((n) => n > 0);
    const names = await Promise.all(
      numbers.map((n) => this.stremioFiles(imdbId, { season: 1, episode: n }, null).then((a) => a.names, () => [])),
    );
    return countingShift(numbers.map((number, i) => ({ number, names: names[i]! })), countedNames);
  }

  private async stremioFiles(imdbId: string, episode: EpisodeNumber | null, fingerprint: Fingerprint | null): Promise<StremioAnswer> {
    const what = episode ? `series/${imdbId}:${episode.season}:${episode.episode}` : `movie/${imdbId}`;
    const extra = fingerprint ? `/videoHash=${fingerprint.hash}&videoSize=${fingerprint.size}` : "";
    let json: unknown;
    try {
      const bytes = await safeFetch(`${STREMIO_URL}/subtitles/${what}${extra}.json`, { timeoutMs: TIMEOUT_MS, maxBytes: 4 * 1024 * 1024 }, this.fetchFn);
      json = JSON.parse(bytes.toString("utf8"));
    } catch (error) {
      throw new HttpError(502, `Subtitle search failed: ${reason(error)}`);
    }
    const answer = readStremio(json);
    for (const [id, link] of answer.links) this.links.set(id, link);
    return answer;
  }
}

/** Works out which movie or episode is playing, from what was picked while browsing or else the file's name. */
export async function identify(titles: TitleLookup, name: ReleaseName, about: TitleRef | null): Promise<Wanted | null> {
  const picked = /^(tt\d{5,10})(?::(\d{1,3}):(\d{1,5}))?$/.exec(about?.id ?? "");
  if (about && picked) {
    const imdbId = picked[1]!;
    if (about.type === "movie") return movie(imdbId);
    const number = picked[2] ? { season: Number(picked[2]), episode: Number(picked[3]) } : null;
    if (!number && name.episode === null) return null;
    const episodes = await titles.details(about.type, imdbId).then((d) => d.episodes, () => []);
    if (number) return { imdbId, ...bySeason(episodes, number, name) };
    const placed = byName(episodes, name);
    if (placed) return { imdbId, ...placed };
    // A show whose episodes couldn't be looked up: go by the file's own numbers.
    return { imdbId, episode: { season: name.season ?? 1, episode: name.episode! }, other: null, countedNames: null };
  }

  if (!name.title) return null;
  const type = name.episode === null ? "movie" : "series";
  const sameYear = (card: TitleCard) => name.year === null || card.year === null || card.year.startsWith(String(name.year));
  const cards = (await titles.findTitles(type, name.title)).filter((c) => /^tt\d+$/.test(c.id) && sameYear(c));
  if (type === "movie") {
    const card = cards.find((c) => plain(c.name) === plain(name.title)) ?? (name.year === null ? undefined : cards[0]);
    return card ? movie(card.id) : null;
  }
  const shows = await Promise.all(cards.slice(0, MAX_CANDIDATES).map((c) => titles.details(type, c.id).catch(() => null)));
  const fits = shows.flatMap((show) => {
    const placed = show && byName(show.episodes, name);
    return show && placed ? [{ show, wanted: { imdbId: show.id, ...placed } }] : [];
  });
  // Several shows share a name: "[Group] One Piece - 05" is the anime, not the live-action series.
  const isAnimated = ({ show }: (typeof fits)[number]) => show.genres.some((g) => /anim/i.test(g));
  return ((name.isAnime && fits.find(isAnimated)) || fits[0])?.wanted ?? null;
}

type Numbers = Omit<Wanted, "imdbId">;

const movie = (imdbId: string): Wanted => ({ imdbId, episode: null, other: null, countedNames: null });

const regular = (episodes: Episode[]) => episodes.filter((e) => e.season > 0);

/** The episode's own season and number, and how a site that counts straight through would number it. */
function bySeason(all: Episode[], number: EpisodeNumber, name: ReleaseName): Numbers {
  const { season, episode } = number;
  const episodes = regular(all);
  const before = episodes.filter((e) => e.season < season).length;
  if (season <= 1 || before === 0) return { episode: number, other: null, countedNames: null };
  // The file's own name may say the full count ("One Piece - 1071"), which is surer than counting.
  if (name.season === null && name.episode !== null && name.episode > before) {
    return { episode: number, other: { season: 1, episode: name.episode }, countedNames: null };
  }
  return { episode: number, other: { season: 1, episode: before + episode }, countedNames: episodes.map((e) => e.name) };
}

/** The episode a file name's numbers mean in this show; null when the show has no such episode. */
function byName(all: Episode[], name: ReleaseName): Numbers | null {
  if (name.episode === null) return null;
  const episodes = regular(all);
  const { season, episode } = name;
  if (season !== null && all.some((e) => e.season === season && e.episode === episode)) return bySeason(all, { season, episode }, name);
  if (season !== null && season !== 1) return null;
  if (episode === 0 || episode > episodes.length + NEW_EPISODES) return null;
  const counted = episodes[episode - 1];
  const isSame = !counted || (counted.season === 1 && counted.episode === episode);
  return {
    episode: { season: 1, episode },
    other: isSame ? null : { season: counted.season, episode: counted.episode },
    countedNames: null,
  };
}

/**
 * The shift most files agree on. filed holds what the site has under each full-count number;
 * episodeNames are this app's, in the same order from 1.
 */
export function countingShift(filed: { number: number; names: string[] }[], episodeNames: (string | null)[]): number {
  const words = episodeNames.map((name) => plain(name ?? "").split(" ").filter((w) => w.length > 3));
  const votes = new Map<number, number>();
  for (const { number, names } of filed) {
    // Copies of one release in many languages have one say.
    for (const name of new Set(names.map(plain))) {
      const said = new Set(name.split(" "));
      for (let shift = -MAX_SHIFT; shift <= MAX_SHIFT; shift++) {
        const named = words[number - shift - 1];
        if (!named || named.length < 2) continue;
        if (named.filter((w) => said.has(w)).length >= named.length * 0.6) votes.set(shift, (votes.get(shift) ?? 0) + 1);
      }
    }
  }
  let best = 0;
  for (const [shift, count] of votes) if (count >= 2 && count > (votes.get(best) ?? 0)) best = shift;
  return best;
}

interface StremioFile {
  url?: unknown;
  lang?: unknown;
  /** How it was found: "h" by the file's fingerprint, "i" by the id. */
  m?: unknown;
  movieReleaseName?: unknown;
  subtitleFileName?: unknown;
}

interface StremioAnswer {
  results: SubtitleResult[];
  /** Where each result's file is, by its id. */
  links: Map<string, string>;
  /** What the files in every language are called. */
  names: string[];
}

function readStremio(answer: unknown): StremioAnswer {
  const files = (answer as { subtitles?: StremioFile[] } | null)?.subtitles;
  const results: SubtitleResult[] = [];
  const links = new Map<string, string>();
  const names: string[] = [];
  for (const f of Array.isArray(files) ? files : []) {
    names.push(`${String(f?.movieReleaseName)} ${String(f?.subtitleFileName)}`);
    const language = typeof f?.lang === "string" ? STREMIO_LANGUAGES[f.lang] : undefined;
    if (!language || typeof f.url !== "string") continue;
    const fileName = typeof f.subtitleFileName === "string" ? f.subtitleFileName : "";
    // The player reads SRT and WebVTT only.
    if (/\.(ass|ssa|sub|txt|smi|idx|sup)$/i.test(fileName)) continue;
    const id = `s${shortHash(f.url)}`;
    if (links.has(id)) continue;
    links.set(id, f.url);
    const release = typeof f.movieReleaseName === "string" ? f.movieReleaseName.replace(/\s+/g, " ").trim() : "";
    results.push({
      id,
      language,
      release: (release || fileName.replace(/\.(srt|vtt)$/i, "") || "Untitled release").slice(0, MAX_RELEASE_LENGTH),
      downloads: null,
      hearingImpaired: /\b(sdh|hi)\b/i.test(fileName.replace(/[._]/g, " ")),
      matchesFile: f.m === "h",
      filedAs: null,
      isLimited: false,
    });
  }
  return { results, links, names };
}

/** Both sources have many of the same files: leave out copies that would use up a daily download. */
function mergeResults(answers: SubtitleResult[][]): SubtitleResult[] {
  const all = answers.flat();
  const key = (r: SubtitleResult) => `${r.language}|${plain(r.release)}`;
  const free = new Set(all.filter((r) => !r.isLimited).map(key));
  return all.filter((r) => !r.isLimited || r.matchesFile || !free.has(key(r)));
}

/** Best first: made for this very file, then the right episode, then the closest release. */
export function rankResults(results: SubtitleResult[], fileName: string, wanted: Wanted | null): SubtitleResult[] {
  const playing = wanted?.episode ? [wanted.episode, ...(wanted.other ? [wanted.other] : [])] : [];
  // A count worked out here may be a few off, so it's no proof against a file.
  const tolerance = wanted?.countedNames ? MAX_SHIFT : 0;
  const ranked = results
    .map((r) => {
      const result = { ...r, filedAs: r.filedAs ?? (r.matchesFile ? null : namedAs(r.release, playing, tolerance)) };
      return { result, fit: releaseFit(fileName, r.release) };
    })
    .sort(
      (a, b) =>
        Number(b.result.matchesFile) - Number(a.result.matchesFile) ||
        Number(a.result.filedAs !== null) - Number(b.result.filedAs !== null) ||
        b.fit - a.fit ||
        (b.result.downloads ?? 0) - (a.result.downloads ?? 0),
    )
    .map((r) => r.result);
  return LANGUAGES.flatMap((language) => ranked.filter((r) => r.language === language).slice(0, RESULTS_PER_LANGUAGE));
}

/**
 * The episode a release's name says it's for, when that's none of these (some are filed under the
 * wrong one). tolerance is for the full count, which is given as season 1 after the season's own number.
 */
function namedAs(release: string, playing: EpisodeNumber[], tolerance = 0): string | null {
  if (playing.length === 0) return null;
  const { season, episode } = /^\d{1,4}$/.test(release) ? { season: null, episode: Number(release) } : parseReleaseName(release);
  if (episode === null) return null;
  // A number over 99 is a full count, whatever season stands next to it ("S14E1071").
  const isIt = playing.some(
    (n, i) => Math.abs(n.episode - episode) <= (i > 0 ? tolerance : 0) && (season === null || season === n.season || episode > 99),
  );
  return isIt ? null : season === null ? `episode ${episode}` : episodeLabel(season, episode);
}

/** For comparing names: letters and digits only, without accents. */
function plain(text: string): string {
  return text
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

const shortHash = (text: string) => createHash("sha256").update(text).digest("hex").slice(0, 12);

function reason(error: unknown): string {
  if (error instanceof HttpError) return error.message;
  if (error instanceof Error && error.name === "TimeoutError") return "it took too long to answer";
  return "couldn't reach it, check your internet";
}

function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T> {
  return Promise.race([promise, new Promise<T>((_, reject) => setTimeout(() => reject(new Error("timed out")), ms))]);
}
