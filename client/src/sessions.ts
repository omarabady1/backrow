import { useCallback, useEffect, useRef } from "react";
import {
  ROOM_KEEP_MS,
  expectedPosition,
  type ChatMessage,
  type PlaybackSource,
  type SavedSession,
  type SessionSummary,
} from "@backrow/shared";
import { backrow } from "./desktop";
import { saveHostKey } from "./identity";
import { createRoom, type RoomClient, type RoomSnapshot } from "./roomClient";

// The parties this PC was in, saved by the app (desktop sessions.ts) so the chat can be read
// later, and the party rejoined while its room is open or started again once it's gone.

/** While a party is on, its saved copy catches up this often (where the movie is). */
const SAVE_EVERY_MS = 15_000;
/** Changes (a chat message, someone joining) are saved this soon after they happen. */
const SAVE_SOON_MS = 1000;

/** The room is (as far as this PC knows) still open, so friends can rejoin it with the same link. */
export function canRejoin(session: Pick<SessionSummary, "state" | "lastSeenAt">, now = Date.now()): boolean {
  return session.state === "open" && now - session.lastSeenAt < ROOM_KEEP_MS;
}

/** The link that takes this PC back into a saved party. */
export function rejoinPath(session: Pick<SessionSummary, "code" | "inviteToken">): string {
  return `/r/${session.code}#t=${session.inviteToken}`;
}

/**
 * Starting a saved party again needs the person to confirm the rights to a torrent or an addon's
 * link, unless they hosted it (and confirmed then). A link someone pasted needs no confirmation.
 */
export function startNeedsRights(session: Pick<SessionSummary, "hosted" | "source">): boolean {
  const { source, hosted } = session;
  return !hosted && (source?.kind === "torrent" || (source?.kind === "url" && source.title !== undefined));
}

const START_KEY = "backrow.startAgain";
interface StartAgain {
  code: string;
  source: PlaybackSource;
  positionSec: number;
}

/** Opens a new room with the saved party's movie at the spot it stopped; this PC hosts it. */
export async function startAgain(session: Pick<SessionSummary, "source" | "positionSec">): Promise<void> {
  if (!session.source) throw new Error("This party never got to a movie");
  const room = await createRoom();
  saveHostKey(room.code, room.hostKey);
  const intent: StartAgain = { code: room.code, source: session.source, positionSec: session.positionSec };
  sessionStorage.setItem(START_KEY, JSON.stringify(intent));
  location.assign(`/r/${room.code}#t=${room.inviteToken}`);
}

/** In a room started again: once in as host, load the movie and go to the saved spot. */
export function useStartAgain(code: string, room: RoomSnapshot, client: RoomClient): void {
  const sent = useRef(false);
  useEffect(() => {
    const raw = sessionStorage.getItem(START_KEY);
    if (!raw || !room.joined || !room.isHost || !room.playback) return;
    const intent = JSON.parse(raw) as StartAgain;
    if (intent.code !== code) return;
    const source = room.playback.source;
    if (!source) {
      if (sent.current) return;
      sent.current = true;
      // The person confirmed the rights before starting again (startNeedsRights).
      client.send({ type: "setSource", source: intent.source, rightsConfirmed: true });
      return;
    }
    sessionStorage.removeItem(START_KEY);
    if (JSON.stringify(source) === JSON.stringify(intent.source) && intent.positionSec > 1) {
      client.control("seek", intent.positionSec);
    }
  }, [code, room.joined, room.isHost, room.playback, client]);
}

/**
 * Keeps this PC's copy of the party up to date while it's open: the movie, where it is, who is
 * there and the whole chat. Returns save(), to call before leaving.
 */
export function useSessionRecorder(
  code: string,
  inviteToken: string,
  room: RoomSnapshot,
  client: RoomClient,
): () => Promise<void> {
  const record = useRef<SavedSession | null>(null);
  const loaded = useRef<Promise<void> | null>(null);
  const timer = useRef<number | undefined>(undefined);

  const load = useCallback(() => {
    loaded.current ??= (backrow?.session(code) ?? Promise.resolve(null)).then(
      (saved) => {
        // Something may already have been recorded while the saved copy was being read.
        if (saved) record.current = merge(saved, record.current);
      },
      () => undefined,
    );
    return loaded.current;
  }, [code]);

  const save = useCallback(async () => {
    window.clearTimeout(timer.current);
    await load();
    const r = record.current;
    if (!r || !backrow) return;
    await backrow.saveSession(r).catch(() => undefined);
  }, [load]);

  const saveSoon = useCallback(() => {
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => void save(), SAVE_SOON_MS);
  }, [save]);

  // What the room says while this PC is in it. The chat is only taken from a joined room, so a
  // room that has gone (and sends nothing) never wipes the saved chat.
  useEffect(() => {
    if (!room.joined || !room.playback) return;
    const now = Date.now();
    const r: SavedSession = record.current ?? {
      code,
      inviteToken,
      hosted: false,
      firstJoinedAt: now,
      lastSeenAt: now,
      state: "open",
      source: null,
      positionSec: 0,
      people: [],
      chat: [],
    };
    const people = new Map(r.people.map((p) => [p.id, p.name]));
    for (const m of room.members) people.set(m.id, m.name);
    record.current = {
      ...r,
      inviteToken,
      hosted: r.hosted || room.isHost,
      lastSeenAt: now,
      state: "open",
      source: room.playback.source ?? r.source,
      positionSec: room.playback.source ? expectedPosition(room.playback, client.serverNow()) : r.positionSec,
      people: [...people].map(([id, name]) => ({ id, name })),
      chat: withOlder(r.chat, room.chat),
    };
    void load();
    saveSoon();
  }, [code, inviteToken, room.joined, room.isHost, room.playback, room.members, room.chat, client, load, saveSoon]);

  // The party is over: the host ended it, or the room is gone.
  useEffect(() => {
    if (room.closedReason !== "ended" && room.closedReason !== "gone") return;
    void load().then(() => {
      if (!record.current) return;
      record.current = { ...record.current, state: "closed" };
      void save();
    });
  }, [room.closedReason, load, save]);

  // Where the movie is, now and then, and when the window closes.
  useEffect(() => {
    if (!room.joined) return;
    const tick = () => {
      const r = record.current;
      const playback = client.getSnapshot().playback;
      if (!r || !playback?.source) return;
      record.current = { ...r, lastSeenAt: Date.now(), positionSec: expectedPosition(playback, client.serverNow()) };
      void save();
    };
    const interval = window.setInterval(tick, SAVE_EVERY_MS);
    window.addEventListener("pagehide", tick);
    return () => {
      window.clearInterval(interval);
      window.removeEventListener("pagehide", tick);
    };
  }, [room.joined, client, save]);

  return save;
}

/** The saved copy, brought up to date with what this visit recorded so far. */
function merge(saved: SavedSession, recorded: SavedSession | null): SavedSession {
  if (!recorded) return saved;
  const people = new Map(saved.people.map((p) => [p.id, p.name]));
  for (const p of recorded.people) people.set(p.id, p.name);
  return {
    ...recorded,
    firstJoinedAt: Math.min(saved.firstJoinedAt, recorded.firstJoinedAt),
    hosted: saved.hosted || recorded.hosted,
    people: [...people].map(([id, name]) => ({ id, name })),
    chat: withOlder(saved.chat, recorded.chat),
  };
}

/** The room keeps its latest 500 messages; a saved copy may hold older ones too. */
function withOlder(saved: ChatMessage[], latest: ChatMessage[]): ChatMessage[] {
  const first = latest[0]?.id ?? Infinity;
  return [...saved.filter((m) => m.id < first), ...latest];
}
