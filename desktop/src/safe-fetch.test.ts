import { describe, expect, it } from "vitest";
import { checkUrl, isPrivateHost, safeFetch } from "./safe-fetch.js";

const LIMITS = { timeoutMs: 1000, maxBytes: 100 };
const redirect = (to: string) => new Response(null, { status: 302, headers: { location: to } });

describe("checkUrl", () => {
  it("takes only https to public hosts", () => {
    expect(checkUrl("https://addon.test/a").href).toBe("https://addon.test/a");
    for (const bad of [
      "http://addon.test/",
      "file:///C:/secret.txt",
      "https://localhost/",
      "https://192.168.1.1/",
      "https://2130706433/",
      "https://[::1]/",
      "https://user:pass@addon.test/",
      "nonsense",
    ]) {
      expect(() => checkUrl(bad), bad).toThrow();
    }
  });

  it("allows plain http on the person's own network when told to", () => {
    expect(checkUrl("http://192.168.1.5:7000/", true).port).toBe("7000");
    expect(() => checkUrl("http://addon.test/", true)).toThrow();
  });
});

describe("isPrivateHost", () => {
  it("knows private addresses from public ones", () => {
    for (const host of ["10.1.2.3", "172.16.0.1", "172.31.9.9", "169.254.1.1", "100.64.0.1", "router", "nas.local", "a.localhost"]) {
      expect(isPrivateHost(host), host).toBe(true);
    }
    for (const host of ["172.32.0.1", "8.8.8.8", "100.128.0.1", "example.com"]) expect(isPrivateHost(host), host).toBe(false);
  });
});

describe("safeFetch", () => {
  it("follows redirects, checking each address", async () => {
    const seen: string[] = [];
    const answer = await safeFetch("https://a.test/x", LIMITS, async (url) => {
      seen.push(url);
      return url === "https://a.test/x" ? redirect("https://b.test/y") : new Response("hello");
    });
    expect(answer.toString()).toBe("hello");
    expect(seen).toEqual(["https://a.test/x", "https://b.test/y"]);
  });

  it("won't be redirected into the home network", async () => {
    await expect(safeFetch("https://a.test/", LIMITS, async () => redirect("http://192.168.1.1/admin"))).rejects.toThrow(/private/);
  });

  it("gives up on loops, errors and answers that are too big", async () => {
    await expect(safeFetch("https://a.test/", LIMITS, async () => redirect("/again"))).rejects.toThrow(/redirects/);
    await expect(safeFetch("https://a.test/", LIMITS, async () => new Response("no", { status: 500 }))).rejects.toThrow(/500/);
    await expect(safeFetch("https://a.test/", LIMITS, async () => new Response("x".repeat(101)))).rejects.toThrow(/too big/);
  });
});
