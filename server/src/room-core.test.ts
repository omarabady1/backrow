import { afterEach, beforeEach, describe, expect, it, vi, type Mock } from "vitest";
import { PROTOCOL_VERSION, type ClientMessage, type ServerMessage } from "@backrow/shared";
import { OLD_APP_SILENCE_MS, RECONNECT_GRACE_MS, RoomCore, SILENCE_MS, type Connection, type RoomHooks } from "./room-core.js";

const secrets = { inviteToken: "invite_token_1", hostKey: "host_key_12345" };
const URL_A = "https://example.com/movie.mp4";

class FakeConnection implements Connection {
  sent: ServerMessage[] = [];
  closed = false;
  send(message: ServerMessage) {
    this.sent.push(message);
  }
  close() {
    this.closed = true;
  }
  last<T extends ServerMessage["type"]>(type: T): Extract<ServerMessage, { type: T }> | undefined {
    return this.sent.filter((m) => m.type === type).at(-1) as
      | Extract<ServerMessage, { type: T }>
      | undefined;
  }
}

let now: number;
let hooks: {
  onEmpty: Mock<() => void>;
  onActive: Mock<() => void>;
  onEnded: Mock<() => void>;
  save: Mock<RoomHooks["save"]>;
  saveChat: Mock<RoomHooks["saveChat"]>;
};
let room: RoomCore;

beforeEach(() => {
  vi.useFakeTimers();
  now = 1_000_000;
  hooks = {
    onEmpty: vi.fn<() => void>(),
    onActive: vi.fn<() => void>(),
    onEnded: vi.fn<() => void>(),
    save: vi.fn<RoomHooks["save"]>(),
    saveChat: vi.fn<RoomHooks["saveChat"]>(),
  };
  room = new RoomCore(secrets, hooks, () => now);
});

afterEach(() => {
  vi.useRealTimers();
});

function send(connection: FakeConnection, message: ClientMessage) {
  room.message(connection, JSON.stringify(message));
}

/** An app of today's version, unless told otherwise (null: from before apps said their version). */
function join(memberId: string, name: string, host = false, protocolVersion: number | null = PROTOCOL_VERSION): FakeConnection {
  const connection = new FakeConnection();
  room.connect(connection);
  send(connection, {
    type: "join",
    inviteToken: secrets.inviteToken,
    memberId,
    name,
    ...(host && { hostKey: secrets.hostKey }),
    ...(protocolVersion !== null && { protocolVersion }),
  });
  return connection;
}

function playback(connection: FakeConnection) {
  return connection.last("state")?.playback ?? connection.last("joined")?.playback;
}

/** Host with a video loaded, plus one friend. */
function roomWithVideo() {
  const host = join("host_member", "Omar", true);
  const friend = join("friend_member", "Sara");
  send(host, { type: "setSource", source: { kind: "url", url: URL_A }, rightsConfirmed: false });
  return { host, friend };
}

describe("joining", () => {
  it("greets, then sends the full room on join", () => {
    const host = join("host_member", "Omar", true);
    expect(host.sent[0]).toMatchObject({ type: "hello" });
    expect(host.last("joined")).toMatchObject({ memberId: "host_member", isHost: true });
    expect(hooks.onActive).toHaveBeenCalledOnce();
  });

  it("rejects a wrong invite token", () => {
    const c = new FakeConnection();
    send(c, { type: "join", inviteToken: "wrong_token_1", memberId: "someone_1", name: "X" });
    expect(c.last("closed")).toEqual({ type: "closed", reason: "badInvite" });
    expect(c.closed).toBe(true);
    expect(room.memberCount).toBe(0);
  });

  it("only gives host rights with the host key", () => {
    const friend = join("friend_member", "Sara");
    expect(friend.last("joined")?.isHost).toBe(false);
  });

  it("refuses control messages before joining", () => {
    const c = new FakeConnection();
    send(c, { type: "chat", text: "hi" });
    expect(c.last("error")).toBeDefined();
  });

  it("caps the room at 8 members", () => {
    for (let i = 0; i < 8; i++) join(`member_${i}xx`, `M${i}`);
    const ninth = join("member_9xx", "Late");
    expect(ninth.last("closed")?.reason).toBe("full");
  });

  it("tells everyone who is in the room", () => {
    const { host } = roomWithVideo();
    expect(host.last("members")?.members.map((m) => m.name)).toEqual(["Omar", "Sara"]);
  });
});

describe("playback", () => {
  it("broadcasts play to everyone, with who did it", () => {
    const { host, friend } = roomWithVideo();
    const version = playback(friend)!.version;
    send(friend, { type: "play", positionSec: 0, baseVersion: version });
    for (const c of [host, friend]) {
      expect(playback(c)).toMatchObject({
        status: "playing",
        positionSec: 0,
        updatedAt: now,
        version: version + 1,
        lastAction: { kind: "play", name: "Sara" },
      });
    }
  });

  it("lets anyone pause, seek and stop", () => {
    const { friend } = roomWithVideo();
    send(friend, { type: "play", positionSec: 0, baseVersion: playback(friend)!.version });
    now += 5_000;
    send(friend, { type: "pause", positionSec: 5, baseVersion: playback(friend)!.version });
    expect(playback(friend)).toMatchObject({ status: "paused", positionSec: 5 });
    now += 1_000;
    send(friend, { type: "seek", positionSec: 600, baseVersion: playback(friend)!.version });
    expect(playback(friend)).toMatchObject({ status: "paused", positionSec: 600 });
    now += 1_000;
    send(friend, { type: "stop", baseVersion: playback(friend)!.version });
    expect(playback(friend)).toMatchObject({ status: "idle", positionSec: 0, source: { url: URL_A } });
  });

  it("carries on from the same spot with another source of the movie", () => {
    const { host, friend } = roomWithVideo();
    const source = { kind: "url" as const, url: "https://films.test/other.mp4" };
    send(host, { type: "setSource", source, rightsConfirmed: true, positionSec: 600 });
    // Idle after a new source: the first copy that's ready presses play from there.
    expect(playback(friend)).toMatchObject({ status: "idle", positionSec: 600, source, lastAction: { kind: "source" } });
  });

  it("needs the rights confirmation for a torrent", () => {
    const host = join("host_member", "Omar", true);
    const source = {
      kind: "torrent" as const,
      magnet: "magnet:?xt=urn:btih:" + "a".repeat(40),
      infoHash: "a".repeat(40),
      fileIndex: 0,
      fileName: "Film.mp4",
      fileSize: 1000,
    };
    send(host, { type: "setSource", source, rightsConfirmed: false });
    expect(host.last("error")?.message).toMatch(/rights/);
    expect(playback(host)!.source).toBeNull();
    send(host, { type: "setSource", source, rightsConfirmed: true });
    expect(playback(host)!.source).toEqual(source);
  });

  it("shares each member's download stats", () => {
    const { host, friend } = roomWithVideo();
    const stats = { downloadBps: 2e6, uploadBps: 4e4, progress: 0.1, peers: 9, bufferedSec: 12 };
    send(friend, { type: "stats", stats });
    expect(host.last("members")?.members.find((m) => m.name === "Sara")?.stats).toEqual(stats);
  });

  it("plays a file from the host's PC without a torrent, and shares which copy each member watches", () => {
    const host = join("host_member", "Omar", true);
    const friend = join("friend_member", "Sara");
    const source = { kind: "file" as const, fileName: "Film.mkv", fileSize: 4e9, durationSec: 7200.5 };
    send(host, { type: "setSource", source, rightsConfirmed: false });
    expect(playback(friend)!.source).toEqual(source);
    send(friend, { type: "copy", copy: { own: true, durationSec: 7204 } });
    expect(host.last("members")?.members.find((m) => m.name === "Sara")?.copy).toEqual({ own: true, durationSec: 7204 });
    // A new movie starts with nobody's copy known.
    send(host, { type: "setSource", source: { kind: "url", url: URL_A }, rightsConfirmed: false });
    expect(host.last("members")?.members.find((m) => m.name === "Sara")?.copy).toBeNull();
  });

  it("drops a stale action that lands right after another change", () => {
    const { host, friend } = roomWithVideo();
    now += 10_000;
    const version = playback(host)!.version;
    send(host, { type: "play", positionSec: 0, baseVersion: version });
    now += 100;
    send(friend, { type: "play", positionSec: 0, baseVersion: version });
    expect(playback(host)!.version).toBe(version + 1);
  });

  it("accepts a stale action once the change has settled", () => {
    const { host, friend } = roomWithVideo();
    now += 10_000;
    const version = playback(host)!.version;
    send(host, { type: "play", positionSec: 0, baseVersion: version });
    now += 600;
    send(friend, { type: "pause", positionSec: 0.6, baseVersion: version });
    expect(playback(host)).toMatchObject({ status: "paused", version: version + 2 });
  });

  it("needs a video before playing", () => {
    const host = join("host_member", "Omar", true);
    send(host, { type: "play", positionSec: 0, baseVersion: 0 });
    expect(host.last("error")?.message).toMatch(/No video/);
  });

  it("only lets the host change the video", () => {
    const { friend } = roomWithVideo();
    send(friend, {
      type: "setSource",
      source: { kind: "url", url: "https://example.com/other.mp4" },
      rightsConfirmed: false,
    });
    expect(friend.last("error")?.message).toMatch(/host/);
    expect(playback(friend)!.source).toEqual({ kind: "url", url: URL_A });
  });
});

describe("buffering", () => {
  it("makes everyone wait for a buffering member, then resumes", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
    now += 10_000;
    send(friend, { type: "buffering", isBuffering: true });
    expect(playback(host)).toMatchObject({
      status: "waiting",
      positionSec: 10,
      lastAction: { kind: "wait", name: "Sara" },
    });
    now += 3_000;
    send(friend, { type: "buffering", isBuffering: false });
    expect(playback(host)).toMatchObject({ status: "playing", positionSec: 10, updatedAt: now });
  });

  it("starts in waiting when someone is still buffering", () => {
    const { host, friend } = roomWithVideo();
    send(friend, { type: "buffering", isBuffering: true });
    send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
    expect(playback(host)!.status).toBe("waiting");
  });

  it("stays on when an older app turns it off, and says so", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
    send(friend, { type: "buffering", isBuffering: true });
    send(host, { type: "setWaitForBuffering", enabled: false });
    expect(playback(host)!.status).toBe("waiting");
    expect(host.last("settings")?.settings.waitForBuffering).toBe(true);
    expect(host.last("error")?.message).toMatch(/waits for everyone/);
  });

  it("doesn't carry on without someone when an older app asks", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
    send(friend, { type: "buffering", isBuffering: true });
    send(host, { type: "skipWaiting" });
    expect(playback(host)!.status).toBe("waiting");
    expect(host.last("error")?.message).toMatch(/waits for everyone/);
  });

  it("waits for a copy that can't be played, until it can", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
    send(friend, { type: "buffering", isBuffering: false, failed: true });
    expect(playback(host)?.status).toBe("waiting");
    expect(host.last("members")?.members[1]).toMatchObject({ failed: true, buffering: false });
    send(friend, { type: "buffering", isBuffering: true });
    expect(playback(host)?.status).toBe("waiting");
    send(friend, { type: "buffering", isBuffering: false });
    expect(playback(host)?.status).toBe("playing");
    expect(host.last("members")?.members[1]?.failed).toBe(false);
  });

  it("goes on when whoever it waited for leaves", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
    send(friend, { type: "buffering", isBuffering: true });
    send(friend, { type: "leave" });
    expect(playback(host)?.status).toBe("playing");
  });
});

const press = (connection: FakeConnection, type: "play" | "pause", positionSec = 60) =>
  send(connection, { type, positionSec, baseVersion: playback(connection)!.version });
const ready = (connection: FakeConnection) =>
  connection
    .last("members")!
    .members.filter((m) => m.ready)
    .map((m) => m.name);

/** Three people, a minute into the movie. Ali's app is 0.2.0. */
function threeWatching() {
  roomWithVideo();
  const old = join("third_member", "Ali");
  const joinShowing = (id: string, name: string, host: boolean) => {
    const connection = new FakeConnection();
    send(connection, {
      type: "join",
      inviteToken: secrets.inviteToken,
      memberId: id,
      name,
      ...(host && { hostKey: secrets.hostKey }),
      protocolVersion: PROTOCOL_VERSION,
      showsReady: true,
    });
    return connection;
  };
  const host = joinShowing("host_member", "Omar", true);
  const friend = joinShowing("friend_member", "Sara", false);
  send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
  now += 60_000;
  for (const c of [host, friend, old]) send(c, { type: "ping", clientTime: now });
  return { host, friend, old, joinShowing };
}

describe("resuming together", () => {
  it("goes on only when everyone has pressed play, from where it was paused", () => {
    const { host, friend, old } = threeWatching();
    press(friend, "pause");
    expect(playback(host)).toMatchObject({ status: "paused", lastAction: { kind: "pause", name: "Sara" } });
    const version = playback(host)!.version;

    // Whoever paused has to be ready too, and pressing twice counts once.
    press(host, "play", 61);
    press(host, "play", 61);
    // At the same moment, before hearing of the other's.
    press(old, "play", 59);
    expect(playback(host)).toMatchObject({ status: "paused", version });
    expect(ready(friend)).toEqual(["Omar", "Ali"]);

    now += 5000;
    press(friend, "play");
    expect(playback(host)).toMatchObject({
      status: "playing",
      positionSec: 60,
      updatedAt: now,
      lastAction: { kind: "play", name: "Sara" },
    });
    expect(ready(friend)).toEqual([]);
  });

  it("starts a new movie by itself, but not one that was stopped", () => {
    const { host, friend, old } = threeWatching();
    send(friend, { type: "stop", baseVersion: playback(friend)!.version });
    now += 1000;
    press(host, "play", 0);
    expect(playback(host)?.status).toBe("idle");
    press(friend, "play", 0);
    press(old, "play", 0);
    expect(playback(host)).toMatchObject({ status: "playing", positionSec: 0 });
  });

  it("takes back a yes with pause, and keeps it through a seek", () => {
    const { host, friend, old } = threeWatching();
    press(host, "pause");
    press(host, "play");
    press(friend, "play");
    send(friend, { type: "seek", positionSec: 30, baseVersion: playback(friend)!.version });
    expect(ready(host)).toEqual(["Omar", "Sara"]);
    press(host, "pause");
    expect(ready(host)).toEqual(["Sara"]);
    press(old, "play");
    expect(playback(host)?.status).toBe("paused");
    press(host, "play");
    expect(playback(host)).toMatchObject({ status: "playing", positionSec: 30 });
  });

  it("asks someone who joins during the pause too, and not someone who left", () => {
    const { host, friend, old, joinShowing } = threeWatching();
    press(host, "pause");
    const late = joinShowing("late_member", "Mona", false);
    for (const c of [host, friend, old]) press(c, "play");
    expect(playback(host)?.status).toBe("paused");
    send(late, { type: "leave" });
    expect(playback(host)).toMatchObject({ status: "playing", lastAction: { kind: "resume" } });
  });

  it("waits for a copy that's still loading once everyone is ready", () => {
    const { host, friend, old } = threeWatching();
    press(host, "pause");
    send(friend, { type: "buffering", isBuffering: true });
    for (const c of [host, friend, old]) press(c, "play");
    expect(playback(host)?.status).toBe("waiting");
    send(friend, { type: "buffering", isBuffering: false });
    expect(playback(host)?.status).toBe("playing");
  });

  it("lets one person alone press play and go on", () => {
    const host = join("host_member", "Omar", true);
    send(host, { type: "setSource", source: { kind: "url", url: URL_A }, rightsConfirmed: false });
    press(host, "play", 0);
    now += 1000;
    press(host, "pause", 1);
    press(host, "play", 1);
    expect(playback(host)?.status).toBe("playing");
  });

  it("says in words who is ready to an app that can't show it, and only to that one", () => {
    const { host, friend, old } = threeWatching();
    press(old, "pause");
    press(host, "play");
    expect(old.last("error")?.message).toBe("Omar is ready. Press play when you are too.");
    press(old, "play");
    expect(old.last("error")?.message).toBe("You're ready. Waiting for Sara to press play.");
    press(friend, "play");
    // Nothing left to say.
    const said = old.sent.filter((m) => m.type === "error").map((m) => m.message);
    expect(said.slice(-2)).toEqual(["You're ready. Waiting for Sara to press play.", ""]);
    expect(host.last("error")).toBeUndefined();
  });
});

describe("a connection that drops", () => {
  it("stops the movie for everyone, and goes on by itself when they're back in a moment", () => {
    const { host, friend, old, joinShowing } = threeWatching();
    room.disconnect(friend);
    expect(playback(host)).toMatchObject({
      status: "waiting",
      positionSec: 60,
      lastAction: { kind: "wait", name: "Sara" },
    });
    expect(old.last("error")?.message).toBe("Waiting for Sara to connect again.");
    // Nobody can go on without them.
    for (const c of [host, old]) press(c, "play");
    expect(playback(host)?.status).toBe("waiting");
    now += 5000;
    joinShowing("friend_member", "Sara", false);
    expect(playback(host)).toMatchObject({ status: "playing", positionSec: 60, updatedAt: now });
    expect(old.last("error")?.message).toBe("");
  });

  it("stays paused when they're gone longer, and everyone presses play once they're back", () => {
    const { host, friend, old, joinShowing } = threeWatching();
    room.disconnect(friend);
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    expect(playback(host)).toMatchObject({ status: "paused", positionSec: 60, lastAction: { kind: "wait", name: "Sara" } });
    expect(host.last("members")?.members[1]).toMatchObject({ name: "Sara", connected: false });
    press(host, "play");
    press(old, "play");
    expect(playback(host)?.status).toBe("paused");
    const back = joinShowing("friend_member", "Sara", false);
    expect(playback(host)?.status).toBe("paused");
    press(back, "play");
    expect(playback(host)?.status).toBe("playing");
  });

  it("lets the host remove them, and the rest accept and go on", () => {
    const { host, friend, old } = threeWatching();
    room.disconnect(friend);
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    send(old, { type: "kick", memberId: "friend_member" });
    expect(old.last("error")?.message).toMatch(/host/);
    send(host, { type: "kick", memberId: "friend_member" });
    expect(playback(host)?.status).toBe("paused");
    press(host, "play");
    press(old, "play");
    expect(playback(host)?.status).toBe("playing");
  });

  it("pauses for the rest to accept when they're removed right away", () => {
    const { host, friend, old } = threeWatching();
    room.disconnect(friend);
    send(host, { type: "kick", memberId: "friend_member" });
    expect(playback(host)).toMatchObject({ status: "paused", lastAction: { kind: "pause", name: "Omar" } });
    press(host, "play");
    press(old, "play");
    expect(playback(host)?.status).toBe("playing");
  });

  it("lets anyone remove a host who is gone, and the host can come back as the host", () => {
    const { host, friend, old, joinShowing } = threeWatching();
    room.disconnect(host);
    send(friend, { type: "kick", memberId: "host_member" });
    expect(friend.last("members")?.members.map((m) => m.name)).toEqual(["Sara", "Ali"]);
    press(friend, "play");
    press(old, "play");
    expect(playback(friend)?.status).toBe("playing");
    const back = joinShowing("host_member", "Omar", true);
    expect(back.last("joined")?.isHost).toBe(true);
    send(friend, { type: "kick", memberId: "host_member" });
    expect(friend.last("error")?.message).toMatch(/host/);
  });

  it("doesn't start a new movie without someone who is gone", () => {
    const { host, friend } = threeWatching();
    room.disconnect(friend);
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    send(host, { type: "setSource", source: { kind: "url", url: "https://example.com/b.mp4" }, rightsConfirmed: false });
    press(host, "play", 0);
    expect(playback(host)).toMatchObject({ status: "paused", positionSec: 0, lastAction: { kind: "wait", name: "Sara" } });
  });

  it("counts closing the app as leaving", () => {
    const { host, friend } = threeWatching();
    room.disconnect(friend, true);
    expect(playback(host)?.status).toBe("playing");
    expect(host.last("members")?.members.map((m) => m.name)).toEqual(["Omar", "Ali"]);
  });

  it("empties the room at the same spot when everyone's dropped and nobody came back", () => {
    const { host, friend, old } = threeWatching();
    room.disconnect(friend);
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    send(old, { type: "leave" });
    room.disconnect(host);
    expect(hooks.onEmpty).not.toHaveBeenCalled();
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    expect(room.memberCount).toBe(0);
    expect(hooks.onEmpty).toHaveBeenCalledOnce();
    expect(hooks.save.mock.lastCall![0].playback).toMatchObject({ status: "paused", positionSec: 60 });
  });
});

describe("chat", () => {
  it("stamps messages with the room's movie time", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 2460, baseVersion: playback(host)!.version });
    now += 10_000;
    send(friend, { type: "chat", text: "look at that" });
    expect(host.last("chat")?.message).toMatchObject({
      name: "Sara",
      text: "look at that",
      movieTimeSec: 2470,
    });
  });

  it("sends chat history to late joiners", () => {
    const { friend } = roomWithVideo();
    send(friend, { type: "chat", text: "first" });
    const late = join("late_member", "Ali");
    expect(late.last("joined")?.chat.map((m) => m.text)).toEqual(["first"]);
  });
});

describe("leaving and reconnecting", () => {
  it("keeps a dropped member's place for the grace period", () => {
    const { host, friend } = roomWithVideo();
    room.disconnect(friend);
    expect(host.last("members")?.members.find((m) => m.name === "Sara")?.connected).toBe(false);

    const back = join("friend_member", "Sara");
    expect(back.last("joined")).toBeDefined();
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    expect(room.memberCount).toBe(2);
  });

  it("keeps the seat of a member who doesn't come back, and reports an empty room", () => {
    const { host, friend } = roomWithVideo();
    room.disconnect(friend);
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    expect(host.last("members")?.members.map((m) => m.name)).toEqual(["Omar", "Sara"]);
    room.disconnect(host);
    vi.advanceTimersByTime(RECONNECT_GRACE_MS + 1);
    expect(hooks.onEmpty).toHaveBeenCalledOnce();
  });

  it("lets someone who leaves go at once, without the grace period", () => {
    const { host, friend } = roomWithVideo();
    send(friend, { type: "leave" });
    expect(friend.closed).toBe(true);
    expect(host.last("members")?.members.map((m) => m.name)).toEqual(["Omar"]);
    room.disconnect(friend);
    expect(room.memberCount).toBe(1);
  });

  it("pauses at the spot when the last person leaves, so they come back to it", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 60, baseVersion: playback(host)!.version });
    send(friend, { type: "leave" });
    now += 30_000;
    send(host, { type: "leave" });
    const saved = hooks.save.mock.lastCall![0].playback;
    expect(saved.status).toBe("paused");
    expect(saved.positionSec).toBe(90);
    expect(saved.lastAction?.kind).toBe("empty");
    expect(hooks.onEmpty).toHaveBeenCalledOnce();

    const back = join("friend_member", "Sara");
    expect(playback(back)).toMatchObject({ status: "paused", positionSec: 90 });
  });

  it("closes the older socket when the same member connects again", () => {
    const { friend } = roomWithVideo();
    join("friend_member", "Sara");
    expect(friend.last("closed")?.reason).toBe("replaced");
    expect(friend.closed).toBe(true);
    expect(room.memberCount).toBe(2);
  });
});

describe("host powers", () => {
  it("kicks a member", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "kick", memberId: "friend_member" });
    expect(friend.last("closed")?.reason).toBe("kicked");
    expect(room.memberCount).toBe(1);
  });

  it("ends the room for everyone", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "endRoom" });
    expect(friend.last("closed")?.reason).toBe("ended");
    expect(hooks.onEnded).toHaveBeenCalledOnce();
    expect(join("new_member", "Late").last("closed")?.reason).toBe("ended");
  });

  it("refuses kicks from friends", () => {
    const { friend } = roomWithVideo();
    send(friend, { type: "kick", memberId: "host_member" });
    expect(room.memberCount).toBe(2);
  });
});

describe("shared subtitles", () => {
  const share = (id: string): ClientMessage => ({
    type: "shareSubtitle",
    id,
    language: "ar",
    release: "Film.2024",
    text: `text ${id}`,
  });
  const setUrl = (connection: FakeConnection, url: string) =>
    send(connection, { type: "setSource", source: { kind: "url", url }, rightsConfirmed: false });

  it("lists a downloaded subtitle for everyone and hands its text to whoever asks", () => {
    const host = join("member_host", "Omar", true);
    const friend = join("member_sara", "Sara");
    setUrl(host, URL_A);
    send(host, share("101"));
    expect(friend.last("subtitles")?.subtitles).toEqual([
      { id: "101", language: "ar", release: "Film.2024", sharedBy: "Omar" },
    ]);
    send(friend, { type: "getSubtitle", id: "101" });
    expect(friend.last("subtitle")).toEqual({ type: "subtitle", id: "101", text: "text 101" });
    expect(host.last("subtitle")).toBeUndefined();
  });

  it("gives late joiners the list, keeps one copy of each, and caps the list", () => {
    const host = join("member_host", "Omar", true);
    setUrl(host, URL_A);
    for (let i = 0; i < 14; i++) send(host, share(String(i)));
    send(host, share("13"));
    const late = join("member_late", "Late");
    const ids = late.last("joined")!.subtitles.map((s) => s.id);
    expect(ids).toEqual(["2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13"]);
  });

  it("sends the host's pick to everyone, now and on joining, and clears it with a new movie", () => {
    const host = join("member_host", "Omar", true);
    const friend = join("member_sara", "Sara");
    setUrl(host, URL_A);
    send(friend, { type: "pickSubtitle", pick: { kind: "off" } });
    expect(friend.last("error")?.message).toMatch(/host/);
    send(host, { type: "pickSubtitle", pick: { kind: "file", stream: 2 } });
    send(host, { type: "pickSubtitle", pick: { kind: "file", stream: 2 } });
    expect(friend.last("subtitlePick")?.subtitlePick).toEqual({ pick: { kind: "file", stream: 2 }, n: 2 });
    const late = join("member_late", "Late");
    expect(late.last("joined")?.subtitlePick).toEqual({ pick: { kind: "file", stream: 2 }, n: 2 });
    setUrl(host, "https://example.com/b.mp4");
    expect(friend.last("subtitlePick")?.subtitlePick).toBeNull();
  });

  it("sends the host's subtitle timing to everyone, now and on joining, and clears it with a new movie", () => {
    const host = join("member_host", "Omar", true);
    const friend = join("member_sara", "Sara");
    setUrl(host, URL_A);
    send(friend, { type: "shiftSubtitles", offsetSec: 1 });
    expect(friend.last("error")?.message).toMatch(/host/);
    send(host, { type: "shiftSubtitles", offsetSec: -1.5 });
    expect(friend.last("subtitleShift")?.subtitleShift).toEqual({ offsetSec: -1.5, n: 1 });
    const late = join("member_late", "Late");
    expect(late.last("joined")?.subtitleShift).toEqual({ offsetSec: -1.5, n: 1 });
    setUrl(host, "https://example.com/b.mp4");
    expect(friend.last("subtitleShift")?.subtitleShift).toBeNull();
  });

  it("starts each new movie with none, and ignores shares with no movie", () => {
    const host = join("member_host", "Omar", true);
    send(host, share("1"));
    expect(host.last("subtitles")).toBeUndefined();
    setUrl(host, URL_A);
    send(host, share("1"));
    setUrl(host, "https://example.com/b.mp4");
    expect(host.last("subtitles")?.subtitles).toEqual([]);
    send(host, { type: "getSubtitle", id: "1" });
    expect(host.last("subtitle")).toEqual({ type: "subtitle", id: "1", text: null });
  });
});

describe("restarts", () => {
  it("reads rooms saved before sources had a kind", () => {
    const old = {
      playback: { status: "paused", positionSec: 5, updatedAt: now, version: 3, source: { url: URL_A }, lastAction: null },
      settings: { waitForBuffering: true },
    } as unknown as Parameters<RoomHooks["save"]>[0];
    room = new RoomCore(secrets, hooks, () => now, { state: old, chat: [] });
    expect(join("host_member", "Omar", true).last("joined")?.playback.source).toEqual({ kind: "url", url: URL_A });
  });

  it("saves playback and chat, and picks up where it left off", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 30, baseVersion: playback(host)!.version });
    send(friend, { type: "chat", text: "still here" });
    const saved = hooks.save.mock.calls.at(-1)![0];
    const chat = hooks.saveChat.mock.calls.map(([message]) => message);

    now += 5_000;
    room = new RoomCore(secrets, hooks, () => now, { state: saved, chat });
    const back = join("friend_member", "Sara");
    const joined = back.last("joined")!;
    expect(joined.playback).toMatchObject({ status: "playing", source: { kind: "url", url: URL_A } });
    expect(joined.chat.map((m) => m.text)).toEqual(["still here"]);
    send(back, { type: "chat", text: "again" });
    expect(back.last("chat")?.message.id).toBe(2);
  });

  it("is paused after a restart while it waited for someone", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 0, baseVersion: playback(host)!.version });
    send(friend, { type: "buffering", isBuffering: true });
    const saved = hooks.save.mock.calls.at(-1)![0];
    expect(saved.playback.status).toBe("waiting");
    room = new RoomCore(secrets, hooks, () => now, { state: saved, chat: [] });
    expect(join("host_member", "Omar", true).last("joined")?.playback.status).toBe("paused");
  });
});

/** Time passes; everyone in pinging keeps in touch with the room. */
function pass(ms: number, ...pinging: FakeConnection[]) {
  for (let t = 0; t < ms; t += 1000) {
    now += 1000;
    if (now % 10_000 === 0) for (const c of pinging) send(c, { type: "ping", clientTime: now });
    vi.advanceTimersByTime(1000);
  }
}

describe("connections that die without closing", () => {
  it("shows a buffering member who went silent as gone, and lets their connection go", () => {
    const { host, friend } = roomWithVideo();
    send(host, { type: "play", positionSec: 0, baseVersion: 1 });
    send(friend, { type: "buffering", isBuffering: true });
    expect(playback(host)?.status).toBe("waiting");

    pass(SILENCE_MS - 1000, host);
    expect(playback(host)?.status).toBe("waiting");
    pass(6000, host);
    expect(playback(host)?.status).toBe("waiting");
    expect(friend.closed).toBe(true);
    // Closed like any dropped connection, so an app that is still there connects again.
    expect(friend.last("closed")).toBeUndefined();
    expect(host.last("members")?.members[1]).toMatchObject({ name: "Sara", connected: false });

    pass(RECONNECT_GRACE_MS, host);
    expect(playback(host)?.status).toBe("paused");
  });

  it("keeps a quiet member who still pings", () => {
    const { host, friend } = roomWithVideo();
    pass(10 * 60_000, host, friend);
    expect(friend.closed).toBe(false);
    expect(room.memberCount).toBe(2);
  });

  it("gives apps from before protocol 5 longer, since they slow down while minimized", () => {
    const host = join("host_member", "Omar", true);
    const old = join("friend_member", "Sara", false, null);
    pass(OLD_APP_SILENCE_MS - 1000, host);
    expect(old.closed).toBe(false);
    pass(6000, host);
    expect(old.closed).toBe(true);
  });

  it("empties a room where everyone went silent", () => {
    roomWithVideo();
    pass(SILENCE_MS + 5000 + RECONNECT_GRACE_MS);
    expect(room.memberCount).toBe(0);
    expect(hooks.onEmpty).toHaveBeenCalledOnce();
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("app versions", () => {
  it("tells an old app to update, and shows the others", () => {
    const host = join("host_member", "Omar", true);
    const old = join("friend_member", "Sara", false, null);
    expect(old.last("joined")).toBeDefined();
    expect(old.last("error")?.message).toContain("out of date");
    expect(host.last("error")).toBeUndefined();
    expect(host.last("members")?.members.map((m) => m.outdated)).toEqual([false, true]);
  });
});
