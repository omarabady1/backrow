import { describe, expect, it } from "vitest";
import { MAX_SUBTITLE_CHARS, isRoomCode, parseClientMessage } from "./protocol.js";

const ok = (value: unknown) => parseClientMessage(JSON.stringify(value));

describe("parseClientMessage: shared subtitles", () => {
  const share = {
    type: "shareSubtitle",
    id: "8628615",
    language: "ar",
    release: " Dune.2024 ",
    text: "1\n00:00:01,000 --> 00:00:02,000\nHi",
  };

  it("accepts a subtitle file well past the ordinary message size", () => {
    const big = { ...share, text: "x".repeat(200_000) };
    expect(ok(big)).toEqual({ ...big, release: "Dune.2024" });
    expect(ok({ type: "getSubtitle", id: "8628615" })).toEqual({ type: "getSubtitle", id: "8628615" });
  });

  it.each([
    { ...share, id: "abc" },
    { ...share, language: "fr" },
    { ...share, text: "" },
    { ...share, text: "x".repeat(MAX_SUBTITLE_CHARS + 1) },
    { type: "getSubtitle", id: "../x" },
  ])("rejects bad shares (%#)", (message) => {
    expect(ok(message)).toBeNull();
  });

  it("accepts files added from a PC and the host's picks", () => {
    expect(ok({ ...share, id: "u0123456789ab" })).not.toBeNull();
    expect(ok({ type: "pickSubtitle", pick: { kind: "off" } })).toEqual({ type: "pickSubtitle", pick: { kind: "off" } });
    expect(ok({ type: "pickSubtitle", pick: { kind: "file", stream: 2, extra: 1 } })).toEqual({
      type: "pickSubtitle",
      pick: { kind: "file", stream: 2 },
    });
    expect(ok({ type: "pickSubtitle", pick: { kind: "shared", id: "8628615" } })).toEqual({
      type: "pickSubtitle",
      pick: { kind: "shared", id: "8628615" },
    });
    expect(ok({ type: "shiftSubtitles", offsetSec: 0.0504 })).toEqual({ type: "shiftSubtitles", offsetSec: 0.05 });
    expect(ok({ type: "shiftSubtitles", offsetSec: 601 })).toBeNull();
    expect(ok({ type: "shiftSubtitles", offsetSec: "1" })).toBeNull();
  });

  it.each([
    { ...share, id: "u123" },
    { type: "pickSubtitle" },
    { type: "pickSubtitle", pick: { kind: "file", stream: -1 } },
    { type: "pickSubtitle", pick: { kind: "file", stream: 1.5 } },
    { type: "pickSubtitle", pick: { kind: "shared", id: "x" } },
    { type: "pickSubtitle", pick: { kind: "online", id: "1" } },
  ])("rejects bad ids and picks (%#)", (message) => {
    expect(ok(message)).toBeNull();
  });

  it("keeps other messages to the ordinary size", () => {
    expect(ok({ type: "chat", text: "hi", padding: "x".repeat(20_000) })).toBeNull();
  });
});

describe("parseClientMessage", () => {
  it("accepts valid messages", () => {
    expect(ok({ type: "ping", clientTime: 123.5 })).toEqual({ type: "ping", clientTime: 123.5 });
    expect(ok({ type: "seek", positionSec: 61.5, baseVersion: 4 })).toEqual({
      type: "seek",
      positionSec: 61.5,
      baseVersion: 4,
    });
    expect(ok({ type: "chat", text: "  hi  " })).toEqual({ type: "chat", text: "hi" });
    expect(
      ok({ type: "join", inviteToken: "abcdefgh12", memberId: "member_123", name: " Sara " }),
    ).toEqual({ type: "join", inviteToken: "abcdefgh12", memberId: "member_123", name: "Sara" });
  });

  it("keeps the title of an addon's link", () => {
    const source = { kind: "url", url: "https://films.test/charade.mkv", title: "Charade (1963)" };
    const message = { type: "setSource", rightsConfirmed: true, source };
    expect(ok({ ...message, source: { ...source, extra: 1 } })).toEqual(message);
    expect(ok({ ...message, source: { ...source, title: " " } })).toBeNull();
  });

  it("keeps what the movie is, last, as the app sends it", () => {
    const about = { type: "series", id: "tt0903747:3:7" };
    const source = { kind: "url", url: "https://films.test/a.mkv", title: "Breaking Bad S03E07", about };
    const message = { type: "setSource", rightsConfirmed: true, source };
    // A party started again compares the two as text.
    expect(JSON.stringify(ok(message))).toBe(JSON.stringify({ type: "setSource", source, rightsConfirmed: true }));
    expect(ok({ ...message, source: { ...source, about: { type: "series" } } })).toBeNull();
  });

  it("takes subtitle files from each source", () => {
    const share = { type: "shareSubtitle", language: "ar", release: "A", text: "1" };
    for (const id of ["123", "s0123456789ab", "u0123456789ab"]) expect(ok({ ...share, id })).toMatchObject({ id });
    expect(ok({ ...share, id: "x0123456789ab" })).toBeNull();
  });

  it.each([
    "not json",
    "null",
    "[]",
    '{"type":"ping"}',
    '{"type":"ping","clientTime":"1"}',
    '{"type":"nope"}',
    '{"type":"seek","positionSec":-1,"baseVersion":0}',
    '{"type":"play","positionSec":1,"baseVersion":1.5}',
    '{"type":"chat","text":"   "}',
    `{"type":"chat","text":"${"x".repeat(501)}"}`,
    '{"type":"setSource","rightsConfirmed":true,"source":{"kind":"url","url":"javascript:alert(1)"}}',
    '{"type":"setSource","rightsConfirmed":true,"source":{"kind":"url","url":"file:///c:/x.mp4"}}',
    '{"type":"setSource","source":{"kind":"url","url":"https://x.com/a.mp4"}}',
    `{"type":"setSource","rightsConfirmed":true,"source":{"kind":"torrent","magnet":"http://x","infoHash":"${"a".repeat(40)}","fileIndex":0,"fileName":"a.mp4","fileSize":1}}`,
    `{"type":"setSource","rightsConfirmed":true,"source":{"kind":"torrent","magnet":"magnet:?xt=1","infoHash":"XYZ","fileIndex":0,"fileName":"a.mp4","fileSize":1}}`,
    '{"type":"stats","stats":{"downloadBps":-1,"uploadBps":0,"progress":0,"peers":0,"bufferedSec":0}}',
    '{"type":"stats","stats":{"downloadBps":1,"uploadBps":0,"progress":2,"peers":0,"bufferedSec":0}}',
    '{"type":"join","inviteToken":"short","memberId":"member_123","name":"Sara"}',
    '{"type":"join","inviteToken":"abcdefgh12","memberId":"bad id!","name":"Sara"}',
    '{"type":"join","inviteToken":"abcdefgh12","memberId":"member_123","name":""}',
  ])("rejects %s", (raw) => {
    expect(parseClientMessage(raw)).toBeNull();
  });

  it("accepts a torrent source and stats", () => {
    const source = {
      kind: "torrent",
      magnet: "magnet:?xt=urn:btih:" + "a".repeat(40),
      infoHash: "a".repeat(40),
      fileIndex: 2,
      fileName: "Film.mp4",
      fileSize: 123456,
    };
    expect(ok({ type: "setSource", source, rightsConfirmed: true })).toEqual({
      type: "setSource",
      source,
      rightsConfirmed: true,
    });
    const stats = { downloadBps: 1e6, uploadBps: 5e4, progress: 0.5, peers: 12, bufferedSec: 31 };
    expect(ok({ type: "stats", stats })).toEqual({ type: "stats", stats });
    expect(ok({ type: "stats", stats: null })).toEqual({ type: "stats", stats: null });
  });

  it("accepts a file on the host's PC as the source, and each member's copy", () => {
    const source = { kind: "file", fileName: "Film.mkv", fileSize: 4e9, durationSec: 7200.5 };
    expect(ok({ type: "setSource", source, rightsConfirmed: false })).toEqual({ type: "setSource", source, rightsConfirmed: false });
    expect(ok({ type: "setSource", source: { ...source, durationSec: null }, rightsConfirmed: false })).not.toBeNull();
    expect(ok({ type: "setSource", source: { ...source, durationSec: -1 }, rightsConfirmed: false })).toBeNull();
    expect(ok({ type: "copy", copy: { own: true, durationSec: 7204 } })).toEqual({ type: "copy", copy: { own: true, durationSec: 7204 } });
    expect(ok({ type: "copy", copy: null })).toEqual({ type: "copy", copy: null });
    expect(ok({ type: "copy", copy: { own: "yes", durationSec: null } })).toBeNull();
  });

  it("drops unknown fields", () => {
    expect(ok({ type: "ping", clientTime: 1, extra: true })).toEqual({ type: "ping", clientTime: 1 });
  });
});

it("recognises room codes", () => {
  expect(isRoomCode("K7PQ2M")).toBe(true);
  expect(isRoomCode("k7pq2m")).toBe(false);
  expect(isRoomCode("K7PQ2O")).toBe(false);
  expect(isRoomCode("K7PQ2")).toBe(false);
});
