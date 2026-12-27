import { useCallback, useEffect, useState, type FormEvent } from "react";
import { TriangleAlert } from "lucide-react";
import type { AdminConfig, PlanLimits, PlanName, Plans, Pricing } from "@noxxie/shared";
import { formatDateTime, useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { centsToText, formatPrice, parsePriceCents, plansErrors, plansValid, pricingErrors, SCREEN_FPS, SCREEN_HEIGHTS, type LimitField } from "@/lib/plans";
import type { Realtime } from "@/lib/realtime";
import { admin } from "@/locales/admin";
import { common } from "@/locales/common";
import { plans as planMessages } from "@/locales/plans";
import { ProTag, Switch } from "@/shared/ui";
import styles from "./AdminSettings.module.css";

const MB = 1024 ** 2;
const PLAN_NAMES: PlanName[] = ["free", "pro"];

/** A plan as the form edits it: numbers as typed, the storage in MB. */
type Draft = Record<"screenMaxHeight" | "screenMaxFps" | "storageMb" | "roomCapacity" | "roomScreens", string>;

function toDraft(limits: PlanLimits): Draft {
  return {
    screenMaxHeight: String(limits.screenMaxHeight),
    screenMaxFps: String(limits.screenMaxFps),
    storageMb: String(Math.round((limits.storageBytes / MB) * 100) / 100),
    roomCapacity: String(limits.roomCapacity),
    roomScreens: String(limits.roomScreens),
  };
}

function fromDraft(draft: Draft): PlanLimits {
  const number = (value: string) => value.trim() === "" ? NaN : Number(value);
  return {
    screenMaxHeight: number(draft.screenMaxHeight) as PlanLimits["screenMaxHeight"],
    screenMaxFps: number(draft.screenMaxFps) as PlanLimits["screenMaxFps"],
    storageBytes: Math.round(number(draft.storageMb) * MB),
    roomCapacity: number(draft.roomCapacity),
    roomScreens: number(draft.roomScreens),
  };
}

const FIELDS: { field: LimitField; draft: keyof Draft; label: "fieldScreenHeight" | "fieldScreenFps" | "fieldStorage" | "fieldRoomCapacity" | "fieldRoomScreens" }[] = [
  { field: "screenMaxHeight", draft: "screenMaxHeight", label: "fieldScreenHeight" },
  { field: "screenMaxFps", draft: "screenMaxFps", label: "fieldScreenFps" },
  { field: "storageBytes", draft: "storageMb", label: "fieldStorage" },
  { field: "roomCapacity", draft: "roomCapacity", label: "fieldRoomCapacity" },
  { field: "roomScreens", draft: "roomScreens", label: "fieldRoomScreens" },
];

/** Fields where Pro gives less than Free: allowed, but likely a mistake. */
export function proBelowFree({ free, pro }: Plans): LimitField[] {
  return FIELDS.map(({ field }) => field).filter(field => pro[field] < free[field]);
}

/** Free × Pro limits, checked like the API does before saving. */
export function PlansEditor({ realtime }: { realtime?: Realtime }) {
  const t = useT(planMessages);
  const tc = useT(common);
  const ta = useT(admin);
  const [config, setConfig] = useState<AdminConfig | null>(null);
  const [drafts, setDrafts] = useState<Record<PlanName, Draft> | null>(null);
  const [dirty, setDirty] = useState(false);
  const [touched, setTouched] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");

  const load = useCallback((signal?: AbortSignal) => api.adminConfig(signal)
    .then(result => {
      if (signal?.aborted) return;
      setConfig(result);
      setDrafts({ free: toDraft(result.plans.free), pro: toDraft(result.plans.pro) });
      setDirty(false); setTouched(false); setError("");
    })
    .catch(cause => { if (!signal?.aborted) setError(message(cause)); }), []);

  useEffect(() => {
    const controller = new AbortController();
    void load(controller.signal);
    return () => controller.abort();
  }, [load]);
  // Another administrator saved: show their values unless this form has changes.
  useEffect(() => realtime?.onEvent(event => {
    if (event.type === "config.updated" && !dirty && !saving) void load();
  }), [realtime, load, dirty, saving]);

  if (!drafts) {
    return <section className={styles.card} aria-labelledby="plans-title">
      <h2 id="plans-title" className="settings-section-title">{t("plansTitle")}</h2>
      {error ? <p className="inline-error" role="alert">{error}</p> : <p className="field-help" role="status">{t("loading")}</p>}
    </section>;
  }

  const plans: Plans = { free: fromDraft(drafts.free), pro: fromDraft(drafts.pro) };
  const errors = plansErrors(plans);
  const valid = plansValid(plans);
  const below = proBelowFree(plans);

  function change(plan: PlanName, key: keyof Draft, value: string) {
    setDrafts(current => current && { ...current, [plan]: { ...current[plan], [key]: value } });
    setDirty(true); setSaved(false);
  }

  function discard() {
    if (!config) return;
    setDrafts({ free: toDraft(config.plans.free), pro: toDraft(config.plans.pro) });
    setDirty(false); setTouched(false); setSaved(false); setError("");
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    setTouched(true); setSaved(false);
    if (!valid) { setError(t("fixErrors")); return; }
    setSaving(true); setError("");
    try {
      const result = await api.saveAdminPlans(plans);
      setConfig(result);
      setDrafts({ free: toDraft(result.plans.free), pro: toDraft(result.plans.pro) });
      setDirty(false); setTouched(false); setSaved(true);
    } catch (cause) { setError(message(cause)); }
    finally { setSaving(false); }
  }

  const planName = (plan: PlanName) => t(plan === "pro" ? "planPro" : "planFree");
  return <section className={styles.card} aria-labelledby="plans-title">
    <h2 id="plans-title" className="settings-section-title">{t("plansTitle")}</h2>
    <p className="field-help">{t("plansHelp")}</p>
    <form className={styles.plansForm} noValidate onSubmit={save}>
      <table className={styles.plansTable}>
        <thead><tr><th scope="col">{t("columnLimit")}</th>{PLAN_NAMES.map(plan => <th key={plan} scope="col">{plan === "pro" ? <ProTag /> : planName(plan)}</th>)}</tr></thead>
        <tbody>{FIELDS.map(({ field, draft, label }) => <tr key={field}>
          <th scope="row">{t(label)}</th>
          {PLAN_NAMES.map(plan => {
            const id = `plan-${plan}-${field}`;
            const problem = touched || drafts[plan][draft] !== "" ? errors[plan][field] : undefined;
            const name = t("fieldFor", { field: t(label), plan: planName(plan) });
            const props = { id, "aria-label": name, "aria-invalid": !!problem, "aria-describedby": problem ? `${id}-error` : undefined, disabled: saving };
            return <td key={plan}>
              {field === "screenMaxHeight" ? <select {...props} value={drafts[plan][draft]} onChange={e => change(plan, draft, e.target.value)}>
                {SCREEN_HEIGHTS.map(height => <option key={height} value={height}>{height}p</option>)}
              </select>
                : field === "screenMaxFps" ? <select {...props} value={drafts[plan][draft]} onChange={e => change(plan, draft, e.target.value)}>
                  {SCREEN_FPS.map(fps => <option key={fps} value={fps}>{fps} fps</option>)}
                </select>
                : <input {...props} type="number" inputMode={field === "storageBytes" ? "decimal" : "numeric"} min={field === "roomCapacity" ? 2 : 1}
                  step={field === "storageBytes" ? "any" : 1} value={drafts[plan][draft]} onChange={e => change(plan, draft, e.target.value)} />}
              {problem && <small id={`${id}-error`} className="field-error">{t(problem)}</small>}
            </td>;
          })}
        </tr>)}</tbody>
      </table>
      {below.length > 0 && <p className={styles.warning} role="status"><TriangleAlert size={16} aria-hidden="true" />
        <span>{ta("proBelowFree", { fields: FIELDS.filter(item => below.includes(item.field)).map(item => t(item.label)).join(", ") })}</span></p>}
      {error && <p className="inline-error" role="alert">{error}</p>}
      {saved && !dirty && <p className="field-success" role="status">{t("plansSaved")}</p>}
      <div className="button-row">
        <button className="button primary" type="submit" disabled={saving || !dirty}>{saving ? tc("saving") : t("savePlans")}</button>
        {dirty && <button className="button secondary" type="button" disabled={saving} onClick={discard}>{ta("discard")}</button>}
        <span className="field-help">{config?.updatedAt ? t("plansUpdatedAt", { date: formatDateTime(config.updatedAt) }) : t("plansDefaults")}</span>
      </div>
    </form>
  </section>;
}

/** The price of Pro as the form edits it: the value in reais as typed. */
type PricingDraft = { price: string; periodDays: string; checkoutAvailable: boolean; betaFree: boolean };

const toPricingDraft = (pricing: Pricing): PricingDraft => ({
  price: centsToText(pricing.priceCents), periodDays: String(pricing.periodDays), checkoutAvailable: pricing.checkoutAvailable,
  // Absent from older servers, which have no free Pro.
  betaFree: pricing.betaFree === true,
});

/** The price of Pro, its period and whether people can subscribe. */
export function PricingEditor({ realtime }: { realtime?: Realtime }) {
  const t = useT(planMessages);
  const tc = useT(common);
  const ta = useT(admin);
  const [stored, setStored] = useState<Pricing | null>(null);
  const [draft, setDraft] = useState<PricingDraft | null>(null);
  const [dirty, setDirty] = useState(false);
  const [touched, setTouched] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");

  const load = useCallback((signal?: AbortSignal) => api.adminConfig(signal)
    .then(result => {
      if (signal?.aborted) return;
      setStored(result.pricing);
      setDraft(toPricingDraft(result.pricing));
      setDirty(false); setTouched(false); setError("");
    })
    .catch(cause => { if (!signal?.aborted) setError(message(cause)); }), []);

  useEffect(() => {
    const controller = new AbortController();
    void load(controller.signal);
    return () => controller.abort();
  }, [load]);
  useEffect(() => realtime?.onEvent(event => {
    if (event.type === "config.updated" && !dirty && !saving) void load();
  }), [realtime, load, dirty, saving]);

  if (!draft) {
    return <section className={styles.card} aria-labelledby="pricing-title">
      <h2 id="pricing-title" className="settings-section-title">{t("pricingTitle")}</h2>
      {error ? <p className="inline-error" role="alert">{error}</p> : <p className="field-help" role="status">{t("loading")}</p>}
    </section>;
  }

  const pricing: Pricing = {
    priceCents: parsePriceCents(draft.price),
    currency: "BRL",
    periodDays: draft.periodDays.trim() === "" ? NaN : Number(draft.periodDays),
    checkoutAvailable: draft.checkoutAvailable,
    betaFree: draft.betaFree,
  };
  const errors = pricingErrors(pricing);
  const valid = !errors.priceCents && !errors.periodDays;

  function change(next: Partial<PricingDraft>) {
    setDraft(current => current && { ...current, ...next });
    setDirty(true); setSaved(false);
  }

  function discard() {
    if (!stored) return;
    setDraft(toPricingDraft(stored));
    setDirty(false); setTouched(false); setSaved(false); setError("");
  }

  async function save(event: FormEvent) {
    event.preventDefault();
    setTouched(true); setSaved(false);
    if (!valid) { setError(t("fixErrors")); return; }
    setSaving(true); setError("");
    try {
      const result = await api.saveAdminPricing(pricing);
      setStored(result.pricing);
      setDraft(toPricingDraft(result.pricing));
      setDirty(false); setTouched(false); setSaved(true);
    } catch (cause) { setError(message(cause)); }
    finally { setSaving(false); }
  }

  const priceError = (touched || draft.price !== "") && errors.priceCents;
  const periodError = (touched || draft.periodDays !== "") && errors.periodDays;
  return <section className={styles.card} aria-labelledby="pricing-title">
    <h2 id="pricing-title" className="settings-section-title">{t("pricingTitle")}</h2>
    <p className="field-help">{t("pricingHelp")}</p>
    <form className={styles.plansForm} noValidate onSubmit={save}>
      <div className={styles.pricingFields}>
        <div className="field"><label htmlFor="pricing-price">{t("fieldPrice")}</label>
          <input id="pricing-price" inputMode="decimal" maxLength={12} value={draft.price} disabled={saving} aria-invalid={!!priceError}
            aria-describedby={priceError ? "pricing-price-error" : undefined} onChange={e => change({ price: e.target.value })} />
          {priceError && <small id="pricing-price-error" className="field-error">{t(priceError)}</small>}
        </div>
        <div className="field"><label htmlFor="pricing-period">{t("fieldPeriod")}</label>
          <input id="pricing-period" type="number" inputMode="numeric" min={1} max={365} step={1} value={draft.periodDays} disabled={saving}
            aria-invalid={!!periodError} aria-describedby={periodError ? "pricing-period-error" : undefined} onChange={e => change({ periodDays: e.target.value })} />
          {periodError && <small id="pricing-period-error" className="field-error">{t(periodError)}</small>}
        </div>
      </div>
      <div className="switch-list">
        <Switch id="pricing-checkout" checked={draft.checkoutAvailable} disabled={saving} onChange={value => change({ checkoutAvailable: value })}
          label={t("checkoutAvailable")} description={t("checkoutAvailableHelp")} />
        <Switch id="pricing-beta-free" checked={draft.betaFree} disabled={saving} onChange={value => change({ betaFree: value })}
          label={t("betaFreeSwitch")} description={t("betaFreeSwitchHelp")} />
      </div>
      {valid && <div className={styles.preview}>
        <div><small>{ta("previewTitle")}</small>
          <strong>{ta(draft.betaFree ? "previewBeta" : "previewPrice", { price: formatPrice(pricing), period: t("pricePeriod", { count: pricing.periodDays }) })}</strong></div>
        <span className={draft.betaFree || draft.checkoutAvailable ? styles.previewOn : styles.previewOff}>
          {draft.betaFree ? t("tryFree") : draft.checkoutAvailable ? t("subscribe") : ta("previewUnavailable")}</span>
      </div>}
      {error && <p className="inline-error" role="alert">{error}</p>}
      {saved && !dirty && <p className="field-success" role="status">{t("pricingSaved")}</p>}
      <div className="button-row">
        <button className="button primary" type="submit" disabled={saving || !dirty}>{saving ? tc("saving") : t("savePricing")}</button>
        {dirty && <button className="button secondary" type="button" disabled={saving} onClick={discard}>{ta("discard")}</button>}
      </div>
    </form>
  </section>;
}
