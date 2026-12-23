import Link from "next/link";
import { NoxxieMark, Wordmark } from "@/components/Brand";
import { LanguageSwitcher } from "@/components/LanguageSwitcher";
import { localePath, type Locale } from "@/i18n/config";
import { COMMON } from "@/i18n/dictionaries/common";
import { WEB_APP } from "@/lib/web-app";

/** The bar at the top of every page. `current` marks the page it is on. */
export function SiteHeader({ locale, current }: { locale: Locale; current?: "/pro" }) {
  const t = COMMON[locale].header;
  const home = localePath(locale);
  // The home page's section ids stay the same in every language, so old links keep working.
  const links = [
    { key: "features", href: `${home}#recursos`, label: t.features, path: undefined },
    { key: "pro", href: localePath(locale, "/pro"), label: t.pro, path: "/pro" as const },
    { key: "download", href: `${home}#download`, label: t.download, path: undefined },
  ];

  return (
    <header className="sticky top-0 z-50 border-b border-line/70 bg-page/75 backdrop-blur-xl">
      <nav className="mx-auto flex h-16 max-w-6xl items-center justify-between px-3 sm:px-6">
        <Link href={home} className="flex items-center gap-2.5 text-xl transition-opacity hover:opacity-80">
          <NoxxieMark className="size-6" />
          <Wordmark />
          <span className="hidden rounded-md bg-brand-soft px-1.5 py-0.5 text-[0.6rem] font-bold uppercase tracking-wider text-brand-text sm:inline">{t.beta}</span>
        </Link>
        <div className="flex items-center gap-1 text-sm font-semibold sm:gap-2">
          {links.map(link => {
            const active = link.path !== undefined && link.path === current;
            // Pro also shows on phones, where the other links don't fit.
            const visibility = link.key === "pro" ? "block" : "hidden md:block";
            return (
              <Link
                key={link.key}
                href={link.href}
                aria-current={active ? "page" : undefined}
                className={`${visibility} rounded-lg px-2 py-2 transition-colors hover:bg-fill hover:text-ink sm:px-3 ${active ? "text-ink" : "text-ink-muted"}`}
              >
                {link.label}
              </Link>
            );
          })}
          <LanguageSwitcher locale={locale} label={t.language} />
          <a href={WEB_APP} className="btn-brand whitespace-nowrap rounded-xl px-3 py-2 sm:px-4">{t.openApp}</a>
        </div>
      </nav>
    </header>
  );
}
