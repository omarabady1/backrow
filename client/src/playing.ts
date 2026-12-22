import type { Episode, PlaybackSource, TitleStream } from "@backrow/shared";
import { movieKey } from "./ownCopies";

// Which show and episode a room's movie is, kept on the PC that chose it, so the player can offer
// the show's other episodes. The room itself only knows the file or link.

/** Where an episode came from, to offer the same for the next one. */
export interface PickedFrom {
  addonId: string;
  group: string | null;
  infoHash: string | null;
  name: string;
}

export interface PlayingShow {
  type: string;
  id: string;
  name: string;
  /** Null when the person played a file of their own from the show's page. */
  episodeId: string | null;
  from: PickedFrom | null;
}

const KEY = "backrow.shows";
/** Rooms can be started again later, but not forever. */
const MAX_KEPT = 200;

const keyOf = (source: PlaybackSource) => (source.kind === "url" ? `u:${source.url}` : movieKey(source)!);

function kept(): [string, PlayingShow][] {
  try {
    const all: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(all) ? (all as [string, PlayingShow][]) : [];
  } catch {
    return [];
  }
}

export function savePlayingShow(source: PlaybackSource, show: PlayingShow): void {
  const key = keyOf(source);
  try {
    localStorage.setItem(KEY, JSON.stringify([[key, show], ...kept().filter(([k]) => k !== key)].slice(0, MAX_KEPT)));
  } catch {
    // Storage full or blocked: the player shows no episodes this time.
  }
}

/** The show a room's movie belongs to, when it was chosen on this PC. */
export function playingShow(source: PlaybackSource): PlayingShow | null {
  const key = keyOf(source);
  return kept().find(([k]) => k === key)?.[1] ?? null;
}

export const infoHashOf = (stream: TitleStream): string | null =>
  stream.source.kind === "torrent" ? (/btih:([0-9a-f]{40})/i.exec(stream.source.magnet)?.[1]?.toLowerCase() ?? null) : null;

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
