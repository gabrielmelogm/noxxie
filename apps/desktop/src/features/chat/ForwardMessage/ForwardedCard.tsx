import { createContext, useContext, useMemo, useState } from "react";
import { Forward, Lock, Trash2 } from "lucide-react";
import type { ForwardedMessage, ForwardOrigin } from "@noxxie/shared";
import { formatDateTime, useT } from "@/i18n";
import { useIsBlocked } from "@/lib/blocks";
import { messageTime } from "@/lib/display";
import type { NotificationTarget } from "@/lib/notifications";
import { blocks } from "@/locales/blocks";
import { forward } from "@/locales/forward";
import { Attachments, imageLinks, ImageThumb, MessageText, ModeratedNotice, type Media } from "@/features/chat/MessageContent";
import { Avatar } from "@/shared/ui";
import styles from "./ForwardMessage.module.css";

const OpenOriginal = createContext<((target: NotificationTarget) => void) | null>(null);
/** Who can show another channel: without it (a window with a single chat), origins are not links. */
export const OpenOriginalProvider = OpenOriginal.Provider;

/** Where the original is, when the reader can go there. */
function targetOf(origin: ForwardOrigin): NotificationTarget | null {
  if (origin.type === "channel" && origin.channelType === "text" && origin.messageId) {
    return { kind: "channel", serverId: origin.serverId, channelId: origin.channelId, messageId: origin.messageId };
  }
  if (origin.type === "direct" && origin.channelId && origin.messageId) return { kind: "dm", channelId: origin.channelId, messageId: origin.messageId };
  return null;
}

function Origin({ origin }: { origin: ForwardOrigin }) {
  const t = useT(forward);
  const open = useContext(OpenOriginal);
  const target = targetOf(origin);
  const link = (text: string) => open && target
    ? <button type="button" className={styles.origin} title={t("openOriginal")} onClick={() => open(target)}>{text}</button>
    : <strong>{text}</strong>;
  return <p className={styles.from}>
    <Forward size={14} aria-hidden="true" />
    <span>{origin.type === "channel" ? t.rich("from", { origin: link(`#${origin.channelName} · ${origin.serverName}`) })
      : origin.type === "private" ? t("fromPrivate")
      : origin.type === "server" ? t("fromServer")
      : origin.type === "direct" ? (open && target ? link(t("fromDirect")) : t("fromDirect"))
      : t("fromUnknown")}</span>
    {origin.type === "private" && <Lock size={12} aria-hidden="true" />}
  </p>;
}

/** The forwarded message, inside the one that carries it. */
export function ForwardedCard({ forwarded, onView }: { forwarded: ForwardedMessage; onView: (media: Media) => void }) {
  const t = useT(forward);
  const tb = useT(blocks);
  const blocked = useIsBlocked(forwarded.author?.id ?? "");
  const [revealed, setRevealed] = useState(false);
  const { author, content, moderated } = forwarded;
  const images = useMemo(() => content && !moderated ? imageLinks(content) : [], [content, moderated]);
  const files = moderated ? [] : forwarded.attachments ?? [];
  const kept = files.filter(file => !file.deleted);
  return <div className={styles.card}>
    <Origin origin={forwarded.origin} />
    {blocked && !revealed ? <p className={styles.quiet}>{tb("hiddenMessage")} <button type="button" className="link-button" onClick={() => setRevealed(true)}>{tb("show")}</button></p> : <>
      <div className={styles.author}>
        {author && <><Avatar name={author.name} src={author.avatar} still={author.avatarStill} size="xs" /><strong>{author.name}</strong></>}
        <time dateTime={forwarded.sentAt} title={formatDateTime(forwarded.sentAt)}>{messageTime(forwarded.sentAt)}</time>
      </div>
      {moderated ? <ModeratedNotice moderated={moderated} /> : content && <MessageText text={content} mentions={forwarded.mentions} />}
      {images.map(url => <ImageThumb key={url} url={url} name={url.split("/").pop() || t("media")} onView={onView} />)}
      {!!kept.length && <Attachments files={kept} onView={onView} />}
      {files.filter(file => file.deleted).map(file => <p key={file.id} className={styles.deleted}><Trash2 size={16} aria-hidden="true" />{t("mediaDeleted")}</p>)}
    </>}
  </div>;
}
