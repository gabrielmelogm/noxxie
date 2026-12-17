import type { ReactNode } from "react";
import { SiteFooter } from "@/components/SiteFooter";
import { SiteHeader } from "@/components/SiteHeader";
import type { Locale } from "@/i18n/config";
import { LEGAL } from "@/i18n/dictionaries/legal";

/** Contact for privacy requests and questions about the terms. */
export const LEGAL_CONTACT = "dev.gabrielmelo@gmail.com";

/**
 * A section of a legal page. The `id` is the anchor in the URL and is the same
 * in every language, so links to a section keep working after a switch.
 */
export type LegalSection = { id: string; title: string; body: ReactNode };

/** A legal page in one language: metadata, heading, intro and sections. */
export type LegalDocument = {
  meta: { title: string; description: string };
  title: string;
  intro: ReactNode;
  sections: LegalSection[];
};

/** "December 1, 2026", "1 de dezembro de 2026", "1 de diciembre de 2026". */
function formatDate(isoDate: string, locale: Locale) {
  return new Intl.DateTimeFormat(locale, { dateStyle: "long", timeZone: "UTC" }).format(new Date(`${isoDate}T00:00:00Z`));
}

/** Static layout shared by the privacy policy and the terms of service. */
export function LegalPage({
  locale,
  title,
  intro,
  updated,
  sections,
}: {
  locale: Locale;
  title: string;
  intro: ReactNode;
  /** Date of the current version, `YYYY-MM-DD`. */
  updated: string;
  sections: LegalSection[];
}) {
  const t = LEGAL[locale];
  return (
    <>
      <SiteHeader locale={locale} />

      <main className="mx-auto max-w-3xl px-4 pb-24 pt-14 sm:px-6">
        <p className="text-sm font-bold uppercase tracking-[0.2em] text-brand-text">{t.eyebrow}</p>
        <h1 className="mt-3 text-4xl font-extrabold tracking-tight sm:text-5xl">{title}</h1>
        <p className="mt-3 text-sm text-ink-subtle">{t.updated} <time dateTime={updated}>{formatDate(updated, locale)}</time></p>
        <div className="mt-6 text-lg leading-relaxed text-ink-muted">{intro}</div>

        <nav aria-label={t.onThisPage} className="mt-10 rounded-3xl border border-line bg-surface/80 p-6">
          <p className="text-xs font-bold uppercase tracking-[0.2em] text-ink-subtle">{t.onThisPage}</p>
          <ol className="mt-4 grid gap-x-6 gap-y-2 text-sm font-semibold sm:grid-cols-2">
            {sections.map((section, i) => (
              <li key={section.id}>
                <a href={`#${section.id}`} className="text-ink-muted transition-colors hover:text-brand-text">
                  {i + 1}. {section.title}
                </a>
              </li>
            ))}
          </ol>
        </nav>

        <div className="mt-14 flex flex-col gap-12">
          {sections.map((section, i) => (
            <section key={section.id} id={section.id} className="scroll-mt-24">
              <h2 className="text-2xl font-extrabold tracking-tight">
                <span className="text-brand-text">{i + 1}.</span> {section.title}
              </h2>
              <div className="legal-prose mt-4">{section.body}</div>
            </section>
          ))}
        </div>
      </main>

      <SiteFooter locale={locale} />
    </>
  );
}

/** Mail link to the legal contact. */
export function ContactLink() {
  return <a href={`mailto:${LEGAL_CONTACT}`}>{LEGAL_CONTACT}</a>;
}
