import { describe, expect, it } from "vitest";
import { answers, parseCards, parseDetails, parseManifest, resourceUrl, parseStreams } from "./addon-parse.js";

// Cut down from Cinemeta's real manifest.
const CINEMETA = {
  id: "com.linvo.cinemeta",
  version: "3.0.14",
  name: "Cinemeta",
  resources: ["catalog", "meta", "addon_catalog"],
  types: ["movie", "series"],
  idPrefixes: ["tt"],
  catalogs: [
    { type: "movie", id: "top", name: "Popular", extra: [{ name: "genre", options: ["Action"] }, { name: "search" }, { name: "skip" }] },
    {
      type: "movie",
      id: "year",
      name: "New",
      extra: [{ name: "genre", options: ["2026", "2025"], isRequired: true }, { name: "skip" }],
      extraSupported: ["genre", "skip"],
      extraRequired: ["genre"],
    },
    { type: "series", id: "last-videos", name: "Last videos", extra: [{ name: "lastVideosIds", isRequired: true }] },
    { type: "movie", id: "find", name: "Search", extra: [{ name: "search", isRequired: true }] },
    { type: "tv", id: "live", name: "Live TV" },
  ],
};

describe("parseManifest", () => {
  const manifest = parseManifest(CINEMETA);

  it("knows which lists can be rows, and fills in what they need", () => {
    expect(manifest.catalogs.filter((c) => c.browsable).map((c) => [c.id, c.required, c.canSkip])).toEqual([
      ["top", {}, true],
      ["year", { genre: "2026" }, true],
    ]);
  });

  it("knows which lists can search, and leaves out live TV", () => {
    expect(manifest.catalogs.filter((c) => c.canSearch).map((c) => c.id)).toEqual(["top", "find"]);
    expect(manifest.catalogs.some((c) => c.type === "tv")).toBe(false);
  });

  it("uses the manifest's kinds and id prefixes for plain resources", () => {
    expect(answers(manifest, "meta", "movie", "tt0017136")).toBe(true);
    expect(answers(manifest, "meta", "movie", "tmdb:19")).toBe(false);
    expect(answers(manifest, "stream", "movie", "tt0017136")).toBe(false);
  });

  it("rejects anything that isn't an addon", () => {
    for (const bad of [null, [], "x", {}, { id: "a", name: "b" }]) expect(() => parseManifest(bad)).toThrow(/no addon/);
  });
});

describe("resourceUrl", () => {
  it("builds protocol addresses, keeping the addon's settings", () => {
    expect(resourceUrl("https://a.test/u1/conf/manifest.json?k=1", "meta", "series", "tmdb:19")).toBe(
      "https://a.test/u1/conf/meta/series/tmdb%3A19.json?k=1",
    );
    expect(resourceUrl("https://a.test/manifest.json", "catalog", "movie", "top", { search: "a/b & c", skip: "50" })).toBe(
      "https://a.test/catalog/movie/top/search=a%2Fb%20%26%20c&skip=50.json",
    );
  });
});

describe("parseCards", () => {
  it("keeps good titles and drops broken ones", () => {
    const cards = parseCards({
      metas: [
        { id: "tt1", type: "series", name: " Show ", releaseInfo: "2008-2013", poster: "http://img.test/a.jpg" },
        { id: "tt2", type: "movie", name: "Film", year: 1927, poster: "javascript:alert(1)" },
        { id: "tt3", type: "movie" },
        null,
      ],
    });
    expect(cards.map((c) => [c.name, c.year, c.poster])).toEqual([
      ["Show", "2008–2013", "https://img.test/a.jpg"],
      ["Film", "1927", null],
    ]);
    expect(parseCards({ metas: "no" })).toEqual([]);
  });
});

describe("parseDetails", () => {
  it("reads a movie", () => {
    const details = parseDetails(
      {
        meta: {
          id: "tt0017136",
          type: "movie",
          name: "Metropolis",
          runtime: "153 min",
          imdbRating: "8.3",
          genre: ["Drama", "Sci-Fi"],
          director: ["Fritz Lang"],
          cast: ["Brigitte Helm", "Alfred Abel"],
          videos: [{ id: "tt0017136", season: 1, episode: 1 }],
        },
      },
      "Cinemeta",
    );
    expect(details).toMatchObject({
      runtime: "153 min",
      imdbRating: "8.3",
      genres: ["Drama", "Sci-Fi"],
      directors: ["Fritz Lang"],
      episodes: [],
      addonName: "Cinemeta",
    });
  });

  it("orders episodes and reads both ways of writing them", () => {
    const details = parseDetails(
      {
        meta: {
          id: "tt1",
          type: "series",
          name: "Show",
          imdbRating: "",
          videos: [
            { id: "tt1:1:2", season: 1, number: 2, name: "Two", firstAired: "2020-01-08T00:00:00.000Z" },
            { id: "tt1:1:1", season: 1, episode: 1, title: "One", overview: "It starts." },
            { id: "tt1:1:1", season: 1, episode: 1 },
            { id: "x" },
          ],
        },
      },
      "A",
    );
    expect(details!.imdbRating).toBeNull();
    expect(details!.episodes.map((e) => [e.episode, e.name, e.releasedAt])).toEqual([
      [1, "One", null],
      [2, "Two", Date.UTC(2020, 0, 8)],
    ]);
  });

  it("reads people and genres listed as links", () => {
    const details = parseDetails(
      {
        meta: {
          id: "tmdb:1",
          type: "movie",
          name: "Film",
          links: [
            { name: "7.5", category: "imdb" },
            { name: "Drama", category: "Genres" },
            { name: "Someone", category: "Cast" },
            { name: "Them", category: "Directors" },
          ],
        },
      },
      "A",
    );
    expect(details).toMatchObject({ imdbRating: "7.5", genres: ["Drama"], cast: ["Someone"], directors: ["Them"] });
  });
});

describe("text from addons", () => {
  it("reads web-page codes as the letters they stand for", () => {
    const meta = { id: "tt1", type: "movie", name: "Tom &amp; Jerry", cast: ["Judith O&apos;Dea", "Andr&#233;", "a &unknown; b"] };
    expect(parseDetails({ meta }, "A")).toMatchObject({ name: "Tom & Jerry", cast: ["Judith O'Dea", "André", "a &unknown; b"] });
  });
});

describe("parseStreams", () => {
  const HASH = "0123456789ABCDEF0123456789abcdef01234567";

  it("reads links and torrents", () => {
    const { streams, unplayable } = parseStreams(
      {
        streams: [
          { name: "1080p", title: "Restored", url: "https://films.test/charade.mkv" },
          {
            infoHash: HASH,
            fileIdx: 2,
            sources: ["tracker:udp://tracker.test:80/announce", "dht:abc", "tracker:file:///c:/x"],
            behaviorHints: { filename: "Charade.mkv", bingeGroup: "films|1080p" },
          },
        ],
      },
      "Films",
    );
    expect(unplayable).toBe(0);
    expect(streams).toEqual([
      { name: "1080p", description: "Restored", group: null, source: { kind: "url", url: "https://films.test/charade.mkv" } },
      {
        name: "Films",
        description: null,
        group: "films|1080p",
        source: {
          kind: "torrent",
          magnet: `magnet:?xt=urn:btih:${HASH.toLowerCase()}&tr=udp%3A%2F%2Ftracker.test%3A80%2Fannounce`,
          fileIndex: 2,
          fileName: "Charade.mkv",
        },
      },
    ]);
  });

  it("counts what it can't play", () => {
    const streams = [
      { externalUrl: "https://shop.test/charade" },
      { ytId: "abc" },
      { url: "https://films.test/live.m3u8?x=1" },
      { url: "file:///c:/secret.mp4" },
      { url: "https://films.test/a.mp4", behaviorHints: { proxyHeaders: { request: { referer: "x" } } } },
      { infoHash: "nope" },
      null,
    ];
    expect(parseStreams({ streams }, "Films")).toEqual({ streams: [], unplayable: 7 });
    expect(parseStreams("nonsense", "Films")).toEqual({ streams: [], unplayable: 0 });
  });
});
