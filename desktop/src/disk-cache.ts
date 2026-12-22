import { createHash } from "node:crypto";
import { mkdir, readdir, readFile, rename, rm, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";

/** Clean up once per this many writes. */
const PRUNE_EVERY = 100;

/**
 * Answers and pictures from addons, kept on disk so lists open at once and still open when an
 * addon is down. Each lives in a file named by its address; the oldest go once it's full.
 */
export class DiskCache {
  private writes = 0;

  private constructor(
    private readonly dir: string,
    private readonly maxBytes: number,
  ) {}

  static async open(dir: string, maxBytes: number): Promise<DiskCache> {
    await mkdir(dir, { recursive: true });
    const cache = new DiskCache(dir, maxBytes);
    void cache.prune().catch(() => undefined);
    return cache;
  }

  async get(key: string): Promise<{ bytes: Buffer; ageMs: number } | null> {
    try {
      const file = this.file(key);
      const [bytes, info] = await Promise.all([readFile(file), stat(file)]);
      return { bytes, ageMs: Date.now() - info.mtimeMs };
    } catch {
      return null;
    }
  }

  /** Best effort: a full disk only means asking again next time. */
  async set(key: string, bytes: Uint8Array): Promise<void> {
    try {
      const file = this.file(key);
      const temp = `${file}.${this.writes++}.tmp`;
      await writeFile(temp, bytes);
      await rename(temp, file);
      if (this.writes % PRUNE_EVERY === 0) await this.prune();
    } catch {
      // Not kept.
    }
  }

  private async prune(): Promise<void> {
    const files = await Promise.all(
      (await readdir(this.dir)).map(async (name) => {
        const info = await stat(join(this.dir, name)).catch(() => null);
        return info?.isFile() ? { name, size: info.size, at: info.mtimeMs } : null;
      }),
    );
    let total = 0;
    for (const f of files.filter((f) => f !== null).sort((a, b) => b.at - a.at)) {
      total += f.size;
      if (total > this.maxBytes) await rm(join(this.dir, f.name), { force: true });
    }
  }

  private file(key: string): string {
    return join(this.dir, createHash("sha1").update(key).digest("hex"));
  }
}
