import { beforeEach, describe, expect, it } from "vitest";
import { isInviteCode } from "@backrow/shared";
import {
  INVITE_KEEP_MS,
  InviteCore,
  MAX_WRONG_TRIES,
  TRIES_WINDOW_MS,
  networkOf,
  type InviteStore,
} from "./invite-core.js";

class MemoryStore implements InviteStore {
  readonly all = new Map<string, unknown>();
  get<T>(key: string) {
    return Promise.resolve(this.all.get(key) as T | undefined);
  }
  put<T>(key: string, value: T) {
    this.all.set(key, value);
    return Promise.resolve();
  }
  delete(key: string) {
    return Promise.resolve(this.all.delete(key));
  }
  list<T>({ prefix }: { prefix: string }) {
    const found = [...this.all].filter(([key]) => key.startsWith(prefix));
    return Promise.resolve(new Map(found) as Map<string, T>);
  }
}

const party = { code: "K7PQ2M", inviteToken: "secret" };
let store: MemoryStore;
let rooms: Map<string, string>;
let now: number;

const core = (random?: () => string) =>
  new InviteCore(store, (i) => Promise.resolve(rooms.get(i.code) === i.inviteToken), () => now, random);

beforeEach(() => {
  store = new MemoryStore();
  rooms = new Map([[party.code, party.inviteToken]]);
  now = 1_000_000;
});

describe("invite codes", () => {
  it("stand for the room, and stay the same", async () => {
    const code = (await core().codeFor(party)) ?? "";
    expect(isInviteCode(code)).toBe(true);
    expect(await core().codeFor(party)).toBe(code);
    expect(await core().find(code, "a")).toEqual(party);
  });

  it("are only given to someone who has the link", async () => {
    expect(await core().codeFor({ ...party, inviteToken: "guess" })).toBeNull();
    expect(store.all.size).toBe(0);
  });

  it("are never the same for two rooms", async () => {
    rooms.set("ABCDEF", "other");
    const picks = ["11111111", "11111111", "22222222"];
    const one = core(() => picks.shift() ?? "");
    expect(await one.codeFor(party)).toBe("11111111");
    expect(await one.codeFor({ code: "ABCDEF", inviteToken: "other" })).toBe("22222222");
  });

  it("stop working when the party is over", async () => {
    const code = (await core().codeFor(party)) ?? "";
    rooms.clear();
    expect(await core().find(code, "a")).toBe("unknown");
    expect([...store.all.keys()]).toEqual([]);
  });

  it("don't lead to a newer room with the same room code", async () => {
    const old = (await core(() => "11111111").codeFor(party)) ?? "";
    rooms.set(party.code, "newer");
    const newer = { ...party, inviteToken: "newer" };
    expect(await core(() => "22222222").codeFor(newer)).toBe("22222222");
    expect(await core().find(old, "a")).toBe("unknown");
    expect(await core().find("22222222", "a")).toEqual(newer);
  });
});

describe("wrong codes", () => {
  it("are limited for each network, for a while", async () => {
    const code = (await core(() => "11111111").codeFor(party)) ?? "";
    for (let i = 0; i < MAX_WRONG_TRIES; i++) expect(await core().find("99999999", "a")).toBe("unknown");
    // Not even the right one works then, so a guesser learns nothing.
    expect(await core().find(code, "a")).toBe("tooManyTries");
    expect(await core().find(code, "b")).toEqual(party);
    now += TRIES_WINDOW_MS;
    expect(await core().find(code, "a")).toEqual(party);
  });

  it("don't count when the code was right", async () => {
    const code = (await core(() => "11111111").codeFor(party)) ?? "";
    for (let i = 0; i < MAX_WRONG_TRIES * 2; i++) expect(await core().find(code, "a")).toEqual(party);
  });
});

it("tidies up what's old", async () => {
  await core(() => "11111111").codeFor(party);
  await core().find("99999999", "a");
  now += TRIES_WINDOW_MS;
  expect(await core().tidy()).toBe(true);
  expect([...store.all.keys()]).toEqual(["invite:11111111", "room:K7PQ2M"]);
  now += INVITE_KEEP_MS;
  expect(await core().tidy()).toBe(false);
  expect(store.all.size).toBe(0);
});

it("counts an IPv6 connection's addresses as one", () => {
  expect(networkOf("203.0.113.7")).toBe("203.0.113.7");
  expect(networkOf("2001:db8:1:2:3:4:5:6")).toBe("2001:db8:1:2");
  expect(networkOf("2001:0db8:1:2::9")).toBe("2001:db8:1:2");
  expect(networkOf("2001:db8::9")).toBe("2001:db8:0:0");
});
