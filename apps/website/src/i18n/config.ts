// The site's languages: the same three as the app. Every page lives under
// /<locale> (app/[lang]); `proxy.ts` sends visitors without one to the language
// they chose before (cookie) or their browser's, and to English otherwise.

export const LOCALES = ["en", "pt-BR", "es"] as const;
export type Locale = (typeof LOCALES)[number];

/** For anyone whose browser asks for a language the site doesn't have. */
export const DEFAULT_LOCALE: Locale = "en";

/** Remembers the language picked in the header (read by `proxy.ts`). */
export const LOCALE_COOKIE = "NEXT_LOCALE";

export const isLocale = (value: string | undefined | null): value is Locale =>
  !!value && (LOCALES as readonly string[]).includes(value);

/** Each language's name, written in that language, for the switcher. */
export const LOCALE_NAMES: Record<Locale, string> = { en: "English", "pt-BR": "Português", es: "Español" };

/** Open Graph wants underscores and a region. */
export const OG_LOCALES: Record<Locale, string> = { en: "en_US", "pt-BR": "pt_BR", es: "es_ES" };

/**
 * The best of our languages for an Accept-Language header: the first one,
 * by weight, whose language (`pt`, `es`, `en`) we have; Portuguese of any
 * region gets pt-BR.
 */
export function negotiate(header: string | null | undefined): Locale {
  const wanted = (header ?? "")
    .split(",")
    .map((part, index) => {
      const [tag, ...params] = part.trim().split(";");
      const q = params.map(p => p.trim()).find(p => p.startsWith("q="));
      const weight = q ? Number(q.slice(2)) : 1;
      return { tag: tag.trim().toLowerCase(), weight: Number.isFinite(weight) ? weight : 0, index };
    })
    .filter(item => item.tag && item.weight > 0)
    .sort((a, b) => b.weight - a.weight || a.index - b.index);
  for (const { tag } of wanted) {
    const language = tag.split("-")[0];
    if (language === "pt") return "pt-BR";
    if (language === "es") return "es";
    if (language === "en") return "en";
  }
  return DEFAULT_LOCALE;
}

/** A page's path in a language: `localePath("es", "/pro")` is `/es/pro`. */
export function localePath(locale: Locale, path = "/") {
  return path === "/" ? `/${locale}` : `/${locale}${path}`;
}

/** Canonical and hreflang links for a page in every language, for `metadata.alternates`. */
export function alternates(locale: Locale, path = "/") {
  return {
    canonical: localePath(locale, path),
    languages: {
      ...Object.fromEntries(LOCALES.map(l => [l, localePath(l, path)])),
      "x-default": localePath(DEFAULT_LOCALE, path),
    },
  };
}

/** Open Graph locale of the page and of its other versions. */
export function ogLocales(locale: Locale) {
  return { locale: OG_LOCALES[locale], alternateLocale: LOCALES.filter(l => l !== locale).map(l => OG_LOCALES[l]) };
}
