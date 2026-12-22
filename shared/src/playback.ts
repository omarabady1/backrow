// The room's playback state and the math every client uses to follow it.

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

export const DRIFT_IGNORE_SEC = 0.3;
export const DRIFT_SEEK_SEC = 2;
export const CATCH_UP_RATE = 1.05;
export const SLOW_DOWN_RATE = 0.95;

export type DriftCorrection = { kind: "none" } | { kind: "rate"; rate: number } | { kind: "seek" };

/**
 * What a playing client should do about the gap between its player and the room.
 * Under 0.3 s: nothing. 0.3 to 2 s: nudge the playback rate. Over 2 s: seek.
 */
export function driftCorrection(expectedSec: number, actualSec: number): DriftCorrection {
  const drift = actualSec - expectedSec;
  const size = Math.abs(drift);
  if (size < DRIFT_IGNORE_SEC) return { kind: "none" };
  if (size > DRIFT_SEEK_SEC) return { kind: "seek" };
  return { kind: "rate", rate: drift < 0 ? CATCH_UP_RATE : SLOW_DOWN_RATE };
}

/**
 * Estimates the server clock from ping/pong round trips, NTP style:
 * among recent samples, trust the one with the shortest round trip.
 */
export class ClockSync {
  private samples: { roundTrip: number; offset: number }[] = [];

  constructor(private readonly keep = 8) {}

  /** All times in ms. clientSent and clientReceived come from the same client clock. */
  addSample(clientSent: number, serverTime: number, clientReceived: number): void {
    const roundTrip = clientReceived - clientSent;
    if (roundTrip < 0) return;
    this.samples.push({ roundTrip, offset: serverTime - (clientSent + clientReceived) / 2 });
    if (this.samples.length > this.keep) this.samples.shift();
  }

  get ready(): boolean {
    return this.samples.length > 0;
  }

  /** server clock minus client clock, in ms. */
  get offset(): number {
    let best = this.samples[0];
    for (const s of this.samples) if (best && s.roundTrip < best.roundTrip) best = s;
    return best?.offset ?? 0;
  }

  get roundTrip(): number | null {
    return this.samples.length ? Math.min(...this.samples.map((s) => s.roundTrip)) : null;
  }
}

/**
 * How a person's own copy of the movie lines up with the room's time. The room runs on the
 * reference copy's clock (the torrent's file, or the host's); this copy's time is
 * roomTime * scale - delaySec. scale is below 1 for a PAL copy, which runs 4% fast.
 */
export interface CopyTiming {
  scale: number;
  /** Positive: this copy is held back (it shows things that much later than it otherwise would). */
  delaySec: number;
}

export const SAME_TIMING: CopyTiming = { scale: 1, delaySec: 0 };

/** The timing nudge moves in these steps, up to this far either way. */
export const DELAY_STEP_SEC = 0.5;
export const MAX_DELAY_SEC = 600;

/**
 * Frame-rate speed-ups between releases of one film: a 23.976 or 24 fps film released at 25 fps
 * (PAL) plays 4% faster, so it is shorter by this ratio (or longer, the other way round).
 */
const SPEED_RATIOS = [24000 / 1001 / 25, 24 / 25].flatMap((r) => [r, 1 / r]);
/** Lengths within this share of a speed-up ratio count as that speed-up (trims and logos aside). */
const SPEED_TOLERANCE = 0.003;

/** The scale for a copy of this length against the reference's: 1 unless it's a frame-rate speed-up. */
export function speedScale(copySec: number, referenceSec: number): number {
  if (!(copySec > 0) || !(referenceSec > 0)) return 1;
  const ratio = copySec / referenceSec;
  let best = 1;
  for (const r of SPEED_RATIOS) if (Math.abs(ratio - r) < Math.abs(ratio - best)) best = r;
  return Math.abs(ratio - best) < SPEED_TOLERANCE ? best : 1;
}

/** A copy's length gap from the reference after any speed-up, in seconds (positive: longer). */
export function lengthGap(copySec: number, referenceSec: number, scale: number): number {
  return copySec - referenceSec * scale;
}

/** Gaps under this are the same cut, give or take a frame or the container's rounding. */
export const SAME_LENGTH_SEC = 1;

/** 41:10, or 1:02:03 past an hour. */
export function formatTime(totalSec: number): string {
  const s = Math.max(0, Math.floor(totalSec));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}
