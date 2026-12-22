import type { PlaybackSource } from "@backrow/shared";

export function formatBytes(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(0)} MB`;
  return `${Math.round(bytes / 1e3)} KB`;
}

/** How much of a movie is on this PC (0 to 1), rounded down so only a whole one reads as finished; null when unknown. */
export function formatDownloaded(progress: number | null | undefined): string | null {
  if (progress == null) return null;
  return progress >= 1 ? "fully downloaded" : `${Math.floor(progress * 100)}% downloaded`;
}

/** Bytes per second as megabits per second, the unit people know from speed tests. */
export function formatSpeed(bytesPerSec: number): string {
  return `${((bytesPerSec * 8) / 1e6).toFixed(1)} Mbps`;
}

/** What's playing, as a file name and a short description. */
export function sourceTitle(source: PlaybackSource | null): { name: string; meta: string } | null {
  if (!source) return null;
  if (source.kind === "torrent") return { name: source.fileName, meta: `${formatBytes(source.fileSize)} · torrent` };
  if (source.kind === "file") return { name: source.fileName, meta: `${formatBytes(source.fileSize)} · from the host's PC` };
  if (source.title) return { name: source.title, meta: "from an addon" };
  let file = source.url;
  try {
    file = decodeURIComponent(new URL(source.url).pathname.split("/").pop() || source.url);
  } catch {
    /* keep the raw url */
  }
  return { name: file, meta: "direct link" };
}

/** A file name as a movie title: "Dune.Part.Two.2024.mkv" reads "Dune Part Two 2024". */
export function movieName(source: PlaybackSource | null): string | null {
  if (source?.kind === "url" && source.title) return source.title;
  const title = sourceTitle(source);
  return title ? title.name.replace(/\.[a-z0-9]+(\.[a-z0-9]+)*$/i, "").replace(/[_.]+/g, " ") : null;
}
