import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Clock, ShieldAlert } from "lucide-react";
import { TIMEOUT_DURATIONS, type TimeoutDuration, type User } from "@noxxie/shared";
import { useT } from "@/i18n";
import { message } from "@/lib/api";
import { can, outranks } from "@/lib/roles";
import {
  clearNotice, durationText, endTimeout, giveTimeout, leftText, refusalText, useModerationNotice, useOwnTimeout, usePersonTimeout, whenText,
} from "@/lib/timeouts";
import { useServerRoles, type ServerRoles } from "@/features/servers/ServerRoles";
import { common } from "@/locales/common";
import { serverModeration } from "@/locales/serverModeration";
import styles from "./Moderation.module.css";

export const REASON_MIN = 3;
export const REASON_MAX = 300;

/** Whether the user moderates this member with timeouts (the hierarchy may still be in the way). */
export function seesTimeoutsOf({ serverId, self, access }: ServerRoles, userId: string) {
  return !!serverId && !!access[userId] && can(self, "timeoutMembers");
}

/** Whether the user may give this person a timeout in the server of `roles`, or end theirs. */
export function canTimeoutUser(roles: ServerRoles, userId: string) {
  return seesTimeoutsOf(roles, userId) && outranks(roles.self, roles.access[userId]);
}

/** Asks for how long and why before giving someone a timeout. */
export function TimeoutDialog({ serverId, user, onClose, onGiven }: { serverId: string; user: User; onClose: () => void; onGiven?: () => void }) {
  const t = useT(serverModeration);
  const ref = useRef<HTMLDialogElement>(null);
  const [duration, setDuration] = useState<TimeoutDuration>(3600);
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    // The end shown follows the clock while the reason is being written.
    const timer = setInterval(() => setNow(Date.now()), 10_000);
    return () => { clearInterval(timer); dialog?.close(); };
  }, []);
  const ready = Array.from(reason.trim()).length >= REASON_MIN;

  async function confirm() {
    if (!ready || busy) return;
    setBusy(true);
    setError("");
    try { await giveTimeout(serverId, user, duration, reason.trim()); onGiven?.(); onClose(); }
    catch (cause) { setError(message(cause)); setBusy(false); }
  }

  // In the body: opened from a card, it must not depend on it.
  return createPortal(<dialog ref={ref} className="action-dialog" aria-labelledby="timeout-title" onCancel={event => { event.preventDefault(); onClose(); }}>
    <form method="dialog" onSubmit={event => { event.preventDefault(); void confirm(); }}>
      <div className="dialog-heading"><h2 id="timeout-title">{t("giveTitle", { name: user.name })}</h2></div>
      <p className="lede">{t("giveLede", { name: user.name })}</p>
      <div>
        <fieldset className={styles.durations} disabled={busy}>
          <legend className="field-label">{t("duration")}</legend>
          {TIMEOUT_DURATIONS.map(seconds => <label key={seconds}>
            <input type="radio" name="timeout-duration" checked={duration === seconds} onChange={() => { setDuration(seconds); setNow(Date.now()); }} />{durationText(seconds)}
          </label>)}
        </fieldset>
        <small className="field-help">{t("endsAt", { when: whenText(now + duration * 1000) })}</small>
      </div>
      <div className="field"><label htmlFor="timeout-reason">{t("reason")}</label>
        <textarea id="timeout-reason" autoFocus required rows={3} maxLength={REASON_MAX} value={reason} disabled={busy} placeholder={t("reasonPlaceholder")}
          onChange={event => setReason(event.target.value)} />
        <small>{t("reasonHelp", { name: user.name })}</small></div>
      {error && <p className="inline-error" role="alert">{error}</p>}
      <div className="dialog-actions">
        <button type="button" className="button secondary" onClick={onClose}>{common.t("cancel")}</button>
        <button type="submit" className="button danger" disabled={busy || !ready}><Clock size={16} />{busy ? t("giving") : t("giveFor", { duration: durationText(duration) })}</button>
      </div>
    </form>
  </dialog>, document.body);
}

/**
 * On someone's profile card, for who can give timeouts: the one they are under,
 * with how to end it, or how to give one. When the hierarchy is in the way, the
 * button stays, disabled, with why.
 */
export function TimeoutActions({ user, onDialog, onGiven }: { user: User; onDialog?: (open: boolean) => void; onGiven?: () => void }) {
  const t = useT(serverModeration);
  const roles = useServerRoles();
  const timeout = usePersonTimeout(roles.serverId, user.id);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const { serverId } = roles;
  if (!serverId || !seesTimeoutsOf(roles, user.id)) return null;
  const allowed = canTimeoutUser(roles, user.id);
  const ask = (open: boolean) => { setAsking(open); onDialog?.(open); };
  async function end() {
    setBusy(true);
    setError("");
    try { await endTimeout(serverId!, user); }
    catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }
  return <>
    {timeout && <div className={styles.person} role="note">
      <strong>{t("personUntil", { when: whenText(timeout.expiresAt), left: leftText(timeout.expiresAt) })}</strong>
      <span>{t("personReason", { reason: timeout.reason, by: timeout.by?.name ?? t("deletedAccount") })}</span>
    </div>}
    {timeout
      ? <button type="button" className="button secondary small full" disabled={busy || !allowed} title={t("endSubtitle")} onClick={() => void end()}><Clock size={16} />{t("end")}</button>
      : <button type="button" className="button danger-soft small full" disabled={!allowed} title={t("giveSubtitle")} onClick={() => ask(true)}><Clock size={16} />{t("give")}</button>}
    {!allowed && <p className={styles.why}>{hierarchyText(roles, user)} {t("blockedWhy")}</p>}
    {error && <p className="inline-error" role="alert">{error}</p>}
    {asking && <TimeoutDialog serverId={serverId} user={user} onClose={() => ask(false)} onGiven={onGiven} />}
  </>;
}

/** Why the hierarchy doesn't let the user give this person a timeout. */
function hierarchyText({ self, access, badges }: ServerRoles, user: User) {
  const other = access[user.id];
  if (other.owner) return serverModeration.t("blockedOwner", { name: user.name });
  if (other.top > self.top) return serverModeration.t("blockedAbove", { name: user.name });
  const role = badges[user.id]?.roles[0]?.name;
  return role ? serverModeration.t("blockedSame", { name: user.name, role }) : serverModeration.t("blockedSameNoRole", { name: user.name });
}

/** By an author's name, for who can give timeouts: they are under one, and for how long still. */
export function TimeoutPill({ userId }: { userId: string }) {
  const t = useT(serverModeration);
  const { serverId } = useServerRoles();
  const timeout = usePersonTimeout(serverId, userId);
  return timeout && <span className={styles.pill} title={t("personUntil", { when: whenText(timeout.expiresAt), left: leftText(timeout.expiresAt) })}>
    {t("pill", { left: leftText(timeout.expiresAt) })}</span>;
}

/** The user's own timeout in the open server (none in a direct conversation). */
export const useTimedOutHere = () => useOwnTimeout(useServerRoles().serverId);

/** Takes the composer's place while the user is under a timeout. */
export function TimeoutBanner({ className = "" }: { className?: string }) {
  const t = useT(serverModeration);
  const timeout = useTimedOutHere();
  return timeout && <div className={`${className} ${styles.banner}`} role="note">
    <Clock size={18} aria-hidden="true" />
    <div><strong>{t("bannerTitle", { server: timeout.serverName, when: whenText(timeout.expiresAt) })}</strong>
      <p>{t("bannerText", { left: leftText(timeout.expiresAt), reason: timeout.reason })}</p></div>
  </div>;
}

export interface Refusal { kind: "word" | "link"; term: string }

/** Above the text the server's filter refused, still in the composer to be changed. */
export function RefusedNotice({ refusal }: { refusal: Refusal }) {
  const t = useT(serverModeration);
  const { serverName } = useServerRoles();
  return <div className={styles.refused} role="alert"><ShieldAlert size={16} aria-hidden="true" />
    <span><strong>{t("refusedSend")}</strong> {refusalText(refusal, serverName)} {t("refusedSendHint")}</span></div>;
}

/** What just happened with a timeout, for a few seconds. */
export function ModerationNotice() {
  const notice = useModerationNotice();
  useEffect(() => {
    if (!notice) return;
    // Bad news, with a reason to read, stays longer.
    const timer = setTimeout(() => clearNotice(notice.id), notice.success ? 5000 : 12_000);
    return () => clearTimeout(timer);
  }, [notice]);
  return notice && <div className={`floating-notice ${notice.success ? "success" : ""}`} role={notice.success ? "status" : "alert"}>{notice.text}</div>;
}
