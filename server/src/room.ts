import { DurableObject } from "cloudflare:workers";
import { MAX_SUBTITLE_MESSAGE_BYTES, ROOM_KEEP_MS } from "@backrow/shared";
import type { ChatMessage, ServerMessage } from "@backrow/shared";
import {
  RoomCore,
  sameSecret,
  type Connection,
  type RoomSecrets,
  type SavedRoomState,
} from "./room-core.js";


const chatKey = (id: number) => `chat:${String(id).padStart(10, "0")}`;

/**
 * One Durable Object per room code. Secrets, playback state, settings and chat are kept in
 * storage, so a restart (a deploy, or Cloudflare moving the object) doesn't reset the room.
 * Members and shared subtitle files are only in memory: clients rejoin by themselves, and a
 * subtitle lost to a restart is shared again the next time someone downloads it.
 */
export class Room extends DurableObject {
  private core: RoomCore | null = null;

  /** Called once by the Worker when the room is created. False if the code is already taken. */
  async init(secrets: RoomSecrets): Promise<boolean> {
    if (await this.ctx.storage.get("secrets")) return false;
    await this.ctx.storage.put("secrets", secrets);
    await this.ctx.storage.setAlarm(Date.now() + ROOM_KEEP_MS);
    return true;
  }

  /** Whether this room is still there and the token is its own. */
  async accepts(inviteToken: string): Promise<boolean> {
    const secrets = await this.ctx.storage.get<RoomSecrets>("secrets");
    return secrets !== undefined && sameSecret(inviteToken, secrets.inviteToken);
  }

  async fetch(request: Request): Promise<Response> {
    if (request.headers.get("Upgrade") !== "websocket") {
      return new Response("Expected a WebSocket", { status: 426 });
    }
    const core = await this.loadCore();
    const { 0: client, 1: socket } = new WebSocketPair();
    socket.accept();
    if (!core) {
      // Ended, or empty too long. Saying so (rather than refusing the socket) lets the app stop
      // trying and show what it saved of the party.
      socket.send(JSON.stringify({ type: "closed", reason: "gone" } satisfies ServerMessage));
      socket.close(1000);
      return new Response(null, { status: 101, webSocket: client });
    }
    const connection: Connection = {
      send: (message) => {
        try {
          socket.send(JSON.stringify(message));
        } catch {
          // The socket already closed; its close event cleans up.
        }
      },
      close: () => socket.close(1000),
    };
    core.connect(connection);
    socket.addEventListener("message", (event) => {
      // parseClientMessage holds every message but a shared subtitle file to the ordinary size.
      if (typeof event.data !== "string" || event.data.length > MAX_SUBTITLE_MESSAGE_BYTES) {
        connection.send({ type: "error", message: "Invalid message" });
        return;
      }
      core.message(connection, event.data);
    });
    // 1001: the app's window closed. BackRow up to 0.2.0 says no other goodbye when it does.
    socket.addEventListener("close", (event) => core.disconnect(connection, event.code === 1001));
    socket.addEventListener("error", () => core.disconnect(connection));
    return new Response(null, { status: 101, webSocket: client });
  }

  /** Deletes the room once it has been empty for ROOM_KEEP_MS. */
  async alarm(): Promise<void> {
    if (this.core && this.core.memberCount > 0) return;
    await this.destroy();
  }

  private async loadCore(): Promise<RoomCore | null> {
    if (this.core) return this.core;
    const storage = this.ctx.storage;
    const secrets = await storage.get<RoomSecrets>("secrets");
    if (!secrets) return null;
    const state = (await storage.get<SavedRoomState>("state")) ?? null;
    const chat = [...(await storage.list<ChatMessage>({ prefix: "chat:" })).values()];
    // Another request may have loaded the core while this one was awaiting storage.
    this.core ??= new RoomCore(
      secrets,
      {
        onActive: () => void storage.deleteAlarm(),
        onEmpty: () => void storage.setAlarm(Date.now() + ROOM_KEEP_MS),
        onEnded: () => void this.destroy(),
        save: (saved) => void storage.put("state", saved),
        saveChat: (message, droppedId) => {
          void storage.put(chatKey(message.id), message);
          if (droppedId !== null) void storage.delete(chatKey(droppedId));
        },
      },
      Date.now,
      { state, chat },
    );
    return this.core;
  }

  private async destroy(): Promise<void> {
    this.core = null;
    await this.ctx.storage.deleteAlarm();
    await this.ctx.storage.deleteAll();
  }
}
