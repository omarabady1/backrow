// The room's playback state. The app follows it by the rules in rust/src/sync.rs.

export type PlaybackStatus = "idle" | "playing" | "paused" | "waiting";

/** empty: the room paused itself when the last person left. */
export type ActionKind = "play" | "pause" | "seek" | "stop" | "source" | "wait" | "resume" | "empty";

export interface LastAction {
  kind: ActionKind;
  /** Null for actions the room takes by itself, such as waiting for a buffering member. */
  memberId: string | null;
  name: string | null;
  positionSec: number;
}

/** A movie, show or episode as addons know it: tt0056923, or tt0903747:3:7 for season 3, episode 7. */
export interface TitleRef {
  type: string;
  id: string;
}

/**
 * What the room is watching: a direct video URL, one file inside a torrent, or a movie file on
 * the host's PC with no torrent (everyone else plays their own copy of it).
 */
export type PlaybackSource =
  | {
      kind: "url";
      url: string;
      /** The movie's or episode's name, when the link came from an addon rather than being pasted. */
      title?: string;
      about?: TitleRef;
    }
  | {
      kind: "torrent";
      magnet: string;
      infoHash: string;
      fileIndex: number;
      fileName: string;
      fileSize: number;
      /** What it is, when it was picked while browsing, so everyone's subtitle search knows the episode. */
      about?: TitleRef;
    }
  | {
      kind: "file";
      fileName: string;
      fileSize: number;
      /** The host's copy's length, for friends to compare theirs with; null when it couldn't be read. */
      durationSec: number | null;
      about?: TitleRef;
    };

export interface PlaybackState {
  /** idle: stopped, back in the lobby. waiting: paused for everyone while someone buffers. */
  status: PlaybackStatus;
  /** Position at updatedAt. */
  positionSec: number;
  /** Server time (ms) when positionSec was true. */
  updatedAt: number;
  /** Bumped on every change, so stale actions can be recognised. */
  version: number;
  source: PlaybackSource | null;
  lastAction: LastAction | null;
}

/** Where playback should be at serverNow (ms, server clock). */
export function expectedPosition(state: PlaybackState, serverNow: number): number {
  if (state.status !== "playing") return state.positionSec;
  return state.positionSec + Math.max(0, serverNow - state.updatedAt) / 1000;
}
