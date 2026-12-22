import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { Player, type PlayerMedia } from "./player";

/** What the pretend browser holds: loaded stretches of the movie, in seconds. */
let loaded: [number, number][] = [];
/** The pretend browser's memory, in seconds of video ahead of the playhead. */
let room = Infinity;

class FakeBuffer extends EventTarget {
  updating = false;
  abort() {}
  /** Each chunk is 10 s of video, following what's loaded (or starting where the stream did). */
  appendBuffer() {
    const last = loaded.at(-1);
    const end = (last?.[1] ?? 0) + 10;
    if (end - video.currentTime > room) throw new DOMException("full", "QuotaExceededError");
    if (last) last[1] = end;
    else loaded.push([0, end]);
  }
}
class FakeSource extends EventTarget {
  readyState = "open";
  duration = 0;
  addSourceBuffer = () => new FakeBuffer();
  endOfStream() {}
}

const video = {
  currentTime: 0,
  src: "",
  duration: 6000,
  buffered: {
    get length() {
      return loaded.length;
    },
    start: (i: number) => loaded[i]![0],
    end: (i: number) => loaded[i]![1],
  },
  removeAttribute() {},
  load() {},
};
const media: PlayerMedia = { kind: "convert", key: "movie/0", url: (s) => `app://convert?start=${s}`, type: "video/mp4", durationSec: 6000 };

let sources: FakeSource[] = [];
let convert: ReturnType<typeof vi.fn<() => Promise<Response>>>;
let player: Player;
let heard: (string | null)[];

/** A conversion that sends this many chunks. */
const converted = (chunks: number) =>
  new Response(
    new ReadableStream({
      start(c) {
        for (let i = 0; i < chunks; i++) c.enqueue(new Uint8Array([1]));
        c.close();
      },
    }),
  );

async function pass(ms: number) {
  for (let t = 0; t < ms; t += 500) {
    player.keepLoading();
    await vi.advanceTimersByTimeAsync(500);
  }
}

beforeEach(() => {
  vi.useFakeTimers();
  loaded = [];
  room = Infinity;
  sources = [];
  video.currentTime = 0;
  convert = vi.fn<() => Promise<Response>>();
  vi.stubGlobal("fetch", convert);
  vi.stubGlobal(
    "MediaSource",
    class extends FakeSource {
      constructor() {
        super();
        sources.push(this);
      }
    },
  );
  vi.stubGlobal("URL", { createObjectURL: () => "blob:movie", revokeObjectURL: () => undefined });
  heard = [];
  player = new Player({ current: video as unknown as HTMLVideoElement });
  player.listenForFailure((reason) => heard.push(reason));
});

afterEach(() => {
  player.setMedia(null);
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

function start() {
  player.setMedia(media);
  sources.at(-1)!.dispatchEvent(new Event("sourceopen"));
}

describe("a conversion that fails", () => {
  it("is tried a few times, then says so and stops", async () => {
    convert.mockImplementation(() => Promise.resolve(converted(0)));
    start();
    await pass(60_000);
    expect(convert).toHaveBeenCalledTimes(4);
    expect(heard).toEqual(["The video couldn't be converted for this PC."]);
  });

  it("isn't tried again when this PC has no way to convert it", async () => {
    convert.mockImplementation(() => Promise.resolve(new Response("This PC can't convert this video", { status: 501 })));
    start();
    await pass(60_000);
    expect(convert).toHaveBeenCalledOnce();
    expect(heard).toEqual(["This PC can't convert this video"]);
  });

  it("gets over a hiccup without a word", async () => {
    convert.mockImplementationOnce(() => Promise.resolve(converted(0))).mockImplementation(() => Promise.resolve(converted(6)));
    start();
    await pass(5000);
    expect(heard).toEqual([]);
    expect(player.readyToStart(30)).toBe(true);
  });

  it("plays again after a retry", async () => {
    convert.mockImplementation(() => Promise.resolve(converted(0)));
    start();
    await pass(60_000);
    convert.mockImplementation(() => Promise.resolve(converted(6)));
    player.retry(0);
    sources.at(-1)!.dispatchEvent(new Event("sourceopen"));
    await pass(2000);
    expect(player.readyToStart(30)).toBe(true);
  });
});

it("starts a file too detailed for the player to hold 30 s of, and loads on as it plays", async () => {
  room = 15;
  convert.mockImplementation(() => Promise.resolve(converted(6)));
  start();
  await pass(3000);
  expect(player.bufferedAhead()).toBe(10);
  expect(player.readyToStart(30)).toBe(true);

  video.currentTime = 8;
  await pass(2000);
  expect(loaded).toEqual([[0, 20]]);
  expect(convert).toHaveBeenCalledOnce();
});
