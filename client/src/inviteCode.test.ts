import { afterEach, describe, expect, it, vi } from "vitest";
import { appLink, findParty, groupDigits, inviteDigits, linkedRoom } from "./inviteCode";

afterEach(() => vi.unstubAllGlobals());

const answer = (status: number, body: unknown) =>
  vi.stubGlobal("fetch", vi.fn(async () => new Response(typeof body === "string" ? body : JSON.stringify(body), { status })));

describe("inviteDigits", () => {
  it("reads codes however they were pasted", () => {
    expect(inviteDigits("1234 5678")).toBe("12345678");
    expect(inviteDigits(" 1234-5678\n")).toBe("12345678");
    expect(inviteDigits("١٢٣٤ ٥٦٧٨")).toBe("12345678");
    expect(inviteDigits("۱۲۳۴۵۶۷۸")).toBe("12345678");
    expect(inviteDigits("123456789")).toBe("12345678");
  });
});

describe("groupDigits", () => {
  it("splits a code in two once it is past four digits", () => {
    expect(groupDigits("1234")).toBe("1234");
    expect(groupDigits("12345678")).toBe("1234 5678");
  });
});

describe("linkedRoom", () => {
  it("reads a pasted invite link, for the website or the app", () => {
    expect(linkedRoom("https://example.com/r/ABC234#t=tok_1")).toEqual({ code: "ABC234", token: "tok_1" });
    expect(linkedRoom(" backrow://r/ABC234#t=tok-1 ")).toEqual({ code: "ABC234", token: "tok-1" });
    expect(linkedRoom("https://example.com/r/ABC234")).toEqual({ code: "ABC234", token: null });
  });

  it("leaves codes and other links alone", () => {
    expect(linkedRoom("1234 5678")).toBeNull();
    expect(linkedRoom("https://example.com/r/ABC2345")).toBeNull();
    expect(linkedRoom("https://example.com/12345678")).toBeNull();
  });
});

describe("appLink", () => {
  it("keeps the invite token, when there is one", () => {
    expect(appLink({ code: "ABC234", token: "tok_1" })).toBe("backrow://r/ABC234#t=tok_1");
    expect(appLink({ code: "ABC234", token: null })).toBe("backrow://r/ABC234");
  });
});

describe("findParty", () => {
  it("turns a code into the party's full link", async () => {
    answer(200, { code: "ABC234", inviteToken: "tok_1" });
    expect(await findParty("12345678")).toEqual({ found: "backrow://r/ABC234#t=tok_1" });
    expect(fetch).toHaveBeenCalledWith("/api/invites/12345678");
  });

  it("tells a wrong code from too many tries", async () => {
    answer(404, "Not found");
    expect(await findParty("12345678")).toEqual({ problem: "unknown" });
    answer(429, "Too many");
    expect(await findParty("12345678")).toEqual({ problem: "too-many" });
  });

  it("never opens a link from an answer it doesn't recognise", async () => {
    answer(200, "<!doctype html>");
    expect(await findParty("12345678")).toEqual({ problem: "offline" });
    answer(200, { code: "../x", inviteToken: "tok_1" });
    expect(await findParty("12345678")).toEqual({ problem: "offline" });
    vi.stubGlobal("fetch", vi.fn(async () => Promise.reject(new TypeError("offline"))));
    expect(await findParty("12345678")).toEqual({ problem: "offline" });
  });
});
