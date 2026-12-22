import { describe, expect, it } from "vitest";
import { kindName, rowTitle } from "./catalog";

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
