import { describe, expect, it } from "vitest";
import { LinkFiles } from "./link-files.js";

const URL_A = "https://films.test/a/Charade%20(1963).mkv";
const MOVIE = Buffer.from(Array.from({ length: 1000 }, (_, i) => i % 251));

/** A server for MOVIE that sends at most `most` bytes before the connection drops. */
function server({ most = Infinity, headers = {} as Record<string, string>, ranges = true } = {}) {
  const asked: string[] = [];
  const fetchFn = async (_url: string, init: RequestInit) => {
    const range = new Headers(init.headers).get("range")!;
    asked.push(range);
    if (!ranges) return new Response(MOVIE);
    const [, from, to] = /bytes=(\d+)-(\d+)/.exec(range)!;
    const bytes = MOVIE.subarray(Number(from), Math.min(Number(to) + 1, Number(from) + most));
    return new Response(new Uint8Array(bytes), {
      status: 206,
      headers: { "content-type": "video/x-matroska", "content-range": `bytes ${from}-${to}/${MOVIE.length}`, ...headers },
    });
  };
  return { asked, fetchFn };
}

const open = (s: ReturnType<typeof server>, own = false) => new LinkFiles(() => own, s.fetchFn, 0);

describe("LinkFiles", () => {
  it("opens a link and serves any part of it", async () => {
    const links = open(server());
    const info = await links.open(URL_A);
    expect(info).toMatchObject({ name: "Charade (1963).mkv", size: 1000 });
    expect(links.has(info.id)).toBe(true);

    const part = await links.stream(info.id, "bytes=100-199");
    expect(part.status).toBe(206);
    expect(part.headers.get("content-range")).toBe("bytes 100-199/1000");
    expect(Buffer.from(await part.arrayBuffer())).toEqual(MOVIE.subarray(100, 200));
    expect((await links.stream(info.id, "bytes=5000-")).status).toBe(416);
    expect(await links.readBytes(info.id, 990, 50)).toEqual({ bytes: MOVIE.subarray(990), fileLength: 1000 });
  });

  it("picks up where it was when the connection drops", async () => {
    const s = server({ most: 400 });
    const links = open(s);
    const { id } = await links.open(URL_A);
    const all = await links.stream(id, null);
    expect(Buffer.from(await all.arrayBuffer())).toEqual(MOVIE);
    expect(s.asked.slice(1)).toEqual(["bytes=0-999", "bytes=400-999", "bytes=800-999"]);
  });

  it("gives up on a link that stops sending", async () => {
    const links = open(server({ most: 0 }));
    const { id } = await links.open(URL_A);
    await expect((await links.stream(id, null)).arrayBuffer()).rejects.toThrow();
  });

  it("names the file by its kind when the link doesn't", async () => {
    const plain = await open(server({ headers: { "content-type": "video/mp4" } })).open("https://films.test/watch?id=4");
    expect(plain.name).toBe("watch.mp4");
    const headers = { "content-disposition": 'attachment; filename="Real Name.avi"' };
    expect((await open(server({ headers })).open("https://films.test/x")).name).toBe("Real Name.avi");
  });

  it("refuses what it can't play", async () => {
    await expect(open(server()).open("https://films.test/live.m3u8")).rejects.toThrow(/HLS/);
    await expect(open(server({ headers: { "content-type": "application/x-mpegURL" } })).open(URL_A)).rejects.toThrow(/HLS/);
    await expect(open(server({ headers: { "content-type": "text/html; charset=utf-8" } })).open(URL_A)).rejects.toThrow(/web page/);
    await expect(open(server({ ranges: false })).open(URL_A)).rejects.toThrow(/skipping/);
  });

  it("stays out of the person's own network, except for their own addon's server", async () => {
    const s = server();
    await expect(open(s).open("http://192.168.1.1/a.mkv")).rejects.toThrow(/home network/);
    expect(s.asked).toEqual([]);
    expect((await open(s, true).open("http://192.168.1.1/a.mkv")).size).toBe(1000);
  });
});
