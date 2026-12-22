import { spawn, type ChildProcess } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readFile, rename, writeFile } from "node:fs/promises";
import { basename, join } from "node:path";
import {
  MAX_RELEASE_LENGTH,
  guessLanguage,
  parseSubtitles,
  titleFromFileName,
  type AddedSubtitle,
  type SubtitleLanguage,
  type SubtitleResult,
  type SubtitleStream,
  type SubtitleText,
} from "@backrow/shared";
import { HttpError } from "./errors.js";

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
const RESULTS_PER_LANGUAGE = 25;
const SEARCH_TIMEOUT_MS = 20_000;
/** Reading a torrent file's last 64 KB can wait on peers; search without the fingerprint after this. */
const FINGERPRINT_TIMEOUT_MS = 15_000;

/** Reads part of a torrent file. */
export type ReadBytes = (infoHash: string, index: number, start: number, length: number) => Promise<{ bytes: Buffer; fileLength: number }>;

/** A subtitle file is well under this; anything bigger is something else. */
const MAX_ADDED_FILE_BYTES = 2 * 1024 * 1024;

/**
 * Searches OpenSubtitles for Arabic and English subtitles and downloads the one a person picks.
 * Searching is free; each download counts against the person's daily allowance (5 a day per
 * address without an account). Downloads are kept on this PC, so picking one again costs nothing.
 * Files a person adds from their PC are kept the same way.
 */
export class OpenSubtitles {
  constructor(
    /** Null when this copy of the app was built without a key. */
    private readonly apiKey: string | null,
    private readonly userAgent: string,
    private readonly cacheDir: string,
    private readonly readBytes: ReadBytes,
  ) {}

  async search(fileName: string, file: { infoHash: string; fileIndex: number } | null): Promise<SubtitleResult[]> {
    const { title, year } = titleFromFileName(fileName);
    const hash = file ? await withTimeout(movieHash(this.readBytes, file.infoHash, file.fileIndex), FINGERPRINT_TIMEOUT_MS).catch(() => null) : null;
    const languages = LANGUAGES.join(",");
    // By fingerprint (exact matches) and by title, in parallel; parameters in alphabetical order, as the API asks.
    const [byHash, byTitle] = await Promise.all([
      hash ? this.get(`/subtitles?languages=${languages}&moviehash=${hash}`) : Promise.resolve(null),
      title ? this.get(`/subtitles?languages=${languages}&query=${encodeQuery(title)}${year ? `&year=${year}` : ""}`) : Promise.resolve(null),
    ]);
    const results = new Map<string, SubtitleResult>();
    for (const [response, fromHash] of [
      [byHash, true],
      [byTitle, false],
    ] as const) {
      for (const item of readResults(response, fromHash)) {
        const known = results.get(item.id);
        if (!known) results.set(item.id, item);
        else known.matchesFile ||= item.matchesFile;
      }
    }
    const sorted = [...results.values()].sort(
      (a, b) => Number(b.matchesFile) - Number(a.matchesFile) || b.downloads - a.downloads,
    );
    return LANGUAGES.flatMap((lang) => sorted.filter((r) => r.language === lang).slice(0, RESULTS_PER_LANGUAGE));
  }

  async download(id: string): Promise<string> {
    if (!/^(\d{1,12}|u[0-9a-f]{12})$/.test(id)) throw new HttpError(400, "Bad subtitle id");
    const cached = join(this.cacheDir, `${id}.srt`);
    const kept = await readFile(cached, "utf8").catch(() => null);
    if (kept !== null) return kept;
    if (id.startsWith("u")) throw new HttpError(404, "That subtitle file isn't on this PC anymore. Add it again.");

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
    const text = decodeText(new Uint8Array(await file.arrayBuffer()));
    await mkdir(this.cacheDir, { recursive: true });
    await writeFile(cached, text);
    return text;
  }

  async add(bytes: Uint8Array, fileName: string): Promise<AddedSubtitle> {
    if (bytes.length > MAX_ADDED_FILE_BYTES) throw new HttpError(413, "That file is too big to be subtitles");
    const text = decodeText(bytes);
    const cues = parseSubtitles(text);
    if (cues.length === 0) throw new HttpError(400, "BackRow can't read subtitles in that file. Use an .srt or .vtt file.");
    const id = `u${createHash("sha256").update(text).digest("hex").slice(0, 12)}`;
    await mkdir(this.cacheDir, { recursive: true });
    await writeFile(join(this.cacheDir, `${id}.srt`), text);
    const release = basename(fileName).replace(/\.(srt|vtt)$/i, "").trim().slice(0, MAX_RELEASE_LENGTH);
    return { id, language: guessLanguage(cues), release: release || "Subtitle file" };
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
    });
  }
  return out;
}

/** The API wants + for spaces, lower case. */
function encodeQuery(text: string): string {
  return encodeURIComponent(text.toLowerCase()).replace(/%20/g, "+");
}

/**
 * OpenSubtitles' fingerprint of a video file: its size plus the sums of the 64-bit words of its
 * first and last 64 KB, as 16 hex digits.
 */
export async function movieHash(readBytes: ReadBytes, infoHash: string, index: number): Promise<string> {
  const CHUNK = 64 * 1024;
  const head = await readBytes(infoHash, index, 0, CHUNK);
  const size = head.fileLength;
  if (size < CHUNK * 2) throw new Error("Too small to fingerprint");
  const tail = await readBytes(infoHash, index, size - CHUNK, CHUNK);
  return hashChunks(BigInt(size), head.bytes, tail.bytes);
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

function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T> {
  return Promise.race([promise, new Promise<T>((_, reject) => setTimeout(() => reject(new Error("timed out")), ms))]);
}
