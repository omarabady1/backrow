import { spawn, type ChildProcess } from "node:child_process";
import { mkdir, readFile, rename } from "node:fs/promises";
import { join } from "node:path";
import {
  type ReleaseName,
  type SubtitleLanguage,
  type SubtitleResult,
  type SubtitleStream,
  type SubtitleText,
} from "@backrow/shared";
import { HttpError } from "./errors.js";
import type { Wanted } from "./subtitle-search.js";

/**
 * Reads the text subtitle tracks inside a torrent file. Subtitles are spread through the whole
 * file, so FFmpeg reads it from start to end once, writing every text track to its own SRT file
 * next to the download (they stay with the movie if it's kept). The file downloads as it's read,
 * so the tracks grow while the movie plays; a track is complete once FFmpeg reaches the end.
 */
/** A file that's already on this PC reads in a moment, so the first answer waits this long for the whole track. */
const QUICK_READ_MS = 2_500;

export class EmbeddedSubtitles {
  /** One FFmpeg per file, by "infoHash/index", and when it has finished (its tracks renamed). */
  private readonly jobs = new Map<string, { job: ChildProcess; finished: Promise<void> }>();

  constructor(
    private readonly ffmpeg: string,
    /** Where a torrent's files are saved. */
    private readonly downloadDir: (infoHash: string) => string,
    /** Whether the whole file is on this PC, so a finished read really reached the end. */
    private readonly isDownloaded: (infoHash: string, index: number) => Promise<boolean>,
  ) {}

  async read(infoHash: string, index: number, stream: number, inputUrl: string, tracks: SubtitleStream[]): Promise<SubtitleText> {
    const track = tracks.find((t) => t.index === stream);
    if (!track) throw new HttpError(404, "No such subtitle track in this file");
    if (!track.isText) throw new HttpError(422, "This track is made of pictures, so BackRow can't show it");
    const dir = join(this.downloadDir(infoHash), "Subtitles");
    const done = join(dir, `${index}.${stream}.srt`);
    const complete = () => readFile(done, "utf8").catch(() => null);
    const text = await complete();
    if (text !== null) return { text, complete: true };

    const key = `${infoHash}/${index}`;
    const running = this.jobs.get(key) ?? (await this.extract(key, dir, infoHash, index, inputUrl, tracks.filter((t) => t.isText)));
    await Promise.race([running.finished, new Promise((resolve) => setTimeout(resolve, QUICK_READ_MS))]);
    const whole = await complete();
    if (whole !== null) return { text: whole, complete: true };
    return { text: await readFile(`${done}.part`, "utf8").catch(() => ""), complete: false };
  }

  /** The party let this torrent go: stop reading its files. */
  forget(infoHash: string): void {
    for (const [key, { job }] of this.jobs) if (key.startsWith(`${infoHash}/`)) job.kill();
  }

  /** Stops reading every file: the person left the party, or the app is quitting. */
  stopAll(): void {
    for (const { job } of this.jobs.values()) job.kill();
  }

  private async extract(key: string, dir: string, infoHash: string, index: number, inputUrl: string, tracks: SubtitleStream[]) {
    await mkdir(dir, { recursive: true });
    const args = ["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i", inputUrl];
    for (const t of tracks) {
      // Write each cue as it's read, so the track grows while the file downloads.
      args.push("-map", `0:${t.index}`, "-c:s", "srt", "-flush_packets", "1", "-f", "srt", join(dir, `${index}.${t.index}.srt.part`));
    }
    const job = spawn(this.ffmpeg, args, { stdio: "ignore", windowsHide: true });
    const finish = async (ok: boolean) => {
      // A stream cut short (the party let the torrent go) also ends FFmpeg cleanly, so check the
      // file was all there before calling the tracks complete.
      if (!ok || !(await this.isDownloaded(infoHash, index).catch(() => false))) return;
      for (const t of tracks) {
        const file = join(dir, `${index}.${t.index}.srt`);
        await rename(`${file}.part`, file).catch(() => undefined);
      }
    };
    const finished = new Promise<void>((resolve) => {
      const end = (ok: boolean) => void finish(ok).finally(() => {
        this.jobs.delete(key);
        resolve();
      });
      job.once("error", () => end(false));
      job.once("exit", (code) => end(code === 0));
    });
    const running = { job, finished };
    this.jobs.set(key, running);
    return running;
  }
}

const API = "https://api.opensubtitles.com/api/v1";
const LANGUAGES: SubtitleLanguage[] = ["ar", "en"];
const SEARCH_TIMEOUT_MS = 20_000;

/** Reads part of a torrent file. */
export type ReadBytes = (infoHash: string, index: number, start: number, length: number) => Promise<{ bytes: Buffer; fileLength: number }>;

/**
 * OpenSubtitles' own API, which needs a key. Searching is free; each download counts against the
 * person's daily allowance (5 a day per address without an account).
 */
export class OpenSubtitles {
  constructor(
    /** Null when this copy of the app was built without a key. */
    private readonly apiKey: string | null,
    private readonly userAgent: string,
  ) {}

  /** Files for the movie or episode, by its id when that's known and else by name, and files made for this very video. */
  async search(name: ReleaseName, wanted: Wanted | null, fingerprint: Fingerprint | null): Promise<SubtitleResult[]> {
    if (!this.apiKey) return [];
    const query = searchQuery(name, wanted);
    const [byHash, byTitle] = await Promise.all([
      fingerprint ? this.get(`/subtitles?languages=${LANGUAGES.join(",")}&moviehash=${fingerprint.hash}`) : null,
      query ? this.get(`/subtitles?${query}`) : null,
    ]);
    const results = new Map<string, SubtitleResult>();
    for (const item of [...readResults(byHash, true), ...readResults(byTitle, false)]) {
      if (!results.has(item.id)) results.set(item.id, item);
    }
    return [...results.values()];
  }

  async download(id: string): Promise<string> {
    const res = await this.request("/download", { method: "POST", body: JSON.stringify({ file_id: Number(id) }) });
    const body = (await res.json().catch(() => ({}))) as { link?: string; message?: string; reset_time?: string };
    if (!res.ok || !body.link) {
      if (res.status === 406 || res.status === 429) {
        throw new HttpError(429, `You've used today's subtitle downloads${body.reset_time ? `. More in ${body.reset_time}` : ""}.`);
      }
      throw new HttpError(502, body.message ?? `OpenSubtitles said ${res.status}`);
    }
    const file = await fetch(body.link, { signal: AbortSignal.timeout(SEARCH_TIMEOUT_MS) });
    if (!file.ok) throw new HttpError(502, "Couldn't download that subtitle file");
    return decodeText(new Uint8Array(await file.arrayBuffer()));
  }

  private async get(path: string): Promise<unknown> {
    const res = await this.request(path, { method: "GET" });
    if (!res.ok) {
      if (res.status === 401 || res.status === 403) throw new HttpError(502, "OpenSubtitles didn't accept this copy's key");
      throw new HttpError(502, `Subtitle search failed (${res.status})`);
    }
    return res.json();
  }

  private request(path: string, init: { method: string; body?: string }): Promise<Response> {
    if (!this.apiKey) throw new HttpError(501, "Subtitle search isn't set up in this copy of BackRow");
    return fetch(`${API}${path}`, {
      ...init,
      headers: {
        "Api-Key": this.apiKey,
        "User-Agent": this.userAgent,
        Accept: "application/json",
        ...(init.body && { "Content-Type": "application/json" }),
      },
      signal: AbortSignal.timeout(SEARCH_TIMEOUT_MS),
    }).catch((error: unknown) => {
      throw new HttpError(502, `Couldn't reach OpenSubtitles: ${error instanceof Error ? error.message : String(error)}`);
    });
  }
}

interface ApiSubtitle {
  attributes?: {
    language?: string;
    release?: string;
    download_count?: number;
    hearing_impaired?: boolean;
    moviehash_match?: boolean;
    files?: { file_id?: number }[];
  };
}

function readResults(response: unknown, fromHash: boolean): SubtitleResult[] {
  const data = (response as { data?: ApiSubtitle[] } | null)?.data;
  if (!Array.isArray(data)) return [];
  const out: SubtitleResult[] = [];
  for (const item of data) {
    const a = item.attributes;
    const fileId = a?.files?.[0]?.file_id;
    const language = a?.language as SubtitleLanguage | undefined;
    if (!a || typeof fileId !== "number" || !language || !LANGUAGES.includes(language)) continue;
    out.push({
      id: String(fileId),
      language,
      release: a.release?.trim() || "Untitled release",
      downloads: a.download_count ?? 0,
      hearingImpaired: Boolean(a.hearing_impaired),
      matchesFile: fromHash || Boolean(a.moviehash_match),
      filedAs: null,
      isLimited: true,
    });
  }
  return out;
}

/** The question about one movie or episode, with its parts in alphabetical order, as the API asks; null when there's nothing to go by. */
export function searchQuery(name: ReleaseName, wanted: Wanted | null): string | null {
  const languages = LANGUAGES.join(",");
  if (wanted) {
    // The API wants ids as plain numbers: tt0903747 is 903747.
    const id = String(Number(wanted.imdbId.slice(2)));
    const { episode } = wanted;
    return episode
      ? `episode_number=${episode.episode}&languages=${languages}&parent_imdb_id=${id}&season_number=${episode.season}`
      : `imdb_id=${id}&languages=${languages}`;
  }
  if (!name.title) return null;
  // It wants + for spaces, and lower case.
  const query = encodeURIComponent(name.title.toLowerCase()).replace(/%20/g, "+");
  if (name.episode === null) return `languages=${languages}&query=${query}${name.year ? `&year=${name.year}` : ""}`;
  return `episode_number=${name.episode}&languages=${languages}&query=${query}${name.season === null ? "" : `&season_number=${name.season}`}`;
}

/** Tells one video file from every other. */
export interface Fingerprint {
  /** 16 hex digits. */
  hash: string;
  /** In bytes. */
  size: number;
}

/**
 * OpenSubtitles' fingerprint of a video file: its size plus the sums of the 64-bit words of its
 * first and last 64 KB, as 16 hex digits.
 */
export async function movieHash(readBytes: ReadBytes, infoHash: string, index: number): Promise<Fingerprint> {
  const CHUNK = 64 * 1024;
  const head = await readBytes(infoHash, index, 0, CHUNK);
  const size = head.fileLength;
  if (size < CHUNK * 2) throw new Error("Too small to fingerprint");
  const tail = await readBytes(infoHash, index, size - CHUNK, CHUNK);
  return { hash: hashChunks(BigInt(size), head.bytes, tail.bytes), size };
}

export function hashChunks(size: bigint, head: Buffer, tail: Buffer): string {
  const MASK = (1n << 64n) - 1n;
  let hash = size;
  for (const chunk of [head, tail]) {
    for (let i = 0; i + 8 <= chunk.length; i += 8) hash = (hash + chunk.readBigUInt64LE(i)) & MASK;
  }
  return hash.toString(16).padStart(16, "0");
}

/** Subtitle files are usually UTF-8; older Arabic ones are often Windows-1256. */
export function decodeText(bytes: Uint8Array): string {
  try {
    return new TextDecoder("utf-8", { fatal: true }).decode(bytes).replace(/^\uFEFF/, "");
  } catch {
    // Windows-1256 matches ASCII, so English text without accents reads right too.
    return new TextDecoder("windows-1256").decode(bytes);
  }
}
