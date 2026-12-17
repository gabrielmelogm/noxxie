import { useState } from "react";
import { Cloud, MonitorUp, Users, type LucideIcon } from "lucide-react";
import type { PlanLimits, Plans, Pricing, User } from "@noxxie/shared";
import { fileSize } from "@/features/chat/MessageContent";
import { useRemoteConfig } from "@/hooks/useRemoteConfig";
import { useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { formatPrice, isPro } from "@/lib/plans";
import type { Realtime } from "@/lib/realtime";
import { plans as planMessages } from "@/locales/plans";
import { NoxxieMark, ProTag, SoonTag, Wordmark } from "@/shared/ui";
import styles from "./ProSettings.module.css";

/** The "noxxie Pro" page: what Pro gives, from the remote configuration, and its price. */
export function ProSettings({ user, onUserChange, realtime, onBadge }: {
  user: User;
  onUserChange: (user: User) => void;
  realtime?: Realtime;
  /** Opens the "Pro badge" page, for who already has Pro. */
  onBadge: () => void;
}) {
  const t = useT(planMessages);
  const { config, error } = useRemoteConfig(realtime);
  if (!config) {
    return error ? <p className="inline-error" role="alert">{error}</p> : <p className="field-help" role="status">{t("loading")}</p>;
  }
  return <>
    <Hero user={user} plans={config.plans} pricing={config.pricing} onUserChange={onUserChange} onBadge={onBadge} />
    <Comparison plans={config.plans} />
    <InPractice limits={config.plans.pro} />
  </>;
}

function Hero({ user, plans, pricing, onUserChange, onBadge }: {
  user: User; plans: Plans; pricing: Pricing; onUserChange: (user: User) => void; onBadge: () => void;
}) {
  const t = useT(planMessages);
  const pro = isPro(user);
  // While the app is in beta, anyone may turn Pro on for free (absent from older servers: no).
  const trial = !pro && pricing.betaFree === true;
  return <section className={styles.hero} aria-labelledby="pro-hero-title">
    <div className={styles.heroText}>
      <span className={styles.brand}><NoxxieMark size={26} /><Wordmark /><ProTag /></span>
      <h2 id="pro-hero-title">{t("heroTitle")}</h2>
      <p>{t("heroText", { height: String(plans.pro.screenMaxHeight), fps: plans.pro.screenMaxFps, storage: fileSize(plans.pro.storageBytes), people: plans.pro.roomCapacity })}</p>
    </div>
    <div className={styles.heroOffer}>
      {trial ? <Trial pricing={pricing} onUserChange={onUserChange} onBadge={onBadge} /> : <>
        <p className={styles.price}><strong>{formatPrice(pricing)}</strong> <span>{t("pricePeriod", { count: pricing.periodDays })}</span></p>
        {pro ? <>
          <p className={styles.already} role="status">{t(user.proSource === "beta" ? "alreadyProBeta" : "alreadyPro")}</p>
          <button type="button" className="link-button" onClick={onBadge}>{t("goToBadge")}</button>
        </> : <Subscribe pricing={pricing} />}
      </>}
    </div>
  </section>;
}

/** "Try it for free": turns Pro on at once while the app is in beta, then opens the badge page. */
function Trial({ pricing, onUserChange, onBadge }: { pricing: Pricing; onUserChange: (user: User) => void; onBadge: () => void }) {
  const t = useT(planMessages);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  async function start() {
    setBusy(true); setError("");
    try {
      onUserChange(await api.startProTrial());
      onBadge();
    } catch (cause) {
      setError(message(cause));
      setBusy(false);
    }
  }

  return <>
    <button type="button" className={`button primary large ${styles.subscribe}`} disabled={busy} aria-describedby="pro-beta-free"
      onClick={() => void start()}>{t("tryFree")}</button>
    <p id="pro-beta-free" className={styles.betaFree}>{t("betaFreeNote")}</p>
    <small className={styles.renew}>{t("afterBeta", { price: formatPrice(pricing), period: t("pricePeriod", { count: pricing.periodDays }) })}</small>
    {error && <p className="inline-error" role="alert">{error}</p>}
  </>;
}

function Subscribe({ pricing }: { pricing: Pricing }) {
  const t = useT(planMessages);
  // There is no payment yet: even when an administrator turns subscriptions on, the button only tells so.
  const [notice, setNotice] = useState(false);
  const soon = !pricing.checkoutAvailable;
  return <>
    <button type="button" className={`button primary large ${styles.subscribe}`} disabled={soon}
      aria-describedby={soon ? "pro-checkout-soon" : undefined} onClick={() => setNotice(true)}>{t("subscribe")}</button>
    {soon && <span id="pro-checkout-soon" className={styles.soon}><SoonTag /></span>}
    {notice && <p className="field-help" role="status">{t("checkoutSoon")}</p>}
    <small className={styles.renew}>{t("renewNote", { count: pricing.periodDays })}</small>
  </>;
}

function Comparison({ plans }: { plans: Plans }) {
  const t = useT(planMessages);
  const { free, pro } = plans;
  const rows: { label: string; free: string; pro: string }[] = [
    { label: t("rowResolution"), free: t("valueResolution", { height: String(free.screenMaxHeight) }), pro: t("valueResolution", { height: String(pro.screenMaxHeight) }) },
    { label: t("rowFps"), free: t("valueFps", { fps: free.screenMaxFps }), pro: t("valueFps", { fps: pro.screenMaxFps }) },
    { label: t("rowStorage"), free: fileSize(free.storageBytes), pro: fileSize(pro.storageBytes) },
    { label: t("rowRoom"), free: String(free.roomCapacity), pro: t("valueUpTo", { count: pro.roomCapacity }) },
    { label: t("rowScreens"), free: String(free.roomScreens), pro: t("valueUpTo", { count: pro.roomScreens }) },
  ];
  return <section aria-labelledby="pro-compare-title">
    <h2 id="pro-compare-title" className="settings-section-title">{t("whatChanges")}</h2>
    <div className={styles.compareWrap}>
      <table className={styles.compare}>
        <thead><tr>
          <th scope="col">{t("columnFeature")}</th>
          <th scope="col">{t("planFree")}</th>
          <th scope="col" className={styles.proColumn}>{t("planPro")}</th>
        </tr></thead>
        <tbody>
          {rows.map(row => <tr key={row.label}>
            <th scope="row">{row.label}</th><td>{row.free}</td><td className={styles.proColumn}>{row.pro}</td>
          </tr>)}
          <tr>
            <th scope="row">{t("rowBadge")}</th>
            <td><span aria-hidden="true">—</span><span className="sr-only">{t("valueNo")}</span></td>
            <td className={styles.proColumn}>{t("valueBadge")}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <p className={styles.note}>{t("freeNote", { height: String(free.screenMaxHeight), fps: free.screenMaxFps })}</p>
  </section>;
}

function InPractice({ limits }: { limits: PlanLimits }) {
  const t = useT(planMessages);
  const cards: { icon: LucideIcon; title: string; text: string }[] = [
    { icon: MonitorUp, title: t("practiceScreenTitle"), text: t("practiceScreen", { height: String(limits.screenMaxHeight), fps: limits.screenMaxFps }) },
    { icon: Cloud, title: t("practiceStorageTitle"), text: t("practiceStorage", { storage: fileSize(limits.storageBytes) }) },
    { icon: Users, title: t("practicePeopleTitle"), text: t("practicePeople", { people: limits.roomCapacity, screens: limits.roomScreens }) },
  ];
  return <section aria-labelledby="pro-practice-title">
    <h2 id="pro-practice-title" className="settings-section-title">{t("inPractice")}</h2>
    <ul className={styles.practice}>
      {cards.map((card, index) => <li key={card.title}>
        <span className={`${styles.practiceIcon} ${index === 0 ? styles.practiceIconBrand : ""}`}><card.icon size={18} /></span>
        <strong>{card.title}</strong>
        <p>{card.text}</p>
      </li>)}
    </ul>
  </section>;
}
