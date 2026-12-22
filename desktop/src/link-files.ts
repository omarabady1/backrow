import { createHash } from "node:crypto";
import { extname } from "node:path";
import parseRange from "range-parser";
import type { LocalFileInfo } from "@backrow/shared";
import { isPlaylist } from "./addon-parse.js";
import { HttpError } from "./errors.js";
import { isPrivateHost, safeRequest, type Fetch } from "./safe-fetch.js";

/** How long a server may take to start answering, or to send the next bytes while they're needed. */
const QUIET_MS = 30_000;
/** Tries in a row that bring no bytes before giving up. */
const MAX_TRIES = 5;

interface Entry {
  url: string;
  size: number;
  type: string;
  allowPrivate: boolean;
}

const EXTENSIONS: Record<string, string> = {
  "video/mp4": ".mp4",
  "video/webm": ".webm",
  "video/x-matroska": ".mkv",
  "video/quicktime": ".mov",
  "video/x-msvideo": ".avi",
};

/**
 * Direct video links, read through the app so the player, the converter and subtitle search can
 * use them like any other movie file: MKV and DTS play too, and a dropped connection picks up
 * where it was. A link gets an id like a torrent's, with file number 0. A room's host chooses the
 * link, so it may not point into this PC's own network, unless that's where the person's own
 * addon runs.
 */
export class LinkFiles {
  private readonly entries = new Map<string, Entry>();

  constructor(
    private readonly isOwnServer: (hostname: string) => boolean,
    private readonly fetchFn: Fetch = fetch,
    private readonly retryMs = 500,
  ) {}

  /** Asks the link for its first byte, to learn the file's size and kind. */
  async open(url: string): Promise<LocalFileInfo> {
    if (!URL.canParse(url)) throw new HttpError(400, "That isn't a web address");
    if (isPlaylist(url)) throw new HttpError(415, "BackRow can't play this kind of stream (HLS or DASH)");
    const { hostname } = new URL(url);
    const allowPrivate = this.isOwnServer(hostname);
    if (isPrivateHost(hostname) && !allowPrivate) {
      throw new HttpError(403, "This video is on the host's own PC or home network, so it can't play here");
    }
    const { response, stop } = await this.request({ url, allowPrivate }, "bytes=0-0");
    stop();
    if (!response.ok) throw new HttpError(502, `The link didn't work (error ${response.status}). It may have expired.`);
    const type = (response.headers.get("content-type") ?? "").split(";")[0]!.trim().toLowerCase();
    if (type.includes("mpegurl") || type.includes("dash+xml")) {
      throw new HttpError(415, "BackRow can't play this kind of stream (HLS or DASH)");
    }
    if (type.startsWith("text/")) throw new HttpError(415, "That link is a web page, not a video");
    const size = totalSize(response);
    if (response.status !== 206 || size === null) throw new HttpError(502, "That server doesn't allow skipping around in the video");

    const id = createHash("sha1").update(`backrow-link\0${url}`).digest("hex");
    this.entries.set(id, { url, size, type, allowPrivate });
    return { id, name: fileName(url, response.headers.get("content-disposition"), type), size };
  }

  has(id: string): boolean {
    return this.entries.has(id);
  }

  /** The file with HTTP range support, for the video player and FFmpeg. */
  async stream(id: string, range: string | null, method = "GET"): Promise<Response> {
    const entry = this.entry(id);
    const { size } = entry;
    let start = 0;
    let end = size - 1;
    if (range) {
      const ranges = parseRange(size, range);
      if (ranges === -1) return new Response(null, { status: 416, headers: { "content-range": `bytes */${size}` } });
      if (ranges !== -2 && ranges[0]) ({ start, end } = ranges[0]);
    }
    const headers = {
      "content-type": entry.type || "application/octet-stream",
      "accept-ranges": "bytes",
      "content-length": String(end - start + 1),
      ...(range && { "content-range": `bytes ${start}-${end}/${size}` }),
    };
    const status = range ? 206 : 200;
    if (method === "HEAD" || size === 0) return new Response(null, { status, headers });
    return new Response(this.body(entry, start, end), { status, headers });
  }

  /** length bytes from start (fewer at the end), and the file's length. */
  async readBytes(id: string, start: number, length: number): Promise<{ bytes: Buffer; fileLength: number }> {
    const entry = this.entry(id);
    const end = Math.min(entry.size, start + length) - 1;
    if (end < start) return { bytes: Buffer.alloc(0), fileLength: entry.size };
    const bytes = await new Response(this.body(entry, start, end)).arrayBuffer();
    return { bytes: Buffer.from(bytes), fileLength: entry.size };
  }

  /** The bytes from start to end, asking again from where it got to when the connection drops or goes quiet. */
  private body(entry: Entry, start: number, end: number): ReadableStream<Uint8Array> {
    let offset = start;
    let tries = 0;
    let cancelled = false;
    let open: { reader: ReadableStreamDefaultReader<Uint8Array>; stop: () => void } | null = null;
    const close = () => {
      open?.stop();
      open = null;
    };
    return new ReadableStream<Uint8Array>({
      pull: async (controller) => {
        while (!cancelled) {
          try {
            open ??= await this.read(entry, offset, end);
            if (cancelled) return close();
            const { done, value } = await inTime(open.reader.read(), open.stop);
            if (done) throw new Error("The connection ended early");
            const chunk = value.subarray(0, end - offset + 1);
            offset += chunk.byteLength;
            tries = 0;
            controller.enqueue(new Uint8Array(chunk));
            if (offset > end) {
              close();
              controller.close();
            }
            return;
          } catch (error) {
            close();
            if (cancelled) return;
            if (error instanceof HttpError || ++tries >= MAX_TRIES) return controller.error(error);
            await new Promise((resolve) => setTimeout(resolve, this.retryMs * tries));
          }
        }
      },
      cancel: () => {
        cancelled = true;
        close();
      },
    });
  }

  private async read(entry: Entry, start: number, end: number) {
    const { response, stop } = await this.request(entry, `bytes=${start}-${end}`);
    // A busy server may recover; a link that's gone or has become another file won't.
    if (response.status >= 500 || response.status === 429) {
      stop();
      throw new Error(`The link answered with an error (${response.status})`);
    }
    if (response.status !== 206 || !response.body || totalSize(response) !== entry.size) {
      stop();
      throw new HttpError(502, "The video link stopped working");
    }
    return { reader: response.body.getReader(), stop };
  }

  /** stop ends the request, also while its body is being read. */
  private async request(entry: Pick<Entry, "url" | "allowPrivate">, range: string): Promise<{ response: Response; stop: () => void }> {
    const abort = new AbortController();
    const stop = () => abort.abort();
    // Unpacked bytes wouldn't line up with the range asked for.
    const headers = { range, "accept-encoding": "identity" };
    try {
      const response = await inTime(safeRequest(entry.url, { signal: abort.signal, headers }, entry.allowPrivate, this.fetchFn), stop);
      return { response, stop };
    } catch (error) {
      if (error instanceof HttpError) throw error;
      throw new Error("Couldn't reach the video link", { cause: error });
    }
  }

  private entry(id: string): Entry {
    const entry = this.entries.get(id);
    if (!entry) throw new HttpError(404, "BackRow doesn't know that link");
    return entry;
  }
}

async function inTime<T>(work: Promise<T>, stop: () => void): Promise<T> {
  let timer: NodeJS.Timeout | undefined;
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      stop();
      reject(new Error("The server went quiet"));
    }, QUIET_MS);
  });
  try {
    return await Promise.race([work, late]);
  } finally {
    clearTimeout(timer);
  }
}

/** The whole file's size, from "bytes 0-0/12345". */
function totalSize(response: Response): number | null {
  const m = /\/(\d+)$/.exec(response.headers.get("content-range") ?? "");
  return m ? Number(m[1]) : null;
}

/** The file's name, with an extension that says what kind of file it is where the server does. */
function fileName(url: string, disposition: string | null, type: string): string {
  const sent = /filename="?([^";]+)"?/i.exec(disposition ?? "")?.[1];
  let name = sent ?? new URL(url).pathname.split("/").pop() ?? "";
  try {
    name = decodeURIComponent(name);
  } catch {
    // Keep it as it was sent.
  }
  name = name.slice(-300) || "video";
  const known = Object.values(EXTENSIONS).includes(extname(name).toLowerCase()) || /\.m4v$/i.test(name);
  return known ? name : `${name}${EXTENSIONS[type] ?? ""}`;
}
