import {
  ClockSync,
  PING_INTERVAL_MS,
  PROTOCOL_VERSION,
  parseServerMessage,
  type ChatMessage,
  type ClientMessage,
  type CreateRoomResponse,
  type CloseReason,
  type Member,
  type PlaybackState,
  type HostSubtitlePick,
  type HostSubtitleShift,
  type RoomSettings,
  type SharedSubtitle,
} from "@backrow/shared";
import { serverOrigin } from "./desktop";

export interface RoomSnapshot {
  connection: "connecting" | "open" | "reconnecting";
  joined: boolean;
  memberId: string | null;
  isHost: boolean;
  playback: PlaybackState | null;
  members: Member[];
  chat: ChatMessage[];
  settings: RoomSettings;
  /** Subtitle files people in the room downloaded for the playing movie. */
  subtitles: SharedSubtitle[];
  /** The host's subtitles, which this app turns on too (unless this is the host). */
  subtitlePick: HostSubtitlePick | null;
  /** The host's subtitle timing, which this app uses too (unless this is the host). */
  subtitleShift: HostSubtitleShift | null;
  closedReason: CloseReason | null;
  error: string | null;
  /** The room server is newer than this app, so some things may not work until it updates. */
  outdated: boolean;
  roundTripMs: number | null;
}

/** This many pings in a row with no word from the room: the connection is dead, so start a new one. */
const MAX_UNANSWERED_PINGS = 2;
/** Give up on a connection that hasn't opened after this long, and try again. */
const CONNECT_TIMEOUT_MS = 15_000;
/** Leaving waits this long at most for the room to let go. */
const LEAVE_TIMEOUT_MS = 1500;
const MAX_RECONNECT_DELAY_MS = 10_000;
/** Give up on the room's copy of a subtitle after this long (the app downloads it instead). */
const SUBTITLE_TIMEOUT_MS = 15_000;

/**
 * One room's WebSocket: joins, reconnects with the same member id after drops,
 * keeps a server clock estimate, and holds the latest room state for React.
 */
export class RoomClient {
  private socket: WebSocket | null = null;
  private listeners = new Set<() => void>();
  private timers: number[] = [];
  private reconnectDelay = 1000;
  private stopped = false;
  /** Pings sent since the room last said anything. */
  private unanswered = 0;
  /** Callers waiting for a shared subtitle's text, by id. */
  private subtitleWaiters = new Map<string, ((text: string | null) => void)[]>();
  readonly clock = new ClockSync();
  snapshot: RoomSnapshot = {
    connection: "connecting",
    joined: false,
    memberId: null,
    isHost: false,
    playback: null,
    members: [],
    chat: [],
    settings: { waitForBuffering: true },
    subtitles: [],
    subtitlePick: null,
    subtitleShift: null,
    closedReason: null,
    error: null,
    outdated: false,
    roundTripMs: null,
  };

  constructor(
    private readonly code: string,
    private readonly join: Extract<ClientMessage, { type: "join" }>,
  ) {}

  start(): void {
    this.stopped = false;
    this.open();
  }

  stop(): void {
    this.stopped = true;
    this.clearTimers();
    this.socket?.close();
    this.socket = null;
  }

  /** Leaves for good: the room lets this member go at once (no grace period), then the socket closes. */
  leave(): Promise<void> {
    const socket = this.socket;
    this.stopped = true;
    this.clearTimers();
    this.socket = null;
    if (socket?.readyState !== WebSocket.OPEN) {
      socket?.close();
      return Promise.resolve();
    }
    return new Promise((resolve) => {
      const done = () => {
        window.clearTimeout(timer);
        socket.close();
        resolve();
      };
      const timer = window.setTimeout(done, LEAVE_TIMEOUT_MS);
      socket.addEventListener("close", done);
      socket.send(JSON.stringify({ type: "leave" } satisfies ClientMessage));
    });
  }

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getSnapshot = (): RoomSnapshot => this.snapshot;

  /** Current time on the server's clock, in ms. */
  serverNow(): number {
    return Date.now() + this.clock.offset;
  }

  send(message: ClientMessage): void {
    if (this.socket?.readyState === WebSocket.OPEN) this.socket.send(JSON.stringify(message));
  }

  /** A subtitle file someone in the room shared; null if the room no longer has it or doesn't answer. */
  fetchSubtitle(id: string): Promise<string | null> {
    return new Promise((resolve) => {
      let done = false;
      const finish = (text: string | null) => {
        if (done) return;
        done = true;
        window.clearTimeout(timer);
        const rest = (this.subtitleWaiters.get(id) ?? []).filter((w) => w !== finish);
        if (rest.length) this.subtitleWaiters.set(id, rest);
        else this.subtitleWaiters.delete(id);
        resolve(text);
      };
      const timer = window.setTimeout(() => finish(null), SUBTITLE_TIMEOUT_MS);
      this.subtitleWaiters.set(id, [...(this.subtitleWaiters.get(id) ?? []), finish]);
      this.send({ type: "getSubtitle", id });
    });
  }

  /** Sends a control action against the version this client last saw. */
  control(action: "play" | "pause" | "seek", positionSec: number): void;
  control(action: "stop"): void;
  control(action: "play" | "pause" | "seek" | "stop", positionSec = 0): void {
    const baseVersion = this.snapshot.playback?.version ?? 0;
    if (action === "stop") this.send({ type: "stop", baseVersion });
    else this.send({ type: action, positionSec: Math.max(0, positionSec), baseVersion });
  }

  private update(change: Partial<RoomSnapshot>): void {
    this.snapshot = { ...this.snapshot, ...change };
    for (const listener of this.listeners) listener();
  }

  private open(): void {
    const socket = new WebSocket(`${serverOrigin.replace(/^http/, "ws")}/ws/${this.code}`);
    this.socket = socket;
    this.timers.push(
      window.setTimeout(() => {
        if (socket.readyState === WebSocket.CONNECTING) this.dropped(socket);
      }, CONNECT_TIMEOUT_MS),
    );

    socket.onopen = () => {
      if (this.socket !== socket) return;
      this.unanswered = 0;
      this.reconnectDelay = 1000;
      this.update({ connection: "open", error: null });
      this.send({ ...this.join, protocolVersion: PROTOCOL_VERSION });
      // A few quick pings first, so the clock estimate is good before playback starts.
      for (const delay of [0, 300, 600, 900]) this.timers.push(window.setTimeout(() => this.ping(), delay));
      this.timers.push(
        window.setInterval(() => {
          // A connection can die without closing (Wi-Fi gone, the PC slept): silence is the only sign.
          if (this.unanswered >= MAX_UNANSWERED_PINGS) return this.dropped(socket);
          this.unanswered++;
          this.ping();
        }, PING_INTERVAL_MS),
      );
    };

    socket.onmessage = (event: MessageEvent<string>) => {
      // A connection given up on may still deliver something late, such as being replaced by this one.
      if (this.socket !== socket) return;
      this.unanswered = 0;
      const message = parseServerMessage(event.data);
      if (!message) return;
      switch (message.type) {
        case "joined":
          return this.update({
            joined: true,
            memberId: message.memberId,
            isHost: message.isHost,
            playback: message.playback,
            members: message.members,
            chat: message.chat,
            settings: message.settings,
            subtitles: message.subtitles ?? [],
            subtitlePick: message.subtitlePick ?? null,
            subtitleShift: message.subtitleShift ?? null,
          });
        case "state":
          return this.update({ playback: message.playback });
        case "members":
          return this.update({ members: message.members });
        case "settings":
          return this.update({ settings: message.settings });
        case "chat":
          return this.update({ chat: [...this.snapshot.chat, message.message].slice(-500) });
        case "subtitles":
          return this.update({ subtitles: message.subtitles });
        case "subtitlePick":
          return this.update({ subtitlePick: message.subtitlePick });
        case "subtitleShift":
          return this.update({ subtitleShift: message.subtitleShift });
        case "subtitle":
          for (const waiter of this.subtitleWaiters.get(message.id) ?? []) waiter(message.text);
          return;
        case "pong":
          this.clock.addSample(message.clientTime, message.serverTime, Date.now());
          return this.update({ roundTripMs: this.clock.roundTrip });
        case "closed":
          this.stopped = true;
          return this.update({ closedReason: message.reason });
        case "error":
          return this.update({ error: message.message });
        case "hello":
          return this.update({ outdated: message.protocolVersion > PROTOCOL_VERSION });
      }
    };

    socket.onclose = () => this.dropped(socket);
  }

  /** The connection closed, or stopped answering: connects again shortly. */
  private dropped(socket: WebSocket): void {
    if (this.socket !== socket) return;
    this.clearTimers();
    this.socket = null;
    // A dead connection can take minutes to finish closing; the new one doesn't wait for it.
    socket.close();
    if (this.stopped) return;
    this.update({ connection: "reconnecting", joined: false });
    this.timers.push(window.setTimeout(() => this.open(), this.reconnectDelay));
    this.reconnectDelay = Math.min(this.reconnectDelay * 2, MAX_RECONNECT_DELAY_MS);
  }

  private ping(): void {
    this.send({ type: "ping", clientTime: Date.now() });
  }

  private clearTimers(): void {
    for (const t of this.timers) {
      window.clearTimeout(t);
      window.clearInterval(t);
    }
    this.timers = [];
  }
}

/** Opens a new room on the server. The caller is its host: the host key is in the answer. */
export async function createRoom(): Promise<CreateRoomResponse> {
  const res = await fetch(`${serverOrigin}/api/rooms`, { method: "POST" });
  if (!res.ok) throw new Error(`Server said ${res.status}`);
  return (await res.json()) as CreateRoomResponse;
}
