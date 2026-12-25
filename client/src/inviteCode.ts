import { DEEP_LINK_SCHEME } from "@backrow/shared";

/** Invite codes are 8 digits, shown as "1234 5678". */
export const INVITE_CODE_LENGTH = 8;

/** The digits in what someone typed or pasted: spaces and dashes go, Arabic digits become 0-9. */
export function inviteDigits(typed: string): string {
  return typed
    .replace(/[\u0660-\u0669]/g, (d) => String(d.charCodeAt(0) - 0x0660))
    .replace(/[\u06f0-\u06f9]/g, (d) => String(d.charCodeAt(0) - 0x06f0))
    .replace(/\D/g, "")
    .slice(0, INVITE_CODE_LENGTH);
}

export function groupDigits(digits: string): string {
  return digits.length > 4 ? `${digits.slice(0, 4)} ${digits.slice(4)}` : digits;
}

export interface InvitedRoom {
  code: string;
  token: string | null;
}

/** The room in an invite link that was pasted, whether it opens the website or the app. */
export function linkedRoom(typed: string): InvitedRoom | null {
  const link = /\/r\/([A-Z0-9]{6})(?![A-Z0-9])\/?(?:#t=([A-Za-z0-9_-]+))?/.exec(typed);
  return link ? { code: link[1]!, token: link[2] ?? null } : null;
}

/** The link that opens a party in the installed app. */
export function appLink(room: InvitedRoom): string {
  return `${DEEP_LINK_SCHEME}://r/${room.code}${room.token ? `#t=${room.token}` : ""}`;
}

export type InviteLookup = { found: string } | { problem: "unknown" | "too-many" | "offline" };

/** Asks the room server which party a code is for, as the link that opens it in the app. */
export async function findParty(digits: string): Promise<InviteLookup> {
  try {
    const res = await fetch(`/api/invites/${digits}`);
    if (res.status === 404) return { problem: "unknown" };
    if (res.status === 429) return { problem: "too-many" };
    if (!res.ok) return { problem: "offline" };
    const { code, inviteToken } = (await res.json()) as { code?: unknown; inviteToken?: unknown };
    if (typeof code !== "string" || !/^[A-Z0-9]{6}$/.test(code)) return { problem: "offline" };
    if (typeof inviteToken !== "string" || !/^[A-Za-z0-9_-]+$/.test(inviteToken)) return { problem: "offline" };
    return { found: appLink({ code, token: inviteToken }) };
  } catch {
    return { problem: "offline" };
  }
}
