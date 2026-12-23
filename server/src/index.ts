import {
  ROOM_CODE_ALPHABET,
  ROOM_CODE_LENGTH,
  isInviteCode,
  isRoomCode,
  type CreateRoomResponse,
  type Invite,
  type InviteCodeResponse,
} from "@backrow/shared";
import { networkOf } from "./invite-core.js";
import type { Invites } from "./invites.js";
import type { Room } from "./room.js";

export { Invites } from "./invites.js";
export { Room } from "./room.js";

// The website's files are served by Workers static assets (see wrangler.jsonc);
// only /healthz, /api/* and /ws/* reach this code. The desktop app uses /api and /ws.

interface Env {
  ROOMS: DurableObjectNamespace<Room>;
  INVITES: DurableObjectNamespace<Invites>;
}

function randomCode(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(ROOM_CODE_LENGTH));
  // 256 is not a multiple of the alphabet size; the slight bias doesn't matter for room codes.
  return Array.from(bytes, (b) => ROOM_CODE_ALPHABET[b % ROOM_CODE_ALPHABET.length]).join("");
}

/** 128 random bits as base64url (22 characters). */
function randomSecret(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  return btoa(String.fromCharCode(...bytes))
    .replaceAll("+", "-")
    .replaceAll("/", "_")
    .replace(/=+$/, "");
}

async function createRoom(env: Env): Promise<Response> {
  for (let attempt = 0; attempt < 5; attempt++) {
    const code = randomCode();
    const secrets = { inviteToken: randomSecret(), hostKey: randomSecret() };
    const room = env.ROOMS.get(env.ROOMS.idFromName(code));
    if (await room.init(secrets)) {
      const body: CreateRoomResponse = { code, ...secrets };
      // The desktop app calls from its own app:// origin. Rooms are open to anyone with the
      // link anyway, and no cookies are involved, so any origin may create one.
      return Response.json(body, { status: 201, headers: { "access-control-allow-origin": "*" } });
    }
  }
  return new Response("Could not create a room", { status: 503 });
}

/** Bigger than any invite. */
const MAX_INVITE_BYTES = 1024;

function readInvite(body: string): Invite | null {
  if (body.length > MAX_INVITE_BYTES) return null;
  let data: unknown;
  try {
    data = JSON.parse(body);
  } catch {
    return null;
  }
  if (typeof data !== "object" || data === null) return null;
  const { code, inviteToken } = data as Record<string, unknown>;
  if (typeof code !== "string" || typeof inviteToken !== "string" || !isRoomCode(code)) return null;
  return { code, inviteToken };
}

const allInvites = (env: Env) => env.INVITES.get(env.INVITES.idFromName("all"));

/** The short code for a room, for anyone who has its link. */
async function inviteCode(request: Request, env: Env): Promise<Response> {
  const invite = readInvite(await request.text());
  if (!invite) return new Response("Bad request", { status: 400 });
  const code = await allInvites(env).codeFor(invite);
  if (code === null) return new Response("Not found", { status: 404 });
  const body: InviteCodeResponse = { inviteCode: code };
  return Response.json(body, { headers: { "cache-control": "no-store" } });
}

/** What a code someone typed stands for. */
async function findInvite(code: string, request: Request, env: Env): Promise<Response> {
  const network = networkOf(request.headers.get("cf-connecting-ip") ?? "unknown");
  const invite = await allInvites(env).find(code, network);
  if (invite === "tooManyTries") return new Response("Too many wrong codes", { status: 429 });
  if (invite === "unknown") return new Response("Not found", { status: 404 });
  return Response.json(invite, { headers: { "cache-control": "no-store" } });
}

export default {
  async fetch(request, env): Promise<Response> {
    const { pathname } = new URL(request.url);
    if (pathname === "/healthz") return new Response("ok");
    if (pathname === "/api/rooms") {
      return request.method === "POST"
        ? createRoom(env)
        : new Response("Method not allowed", { status: 405 });
    }
    if (pathname === "/api/invites" && request.method === "POST") return inviteCode(request, env);
    const typed = /^\/api\/invites\/([^/]+)$/.exec(pathname);
    if (typed?.[1] && isInviteCode(typed[1]) && request.method === "GET") {
      return findInvite(typed[1], request, env);
    }
    const ws = /^\/ws\/([^/]+)$/.exec(pathname);
    if (ws?.[1] && isRoomCode(ws[1])) {
      return env.ROOMS.get(env.ROOMS.idFromName(ws[1])).fetch(request);
    }
    return new Response("Not found", { status: 404 });
  },
} satisfies ExportedHandler<Env>;
