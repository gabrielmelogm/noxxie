import type { PlanLimits, Plans, Pricing, ProBadgePlace, User } from "@noxxie/shared";
import { formatNumber, getLocale } from "@/i18n";

/** The most space a plan may give (100 GB), as the API checks it. */
export const MAX_STORAGE_BYTES = 100 * 1024 ** 3;
/** People in a room: the calls are a P2P mesh, so it stays small. */
export const ROOM_CAPACITY_RANGE = [2, 25] as const;
export const SCREEN_HEIGHTS = [360, 720, 1080] as const satisfies readonly PlanLimits["screenMaxHeight"][];
export const SCREEN_FPS = [30, 60] as const satisfies readonly PlanLimits["screenMaxFps"][];

export type LimitField = keyof PlanLimits;
/** What is wrong with a field, as a key of the `plans` messages. */
export type LimitError = "invalidScreenHeight" | "invalidScreenFps" | "invalidStorage" | "invalidRoomCapacity" | "invalidRoomScreens";

/** The user's plan in effect is Pro (absent from older servers: free). */
export function isPro(user: User) {
  return user.plan === "pro";
}

/** The places the badge can show, in the order the API keeps them. */
export const BADGE_PLACES = ["profile", "messages", "members"] as const satisfies readonly ProBadgePlace[];

/** Where the badge shows when the server does not tell (older servers): the profile. */
const DEFAULT_BADGE_PLACES: readonly ProBadgePlace[] = ["profile"];

/**
 * Whether the user's "Pro" badge shows in `place`. Your own account (the only
 * one with `plan`) follows its own settings; other people follow `pro` and
 * `proBadgeIn` as the API sends them.
 */
export function showsProBadge(user: User, place: ProBadgePlace) {
  const shown = user.plan !== undefined ? user.plan === "pro" && user.showProBadge !== false : !!user.pro;
  return shown && (user.proBadgeIn ?? DEFAULT_BADGE_PLACES).includes(place);
}

/** `places` with `place` added or removed, in the API's order. */
export function toggleBadgePlace(places: readonly ProBadgePlace[], place: ProBadgePlace, on: boolean): ProBadgePlace[] {
  return BADGE_PLACES.filter(item => item === place ? on : places.includes(item));
}

/** The price as money in the app's language, e.g. "R$ 5,00". */
export function formatPrice(pricing: Pick<Pricing, "priceCents" | "currency">, locale = getLocale()) {
  return formatNumber(pricing.priceCents / 100, { style: "currency", currency: pricing.currency }, locale);
}

export const PRICE_CENTS_RANGE = [1, 100000] as const;
export const PERIOD_DAYS_RANGE = [1, 365] as const;

/** Cents from a price typed in reais ("5,00", "5.5", "12"), or NaN. */
export function parsePriceCents(text: string) {
  const match = /^(\d{1,9})(?:[.,](\d{1,2}))?$/.exec(text.trim());
  if (!match) return NaN;
  return Number(match[1]) * 100 + Number((match[2] ?? "").padEnd(2, "0"));
}

/** Cents as the price field shows them, e.g. 500 → "5,00" in Portuguese. */
export function centsToText(cents: number, locale = getLocale()) {
  return formatNumber(cents / 100, { minimumFractionDigits: 2, maximumFractionDigits: 2, useGrouping: false }, locale);
}

/** Same rules as the API (`PUT /admin/config/pricing`). */
export function pricingErrors(pricing: Pricing): { priceCents?: "invalidPrice"; periodDays?: "invalidPeriod" } {
  const errors: { priceCents?: "invalidPrice"; periodDays?: "invalidPeriod" } = {};
  const inRange = (value: number, [min, max]: readonly [number, number]) => Number.isInteger(value) && value >= min && value <= max;
  if (!inRange(pricing.priceCents, PRICE_CENTS_RANGE)) errors.priceCents = "invalidPrice";
  if (!inRange(pricing.periodDays, PERIOD_DAYS_RANGE)) errors.periodDays = "invalidPeriod";
  return errors;
}

/** Same rules as the API (`PUT /admin/config/plans`), so mistakes show before saving. */
export function limitErrors(limits: PlanLimits): Partial<Record<LimitField, LimitError>> {
  const errors: Partial<Record<LimitField, LimitError>> = {};
  if (!(SCREEN_HEIGHTS as readonly number[]).includes(limits.screenMaxHeight)) errors.screenMaxHeight = "invalidScreenHeight";
  if (!(SCREEN_FPS as readonly number[]).includes(limits.screenMaxFps)) errors.screenMaxFps = "invalidScreenFps";
  if (!Number.isSafeInteger(limits.storageBytes) || limits.storageBytes <= 0 || limits.storageBytes > MAX_STORAGE_BYTES) {
    errors.storageBytes = "invalidStorage";
  }
  const [min, max] = ROOM_CAPACITY_RANGE;
  const capacity = Number.isInteger(limits.roomCapacity) && limits.roomCapacity >= min && limits.roomCapacity <= max;
  if (!capacity) errors.roomCapacity = "invalidRoomCapacity";
  if (!Number.isInteger(limits.roomScreens) || limits.roomScreens < 1 || (capacity && limits.roomScreens > limits.roomCapacity)) {
    errors.roomScreens = "invalidRoomScreens";
  }
  return errors;
}

export function plansErrors(plans: Plans) {
  return { free: limitErrors(plans.free), pro: limitErrors(plans.pro) };
}

export function plansValid(plans: Plans) {
  const errors = plansErrors(plans);
  return !Object.keys(errors.free).length && !Object.keys(errors.pro).length;
}
