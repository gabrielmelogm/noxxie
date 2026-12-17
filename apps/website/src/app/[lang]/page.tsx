import type { CSSProperties, ReactNode } from "react";
import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { alternates, isLocale, ogLocales } from "@/i18n/config";
import { COMMON } from "@/i18n/dictionaries/common";
import { HOME, type FeatureId, type SpeedId } from "@/i18n/dictionaries/home";
import { AppMockup } from "@/components/AppMockup";
import { AppIcon, NoxxieMark } from "@/components/Brand";
import { DownloadCards, HeroDownload } from "@/components/Download";
import { MotionVars } from "@/components/MotionVars";
import { Reveal } from "@/components/Reveal";
import { SiteFooter } from "@/components/SiteFooter";
import { SiteHeader } from "@/components/SiteHeader";
import { TiltCard } from "@/components/TiltCard";

const depth = (d: number) => ({ "--d": d }) as CSSProperties;

function Icon({ children }: { children: ReactNode }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" className="size-6">
      {children}
    </svg>
  );
}

// The texts, in the order shown, are in i18n/dictionaries/home.tsx.
const FEATURE_ICONS: Record<FeatureId, ReactNode> = {
  servers: <Icon><path d="M4 6h16M4 12h16M4 18h10" /></Icon>,
  voice: <Icon><rect x="9" y="3" width="6" height="11" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" /></Icon>,
  screen: <Icon><rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8M12 16v4" /></Icon>,
  discord: <Icon><path d="M12 3v12M7 10l5 5 5-5M5 21h14" /></Icon>,
  alerts: <Icon><path d="M6 8a6 6 0 1 1 12 0c0 7 3 8 3 8H3s3-1 3-8M10 20a2 2 0 0 0 4 0" /></Icon>,
  themes: <Icon><circle cx="12" cy="12" r="9" /><path d="M12 3a9 9 0 0 0 0 18z" fill="currentColor" /></Icon>,
};

const SPEED_ICONS: Record<SpeedId, ReactNode> = {
  games: <Icon><path d="M3 12h4l3-8 4 16 3-8h4" /></Icon>,
  light: <Icon><rect x="3" y="4" width="18" height="16" rx="2" /><path d="M3 9h18" /></Icon>,
  messages: <Icon><rect x="3" y="4" width="18" height="7" rx="2" /><rect x="3" y="13" width="18" height="7" rx="2" /><path d="M7 7.5h.01M7 16.5h.01" /></Icon>,
};

const keys = <K extends string>(record: Record<K, unknown>) => Object.keys(record) as K[];

export async function generateMetadata({ params }: PageProps<"/[lang]">): Promise<Metadata> {
  const { lang } = await params;
  if (!isLocale(lang)) return {};
  const { meta } = COMMON[lang];
  return {
    title: meta.title,
    description: meta.description,
    alternates: alternates(lang, "/"),
    openGraph: {
      title: meta.title,
      description: meta.ogDescription,
      type: "website",
      ...ogLocales(lang),
    },
  };
}

function Background() {
  return (
    <div className="pointer-events-none fixed inset-0 -z-10 overflow-hidden" aria-hidden="true">
      <div className="parallax absolute -left-48 -top-48 size-[34rem] rounded-full bg-glow/10 blur-[140px]" style={depth(1.2)} />
      {/* The mark, huge and faint, behind the hero */}
      <div className="parallax absolute -right-24 -top-10 opacity-[0.06] sm:right-0" style={depth(0.6)}>
        <NoxxieMark className="size-[34rem]" />
      </div>
      <div className="grid-floor absolute inset-x-[-50%] top-[60%] h-[120%] opacity-60" />
    </div>
  );
}

export default async function Home({ params }: PageProps<"/[lang]">) {
  const { lang } = await params;
  if (!isLocale(lang)) notFound();
  const t = HOME[lang];
  return (
    <>
      <MotionVars />
      <Background />

      <SiteHeader locale={lang} />

      <main>
        {/* Hero */}
        <section className="relative mx-auto grid max-w-6xl grid-cols-1 items-center gap-16 overflow-x-clip px-4 pb-24 pt-14 sm:px-6 lg:min-h-[calc(100svh-4rem)] lg:grid-cols-[1fr_1.1fr] lg:gap-10 lg:overflow-visible lg:pb-16">
          <div className="flex flex-col items-center text-center lg:items-start lg:text-left">
            <Reveal>
              <span className="inline-flex items-center gap-2 rounded-full border border-line bg-surface/80 py-1 pl-1 pr-3.5 text-xs font-bold text-ink-muted">
                <span className="rounded-full bg-brand px-2 py-0.5 text-[0.65rem] uppercase tracking-wider text-on-brand">{t.hero.beta}</span>
                {t.hero.badge}
              </span>
            </Reveal>
            <Reveal delay={80}>
              <h1 className="mt-6 text-5xl font-extrabold leading-[1.02] tracking-tight sm:text-6xl lg:text-7xl">
                {t.hero.title}
                <br />
                <span className="text-brand-text">{t.hero.titleAccent}</span>
              </h1>
            </Reveal>
            <Reveal delay={160}>
              <p className="mt-6 max-w-lg text-lg leading-relaxed text-ink-muted">
                {t.hero.text}
              </p>
            </Reveal>
            <Reveal delay={240} className="mt-10">
              <HeroDownload locale={lang} />
            </Reveal>
          </div>

          <Reveal delay={200} className="mt-6 px-4 sm:px-10 lg:mt-0 lg:px-0">
            <AppMockup t={t.mockup} />
          </Reveal>
        </section>

        {/* Features */}
        <section id="recursos" className="mx-auto max-w-6xl scroll-mt-20 px-4 py-24 sm:px-6">
          <Reveal className="mx-auto max-w-2xl text-center">
            <p className="text-sm font-bold uppercase tracking-[0.2em] text-brand-text">{t.features.eyebrow}</p>
            <h2 className="mt-3 text-4xl font-extrabold tracking-tight sm:text-5xl">{t.features.title}</h2>
            <p className="mt-4 text-lg text-ink-muted">{t.features.text}</p>
          </Reveal>
          <div className="mt-16 grid gap-6 sm:grid-cols-2 lg:grid-cols-3">
            {keys(t.features.items).map((id, i) => {
              const feature = t.features.items[id];
              return (
                <Reveal key={id} delay={(i % 3) * 90}>
                  <TiltCard className="h-full rounded-3xl border border-line bg-surface/80 p-7 backdrop-blur hover:border-brand-text/30">
                    <div className="pop grid size-12 place-items-center rounded-2xl bg-brand-soft text-brand-text [--pop:50px]">{FEATURE_ICONS[id]}</div>
                    <h3 className="pop mt-6 text-xl font-bold [--pop:30px]">{feature.title}</h3>
                    <p className="pop mt-2 leading-relaxed text-ink-muted [--pop:15px]">{feature.text}</p>
                  </TiltCard>
                </Reveal>
              );
            })}
          </div>
        </section>

        {/* Parallax statement */}
        <section className="relative overflow-hidden py-32" aria-label={t.statement.label}>
          <div className="pointer-events-none absolute inset-0" aria-hidden="true">
            <p className="parallax absolute left-[-5%] top-6 whitespace-nowrap text-[9rem] font-extrabold leading-none text-ink/[0.04] sm:text-[13rem]" style={depth(-0.6)}>
              {t.statement.backdrop[0]}
            </p>
            <p className="parallax absolute bottom-4 right-[-5%] whitespace-nowrap text-[9rem] font-extrabold leading-none text-brand-text/10 sm:text-[13rem]" style={depth(0.5)}>
              {t.statement.backdrop[1]}
            </p>
          </div>
          <Reveal className="relative mx-auto max-w-3xl px-4 text-center sm:px-6">
            <h2 className="text-4xl font-extrabold leading-tight tracking-tight sm:text-6xl">
              {t.statement.title}
            </h2>
            <p className="mt-6 text-lg text-ink-muted">{t.statement.text}</p>
          </Reveal>
        </section>

        {/* Light and fast */}
        <section className="mx-auto max-w-6xl px-4 pb-24 sm:px-6" aria-labelledby="speed-title">
          <Reveal>
            <div className="grid gap-10 rounded-3xl border border-line bg-surface/80 p-8 backdrop-blur sm:p-10 lg:grid-cols-2 lg:gap-14">
              <div>
                <p className="text-xs font-bold uppercase tracking-[0.2em] text-brand-text">{t.speed.eyebrow}</p>
                <h2 id="speed-title" className="mt-3 text-3xl font-extrabold tracking-tight sm:text-4xl">{t.speed.title}</h2>
                <p className="mt-4 leading-relaxed text-ink-muted">{t.speed.text}</p>
                <p className="mt-8 flex items-end gap-4">
                  <span className="text-5xl font-extrabold tracking-tight text-brand-text">{t.speed.stat}</span>
                  <span className="max-w-[14rem] pb-1 text-sm leading-snug text-ink-subtle">{t.speed.statText}</span>
                </p>
              </div>
              <ul className="flex flex-col divide-y divide-line">
                {keys(t.speed.items).map(id => {
                  const item = t.speed.items[id];
                  return (
                    <li key={id} className="flex gap-4 py-5 first:pt-0 last:pb-0">
                      <span className="grid size-11 shrink-0 place-items-center rounded-xl bg-brand-soft text-brand-text">{SPEED_ICONS[id]}</span>
                      <span>
                        <span className="block font-bold">{item.title}</span>
                        <span className="mt-1 block text-sm leading-relaxed text-ink-muted">{item.text}</span>
                      </span>
                    </li>
                  );
                })}
              </ul>
            </div>
          </Reveal>
        </section>

        {/* Download */}
        <section id="download" className="relative mx-auto max-w-5xl scroll-mt-20 px-4 pb-32 pt-12 sm:px-6">
          <Reveal className="mx-auto max-w-2xl text-center">
            <AppIcon className="mx-auto size-22 shadow-[0_24px_60px_-14px_color-mix(in_srgb,var(--color-glow)_55%,transparent)]" />
            <h2 className="mt-8 text-4xl font-extrabold tracking-tight sm:text-5xl">{t.download.title}</h2>
            <p className="mt-4 text-lg text-ink-muted">{t.download.text}</p>
          </Reveal>
          <Reveal delay={120} className="mt-16">
            <DownloadCards locale={lang} />
          </Reveal>
        </section>
      </main>

      <SiteFooter locale={lang} />
    </>
  );
}
