import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PlaybackSource, TitleStream } from "@backrow/shared";
import { playingShow, savePlayingShow, similarStream, type PlayingShow } from "./playing";

const HASH = "a".repeat(40);
const OTHER = "b".repeat(40);

beforeEach(() => {
  const kept = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => kept.get(key) ?? null,
    setItem: (key: string, value: string) => void kept.set(key, value),
  });
});

const torrent = (fileIndex: number): PlaybackSource => ({
  kind: "torrent",
  magnet: `magnet:?xt=urn:btih:${HASH}`,
  infoHash: HASH,
  fileIndex,
  fileName: "a.mkv",
  fileSize: 1,
});
const show = (episodeId: string): PlayingShow => ({ type: "series", id: "tt1", name: "Show", episodeId, from: null });

describe("playingShow", () => {
  it("tells the episodes of one torrent apart", () => {
    savePlayingShow(torrent(0), show("tt1:1:1"));
    savePlayingShow(torrent(1), show("tt1:1:2"));
    expect(playingShow(torrent(0))?.episodeId).toBe("tt1:1:1");
    expect(playingShow(torrent(1))?.episodeId).toBe("tt1:1:2");
    expect(playingShow(torrent(2))).toBeNull();
  });

  it("knows a link by its address", () => {
    savePlayingShow({ kind: "url", url: "https://films.test/1.mkv", title: "Show S01E01" }, show("tt1:1:1"));
    expect(playingShow({ kind: "url", url: "https://films.test/1.mkv" })?.name).toBe("Show");
    expect(playingShow({ kind: "url", url: "https://films.test/2.mkv" })).toBeNull();
  });
});

describe("similarStream", () => {
  const stream = (name: string, group: string | null, infoHash?: string): TitleStream => ({
    name,
    description: null,
    group,
    source: infoHash
      ? { kind: "torrent", magnet: `magnet:?xt=urn:btih:${infoHash}`, fileIndex: null, fileName: null }
      : { kind: "url", url: `https://films.test/${name}` },
  });
  const streams = [stream("720p", "low"), stream("1080p", "high"), stream("4K", "top", HASH)];
  const from = { addonId: "a", group: null, infoHash: null, name: "x" };

  it("prefers the same torrent, then the same group, then the same name", () => {
    expect(similarStream(streams, { ...from, infoHash: HASH, group: "high" })?.name).toBe("4K");
    expect(similarStream(streams, { ...from, infoHash: OTHER, group: "high", name: "720p" })?.name).toBe("1080p");
    expect(similarStream(streams, { ...from, name: "720p" })?.name).toBe("720p");
  });

  it("chooses nothing when nothing is like it", () => {
    expect(similarStream(streams, from)).toBeNull();
  });
});
