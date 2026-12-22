import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { PROTOCOL_VERSION, type ClientMessage, type ServerMessage } from "@backrow/shared";

/** A connection to a pretend room, which answers until it's cut (then nothing arrives, and nothing closes). */
class FakeSocket {
  static readonly CONNECTING = 0;
  static readonly OPEN = 1;
  static all: FakeSocket[] = [];
  /** New connections open by themselves unless this is off. */
  static reachable = true;
  readyState = FakeSocket.CONNECTING;
  cut = false;
  closed = false;
  sent: ClientMessage[] = [];
  onopen: (() => void) | null = null;
  onclose: (() => void) | null = null;
  onmessage: ((event: { data: string }) => void) | null = null;

  constructor() {
    FakeSocket.all.push(this);
    if (FakeSocket.reachable) setTimeout(() => this.open(), 10);
  }
  open(protocolVersion = PROTOCOL_VERSION) {
    this.readyState = FakeSocket.OPEN;
    this.onopen?.();
    this.receive({ type: "hello", protocolVersion, serverTime: Date.now() });
  }
  send(raw: string) {
    const message = JSON.parse(raw) as ClientMessage;
    this.sent.push(message);
    if (this.cut) return;
    if (message.type === "ping") this.receive({ type: "pong", clientTime: message.clientTime, serverTime: Date.now() });
    if (message.type === "join") {
      this.receive({
        type: "joined",
        memberId: message.memberId,
        isHost: false,
        playback: { status: "idle", positionSec: 0, updatedAt: 0, version: 0, source: null, lastAction: null },
        members: [],
        chat: [],
        settings: { waitForBuffering: true },
        subtitles: [],
        subtitlePick: null,
        subtitleShift: null,
      });
    }
  }
  receive(message: ServerMessage) {
    this.onmessage?.({ data: JSON.stringify(message) });
  }
  close() {
    this.closed = true;
  }
}

vi.stubGlobal("window", globalThis);
vi.stubGlobal("location", { origin: "http://localhost" });
vi.stubGlobal("WebSocket", FakeSocket);
const { RoomClient } = await import("./roomClient");

let client: InstanceType<typeof RoomClient>;
const latest = () => FakeSocket.all.at(-1)!;

beforeEach(() => {
  vi.useFakeTimers();
  FakeSocket.all = [];
  FakeSocket.reachable = true;
  client = new RoomClient("ABCDEF", { type: "join", inviteToken: "invite_token_1", memberId: "friend_member", name: "Sara" });
  client.start();
});

afterEach(() => {
  client.stop();
  vi.useRealTimers();
});

describe("a connection that dies without closing", () => {
  it("is noticed within 30 seconds and replaced", () => {
    vi.advanceTimersByTime(60_000);
    expect(client.snapshot).toMatchObject({ connection: "open", joined: true });
    expect(FakeSocket.all).toHaveLength(1);

    FakeSocket.reachable = false;
    latest().cut = true;
    vi.advanceTimersByTime(30_000);
    expect(client.snapshot).toMatchObject({ connection: "reconnecting", joined: false });

    FakeSocket.reachable = true;
    vi.advanceTimersByTime(30_000);
    expect(client.snapshot).toMatchObject({ connection: "open", joined: true });
  });

  it("can't close the new connection with something it delivers late", () => {
    vi.advanceTimersByTime(1000);
    const dead = latest();
    dead.cut = true;
    vi.advanceTimersByTime(35_000);
    expect(latest()).not.toBe(dead);
    expect(client.snapshot.joined).toBe(true);

    dead.receive({ type: "closed", reason: "replaced" });
    dead.onclose?.();
    expect(client.snapshot).toMatchObject({ connection: "open", joined: true, closedReason: null });
  });

  it("tries again when a connection never opens", () => {
    client.stop();
    FakeSocket.reachable = false;
    client.start();
    const stuck = latest();
    vi.advanceTimersByTime(14_000);
    expect(latest()).toBe(stuck);
    vi.advanceTimersByTime(3000);
    expect(latest()).not.toBe(stuck);
    expect(stuck.closed).toBe(true);
  });
});

describe("versions", () => {
  it("says which version the app speaks, and notices a newer room server", () => {
    vi.advanceTimersByTime(20);
    expect(latest().sent[0]).toMatchObject({ type: "join", protocolVersion: PROTOCOL_VERSION });
    expect(client.snapshot.outdated).toBe(false);
    latest().receive({ type: "hello", protocolVersion: PROTOCOL_VERSION + 1, serverTime: 0 });
    expect(client.snapshot.outdated).toBe(true);
  });
});
