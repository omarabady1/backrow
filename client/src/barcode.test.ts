import { describe, expect, it } from "vitest";
import { barcode } from "./barcode";

/** The barcode as printed: # for a bar, a space for a gap. */
const printed = (digits: string) => {
  const { bars, width } = barcode(digits);
  return Array.from({ length: width }, (_, x) => (bars.some((bar) => x >= bar.x && x < bar.x + bar.width) ? "#" : " ")).join("");
};

describe("barcode", () => {
  it("draws the start, a pair of digits woven together, and the end", () => {
    // 1 is wide-narrow-narrow-narrow-wide in the bars, 2 is narrow-wide-narrow-narrow-wide in the gaps.
    expect(printed("12")).toBe("# # " + "### #   # # ###   " + "### #");
  });

  it("is as wide for every code, so the ticket doesn't move while typing", () => {
    expect(barcode("00000000").width).toBe(barcode("12345678").width);
  });
});
