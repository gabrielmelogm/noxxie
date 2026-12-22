import type { Locale } from "@/i18n";
import { openExternal } from "./external";
import { SITE_URL } from "./updater";

/** Opens the terms or the privacy policy, on the site, in the app's language. */
export function openLegal(page: "terms" | "privacy", locale: Locale) {
  void openExternal(`${SITE_URL}/${locale}/${page}`).catch(() => {});
}
