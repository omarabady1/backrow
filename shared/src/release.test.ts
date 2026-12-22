import { describe, expect, it } from "vitest";
import { parseReleaseName, releaseFit, releaseLabel } from "./release.js";

const read = (fileName: string) => {
  const { title, year, season, episode } = parseReleaseName(fileName);
  return [title, year, season, episode];
};

describe("parseReleaseName", () => {
  it("reads movies", () => {
    expect(read("Dune.Part.Two.2024.2160p.WEB-DL.DDP5.1.mkv")).toEqual(["Dune Part Two", 2024, null, null]);
    expect(read("Movies/The Matrix (1999) [1080p]/The.Matrix.1999.mp4")).toEqual(["The Matrix", 1999, null, null]);
    expect(read("1917.2019.1080p.BluRay.x264.mkv")).toEqual(["1917", 2019, null, null]);
    expect(read("Big_Buck_Bunny_1080p_h264.mov")).toEqual(["Big Buck Bunny", null, null, null]);
    expect(read("Charade (1963)")).toEqual(["Charade", 1963, null, null]);
  });

  it("reads episodes of shows", () => {
    expect(read("Severance S02E04 1080p WEB h264.mkv")).toEqual(["Severance", null, 2, 4]);
    expect(read("The.Last.of.Us.2023.S01E03.1080p.WEB.mkv")).toEqual(["The Last of Us", 2023, 1, 3]);
    expect(read("Breaking Bad - 03x07 - One Minute.avi")).toEqual(["Breaking Bad", null, 3, 7]);
    expect(read("Naruto Shippuden Season 1 Episode 12.mkv")).toEqual(["Naruto Shippuden", null, 1, 12]);
  });

  it("reads anime, with the group in front and numbers of their own", () => {
    expect(read("[SubsPlease] Sousou no Frieren - 05 (1080p) [A1B2C3D4].mkv")).toEqual(["Sousou no Frieren", null, null, 5]);
    expect(read("[Erai-raws] Jujutsu Kaisen 2nd Season - 13 [1080p][Multiple Subtitle].mkv")).toEqual(["Jujutsu Kaisen", null, 2, 13]);
    expect(read("[Group] Some Show S2 - 03v2 [720p].mkv")).toEqual(["Some Show", null, 2, 3]);
    expect(read("[Group] Death Note 25 [720p].mkv")).toEqual(["Death Note", null, null, 25]);
    expect(read("One.Piece.E1071.1080p.WEB.mkv")).toEqual(["One Piece", null, null, 1071]);
    expect(read("Attack on Titan - 87.mkv")).toEqual(["Attack on Titan", null, null, 87]);
  });

  it("labels what it read", () => {
    expect(releaseLabel(parseReleaseName("Severance.S02E04.mkv"))).toBe("Severance S02E04");
    expect(releaseLabel(parseReleaseName("[X] Frieren - 05.mkv"))).toBe("Frieren episode 5");
    expect(releaseLabel(parseReleaseName("Charade (1963)"))).toBe("Charade (1963)");
  });
});

describe("releaseFit", () => {
  const video = "Severance.S02E04.1080p.WEB.H264-SuccessfulCrab.mkv";
  it("puts the same group first, then the same kind of source", () => {
    const group = releaseFit(video, "Severance.S02E04.720p.WEB.H264-SuccessfulCrab");
    const web = releaseFit(video, "Severance.S02E04.720p.ATVP.WEB-DL.DDP5.1.H.264-NTb");
    const unknown = releaseFit(video, "Severance 2x04");
    const disc = releaseFit(video, "Severance.S02E04.1080p.BluRay.x264-GRP");
    expect([group > web, web > unknown, unknown > disc]).toEqual([true, true, true]);
  });

  it("knows an anime group in front of the name", () => {
    expect(releaseFit("[HorribleSubs] Naruto - 167 [720p].mkv", "[HorribleSubs] Naruto - 167")).toBeGreaterThan(
      releaseFit("[HorribleSubs] Naruto - 167 [720p].mkv", "Naruto 167 WEB-DL"),
    );
  });
});
