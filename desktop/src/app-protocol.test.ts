import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { endsDownloads, handleAppRequest, type AppProtocolDeps } from "./app-protocol.js";

const HASH = "c".repeat(40);
let dir: string;
let deps: AppProtocolDeps;

beforeEach(async () => {
  dir = await mkdtemp(join(tmpdir(), "br-app-"));
  await mkdir(join(dir, "assets"));
  await writeFile(join(dir, "index.html"), "<!doctype html><title>BackRow</title>");
  await writeFile(join(dir, "assets", "app.js"), "console.log(1)");
  deps = {
    media: { stream: vi.fn(async () => new Response("bytes", { status: 206 })) },
    converter: { stream: vi.fn(async () => new Response("mp4")) },
    inputUrl: (h, i) => `http://127.0.0.1:1/stream/${h}/${i}?token=t`,
    // As the app passes it: a folder URL turned into a path, with a trailing separator.
    rendererDir: join(dir, "/"),
    serverOrigin: "https://rooms.example",
  };
});

afterEach(() => rm(dir, { recursive: true, force: true }));

const get = (path: string, headers: Record<string, string> = {}) =>
  handleAppRequest(new Request(`app://backrow${path}`, { headers }), deps);

describe("app:// files", () => {
  it("serves the app's page with a strict content security policy", async () => {
    const res = await get("/");
    expect(res.status).toBe(200);
    expect(res.headers.get("content-type")).toContain("text/html");
    const csp = res.headers.get("content-security-policy")!;
    expect(csp).toContain("connect-src 'self' https://rooms.example wss://rooms.example");
    expect(csp).toContain("default-src 'self'");
  });

  it("loads the page for app routes like /r/CODE", async () => {
    expect(await (await get("/r/ABC234")).text()).toContain("<title>BackRow</title>");
  });

  it("serves assets with their type", async () => {
    const res = await get("/assets/app.js");
    expect(res.headers.get("content-type")).toBe("text/javascript");
  });

  it("never serves files outside the app", async () => {
    expect((await get("/..%2F..%2Fsecret.txt")).status).toBe(404);
    expect((await get("/missing.js")).status).toBe(404);
  });
});

describe("app:// media", () => {
  it("streams torrent files with the player's range", async () => {
    const res = await get(`/media/stream/${HASH}/2`, { range: "bytes=10-" });
    expect(res.status).toBe(206);
    expect(deps.media.stream).toHaveBeenCalledWith(HASH, 2, "bytes=10-", "GET");
  });

  it("converts from the asked time, reading through the loopback address", async () => {
    await get(`/media/convert/${HASH}/1?start=61.5&video=copy`);
    expect(deps.converter!.stream).toHaveBeenCalledWith(
      `${HASH}/1`,
      `http://127.0.0.1:1/stream/${HASH}/1?token=t`,
      61.5,
      "copy",
    );
  });

  it("rejects bad conversion requests", async () => {
    expect((await get(`/media/convert/${HASH}/1?start=-1&video=copy`)).status).toBe(400);
    expect((await get(`/media/convert/${HASH}/1?video=vp9`)).status).toBe(400);
    deps.converter = null;
    expect((await get(`/media/convert/${HASH}/1?video=copy`)).status).toBe(501);
  });
});

describe("app:// pictures", () => {
  it("serves an addon's picture by its address", async () => {
    deps.image = vi.fn(async () => ({ bytes: new Uint8Array([1, 2]), type: "image/png" }));
    const res = await get(`/image?url=${encodeURIComponent("https://img.test/a.png?x=1")}`);
    expect(deps.image).toHaveBeenCalledWith("https://img.test/a.png?x=1");
    expect(res.headers.get("content-type")).toBe("image/png");
    expect(new Uint8Array(await res.arrayBuffer())).toEqual(new Uint8Array([1, 2]));
  });
});

describe("endsDownloads", () => {
  const home = "app://backrow/";
  const room = "app://backrow/r/ABC123#t=x";

  it("ends them on every way out of a party, but not on the way into one", () => {
    expect(endsDownloads(room, home)).toBe(true);
    expect(endsDownloads(room, "app://backrow/s/ABC123")).toBe(true);
    expect(endsDownloads(room, "app://backrow/r/DEF456#t=y")).toBe(true);
    expect(endsDownloads(home, room)).toBe(false);
    expect(endsDownloads(null, room)).toBe(false);
  });
});
