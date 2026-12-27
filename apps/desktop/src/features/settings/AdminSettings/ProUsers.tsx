import { useEffect, useId, useRef, useState, type FormEvent, type ReactNode } from "react";
import { Gem, Search } from "lucide-react";
import type { AdminOverview, ProSource, ProUser } from "@noxxie/shared";
import { formatDate, formatNumber, useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { admin } from "@/locales/admin";
import { common } from "@/locales/common";
import { Avatar, ProTag } from "@/shared/ui";
import styles from "./AdminSettings.module.css";

/** The longest search the API takes. */
const MAX_QUERY = 100;
const SEARCH_DELAY_MS = 300;
/** The longest reason the API takes. */
const MAX_REASON = 200;
const DAY_MS = 24 * 60 * 60 * 1000;

const DURATIONS = ["30", "90", "365", "none"] as const;
type Duration = typeof DURATIONS[number];

/** When Pro given now for `duration` ends (ISO), or null with no end. */
export function proUntil(duration: Duration, now = Date.now()) {
  return duration === "none" ? null : new Date(now + Number(duration) * DAY_MS).toISOString();
}

/** Accounts from the API, searched after a pause in the typing. */
function useAccounts(term: string, source: ProSource | undefined, { reload = 0, idle = false } = {}) {
  const [found, setFound] = useState<{ key: string; users: ProUser[] } | null>(null);
  const [error, setError] = useState("");
  const key = `${source ?? ""}:${term}`;
  useEffect(() => {
    if (idle) { setFound(null); setError(""); return; }
    const controller = new AbortController();
    const timer = setTimeout(() => {
      api.adminUsers({ q: term || undefined, source }, controller.signal)
        .then(users => { if (!controller.signal.aborted) { setFound({ key: `${source ?? ""}:${term}`, users }); setError(""); } })
        .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    }, term ? SEARCH_DELAY_MS : 0);
    return () => { clearTimeout(timer); controller.abort(); };
  }, [term, source, reload, idle]);
  // Rows of another search or filter do not stand in for this one.
  return { users: found?.key === key ? found.users : null, error };
}

/** Who has Pro and how; a search finds any account, to give Pro to it too. */
export function ProUsers({ totals, onChange }: { totals?: AdminOverview["users"]; onChange: () => void }) {
  const t = useT(admin);
  const tc = useT(common);
  const [query, setQuery] = useState("");
  const [source, setSource] = useState<ProSource | undefined>();
  const [reload, setReload] = useState(0);
  const [notice, setNotice] = useState("");
  /** The grant dialog, for one person or to search for someone. */
  const [granting, setGranting] = useState<{ user?: ProUser } | null>(null);
  const [revoking, setRevoking] = useState<ProUser | null>(null);
  const term = query.trim();
  const { users, error } = useAccounts(term, source, { reload });

  const changed = (text: string) => {
    setNotice(text); setGranting(null); setRevoking(null);
    setReload(n => n + 1);
    onChange();
  };
  const filters: { value: ProSource | undefined; label: string }[] = [
    { value: undefined, label: t("filterAll") }, { value: "beta", label: t("sourceBeta") }, { value: "admin", label: t("sourceAdmin") },
  ];

  return <>
    <div className={styles.heading}>
      <div><h2 className="settings-section-title">{t("tabUsers")}</h2><p className="field-help">{t("usersHelp")}</p></div>
      <button type="button" className={`button primary ${styles.headingAction}`} onClick={() => setGranting({})}><Gem size={16} />{t("grantPro")}</button>
    </div>
    <dl className={styles.totals}>
      {([["totalPro", totals?.pro], ["proBeta", totals?.proBeta], ["proAdmin", totals?.proAdmin]] as const).map(([label, value]) =>
        <div key={label} className={styles.card}><dt>{t(label)}</dt><dd>{value === undefined ? "–" : formatNumber(value)}</dd></div>)}
    </dl>
    <div className={styles.filters}>
      <div className={`search-field ${styles.search}`}>
        <Search size={16} />
        <input className="search-input" type="search" aria-label={t("searchUsers")} placeholder={t("searchPlaceholder")} maxLength={MAX_QUERY}
          value={query} onChange={event => setQuery(event.target.value)} />
      </div>
      <div className={styles.chips} role="group" aria-label={t("sourceFilter")}>
        {filters.map(item => <button key={item.label} type="button" aria-pressed={source === item.value} onClick={() => setSource(item.value)}>{item.label}</button>)}
      </div>
    </div>
    {notice && <p className="field-success" role="status">{notice}</p>}
    {error && <p className="inline-error" role="alert">{error}</p>}
    {!users ? !error && <p className="field-help" role="status">{tc("loading")}</p>
      : !users.length ? <p className={styles.empty}>{t(term ? "nobodyFound" : "nobodyPro")}</p>
      : <div className={styles.tableScroll}><table className={`${styles.dataTable} ${styles.usersTable}`} aria-label={t("tabUsers")}>
        <thead><tr>{(["columnUser", "columnSource", "columnSince", "columnUntil", "columnActions"] as const).map(label => <th key={label} scope="col">{t(label)}</th>)}</tr></thead>
        <tbody>{users.map(user => <UserRow key={user.id} user={user} onGrant={() => { setNotice(""); setGranting({ user }); }} onRevoke={() => { setNotice(""); setRevoking(user); }} />)}</tbody>
      </table></div>}
    <p className="field-help">{t("usersNote")}</p>
    {granting && <GrantDialog initial={granting.user} onClose={() => setGranting(null)} onDone={user => changed(t("granted", { name: user.name }))} />}
    {revoking && <RevokeDialog user={revoking} onClose={() => setRevoking(null)} onDone={() => changed(t("revoked", { name: revoking.name }))} />}
  </>;
}

const shortDate = (value: string) => formatDate(value, { dateStyle: "medium" });

function UserRow({ user, onGrant, onRevoke }: { user: ProUser; onGrant: () => void; onRevoke: () => void }) {
  const t = useT(admin);
  const active = user.plan === "pro";
  const source = !user.pro ? "sourceNone" : user.proSource === "beta" ? "sourceBeta" : "sourceAdmin";
  return <tr>
    <th scope="row"><div className={styles.person}><Avatar name={user.name} src={user.avatar} size="sm" />
      <div className={styles.personText}><strong>{user.name}</strong><small>{t("accountCreated", { date: shortDate(user.createdAt) })}</small>
        {user.proReason && <small>{t("reasonNote", { reason: user.proReason })}</small>}</div></div></th>
    <td><span className={`${styles.pill} ${active ? styles.pillPro : ""}`}>{t(source)}</span></td>
    <td>{user.proSince ? shortDate(user.proSince) : "–"}</td>
    <td>{!user.pro ? "–" : user.proUntil ? active ? shortDate(user.proUntil) : t("expired", { date: shortDate(user.proUntil) })
      : t(user.proSource === "beta" ? "whileBeta" : "noEnd")}</td>
    <td>{user.pro ? <button type="button" className="button danger-soft small" aria-label={t("revokeProOf", { name: user.name })} onClick={onRevoke}>{t("revokePro")}</button>
      : <button type="button" className="button secondary small" aria-label={t("grantProTo", { name: user.name })} onClick={onGrant}>{t("grantPro")}</button>}</td>
  </tr>;
}

/** A dialog over the settings: closing it leaves them open. */
function AdminDialog({ title, alert = false, busy, onClose, children }: {
  title: string; alert?: boolean; busy: boolean; onClose: () => void; children: ReactNode;
}) {
  const id = useId();
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  const close = () => { if (!busy) onClose(); };
  return <dialog ref={ref} className="action-dialog" role={alert ? "alertdialog" : undefined} aria-labelledby={id}
    onKeyDown={event => { if (event.key === "Escape") { event.stopPropagation(); event.preventDefault(); close(); } }}
    onClick={event => event.stopPropagation()}
    onCancel={event => { event.preventDefault(); event.stopPropagation(); close(); }}>
    <div className="dialog-heading"><h2 id={id}>{title}</h2></div>
    {children}
  </dialog>;
}

function RevokeDialog({ user, onClose, onDone }: { user: ProUser; onClose: () => void; onDone: () => void }) {
  const t = useT(admin);
  const tc = useT(common);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function revoke() {
    setBusy(true); setError("");
    try { await api.revokePro(user.id); onDone(); }
    catch (cause) { setError(message(cause)); setBusy(false); }
  }
  return <AdminDialog alert title={t("revokeTitle", { name: user.name })} busy={busy} onClose={onClose}>
    <p className="lede">{t("revokeText")}</p>
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="button secondary" autoFocus disabled={busy} onClick={onClose}>{tc("cancel")}</button>
      <button type="button" className="button danger" disabled={busy} onClick={() => void revoke()}>{t(busy ? "revoking" : "revokePro")}</button>
    </div>
  </AdminDialog>;
}

/** Finds a person and gives Pro for a while, or with no end. */
function GrantDialog({ initial, onClose, onDone }: { initial?: ProUser; onClose: () => void; onDone: (user: ProUser) => void }) {
  const t = useT(admin);
  const tc = useT(common);
  const [person, setPerson] = useState<ProUser | null>(initial ?? null);
  const [query, setQuery] = useState("");
  const [duration, setDuration] = useState<Duration>("30");
  const [reason, setReason] = useState(initial?.proReason ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const term = query.trim();
  const { users, error: searchError } = useAccounts(term, undefined, { idle: !term || !!person });
  const problem = error || searchError;

  async function grant(event: FormEvent) {
    event.preventDefault();
    if (!person || busy) return;
    setBusy(true); setError("");
    try { onDone(await api.grantPro(person.id, proUntil(duration), reason.trim() || null)); }
    catch (cause) { setError(message(cause)); setBusy(false); }
  }

  return <AdminDialog title={t("grantPro")} busy={busy} onClose={onClose}>
    <form className="stack-form" onSubmit={event => void grant(event)}>
      <p className="lede">{t("grantLede")}</p>
      {person ? <div className="field"><span className="field-label">{t("person")}</span>
        <div className={`${styles.person} ${styles.picked}`}><Avatar name={person.name} src={person.avatar} size="sm" />
          <div className={styles.personText}><strong>{person.name}</strong><small>{t("accountCreated", { date: shortDate(person.createdAt) })}</small></div>
          <button type="button" className="button secondary small" disabled={busy} onClick={() => { setPerson(null); setReason(""); }}>{t("changePerson")}</button></div>
        {person.plan === "pro" && <small>{t("alreadyPro")}</small>}
      </div> : <div className="field"><label htmlFor="grant-search">{t("person")}</label>
        <div className="search-field"><Search size={16} />
          <input id="grant-search" className="search-input" type="search" autoFocus autoComplete="off" placeholder={t("searchPlaceholder")} maxLength={MAX_QUERY}
            value={query} onChange={event => setQuery(event.target.value)}
            // Enter searches (it already did); it does not send the form.
            onKeyDown={event => { if (event.key === "Enter") event.preventDefault(); }} /></div>
        {term && !searchError && (!users ? <small role="status">{tc("loading")}</small> : !users.length ? <small role="status">{t("nobodyFound")}</small>
          : <ul className={styles.results} aria-label={t("people")}>{users.map(user => <li key={user.id}>
            <button type="button" className={styles.person} onClick={() => {
              setPerson(user);
              // Someone who already has Pro keeps the note, unless it is changed.
              if (user.proReason) setReason(user.proReason);
            }}><Avatar name={user.name} src={user.avatar} size="sm" />
              <span className={styles.personText}><strong>{user.name}{user.plan === "pro" && <ProTag />}</strong><small>{t("accountCreated", { date: shortDate(user.createdAt) })}</small></span></button>
          </li>)}</ul>)}
      </div>}
      <div className="field"><label htmlFor="grant-duration">{t("duration")}</label>
        <select id="grant-duration" value={duration} disabled={busy} onChange={event => setDuration(event.target.value as Duration)}>
          {DURATIONS.map(item => <option key={item} value={item}>{item === "none" ? t("noEnd") : item === "365" ? t("oneYear") : t("days", { count: Number(item) })}</option>)}
        </select></div>
      <div className="field"><label htmlFor="grant-reason">{t("reason")}</label>
        <input id="grant-reason" maxLength={MAX_REASON} value={reason} disabled={busy} placeholder={t("reasonPlaceholder")} onChange={event => setReason(event.target.value)} /></div>
      {problem && <p className="inline-error" role="alert">{problem}</p>}
      <div className="dialog-actions">
        <button type="button" className="button secondary" disabled={busy} onClick={onClose}>{tc("cancel")}</button>
        <button type="submit" className="button primary" disabled={busy || !person}>{t(busy ? "granting" : "grantPro")}</button>
      </div>
    </form>
  </AdminDialog>;
}
