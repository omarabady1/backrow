import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  SAME_LENGTH_SEC,
  SAME_TIMING,
  choosePlayMode,
  convertUrl,
  inBrowserContainer,
  lengthGap,
  mediaSourceType,
  speedScale,
  streamUrl,
  type CopyTiming,
  type LocalFileInfo,
  type MediaInfo,
  type Member,
  type PlaybackSource,
} from "@backrow/shared";
import { backrow } from "./desktop";
import { movieKey, useStoredCopy } from "./ownCopies";
import type { Player, PlayerMedia } from "./player";
import type { RoomClient } from "./roomClient";
import { message } from "./subtitles";

const STATS_INTERVAL_MS = 2000;
/** Reading an MKV's details waits on the torrent; each try runs until the app gives up on it. */
const READ_RETRY_MS = 3000;
const READ_GIVE_UP_MS = 20 * 60_000;
/** A magnet link needs the file list from someone sharing it; each try waits 90 s, and the app keeps trying this long. */
const FIND_GIVE_UP_MS = 15 * 60_000;
/** A link answers right away or not at all, so reading its details isn't worth retrying for long. */
const LINK_GIVE_UP_MS = 60_000;

export type CopyState =
  /** No movie. */
  | { status: "none" }
  /** The room plays a file from the host's PC, and this PC hasn't picked its own copy yet. */
  | { status: "pick" }
  /**
   * reading: joined the torrent (or found the own file); waiting for enough of the file to work out how to play it.
   * stillLooking: a try to find people sharing it timed out, and the app is trying again.
   */
  | { status: "preparing"; reading: boolean; stillLooking: boolean }
  /** info is null when FFmpeg couldn't read the file (it then plays as it is). */
  | { status: "ready"; media: PlayerMedia; info: MediaInfo | null }
  | { status: "error"; error: string };

/** Whether an own copy is the torrent's exact file: being checked, shared with friends, or not shared. */
export type Sharing = "checking" | "sharing" | "notShared";

/** How an own copy compares with the room's: the copy it's measured against, and the gap left after any speed-up. */
export interface CopyMatch {
  /** "the torrent", or the host's name. */
  against: string;
  /** Seconds longer (positive) or shorter, after a frame-rate speed-up is allowed for. */
  gapSec: number;
  /** Set when the copy runs at another frame rate (PAL), which the player stretches by itself. */
  speedUp: boolean;
}

export interface MovieCopy {
  state: CopyState;
  /** The person's own file, when they watch one. */
  own: LocalFileInfo | null;
  /** The person picked a file for this movie that has since moved or changed. */
  ownMissing: boolean;
  /** For an own copy of a torrent's movie. */
  sharing: Sharing | null;
  /** For an own copy, once both lengths are known. */
  match: CopyMatch | null;
  timing: CopyTiming;
  /** The file this PC plays, for subtitle tracks and subtitle search. */
  file: { id: string; index: number; fileName: string } | null;
  /** Asks for a file on this PC to watch instead. Resolves false if the person cancels. */
  pickOwn(): Promise<boolean>;
  /** Goes back to downloading the room's torrent. */
  useRoomCopy(): void;
  setDelay(delaySec: number): void;
}

/**
 * The copy of the room's movie this PC plays: the torrent's file (joined, downloaded, read and
 * reported to the room as today), or a file of the person's own. An own copy is checked against
 * the torrent (an exact match is shared with friends still downloading) and lined up with the
 * room's copy by length (see CopyTiming). The room hears which copy each person plays.
 */
export function useMovieCopy(source: PlaybackSource | null, members: Member[], memberId: string | null, client: RoomClient, player: Player): MovieCopy {
  const torrent = source?.kind === "torrent" ? source : null;
  const key = movieKey(source);
  const [stored, updateStored] = useStoredCopy(key);

  // The own file picked for this movie, checked it's still there (again for each movie: files move).
  const [checked, setChecked] = useState<{ check: string; info: LocalFileInfo | null } | null>(null);
  const check = `${key}|${stored.id}`;
  useEffect(() => {
    if (!stored.id || !backrow) return;
    let live = true;
    backrow.localFile(stored.id).then(
      (info) => live && setChecked({ check, info }),
      () => live && setChecked({ check, info: null }),
    );
    return () => {
      live = false;
    };
  }, [check, stored.id]);
  const ownChecked = stored.id !== null && checked?.check === check;
  const own = ownChecked ? checked.info : null;
  const ownMissing = ownChecked && !checked.info;

  // What to play: the own file, the torrent's file (also while the own file is missing), or nothing yet.
  const link = useLink(source?.kind === "url" ? source.url : null);
  let file: PlayFile | null = null;
  if (own) file = { id: own.id, index: 0, fileName: own.name, magnet: null, isLink: false };
  else if (link?.info) file = { id: link.info.id, index: 0, fileName: link.info.name, magnet: null, isLink: true };
  else if (torrent && (!stored.id || ownMissing))
    file = { id: torrent.infoHash, index: torrent.fileIndex, fileName: torrent.fileName, magnet: torrent.magnet, isLink: false };
  const waitingForOwn = stored.id !== null && !ownChecked;

  /** Set just before switching from the torrent to an own copy, which stops the torrent itself (see useShareOwnCopy). */
  const handingOver = useRef<string | null>(null);
  const played = usePlayFile(file, client, player, handingOver);
  const sharing = useShareOwnCopy(torrent, own);

  let state: CopyState;
  if (!source) state = { status: "none" };
  else if (source.kind === "url") state = link?.state ?? played;
  else if (!backrow) state = { status: "error", error: "Movies play in the BackRow app." };
  else if (waitingForOwn) state = { status: "preparing", reading: true, stillLooking: false };
  else if (!file) state = { status: "pick" };
  else state = played;

  // Tell the room which copy this is, and how long, so others can compare theirs.
  const ready = state.status === "ready";
  const durationSec = state.status === "ready" ? (state.info?.durationSec ?? null) : null;
  const isOwn = own !== null;
  useEffect(() => {
    if (!source || source.kind === "url") return;
    client.send({ type: "copy", copy: ready ? { own: isOwn, durationSec } : null });
  }, [client, source, ready, isOwn, durationSec]);

  const match = useMemo(() => {
    if (!own || durationSec === null || !source) return null;
    const ref = reference(source, members, memberId);
    if (!ref) return null;
    const scale = speedScale(durationSec, ref.sec);
    return { match: { against: ref.name, gapSec: lengthGap(durationSec, ref.sec, scale), speedUp: scale !== 1 }, scale };
  }, [own, durationSec, source, members, memberId]);
  const timing = useMemo<CopyTiming>(
    () => (own ? { scale: match?.scale ?? 1, delaySec: stored.delaySec } : SAME_TIMING),
    [own, match, stored.delaySec],
  );

  const pickOwn = useCallback(async () => {
    if (!backrow) throw new Error("This needs the BackRow app");
    const picked = await backrow.pickMovieFile();
    if (!picked) return false;
    if (torrent) handingOver.current = torrent.infoHash;
    updateStored({ id: picked.id, delaySec: 0 });
    return true;
  }, [torrent, updateStored]);
  const useRoomCopy = useCallback(() => updateStored({ id: null, delaySec: 0 }), [updateStored]);
  const setDelay = useCallback((delaySec: number) => updateStored({ delaySec }), [updateStored]);

  return {
    state,
    own,
    ownMissing,
    sharing,
    match: match?.match ?? null,
    timing,
    file: file && { id: file.id, index: file.index, fileName: file.fileName },
    pickOwn,
    useRoomCopy,
    setDelay,
  };
}

interface PlayFile {
  id: string;
  index: number;
  fileName: string;
  magnet: string | null;
  isLink: boolean;
}

/**
 * A direct link, opened by the app so it plays like a file. info is set once it's open; until
 * then, or when it can't be opened, state says what to show instead. The app wants more of a server
 * than the player does (skipping around), so an https link it can't open is played as it is.
 */
function useLink(url: string | null): { info: LocalFileInfo; state: null } | { info: null; state: CopyState } | null {
  const [opened, setOpened] = useState<{ url: string; info: LocalFileInfo | null; error: string } | null>(null);
  useEffect(() => {
    if (!url || !backrow) return;
    let live = true;
    backrow.openLink(url).then(
      (info) => live && setOpened({ url, info, error: "" }),
      (e: unknown) => live && setOpened({ url, info: null, error: message(e) }),
    );
    return () => {
      live = false;
    };
  }, [url]);
  return useMemo(() => {
    if (!url) return null;
    const asItIs: CopyState = { status: "ready", media: { kind: "direct", url }, info: null };
    if (!backrow) return { info: null, state: asItIs };
    if (opened?.url !== url) return { info: null, state: { status: "preparing", reading: false, stillLooking: false } };
    if (opened.info) return { info: opened.info, state: null };
    return { info: null, state: url.startsWith("https:") ? asItIs : { status: "error", error: opened.error } };
  }, [url, opened]);
}

/** The copy an own copy is measured against: whoever plays the torrent's file, else the host's copy. */
function reference(source: PlaybackSource, members: Member[], memberId: string | null): { sec: number; name: string } | null {
  const host = members.find((m) => m.isHost);
  if (source.kind === "file") {
    if (host?.id === memberId) return null;
    return source.durationSec ? { sec: source.durationSec, name: host?.name ?? "the host" } : null;
  }
  const others = members.filter((m) => m.id !== memberId && m.copy?.durationSec);
  const fromTorrent = others.find((m) => m.copy && !m.copy.own);
  if (fromTorrent) return { sec: fromTorrent.copy!.durationSec!, name: "the torrent" };
  const hostCopy = others.find((m) => m.isHost);
  return hostCopy ? { sec: hostCopy.copy!.durationSec!, name: hostCopy.name } : null;
}

/** Whether two copies' lengths match closely enough to be the same cut. */
export function sameCut(match: CopyMatch): boolean {
  return Math.abs(match.gapSec) < SAME_LENGTH_SEC;
}

/**
 * Plays one file: joins its torrent first when it has one (reporting download stats to the room,
 * and letting it go when the room moves on), then works out how this PC plays it.
 */
function usePlayFile(
  file: PlayFile | null,
  client: RoomClient,
  player: Player,
  handingOver: { current: string | null },
): CopyState {
  const id = file?.id ?? null;
  const index = file?.index ?? null;
  const fileName = file?.fileName ?? null;
  const magnet = file?.magnet ?? null;
  const isLink = file?.isLink ?? false;
  const [state, setState] = useState<{ id: string | null; state: CopyState }>({ id: null, state: { status: "none" } });

  useEffect(() => {
    if (!id || index === null || !fileName || !backrow) return;
    const api = backrow;
    let cancelled = false;
    let statsTimer: number | undefined;
    const set = (s: CopyState) => !cancelled && setState({ id, state: s });
    // These updates come from the app's answers, so set them outside the effect's own run.
    Promise.resolve().then(() => set({ status: "preparing", reading: !magnet, stillLooking: false }));

    (async () => {
      if (magnet) {
        const started = Date.now();
        for (;;) {
          try {
            await api.addTorrent(magnet);
            break;
          } catch (error) {
            // Friends join by magnet link, which needs the file list from someone sharing the movie.
            // That can take longer than one try on a quiet torrent, so keep looking.
            const notFound = error instanceof Error && error.message.includes("Couldn't find anyone sharing");
            if (cancelled) return;
            if (!notFound || Date.now() - started > FIND_GIVE_UP_MS) throw error;
            set({ status: "preparing", reading: false, stillLooking: true });
          }
        }
        if (cancelled) return;
        set({ status: "preparing", reading: true, stillLooking: false });
        // From here the room sees how far this download is, also while the file is being read.
        statsTimer = window.setInterval(() => {
          api.fileStatus(id, index).then(
            ({ downloadBps, uploadBps, progress, peers }) =>
              client.send({
                type: "stats",
                stats: { downloadBps, uploadBps, progress, peers, bufferedSec: Math.round(player.bufferedAhead()) },
              }),
            () => undefined,
          );
        }, STATS_INTERVAL_MS);
      }
      const { media, info } = await playMedia(id, index, fileName, isLink, () => cancelled);
      set({ status: "ready", media, info });
    })().catch((error: unknown) => set({ status: "error", error: error instanceof Error ? error.message : String(error) }));

    return () => {
      cancelled = true;
      window.clearInterval(statsTimer);
      if (!magnet) return;
      client.send({ type: "stats", stats: null });
      // Switching to an own copy stops the torrent there, deleting what was downloaded.
      if (handingOver.current === id) return void (handingOver.current = null);
      // The room moved on (new video, left the room): stop sharing; the app asks about keeping it.
      void api.release(id).catch(() => undefined);
    };
  }, [id, index, fileName, magnet, isLink, client, player, handingOver]);

  return state.id === id && id !== null ? state.state : { status: "preparing", reading: false, stillLooking: false };
}

/**
 * For an own copy of a torrent's movie: stops this PC's download of the torrent and checks the
 * copy against it; the exact file is then shared with friends until the room moves on.
 */
function useShareOwnCopy(torrent: Extract<PlaybackSource, { kind: "torrent" }> | null, own: LocalFileInfo | null): Sharing | null {
  const infoHash = torrent?.infoHash ?? null;
  const fileIndex = torrent?.fileIndex ?? null;
  const magnet = torrent?.magnet ?? null;
  const fileSize = torrent?.fileSize ?? null;
  const ownId = own?.id ?? null;
  const [result, setResult] = useState<{ key: string; sharing: Sharing } | null>(null);
  const key = `${infoHash}/${fileIndex}/${ownId}`;

  useEffect(() => {
    if (!backrow || !infoHash || fileIndex === null || !magnet || fileSize === null || !ownId) return;
    const api = backrow;
    let live = true;
    api.useOwnCopy(infoHash, fileIndex, ownId, { magnet, fileSize }).then(
      (shared) => live && setResult({ key, sharing: shared ? "sharing" : "notShared" }),
      () => live && setResult({ key, sharing: "notShared" }),
    );
    return () => {
      live = false;
      void api.release(infoHash).catch(() => undefined);
    };
  }, [key, infoHash, fileIndex, magnet, fileSize, ownId]);

  if (!torrent || !own) return null;
  return result?.key === key ? result.sharing : "checking";
}

/** How this PC plays the file: straight from the app, or through the converter. */
async function playMedia(
  id: string,
  fileIndex: number,
  fileName: string,
  isLink: boolean,
  isCancelled: () => boolean,
): Promise<{ media: PlayerMedia; info: MediaInfo | null }> {
  const direct: PlayerMedia = { kind: "direct", url: streamUrl(id, fileIndex) };
  const info = await readInfo(id, fileIndex, fileName, isLink, isCancelled);
  // No converter, or an MP4 FFmpeg couldn't read: try playing it as it is.
  if (!info) return { media: direct, info: null };
  const mode = choosePlayMode(fileName, info, canPlayHevc(info));
  if (mode.kind === "direct" || info.durationSec === null) return { media: direct, info };
  return {
    media: {
      kind: "convert",
      key: `${id}/${fileIndex}`,
      url: (start) => convertUrl(id, fileIndex, start, mode.video),
      type: mediaSourceType(info, mode.video),
      durationSec: info.durationSec,
    },
    info,
  };
}

/**
 * What's inside the file. FFmpeg reads the start and end of the file, which can take a while on a
 * slow torrent, and a try that runs out of time fails. An MP4 or WebM may still play as it is
 * then, but an MKV or AVI never will, so for those keep trying while more downloads.
 */
async function readInfo(
  id: string,
  fileIndex: number,
  fileName: string,
  isLink: boolean,
  isCancelled: () => boolean,
): Promise<MediaInfo | null> {
  const started = Date.now();
  for (;;) {
    try {
      return await backrow!.mediaInfo(id, fileIndex);
    } catch (error) {
      const noConverter = error instanceof Error && error.message.includes("can't read video files");
      if (noConverter || inBrowserContainer(fileName) || isCancelled()) return null;
      if (Date.now() - started > (isLink ? LINK_GIVE_UP_MS : READ_GIVE_UP_MS)) {
        const why = isLink
          ? "The link may have expired; try another source."
          : "Too few people may be sharing it; try another torrent.";
        throw new Error(`Couldn't read this video file. ${why}`, { cause: error });
      }
      await new Promise((resolve) => window.setTimeout(resolve, READ_RETRY_MS));
    }
  }
}

/** Whether this PC's graphics hardware decodes this HEVC video (Main or Main 10). */
function canPlayHevc(info: MediaInfo): boolean {
  if (info.video?.codec !== "hevc") return false;
  const codec = info.video.profile === "Main 10" ? "hvc1.2.4.L153.B0" : "hvc1.1.6.L153.B0";
  return MediaSource.isTypeSupported(`video/mp4; codecs="${codec}"`);
}
