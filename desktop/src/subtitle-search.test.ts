import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { parseReleaseName, type Episode, type TitleCard, type TitleDetails } from "@backrow/shared";
import { SubtitleSearch, countingShift, identify, type TitleLookup } from "./subtitle-search.js";
import { OpenSubtitles, searchQuery } from "./subtitles.js";

const card = (id: string, name: string, year: string | null, type = "series"): TitleCard => ({
  type, id, name, year, poster: null, background: null, logo: null, description: null,
});
/** seasons: how many episodes each has, from season 1. */
const show = (base: TitleCard, genres: string[], seasons: number[], names: Record<string, string> = {}): TitleDetails => ({
  ...base,
  runtime: null, imdbRating: null, genres, directors: [], cast: [], addonName: "Cinemeta",
  episodes: [
    { id: `${base.id}:0:1`, season: 0, episode: 1, name: "Special", releasedAt: null, overview: null, thumbnail: null },
    ...seasons.flatMap((count, s) =>
      Array.from({ length: count }, (_, e): Episode => {
        const id = `${base.id}:${s + 1}:${e + 1}`;
        return { id, season: s + 1, episode: e + 1, name: names[`${s + 1}:${e + 1}`] ?? null, releasedAt: null, overview: null, thumbnail: null };
      }),
    ),
  ],
});

const LIVE = card("tt11737520", "One Piece", "2023");
const ANIME = card("tt0388629", "One Piece", "1999");
const SHOWS = [
  show(LIVE, ["Adventure"], [8, 8]),
  // 100 episodes in all; the site's own count is one ahead from season 2 on.
  show(ANIME, ["Animation"], [8, 22, 70], {
    "3:39": "Punch Forward - Warriors Return",
    "3:40": "Luffy's Peak - Attained! Gear Five!",
  }),
];
const FILMS = [card("tt0056923", "Charade", "1963", "movie"), card("tt0000002", "Charade", "1953", "movie")];
const titles: TitleLookup = {
  findTitles: async (type, name) => (type === "movie" ? FILMS : [LIVE, ANIME]).filter((c) => c.name.toLowerCase() === name.toLowerCase()),
  details: async (_type, id) => {
    const found = SHOWS.find((s) => s.id === id);
    if (!found) throw new Error("no such title");
    return found;
  },
};
const about = (id: string, type = "series") => ({ type, id });

describe("identify", () => {
  const find = (fileName: string, ref: { type: string; id: string } | null = null) => identify(titles, parseReleaseName(fileName), ref);

  it("goes by what was picked while browsing", async () => {
    expect(await find("anything.mkv", about("tt0056923", "movie"))).toMatchObject({ imdbId: "tt0056923", episode: null });
    expect(await find("anything.mkv", about("tt0388629:1:5"))).toMatchObject({ episode: { season: 1, episode: 5 }, other: null });
    expect(await find("x.mkv", about("tt0388629:2:3"))).toMatchObject({ episode: { season: 2, episode: 3 }, other: { season: 1, episode: 11 } });
  });

  it("trusts the full count in the file's name over its own counting", async () => {
    expect(await find("[X] One Piece - 71 [1080p].mkv", about("tt0388629:3:40"))).toMatchObject({
      other: { season: 1, episode: 71 },
      countedNames: null,
    });
  });

  it("takes the episode from the file's name when only the show is known", async () => {
    expect(await find("One Piece S02E03.mkv", about("tt0388629"))).toMatchObject({ episode: { season: 2, episode: 3 } });
    expect(await find("One.Piece.E31.mkv", about("tt0388629"))).toMatchObject({
      episode: { season: 1, episode: 31 },
      other: { season: 3, episode: 1 },
    });
    expect(await find("no numbers.mkv", about("tt0388629"))).toBeNull();
  });

  it("finds a title from the file's name alone", async () => {
    expect(await find("Charade.1953.1080p.mkv")).toMatchObject({ imdbId: "tt0000002" });
    // Only the anime has that many episodes, and only it is released by "[Group]".
    expect(await find("One.Piece.E60.mkv")).toMatchObject({ imdbId: "tt0388629" });
    expect(await find("[X] One Piece - 05.mkv")).toMatchObject({ imdbId: "tt0388629" });
    expect(await find("One.Piece.S01E05.mkv")).toMatchObject({ imdbId: "tt11737520" });
    expect(await find("Unheard Of S01E01.mkv")).toBeNull();
  });
});

describe("searchQuery", () => {
  it("asks for the exact episode, parts in alphabetical order", async () => {
    const name = parseReleaseName("One Piece S02E03.mkv");
    expect(searchQuery(name, await identify(titles, name, about("tt0388629")))).toBe(
      "episode_number=3&languages=ar,en&parent_imdb_id=388629&season_number=2",
    );
    expect(searchQuery(name, null)).toBe("episode_number=3&languages=ar,en&query=one+piece&season_number=2");
    expect(searchQuery(parseReleaseName("Charade (1963).mkv"), null)).toBe("languages=ar,en&query=charade&year=1963");
  });
});

describe("SubtitleSearch", () => {
  const SITE = "https://opensubtitles-v3.strem.io/subtitles";
  const SRT = "1\n00:00:01,000 --> 00:00:02,000\nHello\n";
  const file = (n: number, lang: string, movieReleaseName: string, more = {}) => ({
    id: String(n), url: `https://files.test/${n}`, lang, m: "i", movieReleaseName, subtitleFileName: `${n}.srt`, ...more,
  });
  let dir: string;
  let web: Record<string, unknown>;
  let asked: string[];
  const fetchFn = async (url: string) => {
    asked.push(url);
    if (!(url in web)) throw new TypeError("fetch failed");
    const body = web[url];
    return new Response(typeof body === "string" ? body : JSON.stringify(body));
  };
  const noFile = async () => { throw new Error("no file"); };
  const open = (readBytes: ConstructorParameters<typeof SubtitleSearch>[3] = noFile) =>
    new SubtitleSearch(titles, new OpenSubtitles(null, "test"), dir, readBytes, fetchFn);

  beforeEach(async () => {
    dir = await mkdtemp(join(tmpdir(), "backrow-subs-"));
    asked = [];
    web = {};
  });
  afterEach(() => rm(dir, { recursive: true, force: true }));

  it("puts the closest release first and wrongly named episodes last", async () => {
    web[`${SITE}/series/tt0388629:1:5.json`] = {
      subtitles: [
        file(1, "eng", "Show.S01E06.WEB-GRP"),
        file(2, "eng", "Show.S01E05.BluRay.x264-OTHER"),
        file(3, "eng", "Show.S01E05.WEB.x264-GRP"),
        file(4, "ara", "Show S01E05"),
        file(5, "fre", "Show.S01E05.WEB.x264-GRP"),
        file(6, "eng", "Styled", { subtitleFileName: "6.ass" }),
        null,
      ],
    };
    const results = await open().search("Show.S01E05.1080p.WEB.H264-GRP.mkv", null, about("tt0388629:1:5"));
    expect(results.map((r) => [r.language, r.release, r.filedAs])).toEqual([
      ["ar", "Show S01E05", null],
      ["en", "Show.S01E05.WEB.x264-GRP", null],
      ["en", "Show.S01E05.BluRay.x264-OTHER", null],
      ["en", "Show.S01E06.WEB-GRP", "S01E06"],
    ]);
  });

  it("asks by the full count for a language that has none, corrected by the episodes' names", async () => {
    // Counting gives 70, but the site is one ahead there: its episode 71 is this one.
    web[`${SITE}/series/tt0388629:3:40.json`] = { subtitles: [file(1, "ara", "One Piece")] };
    web[`${SITE}/series/tt0388629:1:70.json`] = {
      subtitles: [file(2, "eng", "One Piece 70"), file(3, "fre", "One.Piece.70.Punch.Forward.Warriors.Return")],
    };
    web[`${SITE}/series/tt0388629:1:71.json`] = {
      subtitles: [file(4, "eng", "One.Piece.71.Luffy's.Peak.Attained!.Gear.Five"), file(5, "ara", "One Piece 71"), file(6, "eng", "One Piece - 171")],
    };
    const results = await open().search("x.mkv", null, about("tt0388629:3:40"));
    expect(results.map((r) => [r.language, r.release, r.filedAs])).toEqual([
      ["ar", "One Piece", null],
      ["en", "One.Piece.71.Luffy's.Peak.Attained!.Gear.Five", "episode 71"],
    ]);
  });

  it("keeps its own count unless at least two files disagree", () => {
    const names = ["Alpha Bravo", "Charlie Delta", "Echo Foxtrot", null];
    expect(countingShift([{ number: 2, names: ["Show 2 Charlie Delta"] }], names)).toBe(0);
    expect(countingShift([{ number: 3, names: ["Show 3 Charlie Delta"] }], names)).toBe(0);
    expect(countingShift([{ number: 3, names: ["Show 3 Charlie Delta", "charlie.delta"] }], names)).toBe(1);
    expect(countingShift([{ number: 3, names: [] }], names)).toBe(0);
  });

  it("sends the file's fingerprint and marks files made for it", async () => {
    const readBytes = async () => ({ bytes: Buffer.alloc(64 * 1024), fileLength: 1_000_000 });
    web[`${SITE}/movie/tt0056923/videoHash=00000000000f4240&videoSize=1000000.json`] = {
      subtitles: [file(1, "eng", "Charade 1963 WEB"), file(2, "eng", "Charade", { m: "h" })],
    };
    const results = await open(readBytes).search("Charade.WEB.mkv", { infoHash: "a".repeat(40), fileIndex: 0 }, about("tt0056923", "movie"));
    expect(results.map((r) => r.matchesFile)).toEqual([true, false]);
  });

  it("says what went wrong when nothing could be asked, and nothing when there's simply none", async () => {
    await expect(open().search("x.mkv", null, about("tt0056923", "movie"))).rejects.toThrow(/Subtitle search failed/);
    web[`${SITE}/movie/tt0056923.json`] = { subtitles: [] };
    expect(await open().search("x.mkv", null, about("tt0056923", "movie"))).toEqual([]);
  });

  it("downloads a result once and keeps it", async () => {
    web[`${SITE}/movie/tt0056923.json`] = { subtitles: [file(1, "eng", "Charade"), file(2, "eng", "Broken")] };
    web["https://files.test/1"] = SRT;
    web["https://files.test/2"] = "<html>Sorry</html>";
    const search = open();
    const [good, broken] = await search.search("x.mkv", null, about("tt0056923", "movie"));
    expect(await search.download(good!.id)).toBe(SRT);
    expect(await open().download(good!.id)).toBe(SRT);
    expect(asked.filter((u) => u.startsWith("https://files.test/"))).toEqual(["https://files.test/1"]);
    await expect(search.download(broken!.id)).rejects.toThrow(/can't read/);
    await expect(open().download(`s${"0".repeat(12)}`)).rejects.toThrow(/again/);
  });
});
