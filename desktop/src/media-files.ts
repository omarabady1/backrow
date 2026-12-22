import { join } from "node:path";
import { HttpError } from "./errors.js";
import type { LinkFiles } from "./link-files.js";
import type { LocalFiles } from "./local-files.js";
import type { DownloadStore } from "./store.js";
import type { TorrentEngine } from "./torrents.js";

/**
 * Every movie file the player, the converter and subtitles read, by id and file number: a torrent's
 * file (its infoHash), a file a person picked from their own PC (its LocalFiles id, file 0), or a
 * direct link (its LinkFiles id, file 0).
 */
export class MediaFiles {
  constructor(
    private readonly engine: TorrentEngine,
    private readonly local: LocalFiles,
    private readonly links: LinkFiles,
    private readonly store: DownloadStore,
  ) {}

  stream(id: string, index: number, range: string | null, method = "GET"): Promise<Response> {
    const single = this.single(id);
    if (!single) return this.engine.stream(id, index, range, method);
    if (index !== 0) throw new HttpError(404, "No such file");
    return single.stream(id, range, method);
  }

  readBytes(id: string, index: number, start: number, length: number): Promise<{ bytes: Buffer; fileLength: number }> {
    return this.single(id)?.readBytes(id, start, length) ?? this.engine.readBytes(id, index, start, length);
  }

  private single(id: string): LocalFiles | LinkFiles | null {
    return this.local.has(id) ? this.local : this.links.has(id) ? this.links : null;
  }

  async isDownloaded(id: string, index: number): Promise<boolean> {
    if (this.links.has(id)) return false;
    return this.local.has(id) || this.engine.isDownloaded(id, index);
  }

  /**
   * A folder for what the app makes from the file (subtitle tracks read out of it): next to a
   * torrent's download, or in the app's own data for a person's own file, which stays untouched.
   */
  dir(id: string): string {
    return (!this.single(id) && this.store.downloadDir(id)) || join(this.store.dataDir, "local", id);
  }
}
