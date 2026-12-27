import type { ReactNode } from "react";
import { ArrowDown, ArrowUp, Flag, RefreshCw } from "lucide-react";
import type { AdminOverview, AdminSignups } from "@noxxie/shared";
import { formatDate, formatNumber, formatTime, useT } from "@/i18n";
import { fileSize } from "@/features/chat/MessageContent";
import { admin } from "@/locales/admin";
import { common } from "@/locales/common";
import { SignupsChart } from "./SignupsChart";
import styles from "./AdminSettings.module.css";

const DAY_MS = 24 * 60 * 60 * 1000;

const percent = (share: number) => formatNumber(share, { style: "percent", maximumFractionDigits: 1 });

/** The current month and the one before, by name ("dezembro", "novembro"). */
function monthNames(month: string) {
  const [year, number] = month.split("-").map(Number);
  const name = (index: number) => formatDate(new Date(year, index, 1), { month: "long" });
  return { current: name(number - 1), previous: name(number - 2) };
}

/** The app's numbers: people, storage and reports waiting. Only counts. */
export function Overview({ overview, error, onRetry, onReports }: {
  overview: AdminOverview | null; error: string; onRetry: () => void; onReports: () => void;
}) {
  const t = useT(admin);
  const tc = useT(common);
  if (!overview) {
    return error
      ? <div className={styles.failed}><p className="inline-error" role="alert">{error}</p><button type="button" className="button secondary small" onClick={onRetry}><RefreshCw size={14} />{tc("retry")}</button></div>
      : <p className="field-help" role="status">{tc("loading")}</p>;
  }
  const { users, storage, reports, signups } = overview;
  const months = monthNames(signups.month);
  const waiting = reports.oldestAt ? Math.max(0, Math.floor((Date.now() - new Date(reports.oldestAt).getTime()) / DAY_MS)) : null;

  return <>
    <div className={styles.heading}>
      <h2 className="settings-section-title">{t("tabOverview")}</h2>
      <span className="field-help">{t("updatedAt", { time: formatTime(overview.updatedAt, { hour: "2-digit", minute: "2-digit", second: "2-digit" }) })}</span>
      {!error && <span className="status-chip">{t("live")}</span>}
    </div>
    {error && <p className="inline-error" role="alert">{t("notUpdated")} {error}</p>}

    <div className={styles.kpis}>
      <Kpi label={t("registered")} value={formatNumber(users.total)}>
        <SplitBar parts={[{ className: styles.partFree, value: users.free }, { className: styles.partPro, value: users.pro }]} total={users.total} />
        <small>{t("registeredSplit", { free: users.free, pro: users.pro })}</small>
      </Kpi>
      <Kpi label={t("online")} value={formatNumber(overview.online)}><small>{t("inVoice", { count: overview.inVoice })}</small></Kpi>
      <Kpi label={t("signupsIn", { month: months.current })} value={formatNumber(signups.current)}>
        <Comparison signups={signups} month={months.previous} />
        <small>{t("signupsToDate", { day: signups.currentDaily.length, current: signups.current, previous: signups.previousToDate })}</small>
      </Kpi>
      <Kpi label={t("bucketSpace")} value={fileSize(storage.usedBytes)}>
        {storage.capacityBytes ? <>
          <SplitBar parts={[{ className: styles.partFree, value: storage.usedBytes }]} total={Math.max(storage.capacityBytes, storage.usedBytes)} />
          <small>{t("bucketOf", { used: fileSize(storage.usedBytes), capacity: fileSize(storage.capacityBytes) })} · {t("bucketFree", { free: fileSize(Math.max(0, storage.capacityBytes - storage.usedBytes)) })}</small>
        </> : <small>{t("bucketUnknownSize")}</small>}
      </Kpi>
    </div>

    <section className={styles.card} aria-labelledby="admin-signups-title">
      <div><h3 id="admin-signups-title">{t("chartTitle", months)}</h3><p className="field-help">{t("chartHelp")}</p></div>
      <SignupsChart signups={signups} {...months} />
    </section>

    <Storage storage={storage} />

    <section className={`${styles.card} ${styles.waiting}`} aria-labelledby="admin-waiting-title">
      <div>
        <h3 id="admin-waiting-title">{t("waitingTitle")}</h3>
        <p className="field-help">{!reports.open ? t("noneWaiting") : waiting === null ? t("openReports", { count: reports.open })
          : waiting === 0 ? t("oldestToday") : t("oldestDays", { count: waiting })}</p>
      </div>
      {reports.open > 0 && <button type="button" className="button secondary" onClick={onReports}><Flag size={16} />{t("reviewReports", { count: reports.open })}</button>}
    </section>
    <p className="field-help">{t("privacyNote")}</p>
  </>;
}

function Kpi({ label, value, children }: { label: string; value: string; children: ReactNode }) {
  return <section className={`${styles.card} ${styles.kpi}`} aria-label={label}><h3>{label}</h3><strong>{value}</strong>{children}</section>;
}

/** Parts of a whole. Decorative: the numbers are in the text next to it. */
function SplitBar({ parts, total }: { parts: { className: string; value: number }[]; total: number }) {
  return <span className={styles.bar} aria-hidden="true">
    {total > 0 && parts.filter(part => part.value > 0).map(part => <i key={part.className} className={part.className} style={{ width: `${(part.value / total) * 100}%` }} />)}
  </span>;
}

/** This month against the same days of the one before. */
function Comparison({ signups, month }: { signups: AdminSignups; month: string }) {
  const t = useT(admin);
  const { current, previousToDate: before } = signups;
  if (!before) return <span className={styles.change}>{t(current ? "signupsNoBase" : "signupsSame", { month })}</span>;
  const change = (current - before) / before;
  if (!change) return <span className={styles.change}>{t("signupsSame", { month })}</span>;
  const up = change > 0;
  return <span className={`${styles.change} ${up ? styles.up : ""}`}>
    {up ? <ArrowUp size={14} aria-hidden="true" /> : <ArrowDown size={14} aria-hidden="true" />}
    {t(up ? "signupsUp" : "signupsDown", { percent: percent(Math.abs(change)), month })}
  </span>;
}

/** Where the bucket's space goes: one bar and the same numbers as a table. */
function Storage({ storage }: { storage: AdminOverview["storage"] }) {
  const t = useT(admin);
  const kinds = [
    { id: "attachments", label: t("storageAttachments"), bytes: storage.attachmentsBytes, className: styles.storageAttachments },
    { id: "avatars", label: t("storageAvatars"), bytes: storage.avatarsBytes, className: styles.storageAvatars },
    { id: "other", label: t("storageOther"), bytes: storage.otherBytes, className: styles.storageOther },
  ];
  const free = storage.capacityBytes ? Math.max(0, storage.capacityBytes - storage.usedBytes) : null;
  // Without the size of the plan, the shares are of what is used.
  const total = Math.max(storage.capacityBytes ?? 0, storage.usedBytes);
  const share = (bytes: number) => percent(total ? bytes / total : 0);
  return <section className={styles.card} aria-labelledby="admin-storage-title">
    <div><h3 id="admin-storage-title">{t("storageTitle")}</h3>
      {free !== null && <p className="field-help">{t("bucketUsedPercent", { percent: share(storage.usedBytes) })}</p>}</div>
    <SplitBar parts={kinds.map(kind => ({ className: kind.className, value: kind.bytes }))} total={total} />
    <table className={styles.dataTable} aria-labelledby="admin-storage-title">
      <thead><tr><th scope="col">{t("columnType")}</th><th scope="col">{t("columnUsed")}</th><th scope="col">{t("columnShare")}</th></tr></thead>
      <tbody>
        {kinds.map(kind => <tr key={kind.id}><th scope="row"><i className={`${styles.swatch} ${kind.className}`} aria-hidden="true" />{kind.label}</th><td>{fileSize(kind.bytes)}</td><td>{share(kind.bytes)}</td></tr>)}
        {free !== null && <tr><th scope="row"><i className={`${styles.swatch} ${styles.storageFree}`} aria-hidden="true" />{t("storageFree")}</th><td>{fileSize(free)}</td><td>{share(free)}</td></tr>}
      </tbody>
    </table>
  </section>;
}
