import type { Locale } from "@/i18n/config";
import { PRO } from "@/i18n/dictionaries/pro";

// The Free and Pro plans for the /pro page: the limits and the price an admin
// sets in the app (remote configuration, `GET /api/plans` on the API). The
// page is rebuilt at most every few minutes; while the API can't be reached,
// it shows the defaults the API itself uses.

export type PlanLimits = {
  screenMaxHeight: number;
  screenMaxFps: number;
  storageBytes: number;
  roomCapacity: number;
  roomScreens: number;
};

export type Pricing = {
  priceCents: number;
  currency: string;
  periodDays: number;
  checkoutAvailable: boolean;
  /** Pro is free while the app is in beta ("Experimente grátis" in the app). */
  betaFree: boolean;
};

export type PlanConfig = { plans: { free: PlanLimits; pro: PlanLimits }; pricing: Pricing };

/** How often the page asks the API again, in seconds. */
export const PLANS_REVALIDATE = 300;

const API_URL = (process.env.NOXXIE_API_URL || "https://api.noxxie.io/api").replace(/\/$/, "");
const TIMEOUT_MS = 3_000;

/** The same as the API's defaults (`apps/api/src/plans.rs`). */
export const DEFAULT_CONFIG: PlanConfig = {
  plans: {
    free: { screenMaxHeight: 720, screenMaxFps: 30, storageBytes: 524_288_000, roomCapacity: 10, roomScreens: 2 },
    pro: { screenMaxHeight: 1080, screenMaxFps: 60, storageBytes: 5_368_709_120, roomCapacity: 20, roomScreens: 5 },
  },
  pricing: { priceCents: 500, currency: "BRL", periodDays: 30, checkoutAvailable: false, betaFree: true },
};

const count = (value: unknown, min: number, max: number) =>
  typeof value === "number" && Number.isInteger(value) && value >= min && value <= max;

function validLimits(value: unknown): value is PlanLimits {
  const limits = value as Partial<PlanLimits> | null;
  return !!limits
    && [360, 720, 1080].includes(limits.screenMaxHeight as number)
    && [30, 60].includes(limits.screenMaxFps as number)
    && count(limits.storageBytes, 1, 100 * 1024 ** 3)
    && count(limits.roomCapacity, 2, 25)
    && count(limits.roomScreens, 1, limits.roomCapacity as number);
}

/** Only what the page knows how to show; anything else means "use the defaults". */
export function parseConfig(value: unknown): PlanConfig | null {
  const config = value as { plans?: { free?: unknown; pro?: unknown }; pricing?: Partial<Pricing> } | null;
  const pricing = config?.pricing;
  if (!config?.plans || !validLimits(config.plans.free) || !validLimits(config.plans.pro) || !pricing) return null;
  if (!count(pricing.priceCents, 1, 100_000) || !count(pricing.periodDays, 1, 365) || pricing.currency !== "BRL") return null;
  return {
    plans: { free: config.plans.free, pro: config.plans.pro },
    pricing: {
      priceCents: pricing.priceCents!,
      currency: pricing.currency,
      periodDays: pricing.periodDays!,
      checkoutAvailable: pricing.checkoutAvailable === true,
      // Older APIs don't send it; they also have no free trial.
      betaFree: pricing.betaFree === true,
    },
  };
}

export async function loadPlans(): Promise<PlanConfig> {
  try {
    const response = await fetch(`${API_URL}/plans`, {
      next: { revalidate: PLANS_REVALIDATE },
      signal: AbortSignal.timeout(TIMEOUT_MS),
    });
    if (!response.ok) return DEFAULT_CONFIG;
    return parseConfig(await response.json()) ?? DEFAULT_CONFIG;
  } catch {
    return DEFAULT_CONFIG;
  }
}

/** "R$ 5,00" in pt-BR, "R$5.00" in English, "5,00 R$" in Spanish. */
export function formatPrice({ priceCents, currency }: Pricing, locale: Locale) {
  // narrowSymbol: Spanish has no symbol for BRL and would print "5,00 BRL".
  return new Intl.NumberFormat(locale, { style: "currency", currency, currencyDisplay: "narrowSymbol" }).format(priceCents / 100);
}

/** "every 30 days", "a cada 30 dias", "cada 30 días" (from the /pro dictionary). */
export function formatPeriod(days: number, locale: Locale) {
  return PRO[locale].period(days);
}

/**
 * "500 MB", "5 GB", "1.5 GB" / "1,5 GB", in the same units as the app
 * (1 GB = 1024 MB) and with the language's decimal separator.
 */
export function formatBytes(bytes: number, locale: Locale) {
  const gb = bytes / 1024 ** 3;
  if (gb >= 1) return `${new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }).format(gb)} GB`;
  return `${Math.round(bytes / 1024 ** 2)} MB`;
}
