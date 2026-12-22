import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { Addons, CINEMETA_URL, manifestUrl } from "./addons.js";

const CINEMETA = {
  id: "cinemeta",
  version: "1",
  name: "Cinemeta",
  resources: ["catalog", "meta"],
  types: ["movie"],
  idPrefixes: ["tt"],
  catalogs: [{ type: "movie", id: "top", name: "Popular", extra: [{ name: "search" }, { name: "skip" }] }],
};
const OTHER = { ...CINEMETA, id: "other", name: "Other", idPrefixes: ["tt", "tmdb:"] };
const OTHER_URL = "https://other.test/me/manifest.json";
const film = (id: string, name: string, year: string) => ({ id, type: "movie", name, releaseInfo: year });
const PNG = Buffer.from("89504e470d0a1a0a", "hex");

describe("Addons", () => {
  let dir: string;
  let web: Record<string, unknown>;
  let asked: string[];
  const fetchFn = async (url: string) => {
    asked.push(url);
    if (!(url in web)) throw new TypeError("fetch failed");
    const body = web[url];
    return new Response(Buffer.isBuffer(body) ? new Uint8Array(body) : JSON.stringify(body));
  };
  const open = () => Addons.open(dir, fetchFn);

  beforeEach(async () => {
    dir = await mkdtemp(join(tmpdir(), "backrow-addons-"));
    asked = [];
    web = {
      [CINEMETA_URL]: CINEMETA,
      [OTHER_URL]: OTHER,
      "https://v3-cinemeta.strem.io/catalog/movie/top.json": { metas: [film("tt1", "One", "2001"), null] },
      "https://v3-cinemeta.strem.io/catalog/movie/top/search=one.json": { metas: [film("tt1", "One", "2001")] },
      "https://other.test/me/catalog/movie/top/search=one.json": {
        metas: [film("tmdb:9", "one", "2001"), film("tmdb:8", "One More", "2002")],
      },
    };
  });
  afterEach(() => rm(dir, { recursive: true, force: true }));

  it("starts with Cinemeta, which can be turned off but not removed", async () => {
    const addons = await open();
    const [cinemeta] = await addons.list();
    expect(cinemeta).toMatchObject({ name: "Cinemeta", builtIn: true, enabled: true, problem: null });
    await expect(addons.remove(cinemeta!.id)).rejects.toThrow(/comes with/);
    await addons.setEnabled(cinemeta!.id, false);
    expect((await (await open()).catalogs()).rows).toEqual([]);
  });

  it("adds an addon by its link, puts it first and remembers it", async () => {
    const addons = await open();
    await addons.add("stremio://other.test/me/manifest.json");
    await expect(addons.add(OTHER_URL)).rejects.toThrow(/already/);
    expect((await (await open()).list()).map((a) => a.name)).toEqual(["Other", "Cinemeta"]);
    const other = (await addons.list())[0]!;
    expect((await addons.remove(other.id)).map((a) => a.name)).toEqual(["Cinemeta"]);
    expect(JSON.parse(await readFile(join(dir, "addons.json"), "utf8"))).toHaveLength(1);
  });

  it("turns away addons that only supply video, or still need setting up", async () => {
    const addons = await open();
    web["https://subs.test/manifest.json"] = { ...CINEMETA, name: "Subs", resources: ["subtitles"], catalogs: [] };
    web["https://setup.test/manifest.json"] = { ...CINEMETA, name: "Setup", behaviorHints: { configurationRequired: true } };
    await expect(addons.add("https://subs.test/manifest.json")).rejects.toThrow(/no movie lists, details or video/);
    await expect(addons.add("https://setup.test/manifest.json")).rejects.toThrow(/set up/);
    await expect(addons.add("https://nowhere.test/manifest.json")).rejects.toThrow(/Couldn't reach/);
    expect(await addons.list()).toHaveLength(1);
  });

  it("pages through a list by what the addon sent", async () => {
    const addons = await open();
    const { rows } = await addons.catalogs();
    const page = await addons.catalogPage(rows[0]!.addonId, "movie", "top", 0);
    expect(page.titles.map((t) => t.name)).toEqual(["One"]);
    expect(page.next).toBe(2);
    web["https://v3-cinemeta.strem.io/catalog/movie/top/skip=2.json"] = { metas: [] };
    expect(await addons.catalogPage(rows[0]!.addonId, "movie", "top", 2)).toEqual({ titles: [], next: null });
  });

  it("narrows a list to one genre", async () => {
    const top = { type: "movie", id: "top", name: "Popular", extra: [{ name: "genre", options: ["None", "Drama"] }, { name: "skip" }] };
    const year = { type: "movie", id: "year", name: "New", extra: [{ name: "genre", options: ["2026", "2025"], isRequired: true }] };
    web[CINEMETA_URL] = { ...CINEMETA, catalogs: [top, year] };
    web["https://v3-cinemeta.strem.io/catalog/movie/top/genre=Drama&skip=1.json"] = { metas: [film("tt2", "Two", "2002")] };
    const addons = await open();
    const { rows } = await addons.catalogs();
    expect(rows.map((r) => r.genres)).toEqual([["Drama", "Anime"], []]);
    const page = await addons.catalogPage(rows[0]!.addonId, "movie", "top", 1, "Drama");
    expect(page).toMatchObject({ titles: [{ name: "Two" }], next: 2 });
  });

  it("answers again from disk, also when the addon is down", async () => {
    await (await open()).catalogs();
    const before = asked.length;
    web = {};
    const addons = await open();
    expect((await addons.catalogs()).rows).toHaveLength(1);
    expect(asked).toHaveLength(before);
  });

  it("merges search results, and names addons that didn't answer", async () => {
    const addons = await open();
    await addons.add(OTHER_URL);
    const found = await addons.search(" one ");
    expect(found.groups).toHaveLength(1);
    expect(found.groups[0]!.titles.map((t) => t.id)).toEqual(["tmdb:9", "tmdb:8"]);
    delete web["https://other.test/me/catalog/movie/top/search=two.json"];
    expect((await addons.search("two")).failed).toEqual(["Other", "Cinemeta"]);
  });

  it("gets details from the next addon when the first has none", async () => {
    const addons = await open();
    await addons.add(OTHER_URL);
    web["https://v3-cinemeta.strem.io/meta/movie/tt1.json"] = { meta: film("tt1", "One", "2001") };
    expect((await addons.details("movie", "tt1")).addonName).toBe("Cinemeta");
    await expect(addons.details("movie", "tmdb:8")).rejects.toThrow(/Other didn't answer/);
  });

  it("asks addons that supply video where a title can be watched", async () => {
    const url = "https://films.test/manifest.json";
    web[url] = { id: "films", version: "1", name: "Films", resources: ["stream"], types: ["movie"], idPrefixes: ["tt"] };
    const addons = await open();
    await addons.add(url);
    const [films, ...others] = await addons.streamAddons("movie", "tt1");
    expect(films!.name).toBe("Films");
    expect(others).toEqual([]);
    expect(await addons.streamAddons("series", "tt1:1:1")).toEqual([]);

    const address = "https://films.test/stream/movie/tt1.json";
    web[address] = { streams: [{ name: "HD", url: "https://films.test/one.mp4" }] };
    expect((await addons.streams(films!.id, "movie", "tt1")).streams[0]!.name).toBe("HD");
    // Links expire, so an old answer never stands in for a new one.
    delete web[address];
    await expect(addons.streams(films!.id, "movie", "tt1")).rejects.toThrow(/Films didn't answer/);
  });

  it("knows which private servers are the person's own addons", async () => {
    const url = "http://192.168.1.5:7000/manifest.json";
    web[url] = { ...OTHER, name: "Home" };
    const addons = await open();
    await addons.add(url);
    expect(addons.isOwnServer("192.168.1.5")).toBe(true);
    expect(addons.isOwnServer("192.168.1.1")).toBe(false);
    expect(addons.isOwnServer("v3-cinemeta.strem.io")).toBe(false);
  });

  it("serves pictures only, and only from the web", async () => {
    const addons = await open();
    web["https://img.test/a"] = PNG;
    web["https://img.test/b"] = { not: "a picture" };
    expect((await addons.image("https://img.test/a")).type).toBe("image/png");
    delete web["https://img.test/a"];
    expect((await addons.image("https://img.test/a")).bytes).toEqual(PNG);
    await expect(addons.image("https://img.test/b")).rejects.toThrow(/picture/);
    await expect(addons.image("http://192.168.1.1/a.png")).rejects.toThrow(/private/);
  });
});

describe("manifestUrl", () => {
  it("understands the forms a link comes in", () => {
    for (const link of ["stremio://a.test/x/manifest.json", "a.test/x", "https://a.test/x/", " https://a.test/x/manifest.json "]) {
      expect(manifestUrl(link), link).toBe("https://a.test/x/manifest.json");
    }
    expect(() => manifestUrl("https://a.test/configure")).toThrow(/settings page/);
    expect(() => manifestUrl("http://a.test/manifest.json")).toThrow(/https/);
    expect(() => manifestUrl("  ")).toThrow(/Paste/);
  });
});
