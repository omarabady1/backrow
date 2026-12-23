import {
  MAX_MEMBERS,
  MAX_SHARED_SUBTITLES,
  PING_INTERVAL_MS,
  PROTOCOL_VERSION,
  expectedPosition,
  parseClientMessage,
  type ActionKind,
  type ChatMessage,
  type ClientMessage,
  type CloseReason,
  type ControlAction,
  type HostSubtitlePick,
  type HostSubtitleShift,
  type Member,
  type PlaybackState,
  type RoomSettings,
  type ServerMessage,
  type SharedSubtitle,
} from "@backrow/shared";

// All of a room's rules, with no Cloudflare APIs, so they can be tested in plain Node.
// The Room Durable Object feeds it sockets and messages.

export interface Connection {
  send(message: ServerMessage): void;
  close(): void;
}

export interface RoomSecrets {
  inviteToken: string;
  hostKey: string;
}

export interface RoomHooks {
  /** Everyone has left (after the reconnect grace period). */
  onEmpty(): void;
  /** Someone joined an empty room. */
  onActive(): void;
  /** The host ended the room. */
  onEnded(): void;
  /** Playback or settings changed; keep them so a server restart doesn't reset the room. */
  save(state: SavedRoomState): void;
  /** A chat message was added, and possibly an old one dropped from the history. */
  saveChat(message: ChatMessage, droppedId: number | null): void;
}

export interface SavedRoomState {
  playback: PlaybackState;
  settings: RoomSettings;
}

/** How long a dropped member keeps their place before they count as having left. */
export const RECONNECT_GRACE_MS = 30_000;
/** A stale action (older baseVersion) arriving this soon after a change is dropped. */
export const CONFLICT_WINDOW_MS = 500;
/**
 * A connection this quiet is dead, even if nothing closed it (a cut cable, a PC that went to
 * sleep): the app pings every PING_INTERVAL_MS. Apps before protocol 5 can slow to one ping a
 * minute while minimized, so they get longer.
 */
export const SILENCE_MS = 3 * PING_INTERVAL_MS;
export const OLD_APP_SILENCE_MS = 90_000;
const SILENCE_CHECK_MS = 5_000;
export const CHAT_HISTORY_LIMIT = 500;

interface MemberEntry {
  member: Member;
  connection: Connection | null;
  graceTimer: ReturnType<typeof setTimeout> | null;
  /** When this member's app last sent anything. */
  heardAt: number;
  silenceMs: number;
  /** Someone chose to carry on without them; the room doesn't wait for them until they catch up. */
  skipped: boolean;
}

/** Compares secrets without leaking where they differ through timing. */
export function sameSecret(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

export class RoomCore {
  private readonly members = new Map<string, MemberEntry>();
  /** Which member each joined connection belongs to. */
  private readonly memberOf = new Map<Connection, string>();
  private playback: PlaybackState;
  private settings: RoomSettings = { waitForBuffering: true };
  private chat: ChatMessage[] = [];
  private nextChatId = 1;
  /** Subtitle files members downloaded for the playing movie, so others needn't download them. */
  private subtitles: { info: SharedSubtitle; text: string }[] = [];
  /** The host's subtitles, which everyone else's app turns on. */
  private subtitlePick: HostSubtitlePick | null = null;
  private picks = 0;
  /** The host's subtitle timing, which everyone else's app uses too. */
  private subtitleShift: HostSubtitleShift | null = null;
  private ended = false;
  /** Runs while anyone is connected. */
  private silenceTimer: ReturnType<typeof setInterval> | null = null;

  constructor(
    private readonly secrets: RoomSecrets,
    private readonly hooks: RoomHooks,
    private readonly now: () => number = Date.now,
    saved?: { state: SavedRoomState | null; chat: ChatMessage[] },
  ) {
    this.playback = saved?.state?.playback ?? {
      status: "idle",
      positionSec: 0,
      updatedAt: now(),
      version: 0,
      source: null,
      lastAction: null,
    };
    // Rooms saved before torrents existed stored { url } without a kind.
    const source = this.playback.source as (PlaybackState["source"] & { kind?: string }) | null;
    if (source && !source.kind) {
      this.playback = { ...this.playback, source: { kind: "url", url: (source as { url: string }).url } };
    }
    this.settings = saved?.state?.settings ?? this.settings;
    this.chat = saved?.chat.slice(-CHAT_HISTORY_LIMIT) ?? [];
    this.nextChatId = (this.chat.at(-1)?.id ?? 0) + 1;
    // Nobody is connected after a restart, so nobody can be buffering.
    if (this.playback.status === "waiting") this.playback = { ...this.playback, status: "playing", updatedAt: now() };
  }

  connect(connection: Connection): void {
    connection.send({ type: "hello", protocolVersion: PROTOCOL_VERSION, serverTime: this.now() });
  }

  message(connection: Connection, raw: string): void {
    const message = parseClientMessage(raw);
    if (!message) return connection.send({ type: "error", message: "Invalid message" });
    if (message.type === "ping") {
      const from = this.members.get(this.memberOf.get(connection) ?? "");
      if (from) from.heardAt = this.now();
      return connection.send({ type: "pong", clientTime: message.clientTime, serverTime: this.now() });
    }
    if (message.type === "join") return this.join(connection, message);

    const memberId = this.memberOf.get(connection);
    const entry = memberId ? this.members.get(memberId) : undefined;
    if (!entry) return connection.send({ type: "error", message: "Join the room first" });
    entry.heardAt = this.now();
    this.handle(entry, message);
  }

  disconnect(connection: Connection): void {
    const memberId = this.memberOf.get(connection);
    this.memberOf.delete(connection);
    const entry = memberId ? this.members.get(memberId) : undefined;
    if (!entry || entry.connection !== connection) return;

    entry.connection = null;
    entry.member.connected = false;
    entry.graceTimer = setTimeout(() => this.remove(entry.member.id), RECONNECT_GRACE_MS);
    // Someone who has dropped out shouldn't hold the room while they're gone.
    this.setBuffering(entry.member, false);
    this.broadcastMembers();
    if (this.memberOf.size === 0) this.stopSilenceCheck();
  }

  /** Lets go of connections that died without closing, so nobody waits for someone who is gone. */
  private dropSilent(): void {
    for (const { connection, heardAt, silenceMs } of [...this.members.values()]) {
      if (!connection || this.now() - heardAt < silenceMs) continue;
      // Like any dropped connection: an app that is still there connects again by itself.
      this.disconnect(connection);
      connection.close();
    }
  }

  private stopSilenceCheck(): void {
    if (this.silenceTimer) clearInterval(this.silenceTimer);
    this.silenceTimer = null;
  }

  get memberCount(): number {
    return this.members.size;
  }

  private join(connection: Connection, join: Extract<ClientMessage, { type: "join" }>): void {
    if (this.ended) return this.reject(connection, "ended");
    if (!sameSecret(join.inviteToken, this.secrets.inviteToken)) {
      return this.reject(connection, "badInvite");
    }
    if (this.memberOf.has(connection)) {
      return connection.send({ type: "error", message: "Already joined" });
    }

    let entry = this.members.get(join.memberId);
    if (!entry && this.members.size >= MAX_MEMBERS) return this.reject(connection, "full");

    const isHost = join.hostKey !== undefined && sameSecret(join.hostKey, this.secrets.hostKey);
    const wasEmpty = this.members.size === 0;
    const outdated = (join.protocolVersion ?? 0) < PROTOCOL_VERSION;
    const heardAt = this.now();
    const silenceMs = join.protocolVersion === undefined ? OLD_APP_SILENCE_MS : SILENCE_MS;
    if (entry) {
      // Reconnect, or the same person opening a second tab: the newest socket wins.
      if (entry.graceTimer) clearTimeout(entry.graceTimer);
      entry.graceTimer = null;
      if (entry.connection) {
        this.memberOf.delete(entry.connection);
        entry.connection.send({ type: "closed", reason: "replaced" });
        entry.connection.close();
      }
      entry.connection = connection;
      entry.member = { ...entry.member, name: join.name, isHost, connected: true, buffering: false, outdated };
      Object.assign(entry, { heardAt, silenceMs });
    } else {
      entry = {
        member: {
          id: join.memberId,
          name: join.name,
          isHost,
          connected: true,
          buffering: false,
          failed: false,
          outdated,
          stats: null,
          copy: null,
        },
        connection,
        graceTimer: null,
        heardAt,
        silenceMs,
        skipped: false,
      };
      this.members.set(join.memberId, entry);
    }
    this.memberOf.set(connection, join.memberId);
    this.silenceTimer ??= setInterval(() => this.dropSilent(), SILENCE_CHECK_MS);
    if (wasEmpty) this.hooks.onActive();

    connection.send({
      type: "joined",
      memberId: join.memberId,
      isHost,
      playback: this.playback,
      members: this.memberList(),
      chat: this.chat,
      settings: this.settings,
      subtitles: this.subtitleList(),
      subtitlePick: this.subtitlePick,
      subtitleShift: this.subtitleShift,
    });
    // Apps from protocol 5 on notice by themselves; older ones show what the room says.
    if (join.protocolVersion === undefined) {
      connection.send({ type: "error", message: "Your BackRow is out of date. Close it and open it again to update." });
    }
    this.broadcastMembers();
  }

  private handle(entry: MemberEntry, message: Exclude<ClientMessage, { type: "join" | "ping" }>): void {
    const member = entry.member;
    switch (message.type) {
      case "play":
      case "pause":
      case "seek":
      case "stop":
        return this.control(member, message);
      case "buffering":
        member.failed = message.failed ?? false;
        // Caught up: the room waits for them again next time.
        if (!message.isBuffering) entry.skipped = false;
        this.setBuffering(member, message.isBuffering);
        return this.broadcastMembers();
      case "skipWaiting":
        if (this.playback.status !== "waiting") return;
        for (const e of this.members.values()) if (e.member.connected && e.member.buffering) e.skipped = true;
        // "play", not a new kind of action: apps before protocol 5 only know the kinds they shipped with.
        return this.setPlayback({ status: "playing" }, { kind: "play", member });
      case "chat":
        return this.addChat(member, message.text);
      case "setSource":
        if (!this.requireHost(member)) return;
        // The app never finds sources itself; the host must confirm a torrent is theirs to share.
        if (message.source.kind === "torrent" && !message.rightsConfirmed) {
          return this.sendTo(member.id, {
            type: "error",
            message: "Confirm you have the rights to share and watch this first",
          });
        }
        // Download stats and copies belong to the last movie.
        for (const entry of this.members.values()) {
          entry.member.stats = null;
          entry.member.copy = null;
          entry.member.failed = false;
          entry.skipped = false;
        }
        // Subtitles belong to a movie: a new one starts with none.
        if (this.subtitles.length > 0) {
          this.subtitles = [];
          this.broadcast({ type: "subtitles", subtitles: [] });
        }
        if (this.subtitlePick) {
          this.subtitlePick = null;
          this.broadcast({ type: "subtitlePick", subtitlePick: null });
        }
        if (this.subtitleShift) {
          this.subtitleShift = null;
          this.broadcast({ type: "subtitleShift", subtitleShift: null });
        }
        this.setPlayback(
          { status: "idle", positionSec: message.positionSec ?? 0, source: message.source },
          { kind: "source", member },
        );
        return this.broadcastMembers();
      case "stats":
        member.stats = message.stats;
        return this.broadcastMembers();
      case "copy":
        if (!this.playback.source) return;
        member.copy = message.copy;
        return this.broadcastMembers();
      case "setWaitForBuffering":
        if (!this.requireHost(member)) return;
        this.settings = { waitForBuffering: message.enabled };
        this.hooks.save({ playback: this.playback, settings: this.settings });
        this.broadcast({ type: "settings", settings: this.settings });
        if (!message.enabled) this.resumeIfReady();
        return;
      case "kick":
        if (!this.requireHost(member) || message.memberId === member.id) return;
        return this.kick(message.memberId);
      case "endRoom":
        if (!this.requireHost(member)) return;
        return this.end();
      case "leave": {
        const connection = this.members.get(member.id)?.connection;
        if (connection) this.memberOf.delete(connection);
        this.remove(member.id);
        connection?.close();
        return;
      }
      case "shareSubtitle": {
        if (!this.playback.source || this.subtitles.some((s) => s.info.id === message.id)) return;
        const { id, language, release, text } = message;
        this.subtitles.push({ info: { id, language, release, sharedBy: member.name }, text });
        if (this.subtitles.length > MAX_SHARED_SUBTITLES) this.subtitles.shift();
        return this.broadcast({ type: "subtitles", subtitles: this.subtitleList() });
      }
      case "getSubtitle": {
        const shared = this.subtitles.find((s) => s.info.id === message.id);
        // null: gone with the last movie or a restart; the app downloads it instead.
        return this.sendTo(member.id, { type: "subtitle", id: message.id, text: shared?.text ?? null });
      }
      case "pickSubtitle":
        if (!this.requireHost(member) || !this.playback.source) return;
        this.subtitlePick = { pick: message.pick, n: ++this.picks };
        return this.broadcast({ type: "subtitlePick", subtitlePick: this.subtitlePick });
      case "shiftSubtitles":
        if (!this.requireHost(member) || !this.playback.source) return;
        this.subtitleShift = { offsetSec: message.offsetSec, n: ++this.picks };
        return this.broadcast({ type: "subtitleShift", subtitleShift: this.subtitleShift });
    }
  }

  private subtitleList(): SharedSubtitle[] {
    return this.subtitles.map((s) => s.info);
  }

  private control(member: Member, action: ControlAction): void {
    const now = this.now();
    const stale = action.baseVersion < this.playback.version;
    if (stale && now - this.playback.updatedAt < CONFLICT_WINDOW_MS) return;
    if (!this.playback.source && action.type !== "stop") {
      return this.sendTo(member.id, { type: "error", message: "No video loaded yet" });
    }

    switch (action.type) {
      case "play":
        return this.setPlayback(
          { status: this.someoneBuffering() ? "waiting" : "playing", positionSec: action.positionSec },
          { kind: "play", member },
        );
      case "pause":
        return this.setPlayback(
          { status: "paused", positionSec: action.positionSec },
          { kind: "pause", member },
        );
      case "seek":
        return this.setPlayback(
          {
            status: this.playback.status === "idle" ? "paused" : this.playback.status,
            positionSec: action.positionSec,
          },
          { kind: "seek", member },
        );
      case "stop":
        return this.setPlayback({ status: "idle", positionSec: 0 }, { kind: "stop", member });
    }
  }

  private setBuffering(member: Member, buffering: boolean): void {
    if (member.buffering === buffering) return;
    member.buffering = buffering;
    if (buffering && this.someoneBuffering() && this.playback.status === "playing") {
      this.setPlayback(
        { status: "waiting", positionSec: expectedPosition(this.playback, this.now()) },
        { kind: "wait", member },
      );
    } else if (!buffering) {
      this.resumeIfReady();
    }
  }

  private resumeIfReady(): void {
    if (this.playback.status === "waiting" && !this.someoneBuffering()) {
      this.setPlayback({ status: "playing" }, { kind: "resume", member: null });
    }
  }

  private someoneBuffering(): boolean {
    if (!this.settings.waitForBuffering) return false;
    for (const { member, skipped } of this.members.values()) {
      if (member.connected && member.buffering && !skipped) return true;
    }
    return false;
  }

  private setPlayback(
    change: Partial<Pick<PlaybackState, "status" | "positionSec" | "source">>,
    action: { kind: ActionKind; member: Member | null },
  ): void {
    const next: PlaybackState = {
      ...this.playback,
      ...change,
      updatedAt: this.now(),
      version: this.playback.version + 1,
    };
    next.lastAction = {
      kind: action.kind,
      memberId: action.member?.id ?? null,
      name: action.member?.name ?? null,
      positionSec: next.positionSec,
    };
    this.playback = next;
    this.hooks.save({ playback: next, settings: this.settings });
    this.broadcast({ type: "state", playback: next });
  }

  private addChat(member: Member, text: string): void {
    const message: ChatMessage = {
      id: this.nextChatId++,
      memberId: member.id,
      name: member.name,
      text,
      movieTimeSec: expectedPosition(this.playback, this.now()),
      sentAt: this.now(),
    };
    this.chat.push(message);
    const dropped = this.chat.length > CHAT_HISTORY_LIMIT ? this.chat.shift() : undefined;
    this.hooks.saveChat(message, dropped?.id ?? null);
    this.broadcast({ type: "chat", message });
  }

  private requireHost(member: Member): boolean {
    if (member.isHost) return true;
    this.sendTo(member.id, { type: "error", message: "Only the host can do that" });
    return false;
  }

  private kick(memberId: string): void {
    const entry = this.members.get(memberId);
    if (!entry) return;
    if (entry.connection) {
      entry.connection.send({ type: "closed", reason: "kicked" });
      this.memberOf.delete(entry.connection);
      entry.connection.close();
    }
    this.remove(memberId);
  }

  private end(): void {
    this.ended = true;
    this.broadcast({ type: "closed", reason: "ended" });
    for (const entry of this.members.values()) {
      if (entry.graceTimer) clearTimeout(entry.graceTimer);
      entry.connection?.close();
    }
    this.members.clear();
    this.memberOf.clear();
    this.stopSilenceCheck();
    this.hooks.onEnded();
  }

  private remove(memberId: string): void {
    const entry = this.members.get(memberId);
    if (!entry) return;
    if (entry.graceTimer) clearTimeout(entry.graceTimer);
    this.members.delete(memberId);
    this.setBuffering(entry.member, false);
    this.broadcastMembers();
    if (this.memberOf.size === 0) this.stopSilenceCheck();
    if (this.members.size > 0) return;
    // Nobody is watching: hold the spot, so whoever comes back (days later) starts where they left.
    if (this.playback.status === "playing" || this.playback.status === "waiting") {
      this.setPlayback(
        { status: "paused", positionSec: expectedPosition(this.playback, this.now()) },
        { kind: "empty", member: null },
      );
    }
    this.hooks.onEmpty();
  }

  private reject(connection: Connection, reason: CloseReason): void {
    connection.send({ type: "closed", reason });
    connection.close();
  }

  private memberList(): Member[] {
    return [...this.members.values()].map((e) => e.member);
  }

  private broadcastMembers(): void {
    this.broadcast({ type: "members", members: this.memberList() });
  }

  private sendTo(memberId: string, message: ServerMessage): void {
    this.members.get(memberId)?.connection?.send(message);
  }

  private broadcast(message: ServerMessage): void {
    for (const { connection } of this.members.values()) connection?.send(message);
  }
}
