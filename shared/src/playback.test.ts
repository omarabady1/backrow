import { describe, expect, it } from "vitest";
import { expectedPosition, type PlaybackState } from "./playback.js";

const base: PlaybackState = {
  status: "playing",
  positionSec: 100,
  updatedAt: 10_000,
  version: 3,
  source: { url: "https://example.com/a.mp4" },
  lastAction: null,
};

describe("expectedPosition", () => {
  it("advances while playing", () => {
    expect(expectedPosition(base, 12_500)).toBe(102.5);
  });
  it("holds still otherwise", () => {
    for (const status of ["paused", "waiting", "idle"] as const) {
      expect(expectedPosition({ ...base, status }, 99_999)).toBe(100);
    }
  });
  it("never goes backwards when clocks disagree slightly", () => {
    expect(expectedPosition(base, 9_900)).toBe(100);
  });
});
