// Stands in for a person who used BackRow 0.2.0 for a while, for try-update.ps1.
//   node old-app.mjs files <data folder> <movies folder>   what 0.2.0 kept in files
//   node old-app.mjs window <port>                         what its window kept
//   node old-app.mjs close <port>                          closes it as a person would
//   node old-app.mjs serve <folder> <port>                 a place for updates to come from
import { createHash } from "node:crypto";
import { createReadStream, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const NAME = "ليلى";
const CODE = "ABC234";
const FILM = "clip.mkv";
const PIECE = 262144;
const testdata = join(dirname(fileURLToPath(import.meta.url)), "../testdata");
const film = readFileSync(join(testdata, FILM));
const notes = Buffer.from("a file beside the movie\n");
const torrent = makeTorrent("Test Film (1963)", [["Film: part 1?.mkv", film], ["notes.txt", notes]]);

const [what, ...args] = process.argv.slice(2);
if (what === "files") writeFiles(args[0], args[1]);
else if (what === "window") await fillWindow(Number(args[0]));
else if (what === "close") await call(await browser(Number(args[0])), "Browser.close");
else if (what === "serve") serve(args[0], Number(args[1]));
else throw new Error(`Not something to do: ${what}`);

/** A torrent of several files, each [name, bytes]. */
function makeTorrent(name, files) {
  const all = Buffer.concat(files.map(([, bytes]) => bytes));
  const pieces = [];
  for (let at = 0; at < all.length; at += PIECE) pieces.push(createHash("sha1").update(all.subarray(at, at + PIECE)).digest());
  const info = {
    files: files.map(([file, bytes]) => ({ length: bytes.length, path: [file] })),
    name,
    "piece length": PIECE,
    pieces: Buffer.concat(pieces),
  };
  const infoHash = createHash("sha1").update(bencode(info)).digest("hex");
  // Nobody answers there, so the movie can only come from this PC.
  return { name, infoHash, files, bytes: bencode({ announce: "http://127.0.0.1:9/announce", info }) };
}

function bencode(value) {
  if (typeof value === "number") return Buffer.from(`i${value}e`);
  if (typeof value === "string") value = Buffer.from(value);
  if (Buffer.isBuffer(value)) return Buffer.concat([Buffer.from(`${value.length}:`), value]);
  if (Array.isArray(value)) return Buffer.concat([Buffer.from("l"), ...value.map(bencode), Buffer.from("e")]);
  const keys = Object.keys(value).sort();
  return Buffer.concat([Buffer.from("d"), ...keys.flatMap((key) => [bencode(key), bencode(value[key])]), Buffer.from("e")]);
}

function writeFiles(data, movies) {
  const json = (file, value) => {
    mkdirSync(dirname(join(data, file)), { recursive: true });
    writeFileSync(join(data, file), JSON.stringify(value));
  };
  const now = Date.now();
  const dir = join(movies, "Test Film (1963)");
  const inside = join(dir, torrent.name);
  mkdirSync(inside, { recursive: true });
  for (const [name, bytes] of torrent.files) writeFileSync(join(inside, name.replace(/[<>:"/\\|?*]/g, "")), bytes);
  json("backrow.json", {
    settings: { uploadLimitKBps: 120, downloadLimitKBps: 2500, alwaysKeep: true, downloadFolder: null },
    downloads: [
      {
        infoHash: torrent.infoHash, name: torrent.name, state: "kept", sizeBytes: film.length, endedAt: now, deleteAt: null,
        dir, inKept: true, openedFiles: [0], progress: 1,
      },
    ],
  });
  mkdirSync(join(data, "torrents"), { recursive: true });
  writeFileSync(join(data, "torrents", `${torrent.infoHash}.torrent`), torrent.bytes);
  json(`sessions/${CODE}.json`, {
    code: CODE, inviteToken: "token", hosted: true, firstJoinedAt: now - 7_200_000, lastSeenAt: now - 3_600_000, state: "closed",
    source: {
      kind: "torrent", magnet: `magnet:?xt=urn:btih:${torrent.infoHash}&dn=Test`, infoHash: torrent.infoHash, fileIndex: 0,
      fileName: torrent.files[0][0], fileSize: film.length,
    },
    positionSec: 2, people: [{ id: "deadbeefdeadbeef", name: NAME }, { id: "0123456789abcdef", name: "Sam" }],
    chat: [{ id: 1, memberId: "0123456789abcdef", name: "Sam", text: "hello", movieTimeSec: 1, sentAt: now - 3_700_000 }],
  });
}

async function fillWindow(port) {
  const kept = {
    "wp.name": NAME,
    [`wp.room.${CODE}.member`]: "deadbeefdeadbeef",
    [`wp.room.${CODE}.host`]: "the-host-key",
    "backrow.sound": JSON.stringify({ volume: 0.5, muted: false }),
    "backrow.subtitleStyle": JSON.stringify({ size: "large", position: "high", background: "box" }),
  };
  const page = await find(port, (target) => target.type === "page" && target.url.startsWith("app://backrow"));
  const expression = `Object.entries(${JSON.stringify(kept)}).forEach(([k, v]) => localStorage.setItem(k, v)); localStorage.length`;
  const answer = await call(page.webSocketDebuggerUrl, "Runtime.evaluate", { expression });
  console.log(`The window keeps ${answer.result.value} things`);
}

async function find(port, wanted) {
  for (let tries = 0; tries < 60; tries++) {
    try {
      const found = (await (await fetch(`http://127.0.0.1:${port}/json/list`)).json()).find(wanted);
      if (found) return found;
    } catch {
      // Not open yet.
    }
    await new Promise((done) => setTimeout(done, 1000));
  }
  throw new Error("BackRow's window didn't open");
}

async function browser(port) {
  return (await (await fetch(`http://127.0.0.1:${port}/json/version`)).json()).webSocketDebuggerUrl;
}

function call(address, method, params = {}) {
  return new Promise((resolve, reject) => {
    const socket = new WebSocket(address);
    socket.onopen = () => socket.send(JSON.stringify({ id: 1, method, params }));
    socket.onerror = () => reject(new Error(`${method} failed`));
    socket.onmessage = ({ data }) => {
      const answer = JSON.parse(data);
      if (answer.id !== 1) return;
      socket.close();
      if (answer.error) reject(new Error(answer.error.message));
      else resolve(answer.result);
    };
  });
}

function serve(folder, port) {
  createServer((request, response) => {
    const file = join(folder, basename(new URL(request.url, "http://x").pathname));
    const range = /^bytes=(\d+)-(\d+)$/.exec(request.headers.range ?? "");
    console.log(request.method, request.url, request.headers.range ?? "");
    if (!existsSync(file)) return response.writeHead(404).end();
    const { size } = statSync(file);
    const [start, end] = range ? [Number(range[1]), Number(range[2])] : [0, size - 1];
    const headers = { "content-length": end - start + 1, "content-type": "application/octet-stream" };
    if (range) headers["content-range"] = `bytes ${start}-${end}/${size}`;
    response.writeHead(range ? 206 : 200, headers);
    createReadStream(file, { start, end }).pipe(response);
  }).listen(port, "127.0.0.1");
}
