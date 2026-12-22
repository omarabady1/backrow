import { EventEmitter } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DownloadStore } from "./store.js";
import { IDLE_RELEASE_MS, TorrentEngine } from "./torrents.js";

const A = "a".repeat(40);
const B = "b".repeat(40);
const magnet = (hash: string) => `magnet:?xt=urn:btih:${hash}`;

/** WebTorrent without a network: a torrent's file list comes when a test says so. */
const web = vi.hoisted(() => ({ clients: [] as unknown[] }));
interface FakeTorrent extends EventEmitter {
  infoHash: string;
  numPeers: number;
  arrive(): void;
}
interface FakeClient {
  torrents: FakeTorrent[];
  dht: { lookup: ReturnType<typeof vi.fn> };
  /** The download limit. At 0 nothing comes in, not even a new torrent's file list. */
  limit: number;
}
vi.mock("webtorrent", async () => {
  const { EventEmitter: Emitter } = await import("node:events");
  class Torrent extends Emitter {
    ready = false;
    numPeers = 0;
    downloaded = 0;
    name = "Film";
    files = [];
    torrentFile = null;
    pause = vi.fn();
    resume = vi.fn();
    // Like the real one, it only knows its hash a moment after it was added.
    infoHash: string | undefined;
    constructor(hash: string) {
      super();
      setImmediate(() => (this.infoHash = hash));
    }
    arrive() {
      this.ready = true;
      this.emit("ready");
    }
  }
  return {
    default: class {
      torrents: Torrent[] = [];
      dht = { lookup: vi.fn((_hash: string, done?: () => void) => done?.()) };
      constructor() {
        web.clients.push(this);
      }
      limit = -1;
      throttleUpload() {}
      throttleDownload(rate: number) {
        this.limit = rate;
      }
      get = async (hash: string) => this.torrents.find((t) => t.infoHash === hash) ?? null;
      add(link: string) {
        const torrent = new Torrent(link.slice(-40));
        this.torrents.push(torrent);
        return torrent;
      }
      async remove(which: string | Torrent) {
        this.torrents = this.torrents.filter((t) => t !== which && t.infoHash !== which);
      }
    },
  };
});

let dir: string;
let engine: TorrentEngine;
let client: FakeClient;
const added = (hash: string) => vi.waitFor(() => expect(client.torrents.some((t) => t.infoHash === hash)).toBe(true));

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "backrow-"));
  const store = await DownloadStore.open(join(dir, "data"), join(dir, "movies"));
  engine = new TorrentEngine(store, () => undefined);
  client = web.clients.at(-1) as FakeClient;
});
afterEach(async () => {
  vi.useRealTimers();
  await rm(dir, { recursive: true, force: true });
});

describe("looking for people sharing a torrent", () => {
  it("keeps asking the DHT until someone answers", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    const adding = engine.add(magnet(A));
    while (client.torrents.length === 0) await new Promise((r) => setImmediate(r));
    await vi.advanceTimersByTimeAsync(16_000);
    expect(client.dht.lookup).toHaveBeenCalledTimes(3);
    client.torrents[0]!.numPeers = 1;
    await vi.advanceTimersByTimeAsync(10_000);
    expect(client.dht.lookup).toHaveBeenCalledTimes(3);
    client.torrents[0]!.arrive();
    expect((await adding).infoHash).toBe(A);
    client.torrents[0]!.numPeers = 0;
    await vi.advanceTimersByTimeAsync(20_000);
    expect(client.dht.lookup).toHaveBeenCalledTimes(3);
  });

  it("stops at once when the person gives up on it, and can start again", async () => {
    const adding = engine.add(magnet(A));
    await added(A);
    const refused = expect(adding).rejects.toThrow("Stopped looking");
    await engine.release(A);
    await refused;
    expect(client.torrents).toEqual([]);

    const again = engine.add(magnet(A));
    await added(A);
    client.torrents[0]!.arrive();
    expect((await again).infoHash).toBe(A);
  });

  it("doesn't take a search for a torrent nobody uses", async () => {
    const adding = engine.add(magnet(A));
    await added(A);
    const other = engine.add(magnet(B));
    await added(B);
    client.torrents.find((t) => t.infoHash === B)!.arrive();
    await other;
    await engine.releaseIdle(Date.now() + IDLE_RELEASE_MS + 1000);
    expect(client.torrents.map((t) => t.infoHash)).toEqual([A]);
    client.torrents[0]!.arrive();
    expect((await adding).infoHash).toBe(A);
    expect(await engine.isActive(A)).toBe(true);
  });

  it("ends a pause when another movie is opened, but not when the same one is", async () => {
    const adding = engine.add(magnet(A));
    await added(A);
    client.torrents[0]!.arrive();
    await adding;
    engine.setPaused(true);
    await engine.add(magnet(A));
    expect(client.limit).toBe(0);

    const next = engine.add(magnet(B));
    await added(B);
    expect(client.limit).toBe(-1);
    client.torrents[1]!.arrive();
    await next;
    expect(client.limit).toBe(-1);
  });

  it("stops everything when the party is left, also a search", async () => {
    const adding = engine.add(magnet(A));
    await added(A);
    client.torrents[0]!.arrive();
    await adding;
    const searching = expect(engine.add(magnet(B))).rejects.toThrow("Stopped looking");
    await added(B);
    await engine.releaseAll();
    await searching;
    expect(client.torrents).toEqual([]);
  });
});
