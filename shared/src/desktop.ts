// The BackRow desktop app: what its window can ask the app for (window.backrow), and the
// app:// addresses its video player reads from.

import type { PlaybackSource, TitleRef } from "./playback.js";
import type {
  AddonInfo,
  CatalogPage,
  CatalogRow,
  SearchResults,
  StreamAddon,
  TitleDetails,
  TitleStreams,
} from "./catalog.js";
import type { ChatMessage } from "./protocol.js";

/**
 * The room server built into this version. The desktop app talks to it from its own app://
 * origin, unless SERVER_CONFIG_URL names another one (so the server can move without breaking
 * installed copies).
 */
export const SERVER_ORIGIN = "https://backrow.abadyapps.workers.dev";
/** {"serverOrigin": "https://…"}: where the room server lives now. Read by the app on start. */
export const SERVER_CONFIG_URL = "https://raw.githubusercontent.com/omarabady1/backrow/main/server.json";

/** The server origin in a server.json, or null if it doesn't hold a plain https origin. */
export function parseServerConfig(json: unknown): string | null {
  if (typeof json !== "object" || json === null) return null;
  const value = (json as { serverOrigin?: unknown }).serverOrigin;
  if (typeof value !== "string") return null;
  try {
    const url = new URL(value);
    return url.protocol === "https:" && url.origin === value ? value : null;
  } catch {
    return null;
  }
}
/** The app's window is served from here, by the app itself. */
export const APP_ORIGIN = "app://backrow";
/** Invite links open the app through this scheme: backrow://r/CODE#t=TOKEN. */
export const DEEP_LINK_SCHEME = "backrow";
/**
 * An invite link, as https://…/r/CODE#t=TOKEN or backrow://r/CODE#t=TOKEN, as the app's own
 * path /r/CODE#t=TOKEN. Null for anything else. (Windows may add a slash after the code.)
 */
export function deepLinkPath(link: string): string | null {
  const m = /^(?:backrow:\/\/|https?:\/\/[^/]+\/)r\/([A-Z0-9]{6})\/?(#t=[A-Za-z0-9_-]+)?$/.exec(link.trim());
  return m ? `/r/${m[1]}${m[2] ?? ""}` : null;
}

/** The installer, from the latest release of the public downloads repo. */
export const DOWNLOAD_URL = "https://github.com/omarabady1/backrow/releases/latest/download/BackRow-Setup.exe";

export interface TorrentFileInfo {
  index: number;
  name: string;
  length: number;
}

export interface TorrentInfo {
  infoHash: string;
  name: string;
  /** A magnet link that includes the trackers, to share with the room. */
  magnet: string;
  files: TorrentFileInfo[];
}

/**
 * A movie file a person picked from their own PC. Its id is 40 hex digits like a torrent's
 * infoHash, and every call and address below that takes an infoHash and file number takes it too,
 * with file number 0.
 */
export interface LocalFileInfo {
  id: string;
  /** The file's name, without its folder. */
  name: string;
  size: number;
}

export interface FileStatus {
  downloadBps: number;
  uploadBps: number;
  progress: number;
  peers: number;
  /** Downloads are paused on this PC. */
  paused: boolean;
}

export type DownloadState = "active" | "pending" | "kept";

/** One downloaded torrent the app knows about. */
export interface DownloadEntry {
  infoHash: string;
  name: string;
  state: DownloadState;
  sizeBytes: number;
  /** When the party ended (ms). */
  endedAt: number | null;
  /** For pending downloads: when it's deleted unless kept (ms). */
  deleteAt: number | null;
  /** The folder its files are in: <movies folder>/<name>. */
  dir: string;
  /**
   * The person kept it, and it stays kept when watched again. (Kept movies used to move to a Kept
   * folder; the name stays because version 0.1.2 reads this list too.)
   */
  inKept: boolean;
  /** The files played from it, by number, and how much of them is on this PC (0 to 1), as of the last party. */
  openedFiles?: number[];
  progress?: number | null;
}

export interface AppSettings {
  /** Upload cap in KB/s. BitTorrent needs a little upload to work well, so 0 isn't allowed. */
  uploadLimitKBps: number;
  /** Download cap in KB/s; 0 is no limit. */
  downloadLimitKBps: number;
  /** Keep every download without asking. */
  alwaysKeep: boolean;
  /** The movies folder, with a folder for each movie inside; null until the person picks one on first launch. */
  downloadFolder: string | null;
}

export const DEFAULT_SETTINGS: AppSettings = {
  uploadLimitKBps: 50,
  downloadLimitKBps: 0,
  alwaysKeep: false,
  downloadFolder: null,
};

/** Download speed limits to pick from, in KB/s (0 is no limit): 100, 50, 20, 10, 5 and 2 Mbps. */
export const DOWNLOAD_LIMITS_KBPS = [0, 12_500, 6250, 2500, 1250, 625, 250];

/** Unanswered keep-or-delete questions are answered "delete" after this long. */
export const PENDING_DELETE_AFTER_MS = 7 * 24 * 60 * 60 * 1000;

/** What's inside a video file, read by FFmpeg. */
export interface MediaInfo {
  /** Null when FFmpeg couldn't tell; such files only play as they are. */
  durationSec: number | null;
  /** FFmpeg's codec names, such as h264, hevc, aac, eac3. */
  video: { codec: string; profile: string | null } | null;
  audio: { index: number; codec: string; language: string | null; isDefault: boolean }[];
  /** Subtitle tracks inside the file. */
  subtitles: SubtitleStream[];
}

/** A subtitle track inside a video file. */
export interface SubtitleStream {
  /** FFmpeg's stream number. */
  index: number;
  codec: string;
  language: string | null;
  /** The track's own name, such as "English SDH" or "Forced". */
  title: string | null;
  isDefault: boolean;
  isForced: boolean;
  /** Text tracks can be shown; picture tracks (Blu-ray PGS, DVD) can't. */
  isText: boolean;
}

/** Subtitle codecs that are text, which FFmpeg turns into SRT. */
export const TEXT_SUBTITLE_CODECS = ["subrip", "srt", "ass", "ssa", "webvtt", "mov_text", "text", "subviewer", "microdvd", "sami"];

/** An embedded track's text so far. It grows while the file downloads; complete once read to the end. */
export interface SubtitleText {
  text: string;
  complete: boolean;
}

/** The languages subtitle search looks for. */
export type SubtitleLanguage = "ar" | "en";

/** A subtitle file someone added from their PC, kept with the app's subtitle downloads. */
export interface AddedSubtitle {
  /** "u" and 12 hex digits, from the file's text. */
  id: string;
  /** Guessed from the text's script. */
  language: SubtitleLanguage;
  /** The file's name, without .srt or .vtt. */
  release: string;
}

/** One subtitle file found online for the playing movie. */
export interface SubtitleResult {
  /** The file's id at the subtitle site, for downloadSubtitle(). */
  id: string;
  language: SubtitleLanguage;
  /** The release it was timed for, such as "Dune.Part.Two.2024.1080p.WEB-DL". */
  release: string;
  /** How many people took it; null when the source doesn't say. */
  downloads: number | null;
  hearingImpaired: boolean;
  /** Timed for this exact file (matched by its fingerprint), so it fits without adjusting. */
  matchesFile: boolean;
  /** Set when the site files it, or names it, as another episode number than the one playing. */
  filedAs: string | null;
  /** Downloading it counts against the person's 5 a day. */
  isLimited: boolean;
}

/** A party this PC was in, kept so its chat can be read later and the party rejoined or started again. */
export interface SavedSession {
  code: string;
  /** The room's invite token, to rejoin while the room is open. */
  inviteToken: string;
  /** This PC hosted the party. */
  hosted: boolean;
  /** When this PC first joined, and when it was last in the room (ms). */
  firstJoinedAt: number;
  lastSeenAt: number;
  /** open: the room may still be there (see ROOM_KEEP_MS); closed: the host ended it, or it's gone. */
  state: "open" | "closed";
  source: PlaybackSource | null;
  /** Where the movie was when this PC last saw it. */
  positionSec: number;
  /** Everyone who was in the room while this PC was. */
  people: { id: string; name: string }[];
  chat: ChatMessage[];
}

/** A saved session for the list on Home: everything but the chat itself. */
export type SessionSummary = Omit<SavedSession, "chat"> & { messages: number };

/** The most sessions a PC keeps; the oldest go first. */
export const MAX_SAVED_SESSIONS = 50;

/**
 * window.backrow: what the app's window can ask the app to do. Every call runs in the app's
 * main process; errors come back as rejected promises with a readable message.
 */
export interface BackRowApi {
  /** The room server this copy uses (see SERVER_CONFIG_URL). */
  readonly serverOrigin: string;
  version(): Promise<string>;
  /** Adds a torrent (magnet link, or the bytes of a .torrent file) and lists its files. */
  addTorrent(source: string | Uint8Array): Promise<TorrentInfo>;
  fileStatus(infoHash: string, fileIndex: number): Promise<FileStatus>;
  /** Reads a file's duration and codecs (waits for the start of the file to download). */
  mediaInfo(infoHash: string, fileIndex: number): Promise<MediaInfo>;
  /** The party is done with this torrent: stop sharing it. */
  release(infoHash: string): Promise<void>;
  /** Asks the person for a movie file on their PC with Windows' file picker; null if they cancel. */
  pickMovieFile(): Promise<LocalFileInfo | null>;
  /** A file picked before, if it's still there and unchanged. */
  localFile(id: string): Promise<LocalFileInfo | null>;
  /**
   * Watch a picked file instead of this torrent's: stops and deletes this PC's download of it
   * (unless kept), then checks the file against the torrent piece by piece (the torrent's own
   * file, from room). Returns true when it is exactly the torrent's file and the app now shares it
   * with friends still downloading; release(infoHash) stops that.
   */
  useOwnCopy(infoHash: string, fileIndex: number, localId: string, room: { magnet: string; fileSize: number }): Promise<boolean>;
  downloads(): Promise<DownloadEntry[]>;
  /** Keep the file for good, finished or not, or delete it now. Returns what's left. */
  decide(infoHash: string, keep: boolean): Promise<DownloadEntry[]>;
  /** Pauses or resumes every download on this PC (playback waits for what's already downloaded). */
  pauseDownloads(paused: boolean): Promise<boolean>;
  /** The movies folder now in use (the suggested one until the person picks). */
  downloadFolder(): Promise<string>;
  /** Asks the person for a folder with Windows' folder picker; null if they cancel. */
  chooseFolder(): Promise<string | null>;
  /** Opens a download's folder in Explorer. */
  reveal(infoHash: string): Promise<void>;
  settings(): Promise<AppSettings>;
  updateSettings(patch: Partial<AppSettings>): Promise<AppSettings>;
  /**
   * A subtitle track inside a torrent file, as SRT. The app reads every text track as the file
   * downloads, so ask again until it's complete.
   */
  embeddedSubtitle(infoHash: string, fileIndex: number, stream: number): Promise<SubtitleText>;
  /**
   * Searches online for Arabic and English subtitles of a movie, or of the exact episode: about says
   * which, else the file's name. A file this PC has is also matched by its fingerprint.
   */
  searchSubtitles(
    fileName: string,
    file: { infoHash: string; fileIndex: number } | null,
    about: TitleRef | null,
  ): Promise<SubtitleResult[]>;
  /** One search result's subtitles, as SRT or WebVTT text. */
  downloadSubtitle(id: string): Promise<string>;
  /** Keeps a subtitle file (.srt or .vtt) from this PC; downloadSubtitle(id) then reads it back. */
  addSubtitleFile(bytes: Uint8Array, fileName: string): Promise<AddedSubtitle>;
  /** The parties this PC was in, newest first. */
  sessions(): Promise<SessionSummary[]>;
  /** One saved party with its chat; null if this PC has none for that room. */
  session(code: string): Promise<SavedSession | null>;
  saveSession(session: SavedSession): Promise<void>;
  removeSession(code: string): Promise<void>;
  /** The installed addons, which supply the lists, details and search for browsing. */
  addons(): Promise<AddonInfo[]>;
  /** Installs the addon at a pasted link. */
  addAddon(link: string): Promise<AddonInfo[]>;
  removeAddon(id: string): Promise<AddonInfo[]>;
  setAddonEnabled(id: string, enabled: boolean): Promise<AddonInfo[]>;
  /** The lists to browse; failed names addons that couldn't be reached. */
  catalogs(): Promise<{ rows: CatalogRow[]; failed: string[] }>;
  /** One list's titles, from number skip on. */
  catalogPage(row: Pick<CatalogRow, "addonId" | "type" | "id" | "genre">, skip: number): Promise<CatalogPage>;
  searchTitles(query: string): Promise<SearchResults>;
  titleDetails(type: string, id: string): Promise<TitleDetails>;
  /** The addons that may have video for a movie or episode. */
  streamAddons(type: string, id: string): Promise<StreamAddon[]>;
  /** What one of them offers for it. */
  titleStreams(addonId: string, type: string, id: string): Promise<TitleStreams>;
  /** Gets a direct video link ready to play and seek in; it's then addressed like a file on this PC. */
  openLink(url: string): Promise<LocalFileInfo>;
  /** Invite links opened while the app runs (backrow://…) arrive here, as app paths like /r/CODE#t=…. */
  onOpenPath(listener: (path: string) => void): () => void;
}

/** How the player plays a file: as it is, or through the app's converter. */
export type PlayMode = { kind: "direct" } | { kind: "convert"; video: ConvertVideo };

/** copy keeps the video as it is (only the container changes); h264 re-encodes it. */
export type ConvertVideo = "copy" | "h264";

/** Audio codecs Chromium plays inside MP4 and WebM. */
export const BROWSER_AUDIO = ["aac", "mp3", "opus", "vorbis", "flac"];
/** Video codecs Chromium always plays. HEVC depends on the PC's graphics hardware. */
export const BROWSER_VIDEO = ["h264", "vp8", "vp9", "av1"];
const BROWSER_CONTAINERS = [".mp4", ".m4v", ".webm"];

/** Whether Chromium might play the file as it is (MP4 or WebM), going by its name. */
export function inBrowserContainer(fileName: string): boolean {
  return BROWSER_CONTAINERS.includes(fileName.slice(fileName.lastIndexOf(".")).toLowerCase());
}

/**
 * Picks how to play a file. Files in MP4 or WebM with codecs Chromium knows play as they are;
 * anything else (MKV, AVI, AC-3 or DTS sound) goes through FFmpeg, which only re-encodes the
 * video when it can't be decoded here.
 */
export function choosePlayMode(fileName: string, media: MediaInfo, canPlayHevc: boolean): PlayMode {
  const videoOk = (codec: string) => BROWSER_VIDEO.includes(codec) || (codec === "hevc" && canPlayHevc);
  const audio = media.audio.find((a) => a.isDefault) ?? media.audio[0];
  const direct =
    inBrowserContainer(fileName) &&
    (!media.video || videoOk(media.video.codec)) &&
    (!audio || BROWSER_AUDIO.includes(audio.codec));
  if (direct || media.durationSec === null) return { kind: "direct" };
  // What the converter's MP4 can carry as it is (see mediaSourceType); VP8 and older get re-encoded.
  const copyable = (codec: string) => ["h264", "vp9", "av1"].includes(codec) || (codec === "hevc" && canPlayHevc);
  return { kind: "convert", video: !media.video || copyable(media.video.codec) ? "copy" : "h264" };
}

/**
 * The MediaSource type of the converter's output for this file. The player decodes by what the
 * stream itself says; the type only has to name the right codec families. Sound is always AAC.
 */
export function mediaSourceType(media: MediaInfo, video: ConvertVideo): string {
  const codecs: string[] = [];
  if (media.video) {
    const codec = video === "h264" ? "h264" : media.video.codec;
    const hevc = media.video.profile === "Main 10" ? "hvc1.2.4.L153.B0" : "hvc1.1.6.L153.B0";
    const strings: Record<string, string> = { h264: "avc1.640033", hevc, vp9: "vp09.00.51.08", av1: "av01.0.13M.08" };
    codecs.push(strings[codec] ?? "avc1.640033");
  }
  if (media.audio.length > 0) codecs.push("mp4a.40.2");
  return `video/mp4; codecs="${codecs.join(",")}"`;
}

/** A torrent file as it downloads, with seeking. */
export function streamUrl(infoHash: string, fileIndex: number): string {
  return `${APP_ORIGIN}/media/stream/${infoHash}/${fileIndex}`;
}

/** The converted file (fragmented MP4) from startSec on. */
export function convertUrl(infoHash: string, fileIndex: number, startSec: number, video: ConvertVideo): string {
  const query = new URLSearchParams({ start: startSec.toFixed(3), video });
  return `${APP_ORIGIN}/media/convert/${infoHash}/${fileIndex}?${query}`;
}
