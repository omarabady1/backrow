import { HttpError } from "./errors.js";

const MAX_REDIRECTS = 5;

export interface FetchLimits {
  timeoutMs: number;
  maxBytes: number;
  /** For an addon the person runs on their own PC or network: such addresses, and plain http there. */
  allowPrivate?: boolean;
}

export type Fetch = (url: string, init: RequestInit) => Promise<Response>;

/**
 * Fetches an address that came from outside the app (an addon, or something an addon named).
 * Only https to public hosts, checked again at every redirect, so an addon can't make the app
 * reach into the person's own network; and only so many bytes.
 */
export async function safeFetch(address: string, limits: FetchLimits, fetchFn: Fetch = fetch): Promise<Buffer> {
  const response = await safeRequest(address, { signal: AbortSignal.timeout(limits.timeoutMs) }, limits.allowPrivate, fetchFn);
  if (!response.ok) {
    await response.body?.cancel();
    throw new HttpError(502, `It answered with an error (${response.status})`);
  }
  return readUpTo(response, limits.maxBytes);
}

/** The same checks for an answer that's read as it comes, such as a video. */
export async function safeRequest(
  address: string,
  init: { signal: AbortSignal; headers?: Record<string, string> },
  allowPrivate = false,
  fetchFn: Fetch = fetch,
): Promise<Response> {
  let url = checkUrl(address, allowPrivate);
  for (let hop = 0; ; hop++) {
    const response = await fetchFn(url.href, {
      redirect: "manual",
      signal: init.signal,
      headers: { "user-agent": "BackRow", ...init.headers },
    });
    const location = response.headers.get("location");
    if (response.status >= 300 && response.status < 400 && location) {
      await response.body?.cancel();
      if (hop >= MAX_REDIRECTS) throw new HttpError(502, "Too many redirects");
      url = checkUrl(new URL(location, url).href, allowPrivate);
      continue;
    }
    return response;
  }
}

async function readUpTo(response: Response, maxBytes: number): Promise<Buffer> {
  const parts: Uint8Array[] = [];
  let size = 0;
  const reader = response.body?.getReader();
  if (!reader) return Buffer.alloc(0);
  for (;;) {
    const { done, value } = await reader.read();
    if (done) return Buffer.concat(parts);
    size += value.byteLength;
    if (size > maxBytes) {
      await reader.cancel();
      throw new HttpError(502, "Its answer is too big");
    }
    parts.push(value);
  }
}

export function checkUrl(address: string, allowPrivate = false): URL {
  let url: URL;
  try {
    url = new URL(address);
  } catch {
    throw new HttpError(400, "That isn't a web address");
  }
  if (url.username || url.password) throw new HttpError(400, "That address has a sign-in in it");
  const isPrivate = isPrivateHost(url.hostname);
  if (isPrivate && !allowPrivate) throw new HttpError(400, "That address is on a private network");
  if (url.protocol !== "https:" && !(url.protocol === "http:" && isPrivate)) {
    throw new HttpError(400, "The address has to start with https://");
  }
  return url;
}

/** This PC, or an address only reachable on a home or office network. */
export function isPrivateHost(hostname: string): boolean {
  const host = hostname.toLowerCase().replace(/\.$/, "");
  if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".local") || !/[.:]/.test(host)) return true;
  // URL turns every way of writing an IPv4 address into the plain one. No public site is an IPv6 literal.
  if (host.startsWith("[")) return true;
  const m = /^(\d+)\.(\d+)\.\d+\.\d+$/.exec(host);
  if (!m) return false;
  const [a, b] = [Number(m[1]), Number(m[2])];
  return (
    a === 0 || a === 10 || a === 127 || a >= 224 ||
    (a === 100 && b >= 64 && b < 128) ||
    (a === 169 && b === 254) ||
    (a === 172 && b >= 16 && b < 32) ||
    (a === 192 && b === 168)
  );
}
