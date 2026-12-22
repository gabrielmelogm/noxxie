import { useCallback, useEffect, useState, type FormEvent } from "react";
import { Search } from "lucide-react";
import type { AdminConfig, PlanLimits, PlanName, Plans, Pricing, ProUser } from "@noxxie/shared";
import { formatDate, formatDateTime, useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { centsToText, parsePriceCents, plansErrors, plansValid, pricingErrors, SCREEN_FPS, SCREEN_HEIGHTS, type LimitField } from "@/lib/plans";
import type { Realtime } from "@/lib/realtime";
import { AdminReports } from "@/features/reports";
import { common } from "@/locales/common";
import { plans as planMessages } from "@/locales/plans";
import { Avatar, ProTag, Switch } from "@/shared/ui";
import styles from "./AdminSettings.module.css";

const MB = 1024 ** 2;
const PLAN_NAMES: PlanName[] = ["free", "pro"];
/** The longest search the API takes. */
const MAX_QUERY = 100;
const SEARCH_DELAY_MS = 300;
const TEN_YEARS_MS = 10 * 365.25 * 24 * 60 * 60 * 1000;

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

/** The administration page: the plan limits (remote configuration) and who has Pro. */
export function AdminSettings({ realtime }: { realtime?: Realtime }) {
  return <>
    <PlansEditor realtime={realtime} />
    <PricingEditor realtime={realtime} />
    <ProUsers />
    <AdminReports />
  </>;
}

const FIELDS: { field: LimitField; draft: keyof Draft; label: "fieldScreenHeight" | "fieldScreenFps" | "fieldStorage" | "fieldRoomCapacity" | "fieldRoomScreens" }[] = [
  { field: "screenMaxHeight", draft: "screenMaxHeight", label: "fieldScreenHeight" },
  { field: "screenMaxFps", draft: "screenMaxFps", label: "fieldScreenFps" },
  { field: "storageBytes", draft: "storageMb", label: "fieldStorage" },
  { field: "roomCapacity", draft: "roomCapacity", label: "fieldRoomCapacity" },
  { field: "roomScreens", draft: "roomScreens", label: "fieldRoomScreens" },
];

/** Free × Pro limits, checked like the API does before saving. */
function PlansEditor({ realtime }: { realtime?: Realtime }) {
  const t = useT(planMessages);
  const tc = useT(common);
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
    return <section aria-labelledby="plans-title">
      <h2 id="plans-title" className="settings-section-title">{t("plansTitle")}</h2>
      {error ? <p className="inline-error" role="alert">{error}</p> : <p className="field-help" role="status">{t("loading")}</p>}
    </section>;
  }

  const plans: Plans = { free: fromDraft(drafts.free), pro: fromDraft(drafts.pro) };
  const errors = plansErrors(plans);
  const valid = plansValid(plans);

  function change(plan: PlanName, key: keyof Draft, value: string) {
    setDrafts(current => current && { ...current, [plan]: { ...current[plan], [key]: value } });
    setDirty(true); setSaved(false);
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
  return <section aria-labelledby="plans-title">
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
      {error && <p className="inline-error" role="alert">{error}</p>}
      {saved && !dirty && <p className="field-success" role="status">{t("plansSaved")}</p>}
      <div className="button-row">
        <button className="button primary" type="submit" disabled={saving || !dirty}>{saving ? tc("saving") : t("savePlans")}</button>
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
function PricingEditor({ realtime }: { realtime?: Realtime }) {
  const t = useT(planMessages);
  const tc = useT(common);
  const [draft, setDraft] = useState<PricingDraft | null>(null);
  const [dirty, setDirty] = useState(false);
  const [touched, setTouched] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");

  const load = useCallback((signal?: AbortSignal) => api.adminConfig(signal)
    .then(result => {
      if (signal?.aborted) return;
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
    return <section aria-labelledby="pricing-title">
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

  async function save(event: FormEvent) {
    event.preventDefault();
    setTouched(true); setSaved(false);
    if (!valid) { setError(t("fixErrors")); return; }
    setSaving(true); setError("");
    try {
      const result = await api.saveAdminPricing(pricing);
      setDraft(toPricingDraft(result.pricing));
      setDirty(false); setTouched(false); setSaved(true);
    } catch (cause) { setError(message(cause)); }
    finally { setSaving(false); }
  }

  const priceError = (touched || draft.price !== "") && errors.priceCents;
  const periodError = (touched || draft.periodDays !== "") && errors.periodDays;
  return <section aria-labelledby="pricing-title">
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
      {error && <p className="inline-error" role="alert">{error}</p>}
      {saved && !dirty && <p className="field-success" role="status">{t("pricingSaved")}</p>}
      <div className="button-row">
        <button className="button primary" type="submit" disabled={saving || !dirty}>{saving ? tc("saving") : t("savePricing")}</button>
      </div>
    </form>
  </section>;
}

/** The end of the chosen day, in the user's time zone, or an error when out of range. */
export function proUntil(value: string, now = Date.now()): { until: string | null } | { error: true } {
  if (!value) return { until: null };
  const date = new Date(`${value}T23:59:59`);
  const time = date.getTime();
  if (Number.isNaN(time) || time <= now || time > now + TEN_YEARS_MS) return { error: true };
  return { until: date.toISOString() };
}

/** Search accounts, grant or take Pro, and the list of who has it. */
function ProUsers() {
  const t = useT(planMessages);
  const [query, setQuery] = useState("");
  const [results, setResults] = useState<ProUser[] | null>(null);
  const [searching, setSearching] = useState(false);
  const [members, setMembers] = useState<ProUser[] | null>(null);
  const [error, setError] = useState("");
  const [reload, setReload] = useState(0);
  const term = query.trim();

  useEffect(() => {
    const controller = new AbortController();
    api.adminUsers(undefined, controller.signal)
      .then(list => { if (!controller.signal.aborted) setMembers(list); })
      .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    return () => controller.abort();
  }, [reload]);

  useEffect(() => {
    if (!term) { setResults(null); setSearching(false); return; }
    const controller = new AbortController();
    setSearching(true);
    const timer = setTimeout(() => {
      api.adminUsers(term, controller.signal)
        .then(list => { if (!controller.signal.aborted) { setResults(list); setError(""); } })
        .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); })
        .finally(() => { if (!controller.signal.aborted) setSearching(false); });
    }, SEARCH_DELAY_MS);
    return () => { clearTimeout(timer); controller.abort(); };
  }, [term, reload]);

  const changed = (user: ProUser) => {
    setResults(current => current?.map(item => item.id === user.id ? user : item) ?? null);
    setReload(n => n + 1);
  };

  return <section aria-labelledby="pro-users-title">
    <h2 id="pro-users-title" className="settings-section-title">{t("usersTitle")}</h2>
    <div className="search-field">
      <Search size={16} />
      <input className="search-input" type="search" aria-label={t("searchUsers")} placeholder={t("searchPlaceholder")} maxLength={MAX_QUERY}
        value={query} onChange={event => setQuery(event.target.value)} />
    </div>
    <p className="field-help">{t("untilHelp")}</p>
    {error && <p className="inline-error" role="alert">{error}</p>}
    {term ? <UserList label={t("searchResults")} users={results} loading={searching && !results} empty={t("noUsers")} onChange={changed} />
      : <UserList label={t("proUsers")} users={members} loading={!members && !error} empty={t("noProUsers")} onChange={changed} />}
  </section>;
}

function UserList({ label, users, loading, empty, onChange }: {
  label: string; users: ProUser[] | null; loading: boolean; empty: string; onChange: (user: ProUser) => void;
}) {
  const t = useT(planMessages);
  return <div className={styles.userList}>
    <h3 className={styles.listTitle}>{label}</h3>
    {loading ? <p className="field-help" role="status">{t("loading")}</p>
      : !users?.length ? <p className="field-help">{empty}</p>
      : <ul aria-label={label}>{users.map(user => <ProUserRow key={user.id} user={user} onChange={onChange} />)}</ul>}
  </div>;
}

function ProUserRow({ user, onChange }: { user: ProUser; onChange: (user: ProUser) => void }) {
  const t = useT(planMessages);
  const [date, setDate] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const active = user.plan === "pro";
  const status = active ? (user.proUntil ? t("statusProUntil", { date: formatDate(user.proUntil) }) : t("statusPro"))
    : user.pro && user.proUntil ? t("statusExpired", { date: formatDate(user.proUntil) }) : t("statusFree");

  async function act(action: () => Promise<ProUser>) {
    setBusy(true); setError("");
    try { onChange(await action()); setDate(""); }
    catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }

  function grant() {
    const result = proUntil(date);
    if ("error" in result) { setError(t("untilInvalid")); return; }
    void act(() => api.grantPro(user.id, result.until));
  }

  const dateId = `pro-until-${user.id}`;
  return <li className={styles.userRow}>
    <Avatar name={user.name} src={user.avatar} size="sm" />
    <div className={styles.userText}>
      <strong>{user.name}{active && <ProTag />}</strong>
      <small>{user.email} · {status}{active && user.proSince ? ` · ${t("statusSince", { date: formatDate(user.proSince) })}` : ""}
        {active && user.proSource && <> · <span className={styles.source}>{t(user.proSource === "beta" ? "sourceBeta" : "sourceAdmin")}</span></>}</small>
    </div>
    <div className={styles.userActions}>
      <input id={dateId} type="date" aria-label={t("untilLabel", { name: user.name })} title={t("untilHelp")} value={date} disabled={busy}
        onChange={event => { setDate(event.target.value); setError(""); }} />
      <button type="button" className="button primary small" disabled={busy} onClick={grant}>{t("grantPro")}</button>
      {user.pro && <button type="button" className="button secondary small" disabled={busy} onClick={() => void act(() => api.revokePro(user.id))}>{t("revokePro")}</button>}
    </div>
    {error && <p className="inline-error" role="alert">{error}</p>}
  </li>;
}
