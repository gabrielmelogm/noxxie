"use client";

import { usePathname, useRouter } from "next/navigation";
import { LOCALES, LOCALE_COOKIE, LOCALE_NAMES, isLocale, type Locale } from "@/i18n/config";

/** A year: the choice outlives the visit. */
const COOKIE_MAX_AGE = 60 * 60 * 24 * 365;

/** The same page in another language, remembered for the next visit. */
export function LanguageSwitcher({ locale, label }: { locale: Locale; label: string }) {
  const router = useRouter();
  const pathname = usePathname() ?? `/${locale}`;
  const [, first, ...rest] = pathname.split("/");
  const tail = isLocale(first) ? rest.join("/") : [first, ...rest].filter(Boolean).join("/");

  return (
    <label className="relative flex items-center rounded-lg text-ink-muted transition-colors focus-within:text-ink hover:text-ink">
      <span className="sr-only">{label}</span>
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" className="pointer-events-none absolute left-2.5 size-4">
        <circle cx="12" cy="12" r="9" />
        <path d="M3 12h18M12 3a14 14 0 0 1 0 18M12 3a14 14 0 0 0 0 18" />
      </svg>
      <select
        value={locale}
        onChange={event => {
          const next = event.target.value;
          if (!isLocale(next)) return;
          document.cookie = `${LOCALE_COOKIE}=${next}; path=/; max-age=${COOKIE_MAX_AGE}; samesite=lax`;
          // Each language has its own root layout, so this loads the page anew (with its <html lang>).
          router.push(`/${next}${tail ? `/${tail}` : ""}${window.location.hash}`);
        }}
        className="cursor-pointer appearance-none rounded-lg bg-transparent py-2 pl-8 pr-2 font-semibold outline-none focus-visible:ring-2 focus-visible:ring-brand-text/60"
      >
        {LOCALES.map(code => (
          <option key={code} value={code} lang={code} className="bg-surface text-ink">
            {LOCALE_NAMES[code]}
          </option>
        ))}
      </select>
    </label>
  );
}
