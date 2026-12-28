import { useEffect, useRef, useState } from "react";
import { Trash2 } from "lucide-react";
import type { Channel, ChannelCategory } from "@noxxie/shared";
import { api, message } from "@/lib/api";
import { useT } from "@/i18n";
import { categories } from "@/locales/categories";
import { common } from "@/locales/common";
import { workspace } from "@/locales/workspace";
import styles from "./ChannelCategories.module.css";

/** Asks whether a category's channels go with it or stay without one. */
export function DeleteCategoryDialog({ category, channels, onDeleted, onClose }: {
  category: ChannelCategory;
  /** The channels in it. */
  channels: Channel[];
  onDeleted: () => void;
  onClose: () => void;
}) {
  const t = useT(categories);
  const tc = useT(common);
  const ref = useRef<HTMLDialogElement>(null);
  const [mode, setMode] = useState<"keep" | "delete">("keep");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  const count = channels.length;
  const everything = mode === "delete" && count > 0;

  async function confirm() {
    setBusy(true);
    setError("");
    try {
      await api.deleteCategory(category.id, everything ? "delete" : "keep");
      onDeleted();
      onClose();
    } catch (cause) {
      setError(message(cause));
      setBusy(false);
    }
  }

  return <dialog ref={ref} className="action-dialog" aria-labelledby="delete-category-title" aria-describedby="delete-category-text"
    onCancel={event => { event.preventDefault(); if (!busy) onClose(); }}>
    <div className="dialog-heading"><h2 id="delete-category-title">{t("deleteTitle", { name: category.name })}</h2></div>
    <p id="delete-category-text" className={`lede ${styles.names}`}>{count ? t("deleteLede", { count, names: channels.map(c => c.name).join(", ") }) : t("deleteEmpty")}</p>
    {count > 0 && <fieldset className={styles.choices} disabled={busy}><legend className="sr-only">{t("whatToDo")}</legend>
      <label className={mode === "keep" ? styles.chosen : ""}>
        <input type="radio" name="category-channels" checked={mode === "keep"} onChange={() => setMode("keep")} />
        <span><strong>{t("keepChannels")}</strong><small>{t("keepChannelsHint", { count })}</small></span>
      </label>
      <label className={`${styles.dangerous} ${mode === "delete" ? styles.chosen : ""}`}>
        <input type="radio" name="category-channels" checked={mode === "delete"} onChange={() => setMode("delete")} />
        <span><strong>{t("deleteChannels")}</strong><small>{t("deleteChannelsHint", { count })}</small></span>
      </label>
    </fieldset>}
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="button secondary" autoFocus disabled={busy} onClick={onClose}>{tc("cancel")}</button>
      <button type="button" className="button danger" disabled={busy} onClick={() => void confirm()}><Trash2 size={16} />
        {busy ? workspace.t("deleting") : everything ? t("deleteWithChannels", { count }) : t("deleteCategory")}</button>
    </div>
  </dialog>;
}
