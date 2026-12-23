import { DurableObject } from "cloudflare:workers";
import type { Invite } from "@backrow/shared";
import { InviteCore } from "./invite-core.js";
import type { Room } from "./room.js";

const TIDY_EVERY_MS = 24 * 60 * 60_000;

/** The one place that knows every invite code. */
export class Invites extends DurableObject<{ ROOMS: DurableObjectNamespace<Room> }> {
  private readonly core = new InviteCore(this.ctx.storage, ({ code, inviteToken }) =>
    this.env.ROOMS.get(this.env.ROOMS.idFromName(code)).accepts(inviteToken),
  );

  async codeFor(invite: Invite): Promise<string | null> {
    await this.tidyLater();
    return this.core.codeFor(invite);
  }

  async find(inviteCode: string, network: string): Promise<Invite | "unknown" | "tooManyTries"> {
    await this.tidyLater();
    return this.core.find(inviteCode, network);
  }

  async alarm(): Promise<void> {
    if (await this.core.tidy()) await this.tidyLater();
  }

  private async tidyLater(): Promise<void> {
    const storage = this.ctx.storage;
    if ((await storage.getAlarm()) === null) await storage.setAlarm(Date.now() + TIDY_EVERY_MS);
  }
}
