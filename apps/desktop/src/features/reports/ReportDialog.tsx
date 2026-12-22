import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Flag } from "lucide-react";
import type { ChatMessage, ReportReason, User } from "@noxxie/shared";
import { useT } from "@/i18n";
import { api, message as errorText } from "@/lib/api";
import { mentionText } from "@/lib/mentions";
import { common } from "@/locales/common";
import { reports } from "@/locales/reports";
import { Avatar } from "@/shared/ui";

export const REPORT_REASONS: ReportReason[] = ["spam", "harassment", "hate", "sexual", "minors", "violence", "impersonation", "other"];
/** The longest description the API takes. */
const MAX_DETAILS = 1000;

/** Reports a person, or one of their messages, to the Noxxie team. */
export function ReportDialog({ user, message, onClose }: { user: User; message?: ChatMessage; onClose: () => void }) {
  const t = useT(reports);
  const tc = useT(common);
  const ref = useRef<HTMLDialogElement>(null);
  const [reason, setReason] = useState<ReportReason | "">("");
  const [details, setDetails] = useState("");
  const [busy, setBusy] = useState(false);
  const [sent, setSent] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  async function send() {
    if (!reason) return;
    setBusy(true);
    setError("");
    try {
      await (message ? api.reportMessage(message.channelId, message.id, reason, details.trim()) : api.reportUser(user.id, reason, details.trim()));
      setSent(true);
    } catch (cause) { setError(errorText(cause)); }
    finally { setBusy(false); }
  }

  const text = message && mentionText(message.content, message.mentions).replace(/\s+/g, " ").trim();
  // In the body: opened from a message or a card, it must not depend on them.
  return createPortal(<dialog ref={ref} className="action-dialog" aria-labelledby="report-title" onCancel={event => { event.preventDefault(); onClose(); }}>
    <form method="dialog" onSubmit={event => { event.preventDefault(); void send(); }}>
      <div className="dialog-heading"><h2 id="report-title">{t(message ? "messageTitle" : "userTitle", { name: user.name })}</h2></div>
      {sent ? <p className="lede" role="status">{t("sent")}</p> : <>
        <p className="lede">{t("lede")}</p>
        <blockquote className="delete-preview"><Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="sm" /><span>{text || user.name}</span></blockquote>
        <div className="field"><label htmlFor="report-reason">{t("reason")}</label>
          <select id="report-reason" autoFocus required value={reason} disabled={busy} onChange={event => setReason(event.target.value as ReportReason)}>
            <option value="" disabled>{t("chooseReason")}</option>
            {REPORT_REASONS.map(item => <option key={item} value={item}>{t(item)}</option>)}
          </select></div>
        <div className="field"><label htmlFor="report-details">{t("details")}</label>
          <textarea id="report-details" rows={3} maxLength={MAX_DETAILS} value={details} disabled={busy} placeholder={t("detailsPlaceholder")} onChange={event => setDetails(event.target.value)} /></div>
      </>}
      {error && <p className="inline-error" role="alert">{error}</p>}
      <div className="dialog-actions">
        <button type="button" className="button secondary" onClick={onClose}>{tc(sent ? "close" : "cancel")}</button>
        {!sent && <button type="submit" className="button danger" disabled={busy || !reason}><Flag size={16} />{busy ? t("sending") : t("sendReport")}</button>}
      </div>
    </form>
  </dialog>, document.body);
}
