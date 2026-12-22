import { randomBytes } from "node:crypto";
import { mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import WebTorrent from "webtorrent";
import { DownloadStore } from "./store.js";
import { TorrentEngine } from "./torrents.js";

const MB = 1024 * 1024;

/** The parts of WebTorrent only this test needs: sharing a file, and connecting to a known PC. */
interface Sharer {
  torrentPort: number;
  seed(path: string, opts: object, done: (torrent: { infoHash: string; torrentFile: Uint8Array }) => void): void;
  destroy(done: () => void): void;
}
interface Downloading {
  addPeer(address: string): void;
  on(event: "download", listener: (bytes: number) => void): void;
}

let dir: string;
let movie: Buffer;
let sharer: Sharer;
let shared: { infoHash: string; torrentFile: Uint8Array };
let store: DownloadStore;
let engine: TorrentEngine;

async function start() {
  store = await DownloadStore.open(join(dir, "data"), join(dir, "movies"));
  engine = new TorrentEngine(store, () => undefined);
}

/** Joins a party with the movie until this much of it is here. Returns how far it was at the start, and how much came in. */
async function watchUntil(progress: number) {
  const { client } = engine as unknown as { client: { get(hash: string): Promise<Downloading | null> } };
  // A bare magnet link, like an addon's: the movie's name comes with the file list, from the sharer.
  const adding = engine.add(`magnet:?xt=urn:btih:${shared.infoHash}`);
  const torrent = await vi.waitUntil(() => client.get(shared.infoHash));
  let received = 0;
  torrent.on("download", (bytes) => (received += bytes));
  torrent.addPeer(`127.0.0.1:${sharer.torrentPort}`);
  await adding;
  const from = (await engine.status(shared.infoHash, 0)).progress;
  await vi.waitFor(async () => expect((await engine.status(shared.infoHash, 0)).progress).toBeGreaterThanOrEqual(progress), {
    timeout: 15_000,
    interval: 10,
  });
  return { from, received };
}

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "backrow-"));
  movie = randomBytes(8 * MB + 1000);
  await writeFile(join(dir, "Film.2024.mkv"), movie);
  const opts = { utp: false, dht: false, tracker: false, lsd: false, uploadLimit: 4 * MB };
  sharer = new WebTorrent(opts) as unknown as Sharer;
  shared = await new Promise((resolve) => sharer.seed(join(dir, "Film.2024.mkv"), { announce: [] }, resolve));
  await start();
});
afterEach(async () => {
  await engine.destroy();
  await new Promise<void>((resolve) => sharer.destroy(resolve));
  await rm(dir, { recursive: true, force: true });
});

it("carries on with the same download after leaving, after Keep, and after a restart", async () => {
  await watchUntil(0.2);
  await engine.releaseAll();
  const [left] = store.downloads;
  expect(left).toMatchObject({ state: "pending", openedFiles: [0] });
  expect(left!.progress).toBeGreaterThanOrEqual(0.2);
  expect(left!.progress).toBeLessThan(1);

  const again = await watchUntil(0.5);
  expect(again.from).toBeGreaterThanOrEqual(0.2);
  await engine.releaseAll();
  await store.decide(shared.infoHash, true);

  await engine.destroy();
  await start();
  const last = await watchUntil(1);
  expect(last.from).toBeGreaterThanOrEqual(0.5);
  expect(last.received).toBeLessThan(0.6 * movie.length);
  await engine.releaseAll();
  expect(store.downloads).toMatchObject([{ state: "kept", progress: 1 }]);
  expect(await readdir(join(dir, "movies"))).toEqual(["Film.2024"]);
  expect((await readFile(join(dir, "movies", "Film.2024", "Film.2024.mkv"))).equals(movie)).toBe(true);
}, 60_000);
