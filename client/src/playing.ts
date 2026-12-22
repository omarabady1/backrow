import type { Episode, PlaybackSource, TitleStream } from "@backrow/shared";
import { movieKey } from "./ownCopies";

// Which title a room's movie is, kept on the PC that chose it, so the player can offer its other
// sources and a show's other episodes. The room itself only knows the file or link.

/** A movie or episode to watch: type and id as addons know it, and the name the room shows. */
export interface Watch {
  type: string;
  id: string;
  title: string;
  /** The show an episode belongs to. */
  show?: { id: string; name: string };
}

/** Where a source came from, to offer the same for the next one. */
export interface PickedFrom {
  addonId: string;
  group: string | null;
  infoHash: string | null;
  name: string;
}

export interface PlayingTitle extends Omit<Watch, "id"> {
  /** Null for a file of the person's own from a show's page: it could be any of the episodes. */
  id: string | null;
  /** Null for a file of the person's own. */
  from: PickedFrom | null;
}

const KEY = "backrow.titles";
/** Rooms can be started again later, but not forever. */
const MAX_KEPT = 200;

const keyOf = (source: PlaybackSource) => (source.kind === "url" ? `u:${source.url}` : movieKey(source)!);

function kept(): [string, PlayingTitle][] {
  try {
    const all: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(all) ? (all as [string, PlayingTitle][]) : [];
  } catch {
    return [];
  }
}

export function savePlaying(source: PlaybackSource, title: PlayingTitle): void {
  const key = keyOf(source);
  try {
    localStorage.setItem(KEY, JSON.stringify([[key, title], ...kept().filter(([k]) => k !== key)].slice(0, MAX_KEPT)));
  } catch {
    // Storage full or blocked: the player offers no episodes or other sources this time.
  }
}

/** The title a room's movie is, when it was chosen on this PC. */
export function playingTitle(source: PlaybackSource): PlayingTitle | null {
  const key = keyOf(source);
  return kept().find(([k]) => k === key)?.[1] ?? null;
}

export const infoHashOf = (stream: TitleStream): string | null =>
  stream.source.kind === "torrent" ? (/btih:([0-9a-f]{40})/i.exec(stream.source.magnet)?.[1]?.toLowerCase() ?? null) : null;

/** Whether an addon's source is the very one the room plays. */
export function isPlaying(stream: TitleStream, source: PlaybackSource): boolean {
  if (stream.source.kind === "url") return source.kind === "url" && source.url === stream.source.url;
  if (source.kind !== "torrent" || infoHashOf(stream) !== source.infoHash) return false;
  return stream.source.fileIndex === null || stream.source.fileIndex === source.fileIndex;
}

/** The source most like the last one: in the same torrent, else of the addon's same group, else by the same name. */
export function similarStream(streams: TitleStream[], from: PickedFrom): TitleStream | null {
  return (
    streams.find((s) => from.infoHash !== null && infoHashOf(s) === from.infoHash) ??
    streams.find((s) => from.group !== null && s.group === from.group) ??
    streams.find((s) => s.name === from.name) ??
    null
  );
}

/** "S01E02", the way subtitle search knows episodes. */
export const episodeCode = (e: Episode): string =>
  `S${String(e.season).padStart(2, "0")}E${String(e.episode).padStart(2, "0")}`;
