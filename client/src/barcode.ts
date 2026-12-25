/** Which of a digit's five bars are wide, in the Interleaved 2 of 5 code that tickets use. */
const WIDE = ["00110", "10001", "01001", "11000", "00101", "10100", "01100", "00011", "10010", "01010"];
const WIDE_WIDTH = 3;

export interface Bar {
  x: number;
  width: number;
}

/** A real barcode for an even number of digits: its bars, and how wide it is in total. */
export function barcode(digits: string): { bars: Bar[]; width: number } {
  // Bars and the gaps between them take turns. The first digit of a pair is in the bars, the second in the gaps.
  const widths = [1, 1, 1, 1];
  for (let i = 0; i < digits.length; i += 2) {
    const inBars = WIDE[Number(digits[i])]!;
    const inGaps = WIDE[Number(digits[i + 1])]!;
    for (let j = 0; j < 5; j++) {
      widths.push(inBars[j] === "1" ? WIDE_WIDTH : 1, inGaps[j] === "1" ? WIDE_WIDTH : 1);
    }
  }
  widths.push(WIDE_WIDTH, 1, 1);

  const bars: Bar[] = [];
  let x = 0;
  widths.forEach((width, i) => {
    if (i % 2 === 0) bars.push({ x, width });
    x += width;
  });
  return { bars, width: x };
}

/** A room's six letters and digits as a number a barcode can hold, two digits for each. */
export function roomDigits(code: string): string {
  return [...code].map((c) => String(parseInt(c, 36)).padStart(2, "0")).join("");
}
