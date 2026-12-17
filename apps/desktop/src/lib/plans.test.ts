import { describe, expect, it } from "vitest";
import type { User } from "@noxxie/shared";
import { centsToText, formatPrice, parsePriceCents, pricingErrors, showsProBadge, toggleBadgePlace } from "./plans";

const bia: User = { id: "bia", name: "Bia" };

describe("Pro badge places", () => {
  it("follows pro and proBadgeIn for other people", () => {
    expect(showsProBadge({ ...bia, pro: true, proBadgeIn: ["messages"] }, "messages")).toBe(true);
    expect(showsProBadge({ ...bia, pro: true, proBadgeIn: ["messages"] }, "profile")).toBe(false);
    expect(showsProBadge({ ...bia, proBadgeIn: ["messages"] }, "messages")).toBe(false);
    // Older servers: only on the profile.
    expect(showsProBadge({ ...bia, pro: true }, "profile")).toBe(true);
    expect(showsProBadge({ ...bia, pro: true }, "members")).toBe(false);
  });

  it("follows the account's own settings for the user", () => {
    const own: User = { ...bia, plan: "pro", showProBadge: true, proBadgeIn: ["members"] };
    expect(showsProBadge(own, "members")).toBe(true);
    expect(showsProBadge({ ...own, showProBadge: false }, "members")).toBe(false);
    expect(showsProBadge({ ...own, plan: "free", pro: true }, "members")).toBe(false);
  });

  it("adds and removes places in a fixed order", () => {
    expect(toggleBadgePlace(["members"], "profile", true)).toEqual(["profile", "members"]);
    expect(toggleBadgePlace(["profile", "messages"], "profile", false)).toEqual(["messages"]);
  });
});

describe("price", () => {
  it("formats cents as money", () => {
    expect(formatPrice({ priceCents: 500, currency: "BRL" }, "pt-BR")).toMatch(/^R\$\s5,00$/);
    expect(formatPrice({ priceCents: 1990, currency: "BRL" }, "en")).toBe("R$19.90");
    expect(centsToText(500, "pt-BR")).toBe("5,00");
    expect(centsToText(100000, "pt-BR")).toBe("1000,00");
  });

  it("reads a price typed in reais", () => {
    expect(parsePriceCents("5,00")).toBe(500);
    expect(parsePriceCents(" 5.5 ")).toBe(550);
    expect(parsePriceCents("12")).toBe(1200);
    expect(parsePriceCents("5,001")).toBeNaN();
    expect(parsePriceCents("abc")).toBeNaN();
    expect(parsePriceCents("")).toBeNaN();
  });

  it("checks the ranges the API checks", () => {
    const ok = { priceCents: 500, currency: "BRL" as const, periodDays: 30, checkoutAvailable: false, betaFree: false };
    expect(pricingErrors(ok)).toEqual({});
    expect(pricingErrors({ ...ok, priceCents: 0, periodDays: 366 })).toEqual({ priceCents: "invalidPrice", periodDays: "invalidPeriod" });
    expect(pricingErrors({ ...ok, priceCents: 100001, periodDays: 1.5 })).toEqual({ priceCents: "invalidPrice", periodDays: "invalidPeriod" });
  });
});
