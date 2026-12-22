import { readFile } from "node:fs/promises";
import { extname, join, normalize, resolve, sep } from "node:path";
import { SERVER_ORIGIN } from "@backrow/shared";
import type { Converter } from "./convert.js";
import { HttpError } from "./errors.js";
import type { MediaFiles } from "./media-files.js";

export interface AppProtocolDeps {
  /** Torrent files and people's own files. */
  media: Pick<MediaFiles, "stream">;
  /** Null when FFmpeg isn't available. */
  converter: Pick<Converter, "stream"> | null;
  /** Where FFmpeg reads a movie file from. */
  inputUrl(infoHash: string, index: number): string;
  /** The built web app (client/dist). */
  rendererDir: string;
  /** A picture an addon named (a poster), fetched by the app. */
  image?(url: string): Promise<{ bytes: Uint8Array; type: string }>;
  /** The room server the window may talk to. */
  serverOrigin?: string;
}

const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".jpg": "image/jpeg",
  ".ico": "image/x-icon",
  ".woff2": "font/woff2",
  ".json": "application/json",
};

const isRoom = (url: string) => URL.canParse(url) && new URL(url).pathname.startsWith("/r/");

/**
 * Whether going from one screen to another ends what was downloading. Movies download in a party
 * only; the one exception is a source just chosen while browsing, on its way into its new room.
 */
export function endsDownloads(from: string | null, to: string): boolean {
  return !isRoom(to) || (from !== null && isRoom(from));
}

/**
 * Answers app://backrow/…: the window's own files, and its video. /media/stream plays a torrent
 * file as it downloads (or a person's own file); /media/convert plays it through FFmpeg. /image is a poster from an
 * addon, which the app fetches itself. There is no port for other programs or websites to reach.
 */
export async function handleAppRequest(request: Request, deps: AppProtocolDeps): Promise<Response> {
  const url = new URL(request.url);
  try {
    let m = /^\/media\/stream\/([0-9a-f]{40})\/(\d+)$/.exec(url.pathname);
    if (m) return await deps.media.stream(m[1]!, Number(m[2]), request.headers.get("range"), request.method);

    m = /^\/media\/convert\/([0-9a-f]{40})\/(\d+)$/.exec(url.pathname);
    if (m) {
      if (!deps.converter) throw new HttpError(501, "This copy of BackRow can't convert videos");
      const start = Number(url.searchParams.get("start") ?? "0");
      const video = url.searchParams.get("video");
      if (!Number.isFinite(start) || start < 0) throw new HttpError(400, "Bad start time");
      if (video !== "copy" && video !== "h264") throw new HttpError(400, "video must be copy or h264");
      const index = Number(m[2]);
      return await deps.converter.stream(`${m[1]}/${index}`, deps.inputUrl(m[1]!, index), start, video);
    }

    if (url.pathname === "/image" && deps.image) {
      const { bytes, type } = await deps.image(url.searchParams.get("url") ?? "");
      return new Response(new Uint8Array(bytes), {
        headers: { "content-type": type, "cache-control": "max-age=86400", "x-content-type-options": "nosniff" },
      });
    }

    return await serveFile(url.pathname, deps);
  } catch (error) {
    const status = error instanceof HttpError ? error.status : 500;
    const message = error instanceof Error ? error.message : "Something went wrong";
    return new Response(message, { status, headers: { "content-type": "text/plain; charset=utf-8" } });
  }
}

async function serveFile(pathname: string, deps: AppProtocolDeps): Promise<Response> {
  const root = resolve(deps.rendererDir);
  let path = normalize(join(root, decodeURIComponent(pathname)));
  if (path !== root && !path.startsWith(root + sep)) throw new HttpError(404, "Not found");
  // App routes like /r/CODE have no file extension: they all load the app's page.
  if (!extname(path)) path = join(root, "index.html");
  let body: Buffer;
  try {
    body = await readFile(path);
  } catch {
    throw new HttpError(404, "Not found");
  }
  const type = TYPES[extname(path).toLowerCase()] ?? "application/octet-stream";
  const headers: Record<string, string> = { "content-type": type };
  if (type.startsWith("text/html")) headers["content-security-policy"] = contentSecurityPolicy(deps);
  return new Response(new Uint8Array(body), { headers });
}

/** The window may run only its own code, and talk only to the room server. */
function contentSecurityPolicy(deps: AppProtocolDeps): string {
  const server = new URL(deps.serverOrigin ?? SERVER_ORIGIN);
  const ws = `${server.protocol === "https:" ? "wss:" : "ws:"}//${server.host}`;
  return [
    "default-src 'self'",
    `connect-src 'self' ${server.origin} ${ws}`,
    // Direct video links can come from any https site.
    "media-src 'self' https: blob:",
    "img-src 'self' data:",
    // The design's typeface (Inter) comes from Google Fonts.
    "style-src 'self' 'unsafe-inline' https://fonts.googleapis.com",
    "font-src 'self' data: https://fonts.gstatic.com",
    "object-src 'none'",
    "base-uri 'none'",
  ].join("; ");
}
