import { beforeEach, describe, expect, it, vi } from "vitest";
import type { PlaybackSource, TitleStream } from "@backrow/shared";
import { isPlaying, playingTitle, savePlaying, similarStream, type PlayingTitle } from "./playing";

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
const episode = (id: string): PlayingTitle => ({ type: "series", id, title: "Show", show: { id: "tt1", name: "Show" }, from: null });

describe("playingTitle", () => {
  it("tells the episodes of one torrent apart", () => {
    savePlaying(torrent(0), episode("tt1:1:1"));
    savePlaying(torrent(1), episode("tt1:1:2"));
    expect(playingTitle(torrent(0))?.id).toBe("tt1:1:1");
    expect(playingTitle(torrent(1))?.id).toBe("tt1:1:2");
    expect(playingTitle(torrent(2))).toBeNull();
  });

  it("knows a link by its address", () => {
    savePlaying({ kind: "url", url: "https://films.test/1.mkv", title: "Show S01E01" }, episode("tt1:1:1"));
    expect(playingTitle({ kind: "url", url: "https://films.test/1.mkv" })?.show?.name).toBe("Show");
    expect(playingTitle({ kind: "url", url: "https://films.test/2.mkv" })).toBeNull();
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

describe("isPlaying", () => {
  const from = (fileIndex: number | null, infoHash = HASH): TitleStream => ({
    name: "x",
    description: null,
    group: null,
    source: { kind: "torrent", magnet: `magnet:?xt=urn:btih:${infoHash}&tr=x`, fileIndex, fileName: null },
  });

  it("knows the torrent and the file in it", () => {
    expect(isPlaying(from(1), torrent(1))).toBe(true);
    expect(isPlaying(from(null), torrent(1))).toBe(true);
    expect(isPlaying(from(2), torrent(1))).toBe(false);
    expect(isPlaying(from(1, OTHER), torrent(1))).toBe(false);
    expect(isPlaying(from(1), { kind: "url", url: "https://films.test/1.mkv" })).toBe(false);
  });
});
