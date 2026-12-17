import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { isLocale } from "@/i18n/config";
import type { ReactNode } from "react";
import { NoxxieMark, Wordmark } from "@/components/Brand";
import { Reveal } from "@/components/Reveal";
import { SiteFooter } from "@/components/SiteFooter";
import { SiteHeader } from "@/components/SiteHeader";
import { formatBytes, formatPeriod, formatPrice, loadPlans, type PlanLimits } from "@/lib/plans";

// Literal: Next reads it at build time. Same as PLANS_REVALIDATE.
export const revalidate = 300;

export const metadata: Metadata = {
  title: "noxxie Pro — planos e preços",
  description: "Compartilhe a tela em 1080p a 60 fps, guarde mais arquivos na nuvem e receba mais gente nas salas dos seus servidores.",
  alternates: { canonical: "/pro" },
};

function Icon({ children }: { children: ReactNode }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" className="size-6">
      {children}
    </svg>
  );
}

function ProTag({ className = "" }: { className?: string }) {
  return (
    <span className={`rounded-md bg-brand px-1.5 py-0.5 text-[0.65rem] font-extrabold uppercase tracking-wider text-on-brand ${className}`}>
      Pro
    </span>
  );
}

type Row = { label: string; free: string; pro: string };

function rows(free: PlanLimits, pro: PlanLimits): Row[] {
  return [
    { label: "Resolução da tela compartilhada", free: `${free.screenMaxHeight}p`, pro: `${pro.screenMaxHeight}p` },
    { label: "Quadros por segundo ao compartilhar", free: `${free.screenMaxFps} fps`, pro: `${pro.screenMaxFps} fps` },
    { label: "Armazenamento na nuvem", free: formatBytes(free.storageBytes), pro: formatBytes(pro.storageBytes) },
    { label: "Pessoas por sala nos servidores que você criou", free: `Até ${free.roomCapacity}`, pro: `Até ${pro.roomCapacity}` },
    { label: "Telas compartilhadas ao mesmo tempo por sala", free: `Até ${free.roomScreens}`, pro: `Até ${pro.roomScreens}` },
    { label: "Selo Pro no perfil", free: "—", pro: "Sim, se quiser" },
  ];
}

export default async function ProPage({ params }: PageProps<"/[lang]/pro">) {
  const { lang } = await params;
  if (!isLocale(lang)) notFound();
  const { plans, pricing } = await loadPlans();
  const { free, pro } = plans;
  const price = formatPrice(pricing);
  const period = formatPeriod(pricing.periodDays);

  const practice = [
    {
      title: "Sua tela nítida",
      text: `Jogo, código ou apresentação em ${pro.screenMaxHeight}p a ${pro.screenMaxFps} fps, sem borrar o texto miúdo.`,
      icon: <Icon><rect x="3" y="4" width="18" height="12" rx="2" /><path d="M8 20h8M12 16v4" /></Icon>,
    },
    {
      title: "Espaço de sobra",
      text: `${formatBytes(pro.storageBytes)} na nuvem para os arquivos, imagens e vídeos que você manda nas conversas.`,
      icon: <Icon><path d="M7 18a4 4 0 0 1-.6-7.96A6 6 0 0 1 18 9a4.5 4.5 0 0 1-.5 9z" /></Icon>,
    },
    {
      title: "Salas para a turma toda",
      text: `Nos servidores que você criou, as salas recebem até ${pro.roomCapacity} pessoas e ${pro.roomScreens} telas ao mesmo tempo.`,
      icon: <Icon><circle cx="9" cy="8" r="3.5" /><path d="M2.5 20a6.5 6.5 0 0 1 13 0M16 4.6a3.5 3.5 0 0 1 0 6.8M18 14.2a6.5 6.5 0 0 1 3.5 5.8" /></Icon>,
    },
  ];

  const faq = [
    ...(pricing.betaFree
      ? [{
        question: "Por que o Pro está grátis?",
        answer: "O noxxie está em versão beta. Enquanto ela durar, qualquer pessoa ativa o Pro sem pagar nada e sem data para acabar.",
      }]
      : []),
    {
      question: "Quem precisa ter o Pro para a sala ficar maior?",
      answer: "Quem criou o servidor. As salas seguem o plano do dono do servidor, então todo mundo que entra aproveita, mesmo sem o Pro.",
    },
    {
      question: "E a qualidade da tela?",
      answer: `Ela segue o plano de quem compartilha. Sem o Pro, a tela fica em até ${free.screenMaxHeight}p e fixa em ${free.screenMaxFps} fps.`,
    },
    {
      question: "O que acontece com meus arquivos se eu sair do Pro?",
      answer: `Eles continuam lá. Se passarem de ${formatBytes(free.storageBytes)}, você só não envia novos até apagar alguns na galeria.`,
    },
  ];

  return (
    <>
      <div className="pointer-events-none fixed inset-0 -z-10 overflow-hidden" aria-hidden="true">
        <div className="absolute -right-40 -top-40 size-[34rem] rounded-full bg-glow/10 blur-[140px]" />
      </div>
      <SiteHeader locale={lang} current="/pro" />

      <main className="mx-auto max-w-5xl px-4 pb-24 pt-14 sm:px-6">
        {/* Offer */}
        <Reveal>
          <section className="grid gap-10 rounded-3xl border border-brand-text/40 bg-surface/80 p-8 backdrop-blur sm:p-10 lg:grid-cols-[1.4fr_1fr] lg:items-center">
            <div>
              <p className="flex items-center gap-2.5 text-2xl">
                <NoxxieMark className="size-7" />
                <Wordmark />
                <ProTag />
              </p>
              <h1 className="mt-6 text-4xl font-extrabold leading-tight tracking-tight sm:text-5xl">
                Sua tela em alta, suas salas maiores
              </h1>
              <p className="mt-5 text-lg leading-relaxed text-ink-muted">
                Compartilhe em {pro.screenMaxHeight}p a {pro.screenMaxFps} fps, guarde até {formatBytes(pro.storageBytes)} na
                nuvem e receba até {pro.roomCapacity} pessoas por sala nos seus servidores.
              </p>
            </div>

            <div className="rounded-2xl border border-line bg-page/60 p-6">
              {pricing.betaFree ? (
                <>
                  <span className="rounded-full bg-brand-soft px-2.5 py-1 text-xs font-bold uppercase tracking-wider text-brand-text">Versão beta</span>
                  <p className="mt-4 text-4xl font-extrabold tracking-tight">Grátis</p>
                  <p className="mt-2 text-sm leading-relaxed text-ink-muted">
                    O noxxie Pro fica grátis enquanto durar a versão beta do app.
                  </p>
                  <Link href="/#download" className="mt-6 block rounded-xl bg-brand px-5 py-3 text-center font-bold text-on-brand transition-colors hover:bg-brand-hover">
                    Baixar e experimentar grátis
                  </Link>
                  <p className="mt-4 text-xs leading-relaxed text-ink-subtle">
                    No app, abra Configurações → noxxie Pro e toque em “Experimente grátis”. Depois do beta, {price} {period}.
                  </p>
                </>
              ) : (
                <>
                  <p className="flex items-baseline gap-2">
                    <span className="text-4xl font-extrabold tracking-tight">{price}</span>
                    <span className="text-sm text-ink-muted">{period}</span>
                  </p>
                  <Link href="/#download" className="mt-6 block rounded-xl bg-brand px-5 py-3 text-center font-bold text-on-brand transition-colors hover:bg-brand-hover">
                    Baixar o noxxie
                  </Link>
                  <p className="mt-4 text-xs leading-relaxed text-ink-subtle">
                    {pricing.checkoutAvailable
                      ? `Assine no app, em Configurações → noxxie Pro. Renova ${pricing.periodDays} dias após a contratação; cancele quando quiser.`
                      : "A assinatura chega em breve, direto no app."}
                  </p>
                </>
              )}
            </div>
          </section>
        </Reveal>

        {/* Comparison */}
        <section className="mt-20" aria-labelledby="compare-title">
          <Reveal>
            <h2 id="compare-title" className="text-3xl font-extrabold tracking-tight">O que muda</h2>
            <div className="mt-6 overflow-x-auto rounded-2xl border border-line">
              <table className="w-full min-w-[32rem] border-collapse text-left">
                <thead>
                  <tr className="text-xs font-bold uppercase tracking-wider">
                    <th scope="col" className="bg-surface px-5 py-4 text-ink-muted">Recurso</th>
                    <th scope="col" className="bg-surface px-5 py-4 text-center text-ink-muted">Grátis</th>
                    <th scope="col" className="bg-brand-soft px-5 py-4 text-center text-brand-text">Pro</th>
                  </tr>
                </thead>
                <tbody>
                  {rows(free, pro).map(row => (
                    <tr key={row.label} className="border-t border-line">
                      <th scope="row" className="bg-surface/60 px-5 py-4 font-medium">{row.label}</th>
                      <td className="bg-surface/60 px-5 py-4 text-center text-ink-muted">{row.free}</td>
                      <td className="bg-brand-soft/70 px-5 py-4 text-center font-bold">{row.pro}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            <p className="mt-3 text-sm text-ink-subtle">
              Sem o Pro, toda tela compartilhada fica em até {free.screenMaxHeight}p e fixa em {free.screenMaxFps} fps.
            </p>
          </Reveal>
        </section>

        {/* In practice */}
        <section className="mt-20" aria-labelledby="practice-title">
          <Reveal>
            <h2 id="practice-title" className="text-3xl font-extrabold tracking-tight">Na prática</h2>
          </Reveal>
          <div className="mt-6 grid gap-6 sm:grid-cols-3">
            {practice.map((item, i) => (
              <Reveal key={item.title} delay={i * 90}>
                <div className="h-full rounded-3xl border border-line bg-surface/80 p-6 backdrop-blur">
                  <div className="grid size-11 place-items-center rounded-xl bg-brand-soft text-brand-text">{item.icon}</div>
                  <h3 className="mt-5 text-lg font-bold">{item.title}</h3>
                  <p className="mt-2 text-sm leading-relaxed text-ink-muted">{item.text}</p>
                </div>
              </Reveal>
            ))}
          </div>
        </section>

        {/* Questions */}
        <section className="mt-20" aria-labelledby="faq-title">
          <Reveal>
            <h2 id="faq-title" className="text-3xl font-extrabold tracking-tight">Perguntas frequentes</h2>
            <dl className="mt-6 divide-y divide-line rounded-2xl border border-line bg-surface/80">
              {faq.map(item => (
                <div key={item.question} className="px-6 py-5">
                  <dt className="font-bold">{item.question}</dt>
                  <dd className="mt-2 leading-relaxed text-ink-muted">{item.answer}</dd>
                </div>
              ))}
            </dl>
          </Reveal>
        </section>
      </main>

      <SiteFooter locale={lang} />
    </>
  );
}
