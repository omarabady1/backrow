import { describe, expect, it } from "vitest";
import { chooseFile } from "./torrentFiles";

const files = [
  { index: 0, name: "Show/readme.txt", length: 900 },
  { index: 1, name: "Show/E01.mkv", length: 100 },
  { index: 2, name: "Show/E02.mkv", length: 200 },
];

describe("chooseFile", () => {
  it("takes the file the addon numbers, then the one it names, then the biggest video", () => {
    expect(chooseFile(files, { fileIndex: 1, fileName: "E02.mkv" })?.index).toBe(1);
    expect(chooseFile(files, { fileIndex: 0, fileName: "e01.mkv" })?.index).toBe(1);
    expect(chooseFile(files, { fileIndex: null, fileName: null })?.index).toBe(2);
    expect(chooseFile(files.slice(0, 1), { fileIndex: 0, fileName: null })).toBeNull();
  });
});
