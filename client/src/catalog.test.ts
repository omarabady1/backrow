import { describe, expect, it } from "vitest";
import type { CatalogRow, Episode } from "@backrow/shared";
import { categoryRows, episodeToPlay, kindName, rowTitle } from "./catalog";

describe("rowTitle", () => {
  it("adds the kind only when the list's name doesn't say it", () => {
    expect(rowTitle({ name: "Popular", type: "movie" })).toBe("Popular movies");
    expect(rowTitle({ name: "Popular", type: "series" })).toBe("Popular shows");
    expect(rowTitle({ name: "Trending Movies", type: "movie" })).toBe("Trending Movies");
    expect(rowTitle({ name: "Airing now", type: "anime" })).toBe("Airing now anime");
  });
});

describe("kindName", () => {
  it("names the kinds BackRow knows, and keeps an addon's own", () => {
    expect([kindName("movie"), kindName("series"), kindName("anime")]).toEqual(["Movies", "Shows", "Anime"]);
  });
});

describe("categoryRows", () => {
  const row = (type: string, name: string, genres: string[] = []): CatalogRow => ({ addonId: "a", addonName: "A", type, id: name, name, genres });
  const rows = [
    row("movie", "New"),
    row("movie", "Popular", ["Action", "Anime"]),
    row("series", "Popular", ["Drama", "Anime"]),
    row("anime", "Airing now"),
  ];
  const titles = (category: Parameters<typeof categoryRows>[1]) => categoryRows(rows, category).map(rowTitle);

  it("gives movies and shows their lists, then a row per genre", () => {
    expect(categoryRows(rows, "home")).toBe(rows);
    expect(titles("movies")).toEqual(["New movies", "Popular movies", "Action"]);
    expect(titles("shows")).toEqual(["Popular shows", "Drama"]);
  });

  it("gathers anime from its own lists and from the others", () => {
    expect(titles("anime")).toEqual(["Airing now anime", "Popular anime shows", "Popular anime movies"]);
    expect(categoryRows([row("movie", "New")], "anime")).toEqual([]);
  });
});

describe("episodeToPlay", () => {
  const episode = (season: number, number: number, releasedAt: number | null = 0) =>
    ({ id: `tt1:${season}:${number}`, season, episode: number, releasedAt }) as Episode;
  const show = [episode(0, 1), episode(1, 1), episode(1, 2), episode(2, 1, 900)];

  it("starts a show at its first episode, not at the specials", () => {
    expect(episodeToPlay(show, null, 500)?.id).toBe("tt1:1:1");
    expect(episodeToPlay([episode(0, 1), episode(1, 1, 900)], null, 500)?.id).toBe("tt1:0:1");
    expect(episodeToPlay([], null)).toBeNull();
  });

  it("returns to the episode played last", () => {
    expect(episodeToPlay(show, "tt1:1:2", 500)?.id).toBe("tt1:1:2");
    expect(episodeToPlay(show, "gone", 500)?.id).toBe("tt1:1:1");
  });
});
