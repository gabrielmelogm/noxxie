import { useEffect, useMemo, useState } from "react";
import type { LinkPreview } from "@noxxie/shared";
import { X } from "lucide-react";
import { useT } from "@/i18n";
import { api } from "@/lib/api";
import { firstLink, isImageLink } from "@/features/chat/MessageContent";
import { chat } from "@/locales/chat";
import { playerUrl, previewImage, PreviewImage, SiteIcon } from "./LinkPreviewCard";
import styles from "./LinkPreviewCard.module.css";

/** How long the link stays the same before its preview is asked for. */
export const DRAFT_DELAY = 500;

export interface LinkDraft {
  /** Null with no link, before asking, and when there is no answer. */
  preview: LinkPreview | "loading" | null;
  /** The person chose to send this link without its preview. */
  removed: boolean;
  remove: () => void;
  restore: () => void;
}

/** The preview of the first link being typed. Another link starts over, with its preview. */
export function useLinkDraft(content: string): LinkDraft {
  // A direct image link always shows its image, so there is no preview to take out.
  const link = useMemo(() => {
    const first = firstLink(content);
    return first && !isImageLink(first) ? first : null;
  }, [content]);
  const [found, setFound] = useState<{ link: string; preview: LinkPreview | "loading" } | null>(null);
  const [removedLink, setRemovedLink] = useState<string | null>(null);
  useEffect(() => {
    setRemovedLink(null);
    setFound(null);
    if (!link) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      setFound({ link, preview: "loading" });
      api.linkPreview(link, controller.signal).then(
        preview => { if (!controller.signal.aborted) setFound({ link, preview }); },
        // Older servers do not have the route: the message just goes without a preview here.
        () => { if (!controller.signal.aborted) setFound(null); });
    }, DRAFT_DELAY);
    return () => { clearTimeout(timer); controller.abort(); };
  }, [link]);
  return {
    preview: link && found?.link === link ? found.preview : null,
    removed: !!link && removedLink === link,
    remove: () => setRemovedLink(link),
    restore: () => setRemovedLink(null),
  };
}

/** The preview in the composer, which can be taken out before sending. `onChange`: after either choice. */
export function LinkPreviewDraft({ draft, onChange }: { draft: LinkDraft; onChange?: () => void }) {
  const t = useT(chat);
  const { preview, removed } = draft;
  if (removed) {
    return <p className={styles.draftRemoved}>{t("linkDraftRemoved")}{" "}
      <button type="button" className="link-button" onClick={() => { draft.restore(); onChange?.(); }}>{t("linkDraftShow")}</button></p>;
  }
  if (!preview) return null;
  const loading = preview === "loading" || preview.kind === "loading";
  const text = loading ? "" : preview.kind === "post" && preview.description
    ? [preview.author?.name, preview.description].filter(Boolean).join(": ")
    : preview.title || preview.description || (playerUrl(preview.player) ? "" : t("linkDraftNone"));
  return <div className={styles.draft} role="group" aria-label={t("linkDraft")}>
    {loading ? <span className={styles.draftLoading} role="status" aria-label={t("linkLoading")}>
      <span className={styles.draftThumb} /><span className={styles.skeletonLines}><span /><span /></span>
    </span> : <>
      {previewImage(preview.image?.url) ? <span className={styles.draftThumb}><PreviewImage preview={preview} /></span> : <SiteIcon preview={preview} large />}
      <span className={styles.draftText}>
        <span className={styles.draftSite}>{preview.site}{playerUrl(preview.player) && <em> · {t("linkDraftInApp")}</em>}</span>
        {text && <strong>{text}</strong>}
      </span>
    </>}
    <button type="button" className={`icon-button ${styles.draftRemove}`} aria-label={t("linkDraftRemove")} title={t("linkDraftRemove")}
      onClick={() => { draft.remove(); onChange?.(); }}><X size={16} /></button>
  </div>;
}
