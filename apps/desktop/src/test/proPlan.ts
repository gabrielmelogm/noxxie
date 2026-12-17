import { act } from "@testing-library/react";
import { vi } from "vitest";
import type { Plans, Pricing, RealtimeEvent, User } from "@noxxie/shared";
import type { Realtime } from "@/lib/realtime";

/** The default plans and price, as the API serves them without changes, but with the beta's free Pro off. */
export const freeLimits = { screenMaxHeight: 720, screenMaxFps: 30, storageBytes: 524288000, roomCapacity: 10, roomScreens: 2 } as const;
export const proLimits = { screenMaxHeight: 1080, screenMaxFps: 60, storageBytes: 5368709120, roomCapacity: 20, roomScreens: 5 } as const;
export const defaultPlans: Plans = { free: freeLimits, pro: proLimits };
export const defaultPricing: Pricing = { priceCents: 500, currency: "BRL", periodDays: 30, checkoutAvailable: false, betaFree: false };
/** The price while anyone may turn Pro on for free (the API's default during the beta). */
export const betaPricing: Pricing = { ...defaultPricing, betaFree: true };

export const freeUser: User = { id: "levi", email: "levi@example.com", name: "Levi", pronouns: "ele/dele", plan: "free", showProBadge: true,
  proUntil: null, proSince: null, proBadgeIn: ["profile", "messages"], limits: freeLimits };
export const proUser: User = { ...freeUser, plan: "pro", pro: true, proUntil: "2027-01-16T12:00:00Z", proSince: "2026-12-17T12:00:00Z", proSource: "admin", limits: proLimits };
/** Pro turned on for free during the beta: no end date. */
export const betaProUser: User = { ...proUser, proUntil: null, proSource: "beta" };

type Handler = (path: string, init?: RequestInit) => { status?: number; body?: unknown } | undefined;

/** `fetch` answering `/config` and `/files` with the defaults, and `handler` first. */
export function mockProApi(handler: Handler = () => undefined) {
  return vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const path = String(input);
    const result = handler(path, init) ?? (
      path.endsWith("/config") ? { body: { plans: defaultPlans, pricing: defaultPricing } }
      : path.endsWith("/files") ? { body: { files: [], used: 1288490189, quota: proLimits.storageBytes, maxFileSize: 26214400 } }
      : undefined);
    if (!result) throw new Error(`Unexpected request: ${init?.method || "GET"} ${path}`);
    return new Response(JSON.stringify(result.body), { status: result.status || 200, headers: { "Content-Type": "application/json" } });
  });
}

export function fakeRealtime() {
  const listeners = new Set<(event: RealtimeEvent) => void>();
  return {
    client: { onEvent: (fn: (event: RealtimeEvent) => void) => { listeners.add(fn); return () => listeners.delete(fn); } } as unknown as Realtime,
    emit: (event: RealtimeEvent) => act(() => listeners.forEach(fn => fn(event))),
  };
}

export function stubDialogs() {
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
    configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); },
  });
  Object.defineProperty(HTMLDialogElement.prototype, "close", {
    configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); },
  });
}
