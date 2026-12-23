import { INVITE_CODE_LENGTH, type Invite } from "@backrow/shared";

/** The part of a Durable Object's storage this needs. */
export interface InviteStore {
  get<T>(key: string): Promise<T | undefined>;
  put<T>(key: string, value: T): Promise<void>;
  delete(key: string): Promise<boolean>;
  list<T>(options: { prefix: string }): Promise<Map<string, T>>;
}

interface SavedInvite extends Invite {
  usedAt: number;
}

interface WrongTries {
  count: number;
  since: number;
}

/** One network may guess wrong this often in TRIES_WINDOW_MS. With 100 million codes, that gets nobody in. */
export const MAX_WRONG_TRIES = 10;
export const TRIES_WINDOW_MS = 10 * 60_000;
/** A code nobody used for this long goes. Its room is long gone, or gets a new one. */
export const INVITE_KEEP_MS = 30 * 24 * 60 * 60_000;
const DAY_MS = 24 * 60 * 60_000;

const inviteKey = (inviteCode: string) => `invite:${inviteCode}`;
const roomKey = (code: string) => `room:${code}`;
const triesKey = (network: string) => `tries:${network}`;

/**
 * Hands out invite codes and looks them up. The room's own token stays the thing that lets people
 * in; a code is only a short name for it, so the number of wrong guesses is limited here.
 */
export class InviteCore {
  constructor(
    private readonly store: InviteStore,
    /** Whether the room is still there and the token is its own. */
    private readonly accepts: (invite: Invite) => Promise<boolean>,
    private readonly now: () => number = Date.now,
    private readonly random: () => string = randomInviteCode,
  ) {}

  /** The room's code: the same one every time, as long as it's used. Null if the room doesn't know the token. */
  async codeFor(invite: Invite): Promise<string | null> {
    // Asked first: other requests may run while this waits, but not between the lines below.
    if (!(await this.accepts(invite))) return null;
    const known = await this.store.get<string>(roomKey(invite.code));
    if (known !== undefined) {
      const saved = await this.store.get<SavedInvite>(inviteKey(known));
      if (saved?.inviteToken === invite.inviteToken) {
        await this.touch(known, saved);
        return known;
      }
      // An older room had the same room code.
      await this.store.delete(inviteKey(known));
    }
    for (;;) {
      const inviteCode = this.random();
      if ((await this.store.get(inviteKey(inviteCode))) !== undefined) continue;
      await this.store.put<SavedInvite>(inviteKey(inviteCode), {
        code: invite.code,
        inviteToken: invite.inviteToken,
        usedAt: this.now(),
      });
      await this.store.put(roomKey(invite.code), inviteCode);
      return inviteCode;
    }
  }

  /** `network` is where the question comes from. */
  async find(inviteCode: string, network: string): Promise<Invite | "unknown" | "tooManyTries"> {
    const tries = await this.store.get<WrongTries>(triesKey(network));
    const recent = tries && this.now() - tries.since < TRIES_WINDOW_MS ? tries : null;
    if (recent && recent.count >= MAX_WRONG_TRIES) return "tooManyTries";
    const saved = await this.store.get<SavedInvite>(inviteKey(inviteCode));
    if (!saved) {
      await this.store.put<WrongTries>(triesKey(network), {
        count: (recent?.count ?? 0) + 1,
        since: recent?.since ?? this.now(),
      });
      return "unknown";
    }
    const invite: Invite = { code: saved.code, inviteToken: saved.inviteToken };
    if (!(await this.accepts(invite))) {
      // The party ended, or was empty too long. That isn't a guess.
      await this.forget(inviteCode, saved);
      return "unknown";
    }
    await this.touch(inviteCode, saved);
    return invite;
  }

  /** Lets go of what's too old to matter. Returns whether anything is left. */
  async tidy(): Promise<boolean> {
    let left = false;
    for (const [key, saved] of await this.store.list<SavedInvite>({ prefix: "invite:" })) {
      if (this.now() - saved.usedAt < INVITE_KEEP_MS) left = true;
      else await this.forget(key.slice("invite:".length), saved);
    }
    for (const [key, tries] of await this.store.list<WrongTries>({ prefix: "tries:" })) {
      if (this.now() - tries.since < TRIES_WINDOW_MS) left = true;
      else await this.store.delete(key);
    }
    return left;
  }

  private async touch(inviteCode: string, saved: SavedInvite): Promise<void> {
    if (this.now() - saved.usedAt < DAY_MS) return;
    await this.store.put<SavedInvite>(inviteKey(inviteCode), { ...saved, usedAt: this.now() });
  }

  private async forget(inviteCode: string, saved: SavedInvite): Promise<void> {
    await this.store.delete(inviteKey(inviteCode));
    // The room code may have gone to a newer room.
    if ((await this.store.get<string>(roomKey(saved.code))) === inviteCode) {
      await this.store.delete(roomKey(saved.code));
    }
  }
}

function randomInviteCode(): string {
  const codes = 10 ** INVITE_CODE_LENGTH;
  // Values past the last whole round would make low codes a little likelier.
  const fair = Math.floor(2 ** 32 / codes) * codes;
  for (;;) {
    const value = crypto.getRandomValues(new Uint32Array(1))[0] ?? 0;
    if (value < fair) return String(value % codes).padStart(INVITE_CODE_LENGTH, "0");
  }
}

/** An address, or for IPv6 the part that belongs to one connection: the rest is free to change. */
export function networkOf(address: string): string {
  if (!address.includes(":")) return address;
  const [head = "", tail] = address.toLowerCase().split("::");
  const groups = head.split(":").filter(Boolean);
  if (tail !== undefined) {
    const after = tail.split(":").filter(Boolean);
    while (groups.length + after.length < 8) groups.push("0");
    groups.push(...after);
  }
  return groups.slice(0, 4).map((group) => group.replace(/^0+(?=.)/, "")).join(":");
}
