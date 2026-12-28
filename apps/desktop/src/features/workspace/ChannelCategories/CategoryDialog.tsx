import { useEffect, useRef, useState, type FormEvent } from "react";
import { Check, Plus, X } from "lucide-react";
import type { ChannelAccess, ChannelCategory, Role, Server, ServerMember } from "@noxxie/shared";
import { api, message } from "@/lib/api";
import { ChannelAccessFields, sameAccess } from "@/features/servers/ChannelAccess";
import { useT } from "@/i18n";
import { categories } from "@/locales/categories";
import { common } from "@/locales/common";
import { servers } from "@/locales/servers";

const PUBLIC: ChannelAccess = { private: false, roles: [], members: [] };

/** Creates a category, or edits its name and who sees it (and its channels). */
export function CategoryDialog({ server, category, channelCount, members, roles, selfId, onSaved, onClose }: {
  server: Server;
  /** The one being edited; absent when creating. */
  category?: ChannelCategory;
  /** How many channels follow its access. */
  channelCount: number;
  members: ServerMember[];
  roles: Role[];
  selfId: string;
  onSaved: () => void;
  onClose: () => void;
}) {
  const t = useT(categories);
  const ts = useT(servers);
  const tc = useT(common);
  const ref = useRef<HTMLDialogElement>(null);
  const [name, setName] = useState(category?.name ?? "");
  const [access, setAccess] = useState<ChannelAccess>(PUBLIC);
  // Who saw it when the dialog opened; null while it loads.
  const [saved, setSaved] = useState<ChannelAccess | null>(category ? null : PUBLIC);
  const [accessError, setAccessError] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const editingId = category?.id;

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  useEffect(() => {
    if (!editingId) return;
    const controller = new AbortController();
    api.categoryAccess(editingId, controller.signal)
      .then(found => { if (!controller.signal.aborted) { setAccess(found); setSaved(found); } })
      .catch(() => { if (!controller.signal.aborted) setAccessError(t("accessUnavailable")); });
    return () => controller.abort();
  }, [editingId, t]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      if (!category) await api.createCategory(server.id, name.trim(), access);
      else {
        const renamed = name.trim() !== category.name;
        // Sent only when changed: it replaces the access each channel has.
        const reopened = !!saved && !sameAccess(access, saved);
        if (renamed || reopened) await api.updateCategory(category.id, { ...(renamed ? { name: name.trim() } : {}), ...(reopened ? { access } : {}) });
      }
      onSaved();
      onClose();
    } catch (cause) {
      setError(message(cause));
      setBusy(false);
    }
  }

  return <dialog ref={ref} className="action-dialog" aria-labelledby="category-title" onCancel={event => { event.preventDefault(); if (!busy) onClose(); }}>
    <div className="dialog-heading"><h2 id="category-title">{category ? t("editCategory") : t("createCategory")}</h2>
      <button type="button" className="icon-button" aria-label={tc("close")} disabled={busy} onClick={onClose}><X size={20} /></button></div>
    <form onSubmit={submit} className="stack-form">
      <p className="lede">{category ? t("editLede") : t("createLede", { server: server.name })}</p>
      <div className="field">
        <label htmlFor="category-name">{t("name")}</label>
        <input autoFocus id="category-name" required disabled={busy} maxLength={40} placeholder={t("namePlaceholder")} value={name} onChange={event => setName(event.target.value)} />
        <small>{t("nameHelp")}</small>
      </div>
      {saved ? <>
        <ChannelAccessFields value={access} onChange={setAccess} members={members} roles={roles} creatorId={category ? undefined : selfId} disabled={busy}
          texts={{ public: t("public"), publicHint: t("publicHint"), private: t("private"), privateHint: t("privateHint"), audience: count => t("audience", { count }) }} />
        {!category ? access.private && <p className="field-help">{t("channelsFollow")}</p>
          : channelCount > 0 && !sameAccess(access, saved) && <p className="field-help" role="status">{t("channelsWillFollow", { count: channelCount })}{saved.private && access.private ? ` ${ts("privateAccessWarning")}` : ""}</p>}
      </> : <p className={accessError ? "inline-error" : "muted"} role="status">{accessError || ts("loadingAccess")}</p>}
      <button className="button primary full large" disabled={busy || !name.trim()}>{category ? <Check size={16} /> : <Plus size={16} />}
        {busy ? ts("wait") : category ? t("saveChanges") : access.private ? t("createPrivate") : t("createCategory")}</button>
    </form>
    {error && <p className="inline-error" role="alert">{error}</p>}
  </dialog>;
}
