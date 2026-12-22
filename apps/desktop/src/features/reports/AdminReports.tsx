import { useEffect, useState } from "react";
import type { Report } from "@noxxie/shared";
import { formatDateTime, useT } from "@/i18n";
import { api, mediaUrl, message } from "@/lib/api";
import { common } from "@/locales/common";
import { reports } from "@/locales/reports";
import styles from "./AdminReports.module.css";

/** The reports people sent, for administrators to answer. */
export function AdminReports() {
  const t = useT(reports);
  const tc = useT(common);
  const [resolved, setResolved] = useState(false);
  const [list, setList] = useState<Report[] | null>(null);
  const [error, setError] = useState("");
  const [reload, setReload] = useState(0);
  useEffect(() => {
    const controller = new AbortController();
    api.adminReports(resolved, controller.signal)
      .then(items => { if (!controller.signal.aborted) { setList(items); setError(""); } })
      .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    return () => controller.abort();
  }, [resolved, reload]);

  return <section aria-labelledby="reports-title">
    <h2 id="reports-title" className="settings-section-title">{t("adminTitle")}</h2>
    <label className={styles.filter}><input type="checkbox" checked={resolved} onChange={event => { setList(null); setResolved(event.target.checked); }} />{t("showResolved")}</label>
    {error && <p className="inline-error" role="alert">{error}</p>}
    {!list ? !error && <p className="field-help" role="status">{tc("loading")}</p>
      : !list.length ? <p className="field-help">{t("noReports")}</p>
      : <ul className={styles.list} aria-label={t("adminTitle")}>{list.map(report => <ReportRow key={report.id} report={report} onDone={() => setReload(n => n + 1)} />)}</ul>}
  </section>;
}

function ReportRow({ report, onDone }: { report: Report; onDone: () => void }) {
  const t = useT(reports);
  const [busy, setBusy] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [error, setError] = useState("");
  const { snapshot } = report;
  const name = report.reportedName ?? `${snapshot.name} (${t("deletedUser")})`;
  const outcome = [report.removed && t("wasRemoved"), report.suspended && t("wasSuspended")].filter(Boolean).join(" · ") || t("wasDismissed");

  async function act(action: () => Promise<void>) {
    setBusy(true);
    setError("");
    try { await action(); onDone(); }
    catch (cause) { setError(message(cause)); setConfirming(false); }
    finally { setBusy(false); }
  }

  return <li className={styles.report}>
    <strong>{t(report.reason)}</strong>
    <span>{t(report.messageId ? "messageOf" : "profileOf", { name })}{report.serverName && ` ${t("inServer", { server: report.serverName })}`}</span>
    <blockquote className={styles.content}>
      {(report.messageId ? snapshot.content : [snapshot.name, snapshot.pronouns, snapshot.bio].filter(Boolean).join("\n")) || t("noContent")}
      {snapshot.attachments?.map(file => file.url && <a key={file.url} href={mediaUrl(file.url)} target="_blank" rel="noreferrer">{file.filename}</a>)}
    </blockquote>
    {report.details && <p>{report.details}</p>}
    <small>{t("reportedBy", { name: report.reporterName ?? t("deletedUser"), date: formatDateTime(report.createdAt) })}</small>
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className={styles.actions}>
      {report.resolvedAt ? <small>{outcome}</small> : <>
        <button type="button" className="button secondary small" disabled={busy} onClick={() => void act(() => api.resolveReport(report.id, {}))}>{t("dismiss")}</button>
        {report.messageExists && <button type="button" className="button danger-soft small" disabled={busy} onClick={() => void act(() => api.resolveReport(report.id, { removeMessage: true }))}>{t("removeMessage")}</button>}
        {report.reportedId && !report.reportedSuspended && <button type="button" className="button danger small" disabled={busy}
          onClick={() => confirming ? void act(() => api.resolveReport(report.id, { suspend: true, removeMessage: report.messageExists })) : setConfirming(true)}>{t(confirming ? "confirmSuspend" : "suspend")}</button>}
      </>}
      {report.reportedId && report.reportedSuspended && <button type="button" className="button secondary small" disabled={busy} onClick={() => void act(() => api.unsuspend(report.reportedId!))}>{t("unsuspend")}</button>}
    </div>
  </li>;
}
