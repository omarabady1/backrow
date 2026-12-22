import type { TorrentInfo } from "@backrow/shared";

type TorrentFile = TorrentInfo["files"][number];

const VIDEO_FILE = /\.(mp4|m4v|webm|mkv|mov|avi)$/i;

export const isVideoFile = (file: TorrentFile): boolean => VIDEO_FILE.test(file.name);

/** The file an addon means: the one it numbers or names, else the biggest video. */
export function chooseFile(
  files: TorrentFile[],
  { fileIndex, fileName }: { fileIndex: number | null; fileName: string | null },
): TorrentFile | null {
  const videos = files.filter(isVideoFile);
  const named = fileName?.toLowerCase();
  return (
    videos.find((f) => f.index === fileIndex) ??
    videos.find((f) => named && f.name.toLowerCase().split(/[\\/]/).pop() === named) ??
    [...videos].sort((a, b) => b.length - a.length)[0] ??
    null
  );
}
