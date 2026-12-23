// Messages between the web app and a room, over one WebSocket at /ws/<ROOM_CODE>.
// The server owns one playback state per room; clients send actions and follow its broadcasts.

import type { SubtitleLanguage } from "./desktop.js";
import type { PlaybackSource, PlaybackState, TitleRef } from "./playback.js";

export const PROTOCOL_VERSION = 5;

/** Apps ping the room this often, so each side can tell when the other has gone quiet. */
export const PING_INTERVAL_MS = 10_000;

/** Max size of one incoming message, in bytes. A shared subtitle file may be bigger. */
export const MAX_MESSAGE_BYTES = 16 * 1024;
/** Max size of a message that shares a subtitle file with the room. */
export const MAX_SUBTITLE_MESSAGE_BYTES = 600 * 1024;
/** Max length of one shared subtitle file (a feature film's SRT is usually 50 to 150 KB). */
export const MAX_SUBTITLE_CHARS = 512 * 1024;
export const MAX_RELEASE_LENGTH = 300;
/** The room keeps this many shared subtitle files per movie; the oldest goes first. */
export const MAX_SHARED_SUBTITLES = 12;
export const MAX_NAME_LENGTH = 32;
export const MAX_CHAT_LENGTH = 500;
export const MAX_URL_LENGTH = 2048;
export const MAX_MAGNET_LENGTH = 8192;
export const MAX_FILE_NAME_LENGTH = 512;
/** A title as an addon gives it, with its year or episode number. */
export const MAX_TITLE_LENGTH = 340;
export const MAX_TITLE_ID_LENGTH = 300;
export const MAX_MEMBERS = 8;
/** A room stays open this long after the last person leaves, so friends can come back to it. */
export const ROOM_KEEP_MS = 7 * 24 * 60 * 60_000;

/** Room codes: 6 characters, no look-alikes (0/O, 1/I/L). */
export const ROOM_CODE_ALPHABET = "23456789ABCDEFGHJKMNPQRSTUVWXYZ";
export const ROOM_CODE_LENGTH = 6;
const ROOM_CODE_PATTERN = new RegExp(`^[${ROOM_CODE_ALPHABET}]{${ROOM_CODE_LENGTH}}$`);

export function isRoomCode(value: string): boolean {
  return ROOM_CODE_PATTERN.test(value);
}

/** Response to POST /api/rooms. The invite token goes in the link; the host key stays with the host. */
export interface CreateRoomResponse {
  code: string;
  inviteToken: string;
  hostKey: string;
}

/** Invite codes: what friends type instead of the link. Each one stands for a room and its token. */
export const INVITE_CODE_LENGTH = 8;
const INVITE_CODE_PATTERN = new RegExp(`^[0-9]{${INVITE_CODE_LENGTH}}$`);

export function isInviteCode(value: string): boolean {
  return INVITE_CODE_PATTERN.test(value);
}

/** What an invite code stands for: what's in the link. The body of POST /api/invites, and what GET /api/invites/<CODE> answers. */
export interface Invite {
  code: string;
  inviteToken: string;
}

/** Response to POST /api/invites. */
export interface InviteCodeResponse {
  inviteCode: string;
}

export type ControlAction =
  | { type: "play"; positionSec: number; baseVersion: number }
  | { type: "pause"; positionSec: number; baseVersion: number }
  | { type: "seek"; positionSec: number; baseVersion: number }
  | { type: "stop"; baseVersion: number };

export type ClientMessage =
  /**
   * protocolVersion: what this app speaks. Missing from apps before protocol 5.
   * showsReady: this app shows who is ready to resume (Member.ready), so the room needn't say it in words.
   */
  | {
      type: "join";
      inviteToken: string;
      memberId: string;
      name: string;
      hostKey?: string;
      protocolVersion?: number;
      showsReady?: boolean;
    }
  | { type: "ping"; clientTime: number }
  | ControlAction
  /** failed: this copy can't be played at all. The room waits until it can, or this person is out. */
  | { type: "buffering"; isBuffering: boolean; failed?: boolean }
  /** Only from apps up to 0.2.0, which could carry on without someone. The room no longer does. */
  | { type: "skipWaiting" }
  | { type: "chat"; text: string }
  /** positionSec: where to start, when it takes over from another source of the same movie. */
  | { type: "setSource"; source: PlaybackSource; rightsConfirmed: boolean; positionSec?: number }
  | { type: "stats"; stats: MemberStats | null }
  /** Which copy of the playing movie this member watches; null while they have none yet. */
  | { type: "copy"; copy: MemberCopy | null }
  /** Only from apps up to 0.2.0. The room always waits for everyone. */
  | { type: "setWaitForBuffering"; enabled: boolean }
  /** Removes someone (the host, or anyone while the host isn't connected). */
  | { type: "kick"; memberId: string }
  | { type: "endRoom" }
  /** This member is leaving for good (not a dropped connection): the room lets them go at once. */
  | { type: "leave" }
  /** A subtitle file this member downloaded, for anyone in the room to use without downloading it again. */
  | { type: "shareSubtitle"; id: string; language: SubtitleLanguage; release: string; text: string }
  /** Asks the room for a shared subtitle file's text. */
  | { type: "getSubtitle"; id: string }
  /** The host's subtitles, which everyone else's app then turns on (host only). */
  | { type: "pickSubtitle"; pick: SubtitlePick }
  /** The host's subtitle timing, which everyone else's app then uses too (host only). */
  | { type: "shiftSubtitles"; offsetSec: number };

/** Subtitle timing moves at most this far either way. */
export const MAX_SUBTITLE_OFFSET_SEC = 600;

/** Subtitles the host turned on: a track inside the movie file, or a file shared in the room. */
export type SubtitlePick = { kind: "off" } | { kind: "file"; stream: number } | { kind: "shared"; id: string };

/** The host's latest pick; n counts picks, so picking the same subtitles again still reaches everyone. */
export interface HostSubtitlePick {
  pick: SubtitlePick;
  n: number;
}

/** The host's latest subtitle timing in seconds (later is positive); n counts changes, like picks. */
export interface HostSubtitleShift {
  offsetSec: number;
  n: number;
}

/** A subtitle file someone in the room downloaded or added for the playing movie. */
export interface SharedSubtitle {
  /**
   * The file's id at OpenSubtitles, "s" and 12 hex digits for one from Stremio's OpenSubtitles
   * addon, or "u" and 12 hex digits for a file someone added from their PC.
   */
  id: string;
  language: SubtitleLanguage;
  release: string;
  /** Who downloaded or added it. */
  sharedBy: string;
}

/** What each member's helper reports about their download, shown in the member list. */
export interface MemberStats {
  downloadBps: number;
  uploadBps: number;
  /** 0 to 1, for the room's file. */
  progress: number;
  peers: number;
  /** Seconds of video buffered ahead of the playhead. */
  bufferedSec: number;
}

/** The copy of the movie a member watches. */
export interface MemberCopy {
  /** A file of their own from their PC, rather than the room's torrent or link. */
  own: boolean;
  /** Its length, so others can tell whether theirs is the same cut; null until it's read. */
  durationSec: number | null;
}

export interface Member {
  id: string;
  name: string;
  isHost: boolean;
  connected: boolean;
  buffering: boolean;
  /** Their copy can't be played on their PC. (Missing from servers before protocol 5.) */
  failed?: boolean;
  /**
   * Pressed play since the movie was paused. It goes on once everyone has. (Missing from servers
   * where one person pressing play is enough.)
   */
  ready?: boolean;
  /** Their app is older than the room server. (Missing from servers before protocol 5.) */
  outdated?: boolean;
  stats: MemberStats | null;
  /** Cleared when the host loads another movie. (Missing from servers before protocol 4.) */
  copy?: MemberCopy | null;
}

export interface ChatMessage {
  id: number;
  memberId: string;
  name: string;
  text: string;
  /** The room's movie position when the server received it. */
  movieTimeSec: number;
  sentAt: number;
}

export interface RoomSettings {
  /** Always true. Apps up to 0.2.0 still show it as a switch. */
  waitForBuffering: boolean;
}

/** gone: no such room (the host ended it, or it was empty for ROOM_KEEP_MS). */
export type CloseReason = "kicked" | "ended" | "full" | "badInvite" | "replaced" | "gone";

export type ServerMessage =
  | { type: "hello"; protocolVersion: number; serverTime: number }
  | {
      type: "joined";
      memberId: string;
      isHost: boolean;
      playback: PlaybackState;
      members: Member[];
      chat: ChatMessage[];
      settings: RoomSettings;
      subtitles: SharedSubtitle[];
      subtitlePick: HostSubtitlePick | null;
      subtitleShift: HostSubtitleShift | null;
    }
  | { type: "state"; playback: PlaybackState }
  | { type: "members"; members: Member[] }
  | { type: "settings"; settings: RoomSettings }
  | { type: "chat"; message: ChatMessage }
  /** The subtitle files shared for the playing movie (sent whenever the list changes). */
  | { type: "subtitles"; subtitles: SharedSubtitle[] }
  /** A shared subtitle file's text, for the member who asked; null when the room doesn't have it. */
  | { type: "subtitle"; id: string; text: string | null }
  /** The host's subtitles for the playing movie; null until the host picks. */
  | { type: "subtitlePick"; subtitlePick: HostSubtitlePick | null }
  /** The host's subtitle timing for the playing movie; null until the host changes it. */
  | { type: "subtitleShift"; subtitleShift: HostSubtitleShift | null }
  | { type: "pong"; clientTime: number; serverTime: number }
  | { type: "closed"; reason: CloseReason }
  | { type: "error"; message: string };

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function finite(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function position(value: unknown): value is number {
  return finite(value) && value >= 0 && value < 1e7;
}

function version(value: unknown): value is number {
  return Number.isInteger(value) && (value as number) >= 0;
}

function text(value: unknown, max: number): value is string {
  return typeof value === "string" && value.trim().length > 0 && value.length <= max;
}

function id(value: unknown): value is string {
  return typeof value === "string" && /^[A-Za-z0-9_-]{8,64}$/.test(value);
}

export function isPlayableUrl(value: string): boolean {
  if (value.length > MAX_URL_LENGTH) return false;
  try {
    const url = new URL(value);
    return url.protocol === "https:" || url.protocol === "http:";
  } catch {
    return false;
  }
}

export function isMagnet(value: string): boolean {
  return value.length <= MAX_MAGNET_LENGTH && value.startsWith("magnet:?");
}

function nonNegative(value: unknown): value is number {
  return finite(value) && value >= 0;
}

function parseTitleRef(d: unknown): TitleRef | null {
  return isRecord(d) && text(d.type, 50) && text(d.id, MAX_TITLE_ID_LENGTH) ? { type: d.type, id: d.id } : null;
}

function parseSource(d: unknown): PlaybackSource | null {
  if (!isRecord(d)) return null;
  if (d.about === undefined) return parseFileOrLink(d);
  const [source, about] = [parseFileOrLink(d), parseTitleRef(d.about)];
  return source && about && { ...source, about };
}

function parseFileOrLink(d: Record<string, unknown>): PlaybackSource | null {
  if (d.kind === "url") {
    if (typeof d.url !== "string" || !isPlayableUrl(d.url)) return null;
    if (d.title === undefined) return { kind: "url", url: d.url };
    return text(d.title, MAX_TITLE_LENGTH) ? { kind: "url", url: d.url, title: d.title } : null;
  }
  if (d.kind === "torrent") {
    if (typeof d.magnet !== "string" || !isMagnet(d.magnet)) return null;
    if (typeof d.infoHash !== "string" || !/^[0-9a-f]{40}$/.test(d.infoHash)) return null;
    if (!Number.isInteger(d.fileIndex) || (d.fileIndex as number) < 0) return null;
    if (!Number.isSafeInteger(d.fileSize) || (d.fileSize as number) < 0) return null;
    if (!text(d.fileName, MAX_FILE_NAME_LENGTH)) return null;
    return {
      kind: "torrent",
      magnet: d.magnet,
      infoHash: d.infoHash,
      fileIndex: d.fileIndex as number,
      fileName: d.fileName,
      fileSize: d.fileSize as number,
    };
  }
  if (d.kind === "file") {
    if (!text(d.fileName, MAX_FILE_NAME_LENGTH)) return null;
    if (!Number.isSafeInteger(d.fileSize) || (d.fileSize as number) < 0) return null;
    if (d.durationSec !== null && !duration(d.durationSec)) return null;
    return { kind: "file", fileName: d.fileName, fileSize: d.fileSize as number, durationSec: d.durationSec as number | null };
  }
  return null;
}

/** A movie's length in seconds: up to a day. */
function duration(value: unknown): value is number {
  return finite(value) && value > 0 && value < 86_400;
}

function parseCopy(d: unknown): MemberCopy | null | undefined {
  if (d === null) return null;
  if (!isRecord(d) || typeof d.own !== "boolean") return undefined;
  if (d.durationSec !== null && !duration(d.durationSec)) return undefined;
  return { own: d.own, durationSec: d.durationSec as number | null };
}

function parseStats(d: unknown): MemberStats | null | undefined {
  if (d === null) return null;
  if (!isRecord(d)) return undefined;
  const { downloadBps, uploadBps, progress, peers, bufferedSec } = d;
  if (![downloadBps, uploadBps, peers, bufferedSec].every(nonNegative)) return undefined;
  if (!nonNegative(progress) || progress > 1) return undefined;
  return {
    downloadBps: downloadBps as number,
    uploadBps: uploadBps as number,
    progress,
    peers: peers as number,
    bufferedSec: bufferedSec as number,
  };
}

function subtitleId(value: unknown): value is string {
  return typeof value === "string" && /^(\d{1,12}|[su][0-9a-f]{12})$/.test(value);
}

function subtitlePick(value: unknown): SubtitlePick | null {
  if (!isRecord(value)) return null;
  switch (value.kind) {
    case "off":
      return { kind: "off" };
    case "file":
      return typeof value.stream === "number" && Number.isInteger(value.stream) && value.stream >= 0 && value.stream < 1000
        ? { kind: "file", stream: value.stream }
        : null;
    case "shared":
      return subtitleId(value.id) ? { kind: "shared", id: value.id } : null;
    default:
      return null;
  }
}

/** Parses untrusted text from a client. Returns null for anything that isn't a valid message. */
export function parseClientMessage(raw: string): ClientMessage | null {
  if (raw.length > MAX_SUBTITLE_MESSAGE_BYTES) return null;
  let d: unknown;
  try {
    d = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!isRecord(d)) return null;
  // Only a shared subtitle file may be larger than an ordinary message.
  if (d.type !== "shareSubtitle" && raw.length > MAX_MESSAGE_BYTES) return null;
  switch (d.type) {
    case "join":
      if (!id(d.inviteToken) || !id(d.memberId) || !text(d.name, MAX_NAME_LENGTH)) return null;
      if (d.hostKey !== undefined && !id(d.hostKey)) return null;
      if (d.protocolVersion !== undefined && !version(d.protocolVersion)) return null;
      if (d.showsReady !== undefined && typeof d.showsReady !== "boolean") return null;
      return {
        type: "join",
        inviteToken: d.inviteToken,
        memberId: d.memberId,
        name: d.name.trim(),
        ...(d.hostKey !== undefined && { hostKey: d.hostKey as string }),
        ...(d.protocolVersion !== undefined && { protocolVersion: d.protocolVersion }),
        ...(d.showsReady !== undefined && { showsReady: d.showsReady }),
      };
    case "ping":
      return finite(d.clientTime) ? { type: "ping", clientTime: d.clientTime } : null;
    case "play":
    case "pause":
    case "seek":
      return position(d.positionSec) && version(d.baseVersion)
        ? { type: d.type, positionSec: d.positionSec, baseVersion: d.baseVersion }
        : null;
    case "stop":
      return version(d.baseVersion) ? { type: "stop", baseVersion: d.baseVersion } : null;
    case "buffering":
      if (typeof d.isBuffering !== "boolean") return null;
      if (d.failed !== undefined && typeof d.failed !== "boolean") return null;
      return { type: "buffering", isBuffering: d.isBuffering, ...(d.failed !== undefined && { failed: d.failed }) };
    case "skipWaiting":
      return { type: "skipWaiting" };
    case "chat":
      return text(d.text, MAX_CHAT_LENGTH) ? { type: "chat", text: d.text.trim() } : null;
    case "setSource": {
      const source = parseSource(d.source);
      if (!source || typeof d.rightsConfirmed !== "boolean") return null;
      if (d.positionSec !== undefined && !position(d.positionSec)) return null;
      return {
        type: "setSource",
        source,
        rightsConfirmed: d.rightsConfirmed,
        ...(d.positionSec !== undefined && { positionSec: d.positionSec }),
      };
    }
    case "stats": {
      const stats = parseStats(d.stats);
      return stats === undefined ? null : { type: "stats", stats };
    }
    case "copy": {
      const copy = parseCopy(d.copy);
      return copy === undefined ? null : { type: "copy", copy };
    }
    case "setWaitForBuffering":
      return typeof d.enabled === "boolean"
        ? { type: "setWaitForBuffering", enabled: d.enabled }
        : null;
    case "kick":
      return id(d.memberId) ? { type: "kick", memberId: d.memberId } : null;
    case "endRoom":
      return { type: "endRoom" };
    case "leave":
      return { type: "leave" };
    case "shareSubtitle":
      if (!subtitleId(d.id) || (d.language !== "ar" && d.language !== "en")) return null;
      if (!text(d.release, MAX_RELEASE_LENGTH) || !text(d.text, MAX_SUBTITLE_CHARS)) return null;
      return { type: "shareSubtitle", id: d.id, language: d.language, release: d.release.trim(), text: d.text };
    case "getSubtitle":
      return subtitleId(d.id) ? { type: "getSubtitle", id: d.id } : null;
    case "pickSubtitle": {
      const pick = subtitlePick(d.pick);
      return pick ? { type: "pickSubtitle", pick } : null;
    }
    case "shiftSubtitles":
      return typeof d.offsetSec === "number" && Number.isFinite(d.offsetSec) && Math.abs(d.offsetSec) <= MAX_SUBTITLE_OFFSET_SEC
        ? { type: "shiftSubtitles", offsetSec: Math.round(d.offsetSec * 1000) / 1000 }
        : null;
    default:
      return null;
  }
}

/** Parses text from the server. The server is trusted, so this only checks the shape loosely. */
export function parseServerMessage(raw: string): ServerMessage | null {
  try {
    const data: unknown = JSON.parse(raw);
    return isRecord(data) && typeof data.type === "string" ? (data as ServerMessage) : null;
  } catch {
    return null;
  }
}
