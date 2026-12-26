// What check-features.ps1 uses instead of the internet, on this PC only: an addon with one show, its
// videos, and a slow way to the room server. `node stand-in.mjs MOVIE SERVER_PORT`.
import { createReadStream, statSync } from "node:fs";
import { createServer } from "node:http";
import { connect, createServer as listen } from "node:net";
import { Readable, pipeline } from "node:stream";
import { setTimeout as wait } from "node:timers/promises";

const [movie, serverPort] = process.argv.slice(2);
const ADDON_PORT = 8791;
const SLOW_PORT = 8792;
/** Each way, so the room's answer to anything takes twice this. */
const DELAY_MS = 800;
const HERE = `http://127.0.0.1:${ADDON_PORT}`;
const SHOW = { id: "check:1", type: "series", name: "Check Show" };

const episode = (number, title, released) => ({
  id: `${SHOW.id}:1:${number}`,
  season: 1,
  episode: number,
  title,
  released: `${released}T00:00:00.000Z`,
});
const episodes = [
  episode(1, "First", "2020-01-01"),
  episode(2, "Second", "2020-01-08"),
  // Not out yet, so nothing offers it.
  episode(3, "Third", "2099-01-01"),
];

/** What a download is tried with: slow enough to pause it, and to watch it meanwhile. */
const SLOW_QUALITY = "2160p";
const SLOW_BYTES_PER_SEC = 15_000;

let links = 0;
/** Many addons make a new link each time they're asked, and so does this one. */
const stream = (id, quality) => ({
  name: `Check ${quality}`,
  description: `${id.split(":").at(-1)} in ${quality}`,
  url: `${HERE}/video/${id.replaceAll(":", "-")}-${quality}.mkv?link=${++links}`,
});

function answer(path) {
  if (path === "/manifest.json") {
    return {
      id: "check.stand-in",
      version: "1.0.0",
      name: "Stand-in",
      description: "For checking BackRow",
      types: ["series"],
      idPrefixes: ["check:"],
      resources: ["catalog", "meta", "stream"],
      catalogs: [{ type: "series", id: "shows", name: "Check shows" }],
    };
  }
  const [, resource, , id] = path.replace(/\.json$/, "").split("/").map(decodeURIComponent);
  if (resource === "catalog") return { metas: [SHOW] };
  if (resource === "meta") return { meta: { ...SHOW, videos: episodes } };
  if (resource === "stream") {
    return { streams: ["720p", "1080p", SLOW_QUALITY].map((quality) => stream(id, quality)) };
  }
}

async function* slowed(chunks) {
  for await (const chunk of chunks) {
    yield chunk;
    await wait((chunk.length / SLOW_BYTES_PER_SEC) * 1000);
  }
}

function video(request, response) {
  const { size } = statSync(movie);
  const range = /^bytes=(\d+)-(\d*)$/.exec(request.headers.range ?? "");
  const start = range ? Number(range[1]) : 0;
  const end = Math.min(range?.[2] ? Number(range[2]) : size - 1, size - 1);
  if (start > end) return response.writeHead(416).end();
  response.writeHead(range ? 206 : 200, {
    "accept-ranges": "bytes",
    "content-length": end - start + 1,
    "content-type": "video/x-matroska",
    ...(range && { "content-range": `bytes ${start}-${end}/${size}` }),
  });
  const slow = request.url.includes(SLOW_QUALITY);
  const file = createReadStream(movie, { start, end, highWaterMark: slow ? 4096 : undefined });
  // Whoever asked may leave before it's all sent.
  pipeline(slow ? Readable.from(slowed(file)) : file, response, () => {});
}

createServer((request, response) => {
  const { pathname } = new URL(request.url, HERE);
  // The check reads here which episode was asked for.
  console.log(`${request.method} ${request.url} ${request.headers.range ?? ""}`);
  if (pathname.startsWith("/video/")) return video(request, response);
  const json = answer(pathname);
  response.writeHead(json ? 200 : 404, { "content-type": "application/json" });
  response.end(JSON.stringify(json ?? {}));
}).listen(ADDON_PORT, "127.0.0.1");

function slowly(from, to) {
  from.on("data", (bytes) => setTimeout(() => to.writable && to.write(bytes), DELAY_MS));
  from.on("end", () => setTimeout(() => to.end(), DELAY_MS));
  from.on("error", () => to.destroy());
  from.on("close", () => setTimeout(() => to.destroy(), DELAY_MS));
}
listen({ allowHalfOpen: true }, (near) => {
  const far = connect({ port: Number(serverPort), host: "127.0.0.1", allowHalfOpen: true });
  near.setNoDelay();
  far.setNoDelay();
  slowly(near, far);
  slowly(far, near);
}).listen(SLOW_PORT, "127.0.0.1", () => console.log("ready"));
