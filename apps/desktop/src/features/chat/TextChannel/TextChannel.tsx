import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type DragEvent, type FormEvent, type KeyboardEvent, type MouseEvent as ReactMouseEvent } from "react";
import { MAX_FORWARD_COMMENT, type Channel, type ChatMessage, type CloudFile, type GifChoice, type MessagePage, type Reaction, type ReadState, type Server, type User } from "@noxxie/shared";
import { ArrowDown, EyeOff, FileText, Flag, Forward, History, ImagePlay, LogOut, MessageSquareText, Pencil, Pin, PinOff, Plus, Reply, SendHorizontal, Smile, SmilePlus, Trash2, Upload, X } from "lucide-react";
import { TYPING_INTERVAL, typingLabel, useTyping } from "@/hooks/useTyping";
import { formatDateTime, useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { dayLabel, messageTime } from "@/lib/display";
import { fileProblem, MAX_FILES_PER_MESSAGE, uploadFile } from "@/lib/files";
import { awayFromEnd, guideAt, openingBatch, startsAbove, withArrivals, type Side, type UnreadBatch } from "@/lib/chatScroll";
import { motionReduced } from "@/lib/motion";
import { useHoldAwake } from "@/lib/traySleep";
import type { Realtime } from "@/lib/realtime";
import { encodeMentions, everyoneMatches, mentionMatches, mentionQuery, mentionsEveryone, mentionText } from "@/lib/mentions";
import { showsProBadge } from "@/lib/plans";
import { nameColor, type MemberBadge } from "@/lib/roles";
import { EmojiPicker } from "@/features/chat/EmojiPicker";
import { GifImage, GifPicker } from "@/features/chat/GifPicker";
import { useIsBlocked } from "@/lib/blocks";
import { blocks } from "@/locales/blocks";
import { SEPARATOR, useContextMenu } from "@/shared/ContextMenu";
import { ReportDialog } from "@/features/reports";
import { ForwardedCard, useForward } from "@/features/chat/ForwardMessage";
import { forward } from "@/locales/forward";
import { reports } from "@/locales/reports";
import { applyReaction, DeleteMessageDialog, MentionSuggestions, MessageToolbar, previewOf, Reactions, ReplyQuote } from "@/features/chat/MessageActions";
import { Attachments, fileSize, ImageThumb, firstLink, imageLinks, inviteLinks, InviteCard, MediaViewer, MessageText, ModeratedNotice, type Media } from "@/features/chat/MessageContent";
import { LinkPreviewCard, LinkPreviewDraft, useLinkDraft } from "@/features/chat/LinkPreviewCard";
import { ProfileButton } from "@/features/profile/ProfileCard";
import { RefusedNotice, TimeoutBanner, TimeoutPill, useTimedOutHere, type Refusal } from "@/features/moderation";
import { filterRefusal, refusalText, refusedByTimeout } from "@/lib/timeouts";
import { serverModeration } from "@/locales/serverModeration";
import { TopRoleBadge, useCan, useServerRoles } from "@/features/servers/ServerRoles";
import { Avatar, ProTag } from "@/shared/ui";
import { chat } from "@/locales/chat";
import { common } from "@/locales/common";
import styles from "./TextChannel.module.css";

const GROUP_WINDOW = 7 * 60_000;

/**
 * At most this many messages stay loaded. Past it, the end away from the user
 * is let go (the DOM and the decoded images with it) and loaded again on the
 * way back.
 */
export const MAX_LOADED = 300;
/** At the bottom of the chat, where most time is spent, fewer are kept: the newest ones. */
export const KEEP_AT_BOTTOM = 200;

export function mergeMessages(current: ChatMessage[], incoming: ChatMessage[]) {
  const unique = new Map(current.map(item => [item.id, item]));
  incoming.forEach(item => {
    // The answer to sending may come after the live event that finished the link's preview.
    const known = unique.get(item.id);
    const finished = item.linkPreview?.kind === "loading" && known?.linkPreview?.url === item.linkPreview.url;
    unique.set(item.id, finished ? { ...item, linkPreview: known.linkPreview } : item);
  });
  return [...unique.values()].sort((a, b) => BigInt(a.id) < BigInt(b.id) ? -1 : BigInt(a.id) > BigInt(b.id) ? 1 : 0);
}

/**
 * After a reconnect, the newest page as it is now: edits and reactions missed
 * while offline apply, and deleted messages leave. Older pages stay as loaded.
 */
export function refreshMessages(current: ChatMessage[], page: MessagePage, newest: string) {
  const from = page.hasMore && page.messages[0] ? BigInt(page.messages[0].id) : -1n;
  const to = BigInt(newest);
  const fresh = new Set(page.messages.map(item => item.id));
  return mergeMessages(current.filter(item => {
    const id = BigInt(item.id);
    return id < from || id > to || fresh.has(item.id);
  }), page.messages);
}

/** Inserts text at the field's caret (or over its selection). */
function insertAt(field: HTMLTextAreaElement | null, value: string, text: string) {
  const start = field?.selectionStart ?? value.length;
  const end = field?.selectionEnd ?? value.length;
  return { value: value.slice(0, start) + text + value.slice(end), caret: start + text.length };
}

interface Pending { clientId: string; content: string; gif?: GifChoice; files?: CloudFile[]; reply?: ChatMessage; /** The author took the link's preview out. */ linkPreview?: false; error: string; sending: boolean }

/** A file chosen in the composer: uploads to the user's space right away. */
interface Draft { key: string; name: string; size: number; preview?: string; progress: number; uploaded?: CloudFile; error?: string }

/**
 * Files on the clipboard. A screenshot may come only as a clipboard item, and
 * is always called `image.png`: it gets a name with the date and time.
 */
export function clipboardFiles(data: DataTransfer | null, now = new Date()): File[] {
  if (!data) return [];
  let files = Array.from(data.files || []);
  if (!files.length) {
    files = Array.from(data.items || []).filter(item => item.kind === "file")
      .map(item => item.getAsFile()).filter((file): file is File => !!file);
  }
  const stamp = [now.getFullYear(), now.getMonth() + 1, now.getDate()].map(n => String(n).padStart(2, "0")).join("-")
    + " " + [now.getHours(), now.getMinutes(), now.getSeconds()].map(n => String(n).padStart(2, "0")).join(".");
  return files.map((file, index) => {
    if (file.name && !/^image\.(png|jpe?g|gif|webp|bmp)$/i.test(file.name)) return file;
    const extension = file.type.split("/")[1]?.replace("jpeg", "jpg") || "png";
    const suffix = files.length > 1 ? ` (${index + 1})` : "";
    return new File([file], `${chat.t("screenshotName", { stamp })}${suffix}.${extension}`, { type: file.type, lastModified: file.lastModified });
  });
}

/** Whether a drag carries files (not text or a link). */
function hasFiles(event: DragEvent) {
  return Array.from(event.dataTransfer?.types || []).includes("Files");
}

function focused() {
  return typeof document.hasFocus === "function" ? document.hasFocus() : true;
}

/** Where the "Novas mensagens" divider goes: the first message after the marker that someone else wrote. */
export function newDividerId(messages: ChatMessage[], lastReadId: string | null, selfId?: string) {
  if (!lastReadId) return undefined;
  const marker = BigInt(lastReadId);
  return messages.find(item => BigInt(item.id) > marker && item.author.id !== selfId)?.id;
}

/** Marks a message pinned to its channel. */
function PinnedTag({ at }: { at: string }) {
  const t = useT(chat);
  return <span className={styles.pinnedTag} title={t("pinnedAt", { date: formatDateTime(at) })}><Pin size={12} aria-hidden="true" />{t("pinned")}</span>;
}

/** "3 novas mensagens", up to the API's cap of 100. */
function unreadCountLabel(count: number) {
  return count >= 100 ? chat.t("unreadMax") : chat.t("unread", { count });
}

/**
 * `focusId`: open the history at this message and highlight it.
 * `readState`: the read marker of the channel (`undefined` while it loads, `null`
 * when there is none). With unread messages the chat opens at a "Novas
 * mensagens" divider instead of the bottom.
 * `onRead`: called with the last message the user has seen (window focused, the
 * message inside the visible part of the list) and how many newer ones remain.
 * `peer`: the other person, when the channel is a direct conversation.
 * Role badges and permissions come from the open server (`ServerRolesProvider`).
 * `members`: people of the server, offered when typing `@` (in a direct
 * conversation, the other person).
 * `room`: the chat of a voice room, in the narrow panel next to the call.
 * `covered`: something covers the chat (the direct messages window), so nothing counts as read.
 */
/** What a message row asks of its chat; stable, so typing in the composer does not redraw the list. */
interface RowActions {
  menu: (event: ReactMouseEvent, item: ChatMessage, own: boolean) => void;
  edit: (item: ChatMessage) => void;
  changeEdit: (text: string) => void;
  cancelEdit: () => void;
  saveEdit: (item: ChatMessage) => void;
  react: (item: ChatMessage, emoji: string, add: boolean) => void;
  openReactions: (id: string) => void;
  report: (item: ChatMessage) => void;
  forward: (item: ChatMessage) => void;
  closeReactions: () => void;
  remove: (item: ChatMessage, immediately: boolean) => void;
  jumpTo: (id: string) => void;
  view: (media: Media) => void;
}

type Editing = { id: string; text: string; saving: boolean; error: string };

/**
 * One message, with its day and "new messages" dividers. Memoized: it redraws only when
 * its own message or state changes, and parses its text and links only then.
 */
const MessageRow = memo(function MessageRow({ item, newDay, grouped, isDivider, focused, editing, replied, reacting, replyKnown, self, badge, names,
  canDeleteAny, servers, onJoined, onInviteOpen, actions }: {
  item: ChatMessage; newDay: boolean; grouped: boolean; isDivider: boolean; focused: boolean;
  /** Only for the message being edited. */
  editing: Editing | null;
  replied: boolean;
  /** Whether its reaction picker is open, and upwards. */
  reacting: { up: boolean } | null;
  /** The answered message is loaded, to jump to it. */
  replyKnown: boolean;
  self?: User; badge: MemberBadge | undefined; names: Record<string, string>; canDeleteAny: boolean;
  servers: Server[]; onJoined?: (server: Server) => void; onInviteOpen?: (code: string) => void;
  actions: RowActions;
}) {
  const t = useT(chat);
  const tb = useT(blocks);
  const blocked = useIsBlocked(item.author.id);
  const [revealed, setRevealed] = useState(false);
  // A forwarded message has its own card: here goes only the comment.
  const forwarded = item.forwarded;
  const text = forwarded ? forwarded.comment : item.content;
  const images = useMemo(() => text && !item.moderated ? imageLinks(text) : [], [text, item.moderated]);
  const invites = useMemo(() => text && !item.moderated && onJoined ? inviteLinks(text) : [], [text, item.moderated, onJoined]);
  // A link straight to an image is already shown whole, right below the text.
  const preview = useMemo(() => {
    if (item.moderated || !item.linkPreview) return undefined;
    const shown = forwarded ? [...images, ...imageLinks(forwarded.content)] : images;
    const link = shown.length ? firstLink(item.content) : null;
    return link && shown.includes(link) ? undefined : item.linkPreview;
  }, [item.content, item.moderated, item.linkPreview, images, forwarded]);
  const dividers = <>
    {newDay && <div className={styles.dayDivider} role="separator"><span>{dayLabel(item.createdAt)}</span></div>}
    {isDivider && <div className={styles.newDivider} role="separator" aria-label={t("newMessages")} data-new-divider=""><span>{t("newMessages")}</span></div>}
  </>;
  // Someone the user blocked: one quiet line until they ask to see it.
  if (blocked && !revealed && !item.kind) {
    return <>
      {dividers}
      <p data-message-id={item.id} className={`${styles.systemMessage} ${focused ? styles.isFocused : ""}`}>
        <EyeOff size={16} aria-hidden="true" />
        <span>{tb("hiddenMessage")} <button type="button" className="link-button" onClick={() => setRevealed(true)}>{tb("show")}</button></span>
      </p>
    </>;
  }
  // A system notice is one quiet line, with no actions.
  if (item.kind === "member_left") {
    return <>
      {dividers}
      <p data-message-id={item.id} className={`${styles.systemMessage} ${focused ? styles.isFocused : ""}`}>
        <LogOut size={16} aria-hidden="true" />
        <span>{t.rich("memberLeft", { name: <strong><ProfileButton user={item.author} /></strong> })}</span>
        <time dateTime={item.createdAt} title={formatDateTime(item.createdAt)}>{messageTime(item.createdAt)}</time>
      </p>
    </>;
  }
  // Removed by an administrator: only the notice, with nothing to do about it.
  const moderated = item.moderated;
  const mentionsMe = !!self && !moderated && (!!item.mentions?.some(person => person.id === self.id)
    || (item.author.id !== self.id && (mentionsEveryone(text) || item.replyTo?.author?.id === self.id)));
  const own = !!self && item.author.id === self.id && !item.discordId;
  const isEditing = !!editing && !moderated;
  return <>
    {dividers}
    <article data-message-id={item.id} className={`${styles.chatMessage} ${grouped ? styles.grouped : ""} ${focused ? styles.isFocused : ""} ${mentionsMe ? styles.mentionsMe : ""} ${isEditing ? styles.isEditing : ""} ${item.replyTo ? styles.hasReply : ""} ${replied ? styles.isReplied : ""}`}
      onContextMenu={isEditing || moderated ? undefined : event => actions.menu(event, item, own)}>
      {item.replyTo && <ReplyQuote reply={item.replyTo} onJump={replyKnown ? () => actions.jumpTo(item.replyTo!.id) : undefined} />}
      {grouped ? <span className={styles.messageGutter} /> : <ProfileButton user={item.author} className="avatar-trigger" title={t("profileOf", { name: item.author.name })}><Avatar name={item.author.name} src={item.author.avatar} still={item.author.avatarStill} /></ProfileButton>}
      <div className={styles.messageBody}>
        {!grouped && <div className={styles.messageMeta}><strong style={{ color: nameColor(badge) }}><ProfileButton user={item.author} /></strong>{showsProBadge(own && self ? self : item.author, "messages") && <ProTag />}<TopRoleBadge badge={badge} />{!item.discordId && <TimeoutPill userId={item.author.id} />}{item.discordId && <span className={styles.sourceTag} title={t("importedFromDiscord")}>Discord</span>}<time dateTime={item.createdAt} title={formatDateTime(item.createdAt)}>{messageTime(item.createdAt)}</time>{item.pinnedAt && <PinnedTag at={item.pinnedAt} />}</div>}
        {grouped && item.pinnedAt && <div className={styles.messageMeta}><PinnedTag at={item.pinnedAt} /></div>}
        {moderated ? <ModeratedNotice moderated={moderated} />
         : editing ? <form className={styles.messageEdit} onSubmit={event => { event.preventDefault(); actions.saveEdit(item); }}>
          <label className="sr-only" htmlFor={`edit-${item.id}`}>{t("editMessage")}</label>
          <textarea id={`edit-${item.id}`} autoFocus maxLength={forwarded ? MAX_FORWARD_COMMENT : 4000} rows={Math.min(8, editing.text.split("\n").length)} value={editing.text} disabled={editing.saving}
            onFocus={event => { const end = event.currentTarget.value.length; event.currentTarget.setSelectionRange(end, end); }}
            onChange={event => actions.changeEdit(event.target.value)}
            onKeyDown={event => {
              if (event.nativeEvent.isComposing) return;
              if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); actions.cancelEdit(); }
              if (event.key === "Enter" && !event.shiftKey) { event.preventDefault(); event.currentTarget.form?.requestSubmit(); }
            }} />
          {editing.error && <p className={styles.messageError} role="alert">{editing.error}</p>}
          <p className={styles.messageEditHint}>{t.rich("editHint", {
            cancel: <button type="button" className="link-button" onClick={actions.cancelEdit}>{t("editCancel")}</button>,
            save: <button type="submit" className="link-button" disabled={editing.saving}>{editing.saving ? t("editSaving") : t("editSave")}</button>,
          })}</p>
        </form>
         : text || (forwarded && item.editedAt) ? <MessageText text={text} mentions={item.mentions} selfId={self?.id} onInviteOpen={onInviteOpen}
          suffix={item.editedAt && <> <span className={styles.editedTag} title={t("editedAt", { date: formatDateTime(item.editedAt) })}>{t("edited")}</span></>} />
        : !forwarded && !item.attachments?.length && <p className="muted"><em>{t("noText")}</em></p>}
         {images.map(url => <ImageThumb key={url} url={url} name={url.split("/").pop() || t("imageFallback")} onView={actions.view} />)}
         {onJoined && invites.map(code =>
           <InviteCard key={code} code={code} servers={servers} onJoined={onJoined} />)}
         {forwarded && !moderated && <ForwardedCard forwarded={forwarded} onView={actions.view} />}
         {preview && <LinkPreviewCard preview={preview} createdAt={item.editedAt || item.createdAt} />}
        {!moderated && !forwarded && !!item.attachments?.length && <Attachments files={item.attachments} onView={actions.view} />}
        {!moderated && !!item.reactions?.length && <Reactions reactions={item.reactions} names={names} selfId={self?.id}
          onToggle={(emoji, add) => actions.react(item, emoji, add)} onAdd={() => actions.openReactions(item.id)} />}
      </div>
      {self && !isEditing && !moderated && <MessageToolbar own={own} canDelete={own || canDeleteAny}
        onReact={emoji => actions.react(item, emoji, !item.reactions?.some(r => r.emoji === emoji && r.users.includes(self.id)))}
        onPicker={() => actions.openReactions(item.id)} onEdit={() => actions.edit(item)}
        onDelete={immediately => actions.remove(item, immediately)} onReport={() => actions.report(item)}
        onForward={() => actions.forward(item)} author={item.author.name} />}
      {reacting && !moderated && <EmojiPicker className={`reaction-picker ${reacting.up ? "up" : ""}`} label={t("reactToMessage")} onClose={actions.closeReactions}
        onPick={emoji => { actions.closeReactions(); if (!item.reactions?.some(r => r.emoji === emoji && r.users.includes(self?.id || ""))) actions.react(item, emoji, true); }} />}
    </article>
  </>;
});

/** Stable defaults, so the memoized rows do not see a new list on every render. */
const NO_USERS: User[] = [];
const NO_SERVERS: Server[] = [];

/** Memoized: a call or sidebar change in the workspace does not redraw the chat. */
export const TextChannel = memo(function TextChannel({ channel, realtime, revision, self, focusId, readState, onRead, peer, members = NO_USERS, room = false, covered = false, autoFocus = false, servers = NO_SERVERS, onJoined, onInviteOpen }: {
  channel: Channel; realtime: Realtime; revision: number; self?: User; focusId?: string;
  readState?: ReadState | null;
  onRead?: (messageId: string, remaining: number) => void; peer?: User;
  /** People of the server, who can be mentioned with `@`. */
  members?: User[]; room?: boolean; covered?: boolean;
  /** Focus the composer when the conversation opens. */
  autoFocus?: boolean;
  servers?: Server[]; onJoined?: (server: Server) => void; onInviteOpen?: (code: string) => void;
}) {
  const t = useT(chat);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [pending, setPending] = useState<Pending[]>([]);
  const [content, setContent] = useState("");
  const linkDraft = useLinkDraft(content);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [older, setOlder] = useState(false);
  const [hasMore, setHasMore] = useState(false);
  const [retry, setRetry] = useState(0);
  const hasOlder = useRef(hasMore);
  hasOlder.current = hasMore;
  const cursor = useRef<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const pinBottom = useRef(true);
  /** The row to keep in place on the next render, and its distance from the top of the list. */
  const anchor = useRef<{ id: string; offset: number } | null>(null);
  const olderRequest = useRef<AbortController | null>(null);
  const inFlight = useRef(new Set<string>());
  // Scroll to the focused message once it is rendered.
  const scrollToFocus = useRef(!!focusId);
  const typing = useTyping(realtime, channel.id, self?.id);
  const lastTyping = useRef(0);
  const newest = useRef<string | undefined>(undefined);
  const reader = useRef(onRead);
  reader.current = onRead;
  const hidden = useRef(covered);
  hidden.current = covered;
  const loaded = useRef<ChatMessage[]>(messages);
  loaded.current = messages;
  const selfId = useRef(self?.id);
  selfId.current = self?.id;

  // The marker as it was when the channel opened: the divider stays put while
  // it is open, even after the marker moves forward.
  const start = useRef<ReadState | null | undefined>(undefined);
  if (start.current === undefined && readState !== undefined) start.current = readState;
  /** The chat opens once it knows where the user left off. */
  const markerKnown = !onRead || start.current !== undefined;
  /** The unread messages the chat guides to; `undefined` until something changes the ones it opened with. */
  const [batch, setBatch] = useState<UnreadBatch | null>();
  const unread = batch === undefined ? openingBatch(start.current) : batch;
  const unreadRef = useRef(unread);
  unreadRef.current = unread;
  const changeUnread = (next: UnreadBatch | null) => {
    if (next === unreadRef.current) return;
    unreadRef.current = next;
    setBatch(next);
  };
  /** The newest message already counted as an arrival: a reconnect replays some of them. */
  const counted = useRef(0n);
  const scrollToDivider = useRef(false);
  /** Newer messages are still to load below the ones shown (the chat opened at the divider). */
  const [gap, setGapState] = useState(false);
  const gapRef = useRef(false);
  const setGap = (value: boolean) => { gapRef.current = value; setGapState(value); };
  const newerRequest = useRef<AbortController | null>(null);
  /** Leave the scroll position alone on the next render (newer messages appended below). */
  const hold = useRef(false);
  const [dividerSide, setDividerSide] = useState<Side>("visible");
  /** More than a screen away from the newest message: "Ir para o final" shows. */
  const [away, setAway] = useState(false);
  /** On the way to the end ("Ir para o final"), from this position. */
  const goingDown = useRef<number | null>(null);
  /** While the list is being replaced by another part of the history: what arrives meanwhile. */
  const arriving = useRef<ChatMessage[] | null>(null);
  const lastReported = useRef<string | null>(null);

  /** The last message the user can see, or has scrolled past. */
  const seenUpTo = () => {
    const last = loaded.current.at(-1);
    if (!last) return undefined;
    if (pinBottom.current && !gapRef.current) return last.id;
    const element = list.current;
    const box = element?.getBoundingClientRect();
    if (!element || !box?.height) return undefined;
    // Rows are in order: a binary search measures a handful of them, not the whole history.
    const rows = element.querySelectorAll<HTMLElement>("[data-message-id]");
    let low = 0, high = rows.length - 1, seen: string | undefined;
    while (low <= high) {
      const middle = (low + high) >> 1;
      if (rows[middle].getBoundingClientRect().bottom > box.bottom + 1) high = middle - 1;
      else { seen = rows[middle].dataset.messageId; low = middle + 1; }
    }
    return seen;
  };

  /** Keeps the first row in view where it is on the next render, while rows come and go around it. */
  const holdView = () => {
    const element = list.current;
    const box = element?.getBoundingClientRect();
    if (!element || !box) return;
    const rows = element.querySelectorAll<HTMLElement>("[data-message-id]");
    let low = 0, high = rows.length - 1, first: HTMLElement | undefined;
    while (low <= high) {
      const middle = (low + high) >> 1;
      if (rows[middle].getBoundingClientRect().bottom > box.top) { first = rows[middle]; high = middle - 1; }
      else low = middle + 1;
    }
    if (first) anchor.current = { id: first.dataset.messageId!, offset: first.getBoundingClientRect().top - box.top };
  };

  /** At the bottom with more history loaded than it shows: the oldest messages go, back behind "load older". */
  const trimTop = () => {
    if (!pinBottom.current || gapRef.current || loaded.current.length <= KEEP_AT_BOTTOM) return;
    setMessages(current => current.length > KEEP_AT_BOTTOM ? current.slice(-KEEP_AT_BOTTOM) : current);
    setHasMore(true);
  };

  /** Reports what the user has seen as read, when they can actually see the chat. */
  const reportRead = useRef(() => {
    if (document.visibilityState === "hidden" || !focused() || hidden.current) return;
    const id = seenUpTo();
    if (!id) return;
    if (pinBottom.current && !gapRef.current && unreadRef.current && !unreadRef.current.seen) changeUnread({ ...unreadRef.current, seen: true });
    if (lastReported.current && BigInt(id) <= BigInt(lastReported.current)) return;
    lastReported.current = id;
    const after = BigInt(id);
    const remaining = loaded.current.filter(item => BigInt(item.id) > after && item.author.id !== selfId.current).length;
    reader.current?.(id, gapRef.current ? Math.max(remaining, 1) : remaining);
  }).current;

  useEffect(() => {
    const visible = () => reportRead();
    window.addEventListener("focus", visible);
    document.addEventListener("visibilitychange", visible);
    return () => {
      window.removeEventListener("focus", visible);
      document.removeEventListener("visibilitychange", visible);
    };
  }, [reportRead]);
  // Uncovered: what is on screen now counts as read.
  useEffect(() => { if (!covered) reportRead(); }, [covered, reportRead]);

  /** Messages that came in with the chat open: the ones the user is not following count as unread. */
  const arrived = (incoming: ChatMessage[]) => {
    const fresh = incoming.filter(item => BigInt(item.id) > counted.current);
    if (!fresh.length) return;
    counted.current = fresh.map(item => BigInt(item.id)).reduce((a, b) => a > b ? a : b);
    const others = fresh.filter(item => item.author.id !== selfId.current).map(item => item.id);
    changeUnread(withArrivals(unreadRef.current, others, pinBottom.current && !gapRef.current));
  };

  const accept = (incoming: ChatMessage[]) => {
    arriving.current?.push(...incoming);
    setMessages(current => mergeMessages(current, incoming));
    const ids = new Set(incoming.map(item => item.clientId));
    setPending(current => current.filter(item => !ids.has(item.clientId)));
  };

  const [viewing, setViewing] = useState<Media | null>(null);
  const [gifOpen, setGifOpen] = useState(false);
  const closeGifs = useCallback(() => setGifOpen(false), []);
  const [emojiOpen, setEmojiOpen] = useState(false);
  const closeEmoji = useCallback(() => setEmojiOpen(false), []);
  /** The message whose emoji picker is open, to react with. */
  const [reacting, setReacting] = useState<{ id: string; up: boolean } | null>(null);
  const closeReacting = useCallback(() => setReacting(null), []);
  /** Opens the reaction picker, upwards for messages low in the list so it stays visible. */
  function openReactions(id: string) {
    const box = list.current?.getBoundingClientRect();
    const row = list.current?.querySelector(`[data-message-id="${id}"]`)?.getBoundingClientRect();
    setReacting({ id, up: !!box && !!row && row.top - box.top > box.height / 2 });
  }
  const [editing, setEditing] = useState<{ id: string; text: string; saving: boolean; error: string } | null>(null);
  const [deleting, setDeleting] = useState<{ message: ChatMessage; busy: boolean; error: string } | null>(null);
  /** The message the next one answers ("Responder"). */
  const [replying, setReplying] = useState<ChatMessage | null>(null);
  const tf = useT(forward);
  const forwarding = useForward(channel);
  const [reporting, setReporting] = useState<ChatMessage | null>(null);
  const tr = useT(reports);
  const messageMenu = useContextMenu();
  /** The answered message flashes after jumping to it. */
  const [flash, setFlash] = useState<string | null>(null);
  useEffect(() => {
    if (!flash) return;
    const timer = setTimeout(() => setFlash(null), 1600);
    return () => clearTimeout(timer);
  }, [flash]);
  function jumpTo(id: string) {
    const row = list.current?.querySelector<HTMLElement>(`[data-message-id="${id}"]`);
    if (!row) return;
    pinBottom.current = false;
    row.scrollIntoView?.({ block: "center", behavior: "smooth" });
    setFlash(id);
  }
  function startReply(item: ChatMessage) {
    setEditing(null);
    setReplying(item);
    textarea.current?.focus();
  }
  /** A reaction that could not be saved. */
  const [notice, setNotice] = useState("");
  /** The `@` being typed in the composer, and the highlighted suggestion. */
  const [mention, setMention] = useState<{ start: number; query: string } | null>(null);
  const [mentionIndex, setMentionIndex] = useState(0);

  /** Where the composer's caret goes once the inserted text is rendered. */
  const caretAfter = useRef<number | null>(null);
  useLayoutEffect(() => {
    if (caretAfter.current === null) return;
    const position = caretAfter.current;
    caretAfter.current = null;
    textarea.current?.focus();
    textarea.current?.setSelectionRange(position, position);
  }, [content]);

  function setReactions(messageId: string, reactions: Reaction[]) {
    setMessages(current => current.map(item => item.id === messageId ? { ...item, reactions } : item));
  }

  // Everyone the chat may name: mentions, reactions and the composer's `@`.
  const people = useMemo(() => {
    const people = new Map<string, User>();
    [...members, ...(peer ? [peer] : []), ...(self ? [self] : [])].forEach(person => people.set(person.id, person));
    messages.forEach(item => {
      if (!people.has(item.author.id)) people.set(item.author.id, item.author);
      item.mentions?.forEach(person => { if (!people.has(person.id)) people.set(person.id, person); });
    });
    return people;
  }, [members, peer, self, messages]);
  const names = useMemo(() => Object.fromEntries([...people.values()].map(person => [person.id, person.name])), [people]);
  // Members (or the other person) can be mentioned; one's own name stays out of the list.
  const mentionable = (members.length ? members : peer ? [peer] : []).filter(person => person.id !== self?.id);
  // Like Discord, only the owner and moderators reach everyone, and only in servers.
  // Roles and permissions of the open server (none in a direct conversation).
  const { badges, serverName } = useServerRoles();
  const mayMentionEveryone = useCan("mentionEveryone");
  const mayDeleteAny = useCan("manageMessages");
  const canMentionEveryone = mayMentionEveryone && !!channel.serverId && !peer;
  const canDeleteAny = mayDeleteAny && !!channel.serverId && !peer;
  const mayPin = useCan("pinMessages");
  // In a direct conversation both people can pin.
  const canPin = !!self && (!channel.serverId || !!peer || mayPin || mayDeleteAny);
  const suggestions = mention ? mentionMatches(mentionable, mention.query) : [];
  const offerEveryone = !!mention && canMentionEveryone && everyoneMatches(mention.query);
  /** The names offered, `everyone` first when it fits. */
  const options = [...(offerEveryone ? ["everyone"] : []), ...suggestions.map(person => person.name)];
  const activeSuggestion = Math.min(mentionIndex, Math.max(0, options.length - 1));
  // Nobody fits: say so while a single word is being typed, instead of hiding the list.
  const mentionEmpty = !mention || options.length || /\s/.test(mention.query) ? ""
    : !mentionable.length ? t("mentionNobody")
    : t("mentionNotFound", { query: mention.query });

  async function toggleReaction(item: ChatMessage, emoji: string, add: boolean) {
    if (!self) return;
    setNotice("");
    setMessages(current => current.map(m => m.id === item.id ? { ...m, reactions: applyReaction(m.reactions, emoji, self.id, add) } : m));
    try { setReactions(item.id, await api.react(channel.id, item.id, emoji, add)); }
    catch (cause) {
      setMessages(current => current.map(m => m.id === item.id ? { ...m, reactions: applyReaction(m.reactions, emoji, self.id, !add) } : m));
      refusedByTimeout(cause);
      setNotice(message(cause));
    }
  }

  function startEditing(item: ChatMessage) {
    if (timedOut) return;
    setEditing({ id: item.id, text: mentionText(item.forwarded?.comment ?? item.content, item.mentions), saving: false, error: "" });
  }

  async function saveEdit(item: ChatMessage) {
    if (!editing || editing.saving) return;
    const content = encodeMentions(editing.text.trim(), [...people.values()], canMentionEveryone);
    if (content === (item.forwarded?.comment ?? item.content)) { setEditing(null); return; }
    setEditing({ ...editing, saving: true, error: "" });
    try {
      const saved = await api.editMessage(channel.id, item.id, content);
      setMessages(current => current.map(m => m.id === saved.id ? saved : m));
      setEditing(null);
      textarea.current?.focus();
    } catch (cause) {
      const found = filterRefusal(cause);
      refusedByTimeout(cause);
      setEditing(current => current && { ...current, saving: false, error: found
        ? `${serverModeration.t("refusedEdit")} ${refusalText(found, serverName)} ${serverModeration.t("refusedEditHint")}` : message(cause) });
    }
  }

  async function deleteMessage(item: ChatMessage) {
    setDeleting({ message: item, busy: true, error: "" });
    try {
      await api.deleteMessage(channel.id, item.id);
      setMessages(current => current.filter(m => m.id !== item.id));
      setDeleting(null);
    } catch (cause) {
      setDeleting({ message: item, busy: false, error: message(cause) });
    }
  }

  async function togglePin(item: ChatMessage) {
    setNotice("");
    try {
      const saved = await api.pin(channel.id, item.id, !item.pinnedAt);
      setMessages(current => current.map(m => m.id === saved.id ? saved : m));
    } catch (cause) {
      setNotice(message(cause));
    }
  }

  /** Puts `@Name ` where the `@` being typed was. */
  function pickMention(name: string) {
    if (!mention) return;
    const field = textarea.current;
    const caret = field?.selectionStart ?? content.length;
    const text = `@${name} `;
    setContent(content.slice(0, mention.start) + text + content.slice(caret));
    setMention(null);
    caretAfter.current = mention.start + text.length;
  }

  function insertEmoji(emoji: string) {
    const field = textarea.current;
    const { value, caret } = insertAt(field, content, emoji);
    caretAfter.current = caret;
    setContent(value);
  }

  /** Follows the caret to offer people while an `@` is being typed. */
  function trackMention(field: HTMLTextAreaElement) {
    const found = field.selectionStart === field.selectionEnd ? mentionQuery(field.value, field.selectionStart) : null;
    if (found?.query !== mention?.query) setMentionIndex(0);
    setMention(current => current?.start === found?.start && current?.query === found?.query ? current : found);
  }
  const textarea = useRef<HTMLTextAreaElement>(null);
  useEffect(() => { if (autoFocus) textarea.current?.focus(); }, []);
  const picker = useRef<HTMLInputElement>(null);
  const [drafts, setDrafts] = useState<Draft[]>([]);
  const [fileError, setFileError] = useState("");
  const [dragging, setDragging] = useState(false);
  const uploads = useRef(new Map<string, AbortController>());
  const previews = useRef(new Set<string>());
  // The server's moderation: under a timeout the composer gives way to a notice, and a
  // text the filter refused goes back to the composer (unless something else is there).
  const timedOut = !!useTimedOutHere();
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  const composing = useRef(false);
  composing.current = !!content.trim() || drafts.length > 0;
  /** Whether a message that could not be sent was dealt with here. */
  function backToComposer(item: Pending, cause: unknown) {
    const found = filterRefusal(cause);
    if (!(found || refusedByTimeout(cause)) || composing.current || item.gif) return false;
    composing.current = true;
    setPending(current => current.filter(p => p.clientId !== item.clientId));
    setContent(mentionText(item.content, [...people.values()]));
    setDrafts((item.files ?? []).map(file => ({ key: file.id, name: file.name, size: file.size, progress: 1, uploaded: file })));
    setReplying(current => current ?? item.reply ?? null);
    setRefusal(found);
    return true;
  }
  // In the tray the page may drop this channel to save memory: not while it holds unsent work.
  useHoldAwake(!!content.trim() || drafts.length > 0 || pending.length > 0 || !!editing || !!replying);
  // Leaving the channel cancels uploads still running and frees the previews.
  useEffect(() => () => {
    uploads.current.forEach(controller => controller.abort());
    previews.current.forEach(url => URL.revokeObjectURL(url));
  }, []);

  // Ctrl+V with the focus anywhere but a field (after clicking a message,
  // say) still attaches what is on the clipboard, like a screenshot.
  const attachFromClipboard = useRef<((files: File[]) => void) | null>(null);
  useEffect(() => {
    const paste = (event: globalThis.ClipboardEvent) => {
      const target = event.target instanceof HTMLElement ? event.target : null;
      const editable = target?.closest("input, textarea, select, [contenteditable='true']");
      if (event.defaultPrevented || editable || document.querySelector("dialog[open]") || !attachFromClipboard.current) return;
      const files = clipboardFiles(event.clipboardData);
      if (!files.length) return;
      event.preventDefault();
      attachFromClipboard.current(files);
    };
    document.addEventListener("paste", paste);
    return () => document.removeEventListener("paste", paste);
  }, []);

  function addFiles(files: File[]) {
    if (!files.length) return;
    const problems: string[] = [];
    const room = MAX_FILES_PER_MESSAGE - drafts.length;
    if (files.length > room) problems.push(t("tooManyFiles", { max: MAX_FILES_PER_MESSAGE }));
    const accepted = files.slice(0, Math.max(0, room)).filter(file => {
      const problem = fileProblem(file);
      if (problem) problems.push(problem);
      return !problem;
    });
    setFileError(problems.join(" "));
    const added = accepted.map(file => {
      const preview = /^image\/(png|jpeg|gif|webp|avif)$/.test(file.type) ? URL.createObjectURL(file) : undefined;
      if (preview) previews.current.add(preview);
      return { draft: { key: crypto.randomUUID(), name: file.name, size: file.size, preview, progress: 0 } as Draft, file };
    });
    setDrafts(current => [...current, ...added.map(item => item.draft)]);
    for (const { draft, file } of added) {
      const controller = new AbortController();
      uploads.current.set(draft.key, controller);
      const update = (changes: Partial<Draft>) => setDrafts(current => current.map(d => d.key === draft.key ? { ...d, ...changes } : d));
      uploadFile(file, progress => update({ progress }), controller.signal)
        .then(uploaded => update({ uploaded, progress: 1 }))
        .catch(cause => { if (!controller.signal.aborted) update({ error: message(cause) }); })
        .finally(() => uploads.current.delete(draft.key));
    }
    textarea.current?.focus();
  }

  function removeDraft(draft: Draft) {
    uploads.current.get(draft.key)?.abort();
    if (draft.preview) { URL.revokeObjectURL(draft.preview); previews.current.delete(draft.preview); }
    setDrafts(current => current.filter(d => d.key !== draft.key));
    setFileError("");
  }

  const uploading = drafts.some(d => !d.uploaded && !d.error);
  const failed = drafts.some(d => d.error);
  const ready = drafts.length > 0 && !uploading && !failed;
  const canSend = !uploading && !failed && (!!content.trim() || ready);
  // Imported from Discord: messages arrive in batches as the import advances.
  const importedCount = useRef<number | null>(null);
  useEffect(() => realtime.onEvent(event => {
    if (event.type === "discord.import" && event.import.channelId === channel.id && event.import.imported !== importedCount.current) {
      importedCount.current = event.import.imported;
      // Still empty: load the latest page instead of replaying everything.
      if (cursor.current === "0") cursor.current = null;
      setRetry(n => n + 1);
    }
    if (event.type === "message.created" && event.message.channelId === channel.id) {
      arrived([event.message]);
      // With newer messages still to load, a live one would leave a hole: paging brings it.
      if (!gapRef.current) accept([event.message]);
      else arriving.current?.push(event.message);
    }
    if (event.type === "message.updated" && event.message.channelId === channel.id) {
      const updated = event.message;
      // Replies to it show the new text too.
      setMessages(current => current.map(item => item.id === updated.id ? updated
        : item.replyTo?.id === updated.id && !item.replyTo.deleted ? { ...item, replyTo: previewOf(updated) } : item));
      setReplying(current => current?.id !== updated.id ? current : updated.moderated ? null : updated);
      if (updated.moderated) {
        setEditing(current => current?.id === updated.id ? null : current);
        setDeleting(current => current?.message.id === updated.id ? null : current);
      }
    }
    if (event.type === "message.deleted" && event.channelId === channel.id) {
      setMessages(current => current.filter(item => item.id !== event.messageId)
        .map(item => item.replyTo?.id === event.messageId ? { ...item, replyTo: { id: event.messageId, deleted: true } } : item));
      setEditing(current => current?.id === event.messageId ? null : current);
      setReplying(current => current?.id === event.messageId ? null : current);
    }
    if (event.type === "message.reactions" && event.channelId === channel.id) setReactions(event.messageId, event.reactions);
    // Existing messages show the author's current name.
    if (event.type === "user.updated") {
      setMessages(current => current.some(item => item.author.id === event.user.id)
        ? current.map(item => item.author.id === event.user.id ? { ...item, author: event.user } : item) : current);
    }
  }), [realtime, channel.id]);

  useEffect(() => {
    setError("");
    setLoading(true);
    // `revision` 0: waiting for the subscription, which closes the gap with live events.
    if (!markerKnown || !revision) return;
    const controller = new AbortController();
    void (async () => {
      // The REST watermark is deliberately independent of live events. On
      // reconnect, replay from this point so a missed event cannot be skipped.
      const initial = !cursor.current;
      if (initial) {
        // A focused message opens the page that ends with it, plus one page after it.
        // Unread messages do the same, from the last one read. The rest loads on the way down.
        const end = focusId || unreadRef.current?.from;
        // Shown together: the first page alone would look like the end of the chat, with everything read.
        const [page, next] = await Promise.all([
          api.messages(channel.id, end ? { before: (BigInt(end) + 1n).toString() } : {}, controller.signal),
          end ? api.messages(channel.id, { after: end }, controller.signal) : null,
        ]);
        if (controller.signal.aborted) return;
        accept(next ? [...page.messages, ...next.messages] : page.messages);
        setHasMore(page.hasMore);
        cursor.current = next?.messages.at(-1)?.id || page.messages.at(-1)?.id || end || "0";
        if (next) {
          setGap(next.hasMore);
          scrollToDivider.current = !focusId;
        }
      }
      if (!initial) {
        let more = true;
        while (more && !controller.signal.aborted && !gapRef.current) {
          const page = await api.messages(channel.id, { after: cursor.current! }, controller.signal);
          if (controller.signal.aborted) return;
          // The list jumped to another part of the history meanwhile.
          if (gapRef.current) break;
          arrived(page.messages);
          accept(page.messages);
          cursor.current = page.messages.at(-1)?.id || cursor.current;
          more = page.hasMore;
        }
      }
      if (!initial && cursor.current !== "0") {
        // Edits, reactions and deletions only arrive live: catch up on the ones missed.
        const newest = cursor.current!;
        const page = await api.messages(channel.id, { before: (BigInt(newest) + 1n).toString() }, controller.signal);
        if (controller.signal.aborted) return;
        setMessages(current => refreshMessages(current, page, newest));
      }
    })().catch(cause => { if (!controller.signal.aborted) setError(message(cause)); })
      .finally(() => { if (!controller.signal.aborted) setLoading(false); });
    return () => controller.abort();
  }, [channel.id, revision, retry, markerKnown]);

  useEffect(() => () => { olderRequest.current?.abort(); newerRequest.current?.abort(); }, []);

  const toEnd = (element: HTMLElement) => element.scrollHeight - element.scrollTop - element.clientHeight;

  /** Works out where the first unread message is, for the guide to it, and how far the end is. */
  const updateUnreadBar = () => {
    const element = list.current;
    if (!element) return;
    setAway(awayFromEnd(toEnd(element), element.clientHeight, gapRef.current));
    const divider = element.querySelector("[data-new-divider]");
    if (!divider) {
      // Not loaded: in an older page, or in the newer ones still to come.
      const above = !!unreadRef.current && startsAbove(unreadRef.current, loaded.current[0]?.id, hasOlder.current);
      setDividerSide(above ? "above" : gapRef.current ? "below" : "visible");
      return;
    }
    const line = divider.getBoundingClientRect(), box = element.getBoundingClientRect();
    setDividerSide(line.bottom < box.top ? "above" : line.top > box.bottom ? "below" : "visible");
  };

  /** Loads the next page below, when the chat opened at the divider and the user nears the end. */
  const nearEnd = (element: HTMLElement) => toEnd(element) < 300;
  /** After placing the list: a short chat may show its end already, and follows it from there. */
  const placed = (element: HTMLElement) => { pinBottom.current = !gapRef.current && element.clientHeight > 0 && toEnd(element) < 80; };

  useLayoutEffect(() => {
    const element = list.current;
    if (!element) return;
    const focused = scrollToFocus.current ? element.querySelector<HTMLElement>(`[data-message-id="${focusId}"]`) : null;
    const divider = scrollToDivider.current ? element.querySelector<HTMLElement>("[data-new-divider]") : null;
    scrollToDivider.current = false;
    if (focused) {
      scrollToFocus.current = false;
      focused.scrollIntoView?.({ block: "center" });
      placed(element);
    } else if (divider) {
      // Opens where the user left off: the divider near the top of the view.
      element.scrollTop += divider.getBoundingClientRect().top - element.getBoundingClientRect().top - 16;
      placed(element);
    } else if (anchor.current) {
      const row = element.querySelector(`[data-message-id="${anchor.current.id}"]`);
      if (row) element.scrollTop += row.getBoundingClientRect().top - element.getBoundingClientRect().top - anchor.current.offset;
      anchor.current = null;
      hold.current = false;
    } else if (hold.current) {
      hold.current = false;
    } else if (pinBottom.current) {
      element.scrollTop = element.scrollHeight;
    }
    updateUnreadBar();
    if (gapRef.current && nearEnd(element)) void loadNewer();
    trimTop();
  }, [messages, pending, unread?.from]);

  // The link's preview makes the composer taller: the last message stays in view.
  const linkDraftHeight = linkDraft.removed ? "removed" : !!linkDraft.preview;
  useLayoutEffect(() => {
    if (list.current && pinBottom.current) list.current.scrollTop = list.current.scrollHeight;
  }, [linkDraftHeight]);

  // Each new row is laid out once at its real height, which the browser keeps,
  // and only then left out of layout while off screen (see the stylesheet):
  // an estimate would move the rows in view as the real heights came in.
  useEffect(() => {
    let second = 0;
    const first = requestAnimationFrame(() => {
      second = requestAnimationFrame(() => {
        list.current?.querySelectorAll<HTMLElement>("[data-message-id]:not([data-settled])").forEach(row => { row.dataset.settled = ""; });
      });
    });
    return () => { cancelAnimationFrame(first); cancelAnimationFrame(second); };
  }, [messages]);

  useEffect(() => {
    newest.current = messages.at(-1)?.id;
    reportRead();
  }, [messages, reportRead]);

  async function loadOlder() {
    if (older || !messages[0]) return;
    setOlder(true);
    const controller = new AbortController();
    olderRequest.current = controller;
    try {
      const page = await api.messages(channel.id, { before: messages[0].id }, controller.signal);
      if (controller.signal.aborted) return;
      holdView();
      const merged = mergeMessages(loaded.current, page.messages);
      accept(page.messages);
      if (merged.length > MAX_LOADED) {
        // The newest ones go, and come back page by page when the user scrolls down again.
        const last = BigInt(merged[MAX_LOADED - 1].id);
        newerRequest.current?.abort();
        newerRequest.current = null;
        cursor.current = last.toString();
        pinBottom.current = false;
        setGap(true);
        setMessages(current => current.filter(item => BigInt(item.id) <= last));
      }
      setHasMore(page.hasMore);
      setError("");
    } catch (cause) { if (!controller.signal.aborted) setError(message(cause)); }
    finally { if (!controller.signal.aborted) setOlder(false); }
  }

  async function loadNewer() {
    if (newerRequest.current || !gapRef.current || !cursor.current) return;
    const controller = new AbortController();
    newerRequest.current = controller;
    try {
      const page = await api.messages(channel.id, { after: cursor.current }, controller.signal);
      if (controller.signal.aborted) return;
      hold.current = true;
      const merged = mergeMessages(loaded.current, page.messages);
      accept(page.messages);
      if (merged.length > MAX_LOADED) {
        // The oldest ones go, behind "load older" again; the rows in view stay put.
        const first = BigInt(merged[merged.length - MAX_LOADED].id);
        holdView();
        setMessages(current => current.filter(item => BigInt(item.id) >= first));
        setHasMore(true);
      }
      cursor.current = page.messages.at(-1)?.id || cursor.current;
      setGap(page.hasMore);
      setError("");
    } catch (cause) { if (!controller.signal.aborted) setError(message(cause)); }
    finally { if (newerRequest.current === controller) newerRequest.current = null; }
  }

  /**
   * Replaces the list by another part of the history, out of the pages loaded: the first
   * unread message (`from`), or the end of the chat. Returns the newest message loaded.
   */
  async function reopen(from: string | null) {
    olderRequest.current?.abort();
    newerRequest.current?.abort();
    setOlder(false);
    const controller = new AbortController();
    newerRequest.current = controller;
    const meanwhile: ChatMessage[] = [];
    arriving.current = meanwhile;
    try {
      const page = await api.messages(channel.id, from ? { before: (BigInt(from) + 1n).toString() } : {}, controller.signal);
      const next = from ? await api.messages(channel.id, { after: from }, controller.signal) : null;
      if (controller.signal.aborted) return undefined;
      const found = mergeMessages(page.messages, next?.messages ?? []);
      const more = !!next?.hasMore;
      setGap(more);
      cursor.current = found.at(-1)?.id || "0";
      anchor.current = null;
      hold.current = false;
      pinBottom.current = !from;
      scrollToDivider.current = !!from;
      const shown = more ? found : mergeMessages(found, meanwhile);
      setMessages(shown);
      setHasMore(page.hasMore);
      setError("");
      return shown.at(-1)?.id;
    } catch (cause) {
      if (!controller.signal.aborted) setError(message(cause));
      return undefined;
    } finally {
      if (arriving.current === meanwhile) arriving.current = null;
      if (newerRequest.current === controller) newerRequest.current = null;
    }
  }

  /** Sending a message: the divider goes, and the chat goes to the present. */
  function leaveUnread() {
    changeUnread(null);
    if (gapRef.current) void reopen(null);
  }

  function scrollTo(top: number) {
    const element = list.current!;
    if (element.scrollTo && !motionReduced()) element.scrollTo({ top, behavior: "smooth" });
    else element.scrollTop = top;
  }

  function jumpToDivider() {
    const from = unreadRef.current?.from;
    const element = list.current;
    const divider = element?.querySelector<HTMLElement>("[data-new-divider]");
    if (!element || !divider) { if (from) void reopen(from); return; }
    pinBottom.current = false;
    const place = () => element.scrollTop + divider.getBoundingClientRect().top - element.getBoundingClientRect().top - 16;
    // Rows laid out on the way may turn out taller than estimated: settle on the line at
    // the end, unless the user took over.
    const stop = new AbortController();
    const options = { once: true, passive: true, signal: stop.signal };
    for (const kind of ["wheel", "touchstart", "pointerdown", "keydown"]) element.addEventListener(kind, () => stop.abort(), options);
    element.addEventListener("scrollend", () => { stop.abort(); if (divider.isConnected) element.scrollTop = place(); }, options);
    scrollTo(place());
  }

  function readUpTo(id: string | undefined) {
    if (!id) return;
    lastReported.current = id;
    reader.current?.(id, 0);
  }

  /** "Marcar como lida": everything counts as read, and the divider goes. */
  function markAllRead() {
    changeUnread(null);
    if (!gapRef.current) { readUpTo(messages.at(-1)?.id); return; }
    // The newest message is not loaded: ask which one it is, without leaving the place.
    void api.messages(channel.id).then(page => readUpTo(page.messages.at(-1)?.id)).catch(cause => setError(message(cause)));
  }

  /** "Ir para o final": the newest message, with everything read. */
  function goToEnd() {
    changeUnread(null);
    if (gapRef.current) { void reopen(null).then(readUpTo); return; }
    readUpTo(messages.at(-1)?.id);
    const element = list.current;
    if (!element) return;
    goingDown.current = element.scrollTop;
    pinBottom.current = true;
    scrollTo(element.scrollHeight);
  }

  async function send(item: Pending) {
    if (inFlight.current.has(item.clientId)) return;
    inFlight.current.add(item.clientId);
    setPending(current => current.map(p => p.clientId === item.clientId ? { ...p, sending: true, error: "" } : p));
    try {
      const reply = item.reply?.id;
      const sent = item.linkPreview === false
        ? api.sendMessage(channel.id, item.clientId, item.content, item.gif, item.files?.map(file => file.id), reply, false)
        : reply ? api.sendMessage(channel.id, item.clientId, item.content, item.gif, item.files?.map(file => file.id), reply)
        : item.files?.length ? api.sendMessage(channel.id, item.clientId, item.content, undefined, item.files.map(file => file.id))
        : item.gif ? api.sendMessage(channel.id, item.clientId, item.content, item.gif) : api.sendMessage(channel.id, item.clientId, item.content);
      accept([await sent]);
    }
    catch (cause) {
      if (backToComposer(item, cause)) return;
      const found = filterRefusal(cause);
      setPending(current => current.map(p => p.clientId === item.clientId ? { ...p, sending: false, error: found ? `${serverModeration.t("refusedSend")} ${refusalText(found, serverName)}` : message(cause) } : p));
    } finally { inFlight.current.delete(item.clientId); }
  }

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!canSend) return;
    const files = drafts.flatMap(d => d.uploaded ? [d.uploaded] : []);
    const item: Pending = { clientId: crypto.randomUUID(), content: encodeMentions(content.trim(), [...people.values()], canMentionEveryone),
      ...(files.length ? { files } : {}), ...(replying ? { reply: replying } : {}),
      ...(linkDraft.removed ? { linkPreview: false as const } : {}), sending: true, error: "" };
    setPending(current => [...current, item]);
    setContent("");
    setRefusal(null);
    composing.current = false;
    setReplying(null);
    setMention(null);
    drafts.forEach(d => { if (d.preview) { URL.revokeObjectURL(d.preview); previews.current.delete(d.preview); } });
    setDrafts([]);
    setFileError("");
    leaveUnread();
    pinBottom.current = true;
    // The next message starts a new announcement right away.
    lastTyping.current = 0;
    void send(item);
  }

  /** Sends the GIF chosen in the picker on its own; the text being typed stays. */
  function sendGif(gif: GifChoice) {
    setGifOpen(false);
    const item: Pending = { clientId: crypto.randomUUID(), content: "", gif, ...(replying ? { reply: replying } : {}), sending: true, error: "" };
    setPending(current => [...current, item]);
    setReplying(null);
    leaveUnread();
    pinBottom.current = true;
    void send(item);
    textarea.current?.focus();
  }

  function type(field: HTMLTextAreaElement) {
    const value = field.value;
    setContent(value);
    setRefusal(null);
    trackMention(field);
    const now = Date.now();
    if (!value.trim() || now - lastTyping.current < TYPING_INTERVAL) return;
    lastTyping.current = now;
    // Offline: nobody would see it anyway.
    try { realtime.send({ type: "typing.start", channelId: channel.id }); } catch { /* not connected */ }
  }

  const welcome = !messages.length && !loading && !hasMore;
  const dividerId = unread && !startsAbove(unread, messages[0]?.id, hasMore) ? newDividerId(messages, unread.from, self?.id) : undefined;
  const guide = guideAt(unread, dividerSide);
  const imported = channel.source === "discord";
  const importing = imported && !!channel.readOnly;
  const typingText = typingLabel(typing);
  const typingIndicator = typingText && <span className={styles.typingIndicator}><span className={styles.typingDots} aria-hidden="true"><i /><i /><i /></span>{typingText}</span>;
  const pasteFiles = (event: ClipboardEvent) => {
    const files = clipboardFiles(event.clipboardData);
    if (files.length) { event.preventDefault(); addFiles(files); }
  };
  const lastOwn = [...messages].reverse().find(item => item.author.id === self?.id && !item.discordId && !item.moderated);
  const enterToSend = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (options.length) {
      const move = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
      if (move) { event.preventDefault(); setMentionIndex((activeSuggestion + move + options.length) % options.length); return; }
      if (event.key === "Enter" || event.key === "Tab") { event.preventDefault(); pickMention(options[activeSuggestion]); return; }
      if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); setMention(null); return; }
    }
    if (event.key === "Escape" && replying) { event.preventDefault(); event.stopPropagation(); setReplying(null); return; }
    // Like Discord: ↑ in an empty composer edits the last message the user sent.
    if (event.key === "ArrowUp" && !content && lastOwn) { event.preventDefault(); startEditing(lastOwn); return; }
    if (event.key === "Enter" && !event.shiftKey) {
      event.preventDefault(); event.currentTarget.form?.requestSubmit();
    }
  };
  const composerFieldProps = {
    onChange: (event: { target: HTMLTextAreaElement }) => type(event.target),
    onSelect: (event: { currentTarget: HTMLTextAreaElement }) => trackMention(event.currentTarget),
    onBlur: () => setMention(null),
    onKeyDown: enterToSend,
    onPaste: pasteFiles,
    "aria-autocomplete": "list" as const,
    "aria-controls": options.length ? "mention-suggestions" : undefined,
    "aria-activedescendant": options.length
      ? `mention-${offerEveryone && activeSuggestion === 0 ? "everyone" : suggestions[activeSuggestion - (offerEveryone ? 1 : 0)].id}` : undefined,
  };
  const mentionList = (options.length > 0 || !!mentionEmpty) && <MentionSuggestions people={suggestions} everyone={offerEveryone}
    active={activeSuggestion} empty={mentionEmpty} onPick={pickMention} onHover={setMentionIndex} />;
  const emojiButton = <button type="button" className={`icon-button ${room ? styles.attachButton : ""} ${emojiOpen ? "active" : ""}`} aria-label={t("insertEmoji")} title={t("emojis")}
    aria-haspopup="dialog" aria-expanded={emojiOpen} onPointerDown={event => { if (emojiOpen) event.stopPropagation(); }}
    onClick={() => { setGifOpen(false); setEmojiOpen(open => !open); }}><Smile size={18} /></button>;
  const emojiPicker = emojiOpen && <EmojiPicker className={room ? "narrow" : ""} label={t("insertEmoji")} onPick={insertEmoji} onClose={closeEmoji} />;
  const gifButton = <button type="button" className={`icon-button ${styles.gifButton} ${gifOpen ? "active" : ""}`} aria-label={t("sendGif")} title={t("gifs")}
    aria-haspopup="dialog" aria-expanded={gifOpen} onPointerDown={event => { if (gifOpen) event.stopPropagation(); }}
    onClick={() => { setEmojiOpen(false); setGifOpen(open => !open); }}>GIF</button>;
  const gifPicker = gifOpen && <GifPicker className={room ? "narrow" : ""} label={t("sendGif")} onPick={sendGif} onClose={closeGifs} />;
  const attachButton = <button type="button" className={`icon-button ${room ? styles.attachButton : ""}`} aria-label={t("attachFiles")} title={t("attachFilesTitle")}
    disabled={drafts.length >= MAX_FILES_PER_MESSAGE} onClick={() => picker.current?.click()}><Plus size={18} /></button>;
  const fileInput = <input ref={picker} type="file" multiple hidden data-testid="file-input" tabIndex={-1} aria-hidden="true"
    onChange={event => { addFiles(Array.from(event.target.files || [])); event.target.value = ""; }} />;
  const draftList = (drafts.length > 0 || fileError) && <div className={styles.composerFiles}>
    {fileError && <p className={styles.composerFileError} role="alert">{fileError}</p>}
    {drafts.length > 0 && <ul aria-label={t("filesToSend")}>
      {drafts.map(draft => {
        const sending = !draft.uploaded && !draft.error;
        const percent = Math.round(draft.progress * 100);
        return <li key={draft.key} className={`${styles.draftFile} ${draft.error ? "failed" : ""} ${sending ? styles.sending : ""}`}>
        <span className={styles.draftMedia}>
          {draft.preview ? <img src={draft.preview} alt="" /> : <span className={styles.draftIcon}><FileText size={20} aria-hidden="true" /></span>}
          {sending && <span className={styles.draftPercent} aria-hidden="true">{percent}%</span>}
        </span>
        <span className={styles.draftText}>
          <strong title={draft.name}>{draft.name}</strong>
          <small>{draft.error || (draft.uploaded ? t("draftReady", { size: fileSize(draft.size) }) : t("draftSending", { percent, size: fileSize(draft.size) }))}</small>
          {sending && <span className={styles.uploadBar} role="progressbar" aria-label={t("uploadingName", { name: draft.name })} aria-valuemin={0} aria-valuemax={100} aria-valuenow={percent}>
            <span style={{ width: `${Math.max(percent, 2)}%` }} />
          </span>}
        </span>
        <button type="button" className="icon-button" aria-label={sending ? t("cancelUploadOf", { name: draft.name }) : t("removeName", { name: draft.name })} title={sending ? t("cancelUpload") : common.t("remove")} onClick={() => removeDraft(draft)}><X size={16} /></button>
      </li>;
      })}
    </ul>}
  </div>;
  const linkPreview = <LinkPreviewDraft draft={linkDraft} onChange={() => textarea.current?.focus()} />;
  const replyBar = replying && <div className={styles.replyBar}>
    <span>{t.rich("replyingTo", { name: <strong>{replying.author.name}</strong> })}</span>
    <button type="button" className="icon-button small" aria-label={t("cancelReply")} title={t("cancelReplyEsc")}
      onClick={() => { setReplying(null); textarea.current?.focus(); }}><X size={16} /></button>
  </div>;
  /** The right-click menu of a message. Selected text keeps the webview's menu, to copy it. */
  const openMessageMenu = (event: ReactMouseEvent, item: ChatMessage, own: boolean) => {
    const selection = window.getSelection();
    if (selection?.toString() && event.currentTarget.contains(selection.anchorNode)) return;
    const canReply = !!self && !importing && !timedOut;
    messageMenu.open(event, t("messageActions"), [
      canReply && { label: t("reply"), icon: Reply, onSelect: () => startReply(item) },
      !!self && !timedOut && { label: t("reactEmoji"), icon: SmilePlus, onSelect: () => openReactions(item.id) },
      !!self && { label: tf("forward"), icon: Forward, onSelect: () => forwarding.open(item) },
      canReply && { label: t("replyGif"), icon: ImagePlay, onSelect: () => { startReply(item); setEmojiOpen(false); setGifOpen(true); } },
      canPin && (item.pinnedAt
        ? { label: t("unpinMessage"), icon: PinOff, onSelect: () => void togglePin(item) }
        : { label: t("pinMessage"), icon: Pin, onSelect: () => void togglePin(item) }),
      SEPARATOR,
      own && !timedOut && { label: t("editMessage"), icon: Pencil, onSelect: () => startEditing(item) },
      (own || canDeleteAny) && { label: t("deleteMessage"), icon: Trash2, danger: true, onSelect: () => setDeleting({ message: item, busy: false, error: "" }) },
      !!self && !own && { label: tr("reportMessage"), icon: Flag, danger: true, onSelect: () => setReporting(item) },
    ]);
  };
  // The rows call the latest handlers through a stable object (see `MessageRow`).
  const handlers = {
    menu: openMessageMenu,
    edit: startEditing,
    changeEdit: (text: string) => setEditing(current => current && { ...current, text }),
    cancelEdit: () => { setEditing(null); textarea.current?.focus(); },
    saveEdit: (item: ChatMessage) => void saveEdit(item),
    react: (item: ChatMessage, emoji: string, add: boolean) => void toggleReaction(item, emoji, add),
    openReactions,
    report: setReporting,
    forward: forwarding.open,
    closeReactions: closeReacting,
    remove: (item: ChatMessage, immediately: boolean) => immediately ? void deleteMessage(item) : setDeleting({ message: item, busy: false, error: "" }),
    jumpTo,
    view: setViewing,
  } satisfies RowActions;
  const scrolled = () => {
    updateUnreadBar();
    if (gapRef.current && list.current && nearEnd(list.current)) void loadNewer();
    trimTop();
  };
  const latest = useRef({ ...handlers, scrolled });
  latest.current = { ...handlers, scrolled };
  // The parent's callbacks are often new on every render: hand the rows stable ones.
  const parent = useRef({ onJoined, onInviteOpen });
  parent.current = { onJoined, onInviteOpen };
  const canJoin = !!onJoined, canOpenInvite = !!onInviteOpen;
  const joined = useMemo(() => canJoin ? (server: Server) => parent.current.onJoined?.(server) : undefined, [canJoin]);
  const inviteOpen = useMemo(() => canOpenInvite ? (code: string) => parent.current.onInviteOpen?.(code) : undefined, [canOpenInvite]);
  const rowActions = useMemo<RowActions>(() => ({
    menu: (event, item, own) => latest.current.menu(event, item, own),
    edit: item => latest.current.edit(item),
    changeEdit: text => latest.current.changeEdit(text),
    cancelEdit: () => latest.current.cancelEdit(),
    saveEdit: item => latest.current.saveEdit(item),
    react: (item, emoji, add) => latest.current.react(item, emoji, add),
    openReactions: id => latest.current.openReactions(id),
    report: item => latest.current.report(item),
    forward: item => latest.current.forward(item),
    closeReactions: () => latest.current.closeReactions(),
    remove: (item, immediately) => latest.current.remove(item, immediately),
    jumpTo: id => latest.current.jumpTo(id),
    view: media => latest.current.view(media),
  }), []);
  /** Day breaks and grouping, worked out once per change of the list rather than per keystroke. */
  const layout = useMemo(() => {
    const ids = new Set<string>();
    const rows = messages.map((item, index) => {
      ids.add(item.id);
      const previous = messages[index - 1];
      const newDay = !previous || new Date(previous.createdAt).toDateString() !== new Date(item.createdAt).toDateString();
      // A reply always shows who wrote it, under what it answers.
      const grouped = !!previous && !newDay && !item.replyTo && !previous.kind && previous.author.id === item.author.id
        && new Date(item.createdAt).getTime() - new Date(previous.createdAt).getTime() < GROUP_WINDOW;
      return { newDay, grouped };
    });
    return { ids, rows };
  }, [messages]);
  const canAttach = !importing && !timedOut;
  /** Scrolling fires many events per frame: measure the rows at most once per frame. */
  const scrollFrame = useRef(0);
  useEffect(() => () => cancelAnimationFrame(scrollFrame.current), []);
  const onScroll = () => {
    const element = list.current!;
    const distance = toEnd(element);
    // Going to the end counts as being there, until the user scrolls back up.
    if (goingDown.current !== null && (distance < 80 || element.scrollTop < goingDown.current)) goingDown.current = null;
    if (goingDown.current !== null) goingDown.current = element.scrollTop;
    pinBottom.current = !gapRef.current && (distance < 80 || goingDown.current !== null);
    if (scrollFrame.current) return;
    scrollFrame.current = requestAnimationFrame(() => {
      scrollFrame.current = 0;
      if (!list.current) return;
      reportRead();
      latest.current.scrolled();
    });
  };
  const dragProps = canAttach ? {
    onDragEnter: (event: DragEvent) => { if (hasFiles(event)) { event.preventDefault(); setDragging(true); } },
    onDragOver: (event: DragEvent) => { if (hasFiles(event)) { event.preventDefault(); event.dataTransfer.dropEffect = "copy"; } },
    onDragLeave: (event: DragEvent) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setDragging(false); },
    onDrop: (event: DragEvent) => {
      if (!hasFiles(event)) return;
      event.preventDefault();
      setDragging(false);
      addFiles(Array.from(event.dataTransfer.files));
    },
  } : {};
  attachFromClipboard.current = canAttach ? addFiles : null;
  return <section className={`${styles.textChat} ${room ? styles.room : ""}`} aria-label={room ? t("roomMessages", { name: channel.name }) : peer ? t("conversationWith", { name: peer.name }) : t("textChat", { name: channel.name })} {...dragProps}>
    {dragging && <div className={styles.dropOverlay} aria-hidden="true"><Upload size={32} /><strong>{t("dropToAttach")}</strong><span>{t("dropLimit", { max: MAX_FILES_PER_MESSAGE })}</span></div>}
    {error && <div className="chat-error" role="alert">{error} <button className="link-button" onClick={() => setRetry(n => n + 1)}>{common.t("retry")}</button></div>}
    {notice && <div className="chat-error" role="alert">{notice} <button className="link-button" onClick={() => setNotice("")}>{common.t("close")}</button></div>}
    {unread && guide === "top" && <div className={styles.unreadBar}>
      <button type="button" className={styles.unreadJump} onClick={jumpToDivider}>{unreadCountLabel(unread.count)}</button>
      <button type="button" className={styles.unreadMark} onClick={markAllRead}>{t("markRead")}</button>
    </div>}
    <div ref={list} className={styles.messageList} role="log" aria-label={t("messages")} aria-live="polite" onScroll={onScroll}>
      {hasMore && <button className={`button secondary ${styles.historyButton}`} disabled={older} onClick={() => void loadOlder()}>{older ? common.t("loading") : t("loadOlder")}</button>}
      {loading && <p className={styles.chatStatus} role="status">{t("syncing")}</p>}
      {welcome && (room
        ? <div className={`${styles.chatWelcome} ${styles.roomWelcome}`}><MessageSquareText size={26} /><p>{t("roomWelcome")}</p></div>
        : importing
        ? <div className={styles.chatWelcome}><span className={styles.welcomeIcon}><History size={28} /></span><h2>{t("importTitle", { name: channel.name })}</h2><p>{t("importText")}</p></div>
        : peer ? <div className={styles.chatWelcome}><Avatar name={peer.name} src={peer.avatar} still={peer.avatarStill} size="xl" /><h2>{peer.name}</h2><p>{t("dmWelcome", { name: peer.name })}</p></div>
        : <div className={styles.chatWelcome}><span className={styles.welcomeIcon}><MessageSquareText size={28} /></span><h2>{t("welcomeTitle", { name: channel.name })}</h2><p>{t("welcomeText")}</p></div>)}
      {messages.map((item, index) => <MessageRow key={item.id} item={item} newDay={layout.rows[index].newDay} grouped={layout.rows[index].grouped}
        isDivider={item.id === dividerId} focused={item.id === focusId || item.id === flash} editing={editing?.id === item.id ? editing : null}
        replied={replying?.id === item.id} reacting={reacting?.id === item.id ? reacting : null} replyKnown={!!item.replyTo && layout.ids.has(item.replyTo.id)}
        self={self} badge={badges[item.author.id]} names={names} canDeleteAny={canDeleteAny} servers={servers} onJoined={joined} onInviteOpen={inviteOpen}
        actions={rowActions} />)}
      {gap && <p className={styles.chatStatus} role="status">{t("loadingNewer")}</p>}
      {pending.map(item => <article className={`${styles.chatMessage} ${styles.pendingMessage} ${item.reply ? styles.hasReply : ""}`} key={item.clientId}>
        {item.reply && <ReplyQuote reply={previewOf(item.reply)} />}
        <Avatar name={self?.name || t("you")} src={self?.avatar} still={self?.avatarStill} />
        <div className={styles.messageBody}>
          <div className={styles.messageMeta}><strong>{t("you")}</strong><span>{item.sending ? t("sending") : t("notSent")}</span></div>
          {item.content && <MessageText text={mentionText(item.content, [...people.values()])} />}
          {item.gif && <figure className="message-gif"><GifImage url={item.gif.url} still={item.gif.still} alt={item.gif.title || "GIF"} /></figure>}
          {item.files && <ul className={styles.pendingFiles}>{item.files.map(file => <li key={file.id}><FileText size={14} aria-hidden="true" />{file.name}</li>)}</ul>}
          {item.error && <div className={styles.messageError} role="alert">{item.error} <button className="link-button" onClick={() => void send(item)}>{t("resend")}</button></div>}
        </div>
      </article>)}
    </div>
    {(away || guide === "bottom") && <div className={styles.scrollTools}>
      {unread && guide === "bottom" && <button type="button" className={styles.unreadBelow} onClick={jumpToDivider}>{unreadCountLabel(unread.count)}<ArrowDown size={14} aria-hidden="true" /></button>}
      {away && <button type="button" className={styles.jumpToEnd} aria-label={t("goToEnd")} title={t("goToEnd")} onClick={goToEnd}><ArrowDown size={20} aria-hidden="true" /></button>}
    </div>}
    {messageMenu.element}
    {forwarding.element}
    {reporting && <ReportDialog message={reporting} user={reporting.author} onClose={() => setReporting(null)} />}
    {viewing && <MediaViewer media={viewing} onClose={() => setViewing(null)} />}
    {deleting && <DeleteMessageDialog message={deleting.message} busy={deleting.busy} error={deleting.error} selfId={self?.id}
      onConfirm={() => void deleteMessage(deleting.message)} onClose={() => setDeleting(null)} />}
    {timedOut ? <TimeoutBanner className={`${styles.composer} ${room ? styles.roomNotice : ""}`} />
    : room ? <form className={`${styles.composer} ${styles.roomComposer} ${refusal ? styles.refused : ""}`} onSubmit={submit}>
      {refusal && <RefusedNotice refusal={refusal} />}
      {gifPicker}
      {emojiPicker}
      {mentionList}
      {fileInput}
      {replyBar}
      {draftList}
      {linkPreview}
      {/* Who is typing shows above the field, which stays a single line. */}
      <span className={styles.composerHint} aria-live="polite">{typingIndicator}</span>
      <label className="sr-only" htmlFor="room-message">{t("roomMessageLabel")}</label>
      <div className={styles.roomInput}>
        {attachButton}
        <textarea ref={textarea} id="room-message" placeholder={t("writeIn", { name: channel.name })} maxLength={4000} value={content} rows={1}
          {...composerFieldProps} />
        {emojiButton}
        {gifButton}
      </div>
      <button className="sr-only" type="submit" disabled={!canSend}>{t("sendMessage")}</button>
    </form>
    : importing ? <p className={`${styles.composer} ${styles.readOnlyNotice}`} role="note"><History size={16} aria-hidden="true" />{t("importingNotice")}</p> : <form className={`${styles.composer} ${peer ? styles.dmComposer : ""} ${refusal ? styles.refused : ""}`} onSubmit={submit}>
      {refusal && <RefusedNotice refusal={refusal} />}
      {gifPicker}
      {emojiPicker}
      {mentionList}
      {fileInput}
      {replyBar}
      {draftList}
      {linkPreview}
      <label className="sr-only" htmlFor="message-content">{peer ? t("messageTo", { name: peer.name }) : t("messageIn", { name: channel.name })}</label>
      <textarea ref={textarea} id="message-content" placeholder={peer ? t("chatWith", { name: peer.name }) : t("writeIn", { name: channel.name })} maxLength={4000} value={content} rows={1}
        {...composerFieldProps} />
      <div className={styles.composerActions}>
        {attachButton}
        {emojiButton}
        {gifButton}
        {/* Who is typing takes the hint's place, so the composer never jumps. */}
        {/* The keyboard tip is left out on a phone (no Enter key to speak of); who is typing still shows. */}
        <span className={styles.composerHint} aria-live="polite">{typingIndicator || (uploading ? t("waitingUploads") : <span className={styles.enterHint}>{t("enterHint")}</span>)}</span>
        <button className="button primary small" type="submit" disabled={!canSend} aria-label={t("sendMessage")}><SendHorizontal size={16} />{common.t("send")}</button>
      </div>
    </form>}
  </section>;
});
