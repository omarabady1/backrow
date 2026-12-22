import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rename, rm, rmdir, writeFile } from "node:fs/promises";
import { join } from "node:path";
import {
  DEFAULT_SETTINGS,
  PENDING_DELETE_AFTER_MS,
  type DownloadEntry,
  type AppSettings,
} from "@backrow/shared";

interface SavedData {
  settings: AppSettings;
  downloads: DownloadEntry[];
}

/** Up to version 0.1.2 parties downloaded into Temp in the movies folder, and kept movies moved to Kept. */
const OLD_FOLDERS = ["Temp", "Kept"];

/** How much of a torrent was on this PC when its party ended. */
export interface Downloaded {
  bytes: number;
  /** The files played so far, by number, and how much of them is here (0 to 1). */
  openedFiles?: number[];
  progress?: number | null;
}

/**
 * The app's settings and the list of downloads, kept in backrow.json in its data folder.
 * Each torrent downloads into <movies folder>/<its name> and never moves, so the same movie always
 * carries on from what's there. When a party ends, a download is kept (with "always keep" on) or
 * waits for a keep-or-delete answer, and is deleted after 7 days without one.
 */
export class DownloadStore {
  /** Folders picked for torrents that aren't on the list yet, by infoHash. */
  private readonly claims = new Map<string, string>();

  private constructor(
    readonly dataDir: string,
    /** The movies folder until the person picks one. */
    readonly defaultFolder: string,
    private data: SavedData,
  ) {}

  static async open(dataDir: string, defaultFolder: string): Promise<DownloadStore> {
    await mkdir(dataDir, { recursive: true });
    let data: SavedData = { settings: { ...DEFAULT_SETTINGS }, downloads: [] };
    try {
      const saved = JSON.parse(await readFile(join(dataDir, "backrow.json"), "utf8")) as Partial<SavedData>;
      data = {
        settings: { ...DEFAULT_SETTINGS, ...saved.settings },
        downloads: Array.isArray(saved.downloads) ? saved.downloads : [],
      };
    } catch {
      // First run, or an unreadable file: start fresh.
    }
    // Downloads from earlier versions stay where they are.
    for (const entry of data.downloads) {
      entry.dir ??= join(dataDir, "downloads", entry.infoHash);
      entry.inKept = Boolean(entry.inKept) || entry.state === "kept";
    }
    const store = new DownloadStore(dataDir, defaultFolder, data);
    // A download still "active" means the app stopped mid-party; that party has ended.
    for (const entry of data.downloads) if (entry.state === "active") store.end(entry, Date.now());
    await store.save();
    // Only empty folders go; ones with movies in them stay until those are deleted.
    for (const name of OLD_FOLDERS) await rmdir(join(store.folder, name)).catch(() => undefined);
    return store;
  }

  get settings(): AppSettings {
    return this.data.settings;
  }

  get downloads(): readonly DownloadEntry[] {
    return this.data.downloads;
  }

  /** Where movies go: the folder the person picked, or the suggested one until they pick. */
  get folder(): string {
    return this.data.settings.downloadFolder ?? this.defaultFolder;
  }

  /** The folder a torrent on the list downloads into. */
  downloadDir(infoHash: string): string | null {
    return this.find(infoHash)?.dir ?? null;
  }

  /**
   * The folder to download a torrent into: the one it already has, or a new one named after it.
   * Never one that exists already, since deleting the download deletes its whole folder.
   */
  folderFor(infoHash: string, name: string): string {
    const known = this.downloadDir(infoHash);
    if (known) return known;
    this.claims.delete(infoHash);
    // A folder in use may not be on the disk yet. Windows ignores case in names.
    const taken = new Set([...this.data.downloads.map((e) => e.dir), ...this.claims.values()].map((dir) => dir.toLowerCase()));
    const path = join(this.folder, folderName(name));
    let dir = path;
    for (let n = 2; taken.has(dir.toLowerCase()) || existsSync(dir); n++) dir = `${path} (${n})`;
    this.claims.set(infoHash, dir);
    return dir;
  }

  async updateSettings(patch: Partial<AppSettings>): Promise<AppSettings> {
    if (patch.downloadFolder) {
      // Check the app can make folders in it before saving it.
      await mkdir(patch.downloadFolder, { recursive: true });
      await rmdir(await mkdtemp(join(patch.downloadFolder, "backrow-")));
    }
    this.data.settings = { ...this.data.settings, ...patch };
    await this.save();
    return this.data.settings;
  }

  /** A party started using this torrent. */
  async markActive(infoHash: string, name: string): Promise<void> {
    const entry = this.find(infoHash);
    if (entry) {
      Object.assign(entry, { name, state: "active", endedAt: null, deleteAt: null });
    } else {
      this.data.downloads.push({
        infoHash,
        name,
        state: "active",
        sizeBytes: 0,
        endedAt: null,
        deleteAt: null,
        dir: this.claims.get(infoHash) ?? this.folderFor(infoHash, name),
        inKept: false,
      });
      this.claims.delete(infoHash);
    }
    await this.save();
  }

  /**
   * The party using this torrent ended. Returns the entry if it now waits for a keep-or-delete
   * answer, or null when it was kept automatically or had nothing worth keeping.
   */
  async markEnded(infoHash: string, downloaded: Downloaded, now = Date.now()): Promise<DownloadEntry | null> {
    const entry = this.find(infoHash);
    if (!entry || entry.state !== "active") return null;
    entry.sizeBytes = downloaded.bytes;
    if (downloaded.openedFiles) entry.openedFiles = downloaded.openedFiles;
    if (downloaded.progress !== undefined) entry.progress = downloaded.progress;
    if (downloaded.bytes === 0 && !entry.inKept) {
      await this.remove(infoHash);
      return null;
    }
    this.end(entry, now);
    await this.save();
    // end() changed the state; re-read it rather than trust the narrowing above.
    return (entry.state as DownloadEntry["state"]) === "pending" ? entry : null;
  }

  /** The person's answer: keep the file for good, finished or not, or delete it now. */
  async decide(infoHash: string, keep: boolean): Promise<void> {
    const entry = this.find(infoHash);
    if (!entry || entry.state === "active") return;
    if (!keep) return this.remove(infoHash);
    Object.assign(entry, { state: "kept", inKept: true, deleteAt: null });
    await this.save();
  }

  /**
   * The person watches their own copy instead: delete what was downloaded of this torrent, unless
   * it was kept (then it stays, as it is).
   */
  async discard(infoHash: string): Promise<void> {
    const entry = this.find(infoHash);
    if (!entry) return;
    if (!entry.inKept) return this.remove(infoHash);
    entry.state = "kept";
    await this.save();
  }

  /** Deletes pending downloads nobody answered for. Returns how many were deleted. */
  async sweep(now = Date.now()): Promise<number> {
    const expired = this.data.downloads.filter(
      (e) => e.state === "pending" && e.deleteAt !== null && e.deleteAt <= now,
    );
    for (const entry of expired) await this.remove(entry.infoHash);
    return expired.length;
  }

  private end(entry: DownloadEntry, now: number): void {
    entry.endedAt = now;
    // A movie kept before stays kept when it's watched again.
    if (this.data.settings.alwaysKeep || entry.inKept) {
      Object.assign(entry, { state: "kept", inKept: true, deleteAt: null });
    } else {
      entry.state = "pending";
      entry.deleteAt = now + PENDING_DELETE_AFTER_MS;
    }
  }

  private find(infoHash: string): DownloadEntry | undefined {
    return this.data.downloads.find((e) => e.infoHash === infoHash);
  }

  private async remove(infoHash: string): Promise<void> {
    const dir = this.downloadDir(infoHash);
    if (dir) await rm(dir, { recursive: true, force: true });
    this.data.downloads = this.data.downloads.filter((e) => e.infoHash !== infoHash);
    await this.save();
  }

  private async save(): Promise<void> {
    const file = join(this.dataDir, "backrow.json");
    await writeFile(`${file}.tmp`, JSON.stringify(this.data, null, 2));
    await rename(`${file}.tmp`, file);
  }
}

/** A folder name for a movie: its name without the video extension, safe on Windows. */
export function folderName(name: string): string {
  const clean = [...name.replace(/\.(mkv|mp4|m4v|webm|avi|mov)$/i, "")]
    .map((c) => (c.charCodeAt(0) < 32 || '<>:"/\\|?*'.includes(c) ? " " : c))
    .join("")
    .replace(/\s+/g, " ")
    .slice(0, 120)
    .replace(/[. ]+$/, "")
    .trim();
  return clean || "Movie";
}
