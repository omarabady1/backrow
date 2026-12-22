import { describe, expect, it } from "vitest";
import { activeCues, guessLanguage, lineDirection, parseSubtitles } from "./subtitles.js";

describe("guessLanguage", () => {
  const srt = (line: string) => `1\n00:00:01,000 --> 00:00:02,000\n${line}\n`;
  it("goes by the script most of the text is in", () => {
    expect(guessLanguage(parseSubtitles(srt("مرحبا بك يا Paul")))).toBe("ar");
    expect(guessLanguage(parseSubtitles(srt("Hello there, مرحبا")))).toBe("en");
    expect(guessLanguage([])).toBe("en");
  });
});

const SRT = `\uFEFF1
00:00:01,000 --> 00:00:03,500
Hello <b>there</b>.
<i>Off screen</i> and on.

2
00:00:05,000 --> 00:00:06,000
{\\an8}Top line &amp; more

3
00:00:02,000 --> 00:00:04,000
Overlap
`;

const VTT = `WEBVTT

intro
00:01.250 --> 00:02.000 align:start
مرحبا

01:00:00.000 --> 01:00:01.000
<c.yellow>Late</c>
`;

describe("parseSubtitles", () => {
  it("reads SRT with italics, dropped tags and entities, sorted by start", () => {
    const cues = parseSubtitles(SRT);
    expect(cues.map((c) => c.startSec)).toEqual([1, 2, 5]);
    expect(cues[0]!.lines).toEqual([
      [{ text: "Hello there.", italic: false }],
      [
        { text: "Off screen", italic: true },
        { text: " and on.", italic: false },
      ],
    ]);
    expect(cues[2]!.lines).toEqual([[{ text: "Top line & more", italic: false }]]);
    expect(cues.map((c) => c.top)).toEqual([false, false, true]);
  });

  it("reads WebVTT, with short timestamps and cue settings", () => {
    const cues = parseSubtitles(VTT);
    expect(cues).toEqual([
      { startSec: 1.25, endSec: 2, lines: [[{ text: "مرحبا", italic: false }]], top: false },
      { startSec: 3600, endSec: 3601, lines: [[{ text: "Late", italic: false }]], top: false },
    ]);
  });
});

describe("activeCues", () => {
  const cues = parseSubtitles(SRT);
  it("finds every cue showing at a time", () => {
    expect(activeCues(cues, 0.5)).toEqual([]);
    expect(activeCues(cues, 1).map((c) => c.startSec)).toEqual([1]);
    expect(activeCues(cues, 2.5).map((c) => c.startSec)).toEqual([1, 2]);
    expect(activeCues(cues, 4.5)).toEqual([]);
    expect(activeCues(cues, 5.5).map((c) => c.startSec)).toEqual([5]);
  });
});

describe("lineDirection", () => {
  it("lays out Arabic lines written punctuation-first left to right", () => {
    expect(lineDirection(".سجل الإمبراطورية")).toBe("ltr");
    expect(lineDirection("- !مرحبا")).toBe("ltr");
  });

  it("lets other lines follow their own letters", () => {
    expect(lineDirection("سجل الإمبراطورية.")).toBe("auto");
    expect(lineDirection("...and then")).toBe("auto");
    expect(lineDirection("Hello")).toBe("auto");
  });
});
