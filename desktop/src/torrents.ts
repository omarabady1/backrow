import { mkdir, readFile, writeFile } from "node:fs/promises";
import { extname, join, relative, isAbsolute } from "node:path";
import parseRange from "range-parser";
import WebTorrent, { type Torrent, type TorrentFile } from "webtorrent";
import parseTorrent, { toMagnetURI, type ParsedTorrent } from "parse-torrent";
import type { FileStatus, TorrentInfo } from "@backrow/shared";
import { MovieFolderStore } from "./movie-folder-store.js";
import type { Downloaded, DownloadStore } from "./store.js";
import { HttpError } from "./errors.js";
import { OwnCopyStore } from "./own-copy-store.js";

/** How long to wait for a torrent's file list from peers before giving up. */
const METADATA_TIMEOUT_MS = 90_000;
/** How long after one try to find a torrent's people the next one starts. */
const ASK_AGAIN_MS = 5_000;
/** A torrent nobody has asked about for this long is treated as finished with. */
export const IDLE_RELEASE_MS = 2 * 60_000;

/** What add() says when release() stopped it. */
const STOPPED = "Stopped looking for people sharing it";

const VIDEO_TYPES: Record<string, string> = {
  ".mp4": "video/mp4",
  ".m4v": "video/mp4",
  ".webm": "video/webm",
  ".mkv": "video/x-matroska",
  ".mov": "video/quicktime",
  ".vtt": "text/vtt",
};

/**
 * Downloads torrents with WebTorrent and streams their files with seeking.
 * A stream fetches the pieces it needs first, so playback and seeks start quickly,
 * and the rest of the chosen file keeps downloading behind it.
 */
export class TorrentEngine {
  private readonly client: WebTorrent;
  private readonly lastUsed = new Map<string, number>();
  /** Torrents shared from a person's own copy of the movie (see shareOwnCopy), with the copy's path. */
  private readonly ownCopies = new Map<string, string>();
  /** Stopping a torrent and switching it to someone's own copy run one at a time per torrent. */
  private readonly queues = new Map<string, Promise<unknown>>();
  /** Torrents whose file list is on its way, each with a way to stop waiting for it. */
  private readonly searches = new Map<string, () => void>();
  /** The files played since each torrent was added, by number. */
  private readonly opened = new Map<string, Set<number>>();
  private paused = false;

  constructor(
    private readonly store: DownloadStore,
    /** Called when a party's download waits for a keep-or-delete answer. */
    private readonly onEnded: (name: string) => void,
    private readonly log: (message: string) => void = () => undefined,
  ) {
    // uTP needs a native module, so peers are TCP only.
    this.client = new WebTorrent({ uploadLimit: this.uploadBytesPerSec(), utp: false });
    this.applySettings();
  }

  applySettings(): void {
    this.client.throttleUpload(this.uploadBytesPerSec());
    const kbps = this.store.settings.downloadLimitKBps;
    this.client.throttleDownload(this.paused ? 0 : kbps > 0 ? kbps * 1024 : -1);
  }

  /** Pauses or resumes every download, until another movie is opened. */
  setPaused(paused: boolean): boolean {
    this.paused = paused;
    for (const torrent of this.client.torrents) if (torrent.ready) this.applyPause(torrent);
    this.applySettings();
    return paused;
  }

  /**
   * The download throttle (at zero while paused) holds back what peers send. Web seeds are
   * plain HTTP downloads it doesn't cover, so they're dropped while paused and added back after.
   */
  private applyPause(torrent: Torrent): void {
    if (this.paused) {
      torrent.pause();
      for (const url of torrent.urlList ?? []) torrent.removePeer(url);
    } else {
      torrent.resume();
      for (const url of torrent.urlList ?? []) torrent.addWebSeed(url);
      this.findPeers(torrent);
    }
  }

  /**
   * A pause loses the peers: their piece requests time out and drop them, and WebTorrent turns
   * away any new ones. Trackers and the DHT would only hand peers over again at their next
   * announce, many minutes away, so on resume they're asked at once.
   */
  private findPeers(torrent: Torrent): void {
    torrent.discovery?.tracker?.update();
    if (this.client.dht) this.client.dht.lookup(torrent.infoHash);
  }

  /** Adds a torrent (magnet link or .torrent bytes) and waits for its file list. */
  async add(source: string | Uint8Array): Promise<TorrentInfo> {
    let parsed: ParsedTorrent;
    try {
      parsed = await parseTorrent(source);
    } catch {
      throw new HttpError(400, "That isn't a valid magnet link or .torrent file");
    }
    // After any switch to or from someone's own copy of this torrent has finished.
    return this.serial(parsed.infoHash, () => this.addParsed(source, parsed));
  }

  private async addParsed(source: string | Uint8Array, parsed: ParsedTorrent): Promise<TorrentInfo> {
    // A magnet link needs peers to send the file list; once one has, it's kept here, so opening
    // the same movie again (or after a restart) starts at once, even with nobody answering yet.
    let stopped = false;
    this.searches.set(parsed.infoHash, () => (stopped = true));
    const known = typeof source === "string" ? await this.savedMetadata(parsed.infoHash) : null;
    let torrent = await this.client.get(parsed.infoHash);
    if (!torrent) {
      if (stopped) {
        this.searches.delete(parsed.infoHash);
        throw new HttpError(409, STOPPED);
      }
      // The pause was for an earlier movie. Kept on, it would keep this one from reaching anybody.
      if (this.paused) this.setPaused(false);
      torrent = this.client.add(known ?? source, {
        deselect: true,
        store: MovieFolderStore,
        storeOpts: { folderFor: (name: string) => this.store.folderFor(parsed.infoHash, name) },
        announce: parsed.announce ?? [],
      });
    }
    await this.found(torrent, parsed.infoHash);
    if (this.paused) this.applyPause(torrent);
    if (!known) await this.saveMetadata(torrent);
    await this.store.markActive(torrent.infoHash, torrent.name);
    this.touch(torrent.infoHash);
    return {
      infoHash: torrent.infoHash,
      name: torrent.name,
      // Keep the trackers and web seeds (servers that also host the files), so friends'
      // apps find the torrent as quickly as the host's did.
      magnet:
        typeof source === "string"
          ? source
          : toMagnetURI({
              infoHash: parsed.infoHash,
              name: torrent.name,
              announce: parsed.announce ?? [],
              urlList: parsed.urlList ?? [],
            }),
      files: torrent.files.map((f, index) => ({ index, name: f.path, length: f.length })),
    };
  }

  async status(infoHash: string, index: number): Promise<FileStatus> {
    const { torrent, file } = await this.file(infoHash, index);
    return {
      downloadBps: torrent.downloadSpeed,
      uploadBps: torrent.uploadSpeed,
      progress: file.progress,
      peers: torrent.numPeers,
      paused: this.paused,
    };
  }

  /**
   * One file with HTTP range support, for the video player and for FFmpeg. The body pulls
   * pieces as the reader asks for them, so a slow reader slows the download of what it reads,
   * not the rest of the torrent.
   */
  async stream(infoHash: string, index: number, range: string | null, method = "GET"): Promise<Response> {
    const { file } = await this.file(infoHash, index);
    const type = VIDEO_TYPES[extname(file.name).toLowerCase()] ?? "application/octet-stream";
    let start = 0;
    let end = file.length - 1;
    if (range) {
      const ranges = parseRange(file.length, range);
      if (ranges === -1) return new Response(null, { status: 416, headers: { "content-range": `bytes */${file.length}` } });
      if (ranges !== -2 && ranges[0]) ({ start, end } = ranges[0]);
    }
    const headers = {
      "content-type": type,
      "accept-ranges": "bytes",
      "content-length": String(end - start + 1),
      ...(range && { "content-range": `bytes ${start}-${end}/${file.length}` }),
    };
    const status = range ? 206 : 200;
    if (method === "HEAD" || file.length === 0) return new Response(null, { status, headers });

    let remaining = end - start + 1;
    const chunks = file[Symbol.asyncIterator]({ start, end });
    const body = new ReadableStream<Uint8Array>({
      pull: async (controller) => {
        try {
          const next = remaining > 0 ? await chunks.next() : { done: true as const, value: undefined };
          if (next.done) return controller.close();
          const chunk = next.value.length > remaining ? next.value.subarray(0, remaining) : next.value;
          remaining -= chunk.length;
          this.touch(infoHash);
          controller.enqueue(new Uint8Array(chunk));
          if (remaining <= 0) controller.close();
        } catch {
          // The torrent was removed mid-stream; end the response.
          controller.close();
        }
      },
      cancel: async () => {
        await chunks.return?.();
      },
    });
    return new Response(body, { status, headers });
  }

  /** length bytes of a file from start (fewer at its end), and the file's length. */
  async readBytes(infoHash: string, index: number, start: number, length: number): Promise<{ bytes: Buffer; fileLength: number }> {
    const { file } = await this.file(infoHash, index);
    const end = Math.min(file.length, start + length) - 1;
    const parts: Uint8Array[] = [];
    if (end >= start) for await (const chunk of file[Symbol.asyncIterator]({ start, end })) parts.push(chunk);
    return { bytes: Buffer.concat(parts).subarray(0, end - start + 1), fileLength: file.length };
  }

  /**
   * The person watches their own copy of the movie instead of downloading this torrent. The app
   * stops downloading it and deletes what it downloaded (unless it was kept), then checks the copy
   * against the torrent piece by piece. If it is exactly the torrent's file, the app shares it with
   * the torrent's other people, reading it where it is and never changing it. Returns whether it's
   * shared; a different release (or a torrent whose file list never arrived) isn't.
   */
  shareOwnCopy(
    infoHash: string,
    index: number,
    copy: { path: string; size: number },
    room: { magnet: string; fileSize: number },
  ): Promise<boolean> {
    return this.serial(infoHash, () => this.switchToOwnCopy(infoHash, index, copy, room));
  }

  private async switchToOwnCopy(
    infoHash: string,
    index: number,
    copy: { path: string; size: number },
    room: { magnet: string; fileSize: number },
  ): Promise<boolean> {
    if (this.ownCopies.get(infoHash) === copy.path && (await this.client.get(infoHash))) return true;
    const sameSize = copy.size === room.fileSize;
    let existing = await this.client.get(infoHash);
    let metadata = existing?.torrentFile ?? (await this.savedMetadata(infoHash));
    if (!metadata && sameSize) {
      // The pieces' fingerprints come with the file list, which only people sharing it can send.
      await parseTorrent(room.magnet)
        .then((parsed) => this.addParsed(room.magnet, parsed))
        .catch(() => undefined);
      existing = await this.client.get(infoHash);
      metadata = existing?.torrentFile ?? null;
    }
    if (existing) {
      this.lastUsed.delete(infoHash);
      this.ownCopies.delete(infoHash);
      this.opened.delete(infoHash);
      await this.client.remove(existing, { destroyStore: false });
    }
    // Never delete the copy itself, should someone pick a file from the app's own download.
    const dir = this.store.downloadDir(infoHash);
    const inside = dir && relative(dir, copy.path);
    if (!inside || inside.startsWith("..") || isAbsolute(inside)) await this.store.discard(infoHash);
    if (!metadata || !sameSize) return false;

    const parsed = await parseTorrent(metadata);
    const file = parsed.files?.[index];
    if (!file || file.length !== copy.size || !parsed.pieceLength) return false;
    const torrent = this.client.add(metadata, {
      deselect: true,
      store: OwnCopyStore,
      storeOpts: { copyPath: copy.path, fileIndex: index },
      announce: parsed.announce ?? [],
    });
    // The file list is known, so this waits only for WebTorrent to check the pieces on this PC.
    await new Promise<void>((resolve, reject) => {
      if (torrent.ready) return resolve();
      torrent.once("ready", () => resolve());
      torrent.once("error", (error: Error) => reject(new HttpError(502, error.message)));
    });
    // The pieces wholly inside this file; the ones it shares with neighbouring files can't be checked.
    const pieceLength = parsed.pieceLength;
    const first = Math.ceil(file.offset / pieceLength);
    const fileEnd = file.offset + file.length;
    const last = fileEnd === parsed.length ? parsed.pieces!.length - 1 : Math.floor(fileEnd / pieceLength) - 1;
    let same = last >= first;
    for (let i = first; same && i <= last; i++) same = torrent.bitfield.get(i);
    if (!same) {
      await this.client.remove(torrent, { destroyStore: false });
      return false;
    }
    this.ownCopies.set(infoHash, copy.path);
    this.touch(infoHash);
    return true;
  }

  /** Whether all of a file is on this PC. */
  async isDownloaded(infoHash: string, index: number): Promise<boolean> {
    const torrent = await this.client.get(infoHash);
    return Boolean(torrent?.ready && torrent.files[index]?.done);
  }

  /**
   * The party is over for this torrent: stop sharing it and ask what to do with the file. One that
   * is still looking for people stops looking at once.
   */
  release(infoHash: string): Promise<void> {
    this.searches.get(infoHash)?.();
    return this.serial(infoHash, () => this.stop(infoHash));
  }

  private async stop(infoHash: string): Promise<void> {
    const torrent = await this.client.get(infoHash);
    this.lastUsed.delete(infoHash);
    if (!torrent) return;
    if (this.ownCopies.delete(infoHash)) {
      // Shared from the person's own copy: nothing was downloaded, so there's nothing to ask about.
      await this.client.remove(torrent, { destroyStore: false });
      return;
    }
    const downloaded = this.downloaded(torrent, infoHash);
    await this.client.remove(infoHash, { destroyStore: false });
    const pending = await this.store.markEnded(infoHash, downloaded);
    if (pending) this.onEnded(pending.name);
  }

  /** How much of the files played from a torrent, now or in an earlier party, is on this PC. */
  private downloaded(torrent: Torrent, infoHash: string): Downloaded {
    const before = this.store.downloads.find((d) => d.infoHash === infoHash)?.openedFiles ?? [];
    const openedFiles = [...new Set([...before, ...(this.opened.get(infoHash) ?? [])])];
    this.opened.delete(infoHash);
    const files = openedFiles.flatMap((index) => torrent.files[index] ?? []);
    const total = files.reduce((sum, f) => sum + f.length, 0);
    // WebTorrent counts a finished file that ends exactly on a piece as slightly short.
    const here = files.reduce((sum, f) => sum + (f.done ? f.length : f.downloaded), 0);
    return { bytes: torrent.downloaded, openedFiles, progress: total > 0 ? here / total : null };
  }

  /** The person left the party: every torrent stops, both ways, and so does every search for one. */
  async releaseAll(): Promise<void> {
    const all = new Set([...this.lastUsed.keys(), ...this.searches.keys(), ...this.queues.keys()]);
    await Promise.all([...all].map((infoHash) => this.release(infoHash)));
  }

  /** Releases torrents nobody has used for a while (the tab closed, or the party ended). */
  async releaseIdle(now = Date.now()): Promise<void> {
    for (const torrent of [...this.client.torrents]) {
      // Still looking for people: add() gives up on it in its own time.
      if (!torrent.ready) continue;
      if (now - (this.lastUsed.get(torrent.infoHash) ?? 0) > IDLE_RELEASE_MS) {
        await this.release(torrent.infoHash);
      }
    }
  }

  async isActive(infoHash: string): Promise<boolean> {
    return (await this.client.get(infoHash)) !== null;
  }

  destroy(): Promise<void> {
    return new Promise((resolve) => this.client.destroy(() => resolve()));
  }

  private async file(infoHash: string, index: number): Promise<{ torrent: Torrent; file: TorrentFile }> {
    const torrent = await this.client.get(infoHash);
    if (!torrent) throw new HttpError(404, "That torrent isn't loaded");
    await this.whenReady(torrent);
    const file = torrent.files[index];
    if (!file) throw new HttpError(404, "No such file in that torrent");
    // Download the whole chosen file in the background; streams still jump the queue. (A torrent
    // shared from someone's own copy downloads nothing: its store only reads.)
    if (!this.ownCopies.has(infoHash)) {
      file.select();
      this.opened.set(infoHash, (this.opened.get(infoHash) ?? new Set()).add(index));
    }
    this.touch(infoHash);
    return { torrent, file };
  }

  private metadataPath(infoHash: string): string {
    return join(this.store.dataDir, "torrents", `${infoHash}.torrent`);
  }

  private async savedMetadata(infoHash: string): Promise<Uint8Array | null> {
    try {
      return await readFile(this.metadataPath(infoHash));
    } catch {
      return null;
    }
  }

  private async saveMetadata(torrent: Torrent): Promise<void> {
    if (!torrent.torrentFile) return;
    try {
      await mkdir(join(this.store.dataDir, "torrents"), { recursive: true });
      await writeFile(this.metadataPath(torrent.infoHash), torrent.torrentFile);
    } catch {
      // Only a shortcut for next time; the magnet link still works without it.
    }
  }

  /** Runs fn after whatever is already running for this torrent. */
  private serial<T>(infoHash: string, fn: () => Promise<T>): Promise<T> {
    const run = (this.queues.get(infoHash) ?? Promise.resolve()).then(fn, fn);
    const settled = run.catch(() => undefined);
    this.queues.set(infoHash, settled);
    void settled.then(() => this.queues.get(infoHash) === settled && this.queues.delete(infoHash));
    return run;
  }

  private touch(infoHash: string): void {
    this.lastUsed.set(infoHash, Date.now());
  }

  /**
   * Waits for a new torrent's file list, and removes the torrent if it never comes or nobody wants
   * it any more. The torrent itself doesn't know its infoHash yet right after it was added.
   */
  private async found(torrent: Torrent, infoHash: string): Promise<void> {
    const started = Date.now();
    const stopAsking = this.keepAsking(torrent);
    try {
      await this.whenReady(torrent, (stop) => this.searches.set(infoHash, stop));
    } catch (error) {
      const seconds = Math.round((Date.now() - started) / 1000);
      this.log(`No file list after ${seconds} s from ${torrent.numPeers} people: ${(error as Error).message}`);
      // Remove this torrent only, never a later copy of it added again under the same hash
      // (that one may be playing). Keep any files: a kept movie, or an earlier party's download.
      await this.client.remove(torrent, { destroyStore: false }).catch(() => undefined);
      throw error;
    } finally {
      stopAsking();
      this.searches.delete(infoHash);
    }
  }

  /**
   * WebTorrent asks the DHT (which finds people without a tracker) for a torrent's people once, and
   * then not for 15 minutes. That one try can come back empty while other torrents keep the DHT
   * busy, and many sources have no tracker to fall back on, so this asks again until someone
   * answers. Returns a way to stop.
   */
  private keepAsking(torrent: Torrent): () => void {
    const { dht } = this.client;
    if (torrent.ready || !dht) return () => undefined;
    let timer: NodeJS.Timeout | undefined;
    let stopped = false;
    const again = () => {
      // A try can still be on its way when the search ends.
      if (stopped) return;
      timer = setTimeout(() => {
        if (torrent.numPeers > 0) return again();
        dht.lookup(torrent.infoHash, again);
      }, ASK_AGAIN_MS);
    };
    again();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }

  /** Waits for a torrent's file list; only found() gives up on the torrent itself when it never comes. */
  private whenReady(torrent: Torrent, onWaiting?: (stop: () => void) => void): Promise<void> {
    if (torrent.ready) return Promise.resolve();
    return new Promise((resolve, reject) => {
      const giveUp = (error: HttpError) => {
        cleanup();
        reject(error);
      };
      const timer = setTimeout(
        () => giveUp(new HttpError(504, "Couldn't find anyone sharing this torrent. Check it has seeders.")),
        METADATA_TIMEOUT_MS,
      );
      onWaiting?.(() => giveUp(new HttpError(409, STOPPED)));
      const onReady = () => {
        cleanup();
        resolve();
      };
      const onError = (error: Error) => {
        cleanup();
        reject(new HttpError(502, error.message));
      };
      const cleanup = () => {
        clearTimeout(timer);
        torrent.off("ready", onReady);
        torrent.off("error", onError);
      };
      torrent.on("ready", onReady);
      torrent.on("error", onError);
    });
  }

  private uploadBytesPerSec(): number {
    // At least 1 KB/s: a cap of zero stops magnet links from working at all.
    return Math.max(1, this.store.settings.uploadLimitKBps) * 1024;
  }
}
