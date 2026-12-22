import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Ban } from "lucide-react";
import type { User } from "@noxxie/shared";
import { formatDate, useT } from "@/i18n";
import { message } from "@/lib/api";
import { block, unblock, useBlockedList, useIsBlocked } from "@/lib/blocks";
import { blocks } from "@/locales/blocks";
import { common } from "@/locales/common";
import { Avatar } from "@/shared/ui";
import styles from "./Blocks.module.css";

/** Asks before blocking someone. */
export function BlockDialog({ user, onClose }: { user: User; onClose: () => void }) {
  const t = useT(blocks);
  const tc = useT(common);
  const ref = useRef<HTMLDialogElement>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  async function confirm() {
    setBusy(true);
    setError("");
    try { await block(user.id); onClose(); }
    catch (cause) { setError(message(cause)); setBusy(false); }
  }

  // In the body: opened from a card or a message, it must not depend on them.
  return createPortal(<dialog ref={ref} className="action-dialog" aria-labelledby="block-title" onCancel={event => { event.preventDefault(); onClose(); }}>
    <div className="dialog-heading"><h2 id="block-title">{t("blockTitle", { name: user.name })}</h2></div>
    <p className="lede">{t("blockLede")}</p>
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="button secondary" onClick={onClose}>{tc("cancel")}</button>
      <button type="button" className="button danger" autoFocus disabled={busy} onClick={() => void confirm()}><Ban size={16} />{t("block")}</button>
    </div>
  </dialog>, document.body);
}

function UnblockButton({ user }: { user: User }) {
  const t = useT(blocks);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function run() {
    setBusy(true);
    setError("");
    try { await unblock(user.id); }
    catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }
  return <>
    <button type="button" className="button secondary small" disabled={busy} aria-label={t("unblockName", { name: user.name })} onClick={() => void run()}>{t("unblock")}</button>
    {error && <p className="inline-error" role="alert">{error}</p>}
  </>;
}

/** Blocks someone, after confirming, or undoes it. */
export function BlockButton({ user, onDialog }: { user: User; onDialog?: (open: boolean) => void }) {
  const t = useT(blocks);
  const blocked = useIsBlocked(user.id);
  const [asking, setAsking] = useState(false);
  const ask = (open: boolean) => { setAsking(open); onDialog?.(open); };
  return <>
    {blocked ? <UnblockButton user={user} />
      : <button type="button" className="button danger-soft small full" onClick={() => ask(true)}><Ban size={16} />{t("block")}</button>}
    {asking && <BlockDialog user={user} onClose={() => ask(false)} />}
  </>;
}

/** Above a conversation with someone the user blocked. */
export function BlockedNotice({ user }: { user: User }) {
  const t = useT(blocks);
  return useIsBlocked(user.id)
    ? <div className={styles.notice} role="status"><span>{t("conversationBlocked", { name: user.name })}</span><UnblockButton user={user} /></div>
    : null;
}

/** Settings → Pessoas bloqueadas. */
export function BlockedPeople() {
  const t = useT(blocks);
  const list = useBlockedList();
  return <section aria-label={t("listTitle")}>
    {!list.length ? <p className="field-help">{t("empty")}</p>
      : <ul className={styles.list}>{list.map(({ user, createdAt }) => <li key={user.id}>
        <Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="sm" />
        <span><strong>{user.name}</strong><small>{t("since", { date: formatDate(createdAt) })}</small></span>
        <UnblockButton user={user} />
      </li>)}</ul>}
  </section>;
}
