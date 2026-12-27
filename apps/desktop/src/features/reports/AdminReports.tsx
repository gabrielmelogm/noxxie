import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { Archive, Ban, CheckCircle2, Eye, EyeOff, ImageOff, RotateCcw, Trash2, UserX } from "lucide-react";
import type { AdminOverview, Report, ReportActions } from "@noxxie/shared";
import { formatDate, formatDateTime, formatNumber, useT } from "@/i18n";
import { api, mediaUrl, message } from "@/lib/api";
import { ModeratedNotice } from "@/features/chat/MessageContent";
import { admin } from "@/locales/admin";
import { common } from "@/locales/common";
import { reports as reportMessages } from "@/locales/reports";
import { Avatar } from "@/shared/ui";
import styles from "./AdminReports.module.css";

type Kind = "message" | "media" | "profile";

/** What was reported: a person, a message, or a message that is only files. */
export function reportKind({ messageId, snapshot }: Pick<Report, "messageId" | "snapshot">): Kind {
  if (!messageId) return "profile";
  return !snapshot.content?.trim() && snapshot.attachments?.length ? "media" : "message";
}
const KIND_LABEL = { message: "kindMessage", media: "kindMedia", profile: "kindProfile" } as const;
const REASON_CLASS: Partial<Record<Report["reason"], string>> = { minors: styles.severe, violence: styles.severe, sexual: styles.severe, hate: styles.severe };

const when = (value: string) => formatDateTime(value, { dateStyle: "medium", timeStyle: "short" });

/** Only http(s) links open; anything else in the copy of a message stays text. */
function safeUrl(url: string | undefined) {
  if (!url) return null;
  const full = mediaUrl(url);
  return /^https?:\/\//i.test(full) ? full : null;
}

/** The reports people sent, for administrators to answer: a list and the chosen one. */
export function AdminReports({ counts, onChange }: {
  /** Totals from the overview; absent while they load. */
  counts?: AdminOverview["reports"];
  /** Something was resolved or reopened. */
  onChange?: () => void;
}) {
  const t = useT(admin);
  const tc = useT(common);
  const [resolved, setResolved] = useState(false);
  const [loaded, setLoaded] = useState<{ resolved: boolean; list: Report[] } | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [reload, setReload] = useState(0);
  const title = useRef<HTMLHeadingElement>(null);

  useEffect(() => {
    const controller = new AbortController();
    api.adminReports(resolved, controller.signal)
      .then(list => { if (!controller.signal.aborted) { setLoaded({ resolved, list }); setError(""); } })
      .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    return () => controller.abort();
  }, [resolved, reload]);

  const list = loaded?.resolved === resolved ? loaded.list : null;
  const report = list?.find(item => item.id === selected) ?? list?.[0];

  function done(text: string) {
    setNotice(text);
    setReload(n => n + 1);
    onChange?.();
    // The buttons that were used go away with the report.
    title.current?.focus();
  }

  const views = [{ resolved: false, label: t("viewOpen"), count: counts?.open }, { resolved: true, label: t("viewResolved"), count: counts?.resolved }];
  return <>
    <div className={styles.heading}>
      <h2 ref={title} tabIndex={-1} className="settings-section-title">{t("tabReports")}</h2>
      <div className={styles.views} role="group" aria-label={t("reportsView")}>
        {views.map(view => <button key={view.label} type="button" aria-pressed={resolved === view.resolved}
          onClick={() => { setResolved(view.resolved); setNotice(""); setError(""); }}>{view.label}{view.count !== undefined && <span>{formatNumber(view.count)}</span>}</button>)}
      </div>
    </div>
    {notice && <p className="field-success" role="status">{notice}</p>}
    {error && <p className="inline-error" role="alert">{error}</p>}
    {!list ? !error && <p className="field-help" role="status">{tc("loading")}</p>
      : !report ? <div className={styles.empty}><CheckCircle2 size={28} aria-hidden="true" />
        <h3>{t(resolved ? "emptyResolved" : "emptyOpen")}</h3><p>{t(resolved ? "emptyResolvedHelp" : "emptyOpenHelp")}</p></div>
      : <div className={styles.split}>
        <ul className={styles.list} aria-label={t(resolved ? "viewResolved" : "viewOpen")}>
          {list.map(item => <li key={item.id}><ReportItem report={item} current={item.id === report.id} onSelect={() => { setSelected(item.id); setNotice(""); }} /></li>)}
        </ul>
        {/* A new one per report: no image shown or panel open carries over. */}
        <ReportDetail key={report.id} report={report} onDone={done} />
      </div>}
  </>;
}

function useReportedName(report: Report) {
  const tr = useT(reportMessages);
  return report.reportedName ?? `${report.snapshot.name} (${tr("deletedUser")})`;
}

function usePlace(report: Report) {
  const t = useT(admin);
  if (!report.messageId) return report.serverName;
  if (!report.serverName) return t("directMessage");
  return report.channelName ? `${report.serverName} · #${report.channelName}` : report.serverName;
}

function useOutcome(report: Report) {
  const t = useT(admin);
  const outcomes = [
    report.removed && t(reportKind(report) === "media" ? "outcomeRemovedMedia" : "outcomeRemovedMessage"),
    report.bannedServers > 0 && t("outcomeBanned", { count: report.bannedServers }),
    report.suspended && t("outcomeSuspended"),
  ].filter(Boolean);
  return outcomes.length ? outcomes.join(" · ") : t("outcomeArchived");
}

function ReportItem({ report, current, onSelect }: { report: Report; current: boolean; onSelect: () => void }) {
  const t = useT(admin);
  const tr = useT(reportMessages);
  const name = useReportedName(report);
  const place = usePlace(report);
  const outcome = useOutcome(report);
  const { snapshot } = report;
  const kind = reportKind(report);
  const snippet = kind === "profile" ? snapshot.bio : kind === "media" ? snapshot.attachments?.map(file => file.filename).filter(Boolean).join(", ") : snapshot.content;
  return <button type="button" className={styles.item} aria-current={current || undefined} onClick={onSelect}>
    <span className={styles.pills}><span className={`${styles.pill} ${REASON_CLASS[report.reason] ?? ""}`}>{tr(report.reason)}</span><span className={styles.pill}>{t(KIND_LABEL[kind])}</span></span>
    <span className={styles.who}><Avatar name={snapshot.name} src={snapshot.avatar} size="xs" /><strong>{name}</strong></span>
    {place && <small>{place}</small>}
    {snippet && <span className={styles.snippet}>{snippet}</span>}
    <small>{report.resolvedAt ? outcome : `${t("reportCount", { count: report.count })} · ${when(report.createdAt)}`}</small>
  </button>;
}

type Panel = "delete" | "ban" | "suspend";

function ReportDetail({ report, onDone }: { report: Report; onDone: (notice: string) => void }) {
  const t = useT(admin);
  const tr = useT(reportMessages);
  const id = useId();
  const [panel, setPanel] = useState<Panel | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const name = useReportedName(report);
  const place = usePlace(report);
  const outcome = useOutcome(report);
  const kind = reportKind(report);
  const { snapshot } = report;
  const canDelete = !!report.messageId && report.messageExists;
  const servers = report.reportedServers ?? [];

  async function act(action: () => Promise<void>, notice: string) {
    setBusy(true); setError("");
    try { await action(); onDone(notice); }
    catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }
  const resolve = (actions: ReportActions) => void act(() => api.resolveReport(report.id, actions), t("resolvedNotice"));
  const toggle = (next: Panel) => { setError(""); setPanel(panel === next ? null : next); };
  const panelProps = { report, kind, name, canDelete, busy, onCancel: () => setPanel(null), onConfirm: resolve };

  return <article className={styles.detail} aria-labelledby={id}>
    <header>
      <h3 id={id}>{tr(report.reason)}</h3>
      <p>{[t("reportCount", { count: report.count }), when(report.createdAt), place].filter(Boolean).join(" · ")}</p>
    </header>

    <Section title={t("reportedContent")}>
      <div className={styles.content}>
        <span className={styles.who}><Avatar name={snapshot.name} src={snapshot.avatar} size="sm" /><strong>{name}</strong>
          {snapshot.sentAt && <small>{when(snapshot.sentAt)}</small>}</span>
        {kind === "profile" ? <p>{[snapshot.pronouns, snapshot.bio].filter(Boolean).join("\n") || tr("noContent")}</p>
          : kind === "message" && <p>{snapshot.content || tr("noContent")}</p>}
        {snapshot.attachments?.map((file, index) => <ReportedFile key={file.id ?? index} file={file} />)}
      </div>
      {report.messageId && !report.messageExists && !report.removed && <p className="field-help">{t("contentGone")}</p>}
    </Section>

    <Section title={t("reasonsTitle")}>
      <ul className={styles.reasons}>{report.reasons.map(item => <li key={item.reason} className={styles.pill}>{tr(item.reason)} · {formatNumber(item.count)}</li>)}</ul>
      {report.allDetails.map((text, index) => <blockquote key={index} className={styles.quote}>{text}</blockquote>)}
    </Section>

    <Section title={t("accountTitle")}>
      {report.reportedId ? <ul className={styles.facts}>
        {report.reportedCreatedAt && <li>{t("accountCreated", { date: formatDate(report.reportedCreatedAt) })}</li>}
        <li>{report.previousReports ? t("previousReports", { count: report.previousReports }) : t("noPreviousReports")}</li>
        {report.reportedSuspended && <li className={styles.suspended}>{t("accountSuspended")}</li>}
      </ul> : <p className="field-help">{t("accountGone")}</p>}
    </Section>

    {report.resolvedAt ? <div className={styles.outcome}>
      <div><strong>{outcome}</strong>
        <small>{report.resolvedByName ? t("resolvedBy", { name: report.resolvedByName, date: when(report.resolvedAt) }) : t("resolvedOn", { date: when(report.resolvedAt) })}</small></div>
      <button type="button" className="button secondary small" disabled={busy} aria-describedby={`${id}-reopen`}
        onClick={() => void act(() => api.reopenReport(report.id), t("reopenedNotice"))}><RotateCcw size={14} />{t("reopen")}</button>
      <small id={`${id}-reopen`}>{t("reopenHelp")}</small>
    </div> : <>
      <div className={styles.actions}>
        {canDelete && <button type="button" className="button danger-soft" disabled={busy} aria-expanded={panel === "delete"} onClick={() => toggle("delete")}>
          <Trash2 size={16} />{t(kind === "media" ? "deleteMedia" : "deleteMessage")}</button>}
        {report.reportedId && <button type="button" className="button danger" disabled={busy || !servers.length} aria-expanded={panel === "ban"}
          aria-describedby={servers.length ? undefined : `${id}-no-servers`} onClick={() => toggle("ban")}><Ban size={16} />{t("banFromServers")}</button>}
        <button type="button" className="button secondary" disabled={busy} onClick={() => resolve({})}><Archive size={16} />{t("archive")}</button>
      </div>
      {report.reportedId && !servers.length && <p id={`${id}-no-servers`} className="field-help">{t("noServersToBan")}</p>}
      {panel === "delete" && <DeletePanel {...panelProps} />}
      {panel === "ban" && <BanPanel {...panelProps} />}
      {panel === "suspend" && <SuspendPanel {...panelProps} />}
    </>}
    {error && <p className="inline-error" role="alert">{error}</p>}
    {report.reportedId && (report.reportedSuspended
      ? <button type="button" className={`link-button ${styles.secondary}`} disabled={busy} onClick={() => void act(() => api.unsuspend(report.reportedId!), t("unsuspendedNotice"))}><RotateCcw size={14} />{t("unsuspendAccount")}</button>
      : !report.resolvedAt && <button type="button" className={`link-button subtle ${styles.secondary}`} disabled={busy} aria-expanded={panel === "suspend"} onClick={() => toggle("suspend")}><UserX size={14} />{t("suspendAccount")}</button>)}
  </article>;
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return <div className={styles.block}><h4>{title}</h4>{children}</div>;
}

/** A file of the reported message; images only load and show when asked. */
function ReportedFile({ file }: { file: NonNullable<Report["snapshot"]["attachments"]>[number] }) {
  const t = useT(admin);
  const [shown, setShown] = useState(false);
  const url = safeUrl(file.url);
  const name = file.filename ?? "";
  if (!url) return name ? <span>{name}</span> : null;
  const image = file.contentType?.toLowerCase().startsWith("image/") || file.provider === "klipy";
  if (!image) return <a href={url} target="_blank" rel="noreferrer">{name || url}</a>;
  return <div className={styles.media}>
    {/* Blurred, and out of reach of screen readers, until asked for. */}
    <div className={styles.frame}>
      <img src={url} alt={shown ? t("reportedImage", { name }) : ""} aria-hidden={!shown} className={shown ? "" : styles.blurred} />
      {!shown && <span className={styles.cover}><ImageOff size={18} aria-hidden="true" />{t("mediaHidden")}</span>}
    </div>
    <button type="button" className="button secondary small" aria-pressed={shown} onClick={() => setShown(value => !value)}>
      {shown ? <EyeOff size={14} /> : <Eye size={14} />}{t(shown ? "hideImage" : "showImage")}</button>
  </div>;
}

interface PanelProps {
  report: Report; kind: Kind; name: string; canDelete: boolean; busy: boolean;
  onCancel: () => void; onConfirm: (actions: ReportActions) => void;
}

/** Asks before acting; takes the focus when it opens. */
function ConfirmPanel({ title, confirm, busy, disabled = false, onCancel, onConfirm, children }: {
  title: string; confirm: string; busy: boolean; disabled?: boolean; onCancel: () => void; onConfirm: () => void; children: ReactNode;
}) {
  const t = useT(admin);
  const tc = useT(common);
  const id = useId();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => { heading.current?.focus({ preventScroll: true }); heading.current?.parentElement?.scrollIntoView?.({ block: "nearest" }); }, []);
  return <div className={styles.panel} role="group" aria-labelledby={id}
    // Escape closes this panel, not the settings behind it.
    onKeyDown={event => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); if (!busy) onCancel(); } }}>
    <h4 id={id} ref={heading} tabIndex={-1}>{title}</h4>
    {children}
    <div className={styles.actions}>
      <button type="button" className="button danger" disabled={busy || disabled} onClick={onConfirm}>{busy ? t("working") : confirm}</button>
      <button type="button" className="button secondary" disabled={busy} onClick={onCancel}>{tc("cancel")}</button>
    </div>
  </div>;
}

function DeletePanel({ kind, busy, onCancel, onConfirm }: PanelProps) {
  const t = useT(admin);
  const media = kind === "media";
  return <ConfirmPanel title={t(media ? "confirmDeleteMedia" : "confirmDeleteMessage")} confirm={t(media ? "deleteMedia" : "deleteMessage")} busy={busy}
    onCancel={onCancel} onConfirm={() => onConfirm({ removeMessage: true })}>
    <p>{t("confirmDeleteHelp")}</p>
    <div className={styles.tombstone}><ModeratedNotice moderated={media ? "media" : "message"} /></div>
  </ConfirmPanel>;
}

function AlsoDelete({ kind, checked, disabled, onChange }: { kind: Kind; checked: boolean; disabled: boolean; onChange: (checked: boolean) => void }) {
  const t = useT(admin);
  return <label className={styles.check}><input type="checkbox" checked={checked} disabled={disabled} onChange={event => onChange(event.target.checked)} />
    <span>{t(kind === "media" ? "alsoDeleteMedia" : "alsoDeleteMessage")}</span></label>;
}

function BanPanel({ report, kind, name, canDelete, busy, onCancel, onConfirm }: PanelProps) {
  const t = useT(admin);
  const servers = report.reportedServers;
  const [left, setLeft] = useState<ReadonlySet<string>>(new Set());
  const [remove, setRemove] = useState(canDelete);
  const chosen = useMemo(() => servers.filter(server => !left.has(server.id)), [servers, left]);
  const confirm = !chosen.length ? t("banNone") : chosen.length === 1 ? t("banOne", { server: chosen[0].name })
    : t(chosen.length === servers.length ? "banAll" : "banSome", { count: chosen.length });
  return <ConfirmPanel title={t("confirmBan", { name })} confirm={confirm} busy={busy} disabled={!chosen.length} onCancel={onCancel}
    onConfirm={() => onConfirm({ banServerIds: chosen.map(server => server.id), ...(canDelete && remove ? { removeMessage: true } : {}) })}>
    <ul className={styles.servers}>{servers.map(server => <li key={server.id}><label className={styles.check}>
      <input type="checkbox" checked={!left.has(server.id)} disabled={busy} onChange={event => {
        const next = new Set(left);
        if (event.target.checked) next.delete(server.id); else next.add(server.id);
        setLeft(next);
      }} /><span>{server.name}</span><small>{t("serverMembers", { count: server.members })}</small></label></li>)}</ul>
    {canDelete && <AlsoDelete kind={kind} checked={remove} disabled={busy} onChange={setRemove} />}
    <p>{t("banHelp")}</p>
  </ConfirmPanel>;
}

function SuspendPanel({ kind, name, canDelete, busy, onCancel, onConfirm }: PanelProps) {
  const t = useT(admin);
  const [remove, setRemove] = useState(canDelete);
  return <ConfirmPanel title={t("confirmSuspend", { name })} confirm={t("suspendAccount")} busy={busy} onCancel={onCancel}
    onConfirm={() => onConfirm({ suspend: true, ...(canDelete && remove ? { removeMessage: true } : {}) })}>
    <p>{t("suspendHelp")}</p>
    {canDelete && <AlsoDelete kind={kind} checked={remove} disabled={busy} onChange={setRemove} />}
  </ConfirmPanel>;
}
