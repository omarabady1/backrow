import { afterEach, beforeEach, expect, it } from "vitest";
import { mkdtemp, mkdir, readdir, readFile, rm, stat, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { PENDING_DELETE_AFTER_MS } from "@backrow/shared";
import { DownloadStore, folderName } from "./store.js";

const HASH = "a".repeat(40);
let dir: string;
let movies: string;

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "wp-helper-"));
  movies = join(dir, "Videos", "BackRow");
});
afterEach(async () => {
  await rm(dir, { recursive: true, force: true });
});

const open = () => DownloadStore.open(join(dir, "data"), movies);

async function withFile(store: DownloadStore) {
  const folder = store.folderFor(HASH, "Film.2024.mkv");
  await mkdir(folder, { recursive: true });
  await writeFile(join(folder, "Film.2024.mkv"), "data");
  await store.markActive(HASH, "Film.2024.mkv");
  return folder;
}

const exists = (path: string) => stat(path).then(() => true, () => false);

it("starts with default settings and remembers changes", async () => {
  const store = await open();
  expect(store.settings).toEqual({ uploadLimitKBps: 50, downloadLimitKBps: 0, alwaysKeep: false, downloadFolder: null });
  await store.updateSettings({ uploadLimitKBps: 100, downloadLimitKBps: 2048 });
  expect((await open()).settings).toMatchObject({ uploadLimitKBps: 100, downloadLimitKBps: 2048 });
});

it("downloads into a folder named after the movie, and a picked folder takes over for new downloads", async () => {
  const store = await open();
  expect(store.folderFor(HASH, "Film.2024.mkv")).toBe(join(movies, "Film.2024"));
  const picked = join(dir, "D", "Movies");
  await store.updateSettings({ downloadFolder: picked });
  expect(await readdir(picked)).toEqual([]);
  expect(store.folderFor(HASH, "Film.2024.mkv")).toBe(join(picked, "Film.2024"));
});

it("asks to keep or delete when a party ends, and deletes after 7 days without an answer", async () => {
  const store = await open();
  await withFile(store);
  const pending = await store.markEnded(HASH, { bytes: 4 }, 1000);
  expect(pending).toMatchObject({ state: "pending", deleteAt: 1000 + PENDING_DELETE_AFTER_MS });

  expect(await store.sweep(1000 + PENDING_DELETE_AFTER_MS - 1)).toBe(0);
  expect(await store.sweep(1000 + PENDING_DELETE_AFTER_MS)).toBe(1);
  expect(store.downloads).toEqual([]);
  expect(await exists(join(movies, "Film.2024"))).toBe(false);
});

it("keeps a movie where it is, keeps it kept when watched again, and deletes it from there", async () => {
  const store = await open();
  const folder = await withFile(store);
  await store.markEnded(HASH, { bytes: 4, openedFiles: [0], progress: 0.4 });
  await store.decide(HASH, true);
  expect(store.downloads[0]).toMatchObject({ state: "kept", deleteAt: null, dir: folder, inKept: true, progress: 0.4 });
  expect(await readFile(join(folder, "Film.2024.mkv"), "utf8")).toBe("data");

  // Watched again: it carries on in the same folder and stays kept.
  expect(store.folderFor(HASH, "Film.2024.mkv")).toBe(folder);
  await store.markActive(HASH, "Film.2024.mkv");
  expect(await store.markEnded(HASH, { bytes: 4 })).toBeNull();
  expect(store.downloads[0]).toMatchObject({ state: "kept", dir: folder });
  expect(await store.sweep(Number.MAX_SAFE_INTEGER)).toBe(0);

  await store.decide(HASH, false);
  expect(store.downloads).toEqual([]);
  expect(await exists(folder)).toBe(false);
});

it("never downloads into a folder that's already there, or that another movie has", async () => {
  await mkdir(join(movies, "Film.2024"), { recursive: true });
  const store = await open();
  expect(await withFile(store)).toBe(join(movies, "Film.2024 (2)"));
  // Two at once, before either is on the disk. Windows ignores case in names.
  expect(store.folderFor("b".repeat(40), "Other.mkv")).toBe(join(movies, "Other"));
  expect(store.folderFor("c".repeat(40), "OTHER.mkv")).toBe(join(movies, "OTHER (2)"));
});

it("keeps without asking when 'always keep' is on, and still does once it's off", async () => {
  const store = await open();
  await store.updateSettings({ alwaysKeep: true });
  const folder = await withFile(store);
  expect(await store.markEnded(HASH, { bytes: 4 })).toBeNull();
  await store.updateSettings({ alwaysKeep: false });
  await store.markActive(HASH, "Film.2024.mkv");
  expect(await store.markEnded(HASH, { bytes: 4 })).toBeNull();
  expect(store.downloads[0]).toMatchObject({ state: "kept", inKept: true, dir: folder });
});

it("leaves downloads from the Temp and Kept folders where they are, and clears those folders once empty", async () => {
  const data = join(dir, "data");
  const temp = join(movies, "Temp", HASH);
  await mkdir(temp, { recursive: true });
  await mkdir(join(movies, "Kept"), { recursive: true });
  await mkdir(data, { recursive: true });
  // Kept, but version 0.1.2 couldn't move it.
  const entry = { infoHash: HASH, name: "Old", state: "kept", sizeBytes: 4, endedAt: 1, deleteAt: null, dir: temp, inKept: false };
  await writeFile(join(data, "backrow.json"), JSON.stringify({ settings: {}, downloads: [entry] }));
  const store = await open();
  expect(await readdir(movies)).toEqual(["Temp"]);
  expect(store.folderFor(HASH, "Old")).toBe(temp);
  await store.markActive(HASH, "Old");
  expect(await store.markEnded(HASH, { bytes: 4 })).toBeNull();
  expect(store.downloads[0]!.state).toBe("kept");
  await store.decide(HASH, false);
  await open();
  expect(await readdir(movies)).toEqual([]);
});

it("leaves downloads from before the movies folder where they are", async () => {
  const data = join(dir, "data");
  await mkdir(data, { recursive: true });
  const entry = { infoHash: HASH, name: "Old", state: "kept", sizeBytes: 4, endedAt: 1, deleteAt: null };
  await writeFile(join(data, "backrow.json"), JSON.stringify({ settings: {}, downloads: [entry] }));
  const store = await open();
  expect(store.downloadDir(HASH)).toBe(join(data, "downloads", HASH));
});

it("drops a torrent that never downloaded anything", async () => {
  const store = await open();
  await store.markActive(HASH, "Film");
  expect(await store.markEnded(HASH, { bytes: 0 })).toBeNull();
  expect(store.downloads).toEqual([]);
});

it("treats downloads left active by a crash as ended", async () => {
  const store = await open();
  await store.markActive(HASH, "Film");
  const reopened = await open();
  expect(reopened.downloads[0]?.state).toBe("pending");
});

it("throws away a download someone swapped for their own copy, but never a kept movie", async () => {
  const store = await open();
  const partial = await withFile(store);
  await store.discard(HASH);
  expect(store.downloads).toEqual([]);
  expect(await exists(partial)).toBe(false);

  const folder = await withFile(store);
  await store.markEnded(HASH, { bytes: 4 });
  await store.decide(HASH, true);
  await store.markActive(HASH, "Film.2024.mkv");
  await store.discard(HASH);
  expect(await exists(join(folder, "Film.2024.mkv"))).toBe(true);
  expect(store.downloads).toMatchObject([{ state: "kept" }]);
});

it("names folders safely", () => {
  expect(folderName("X-Men.2000.1080p.mkv")).toBe("X-Men.2000.1080p");
  expect(folderName('Who: "Me"?. ')).toBe("Who Me");
  expect(folderName("...")).toBe("Movie");
});
