import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { Forward, Hash, Lock, Search, X } from "lucide-react";
import { MAX_FORWARD_COMMENT, MAX_FORWARD_DESTINATIONS, type Channel, type ChatMessage, type DirectConversation, type Server, type User } from "@noxxie/shared";
import { useT } from "@/i18n";
import { api, message as errorText } from "@/lib/api";
import { useBlockedList } from "@/lib/blocks";
import { mentionText } from "@/lib/mentions";
import { common } from "@/locales/common";
import { forward } from "@/locales/forward";
import { Avatar } from "@/shared/ui";
import styles from "./ForwardMessage.module.css";

interface Destination {
  id: string;
  name: string;
  /** The server's name, for a channel. */
  server?: string;
  private?: boolean;
  user?: User;
}

const plain = (text: string) => text.normalize("NFD").replace(/\p{Diacritic}/gu, "").toLowerCase().trim();

/** Every conversation and text channel of the user. A server that fails to load is only left out. */
async function loadDestinations(signal: AbortSignal) {
  const [conversations, servers] = await Promise.all([api.dms(signal), api.servers(signal)]);
  const lists = await Promise.allSettled(servers.map(server => api.channels(server.id, signal)));
  return { conversations, servers, partial: lists.some(list => list.status === "rejected"),
    channels: lists.flatMap(list => list.status === "fulfilled" ? list.value : []) };
}

/** Chooses where a message goes, with an optional comment. `onSent` gets how many destinations took it. */
export function ForwardDialog({ message, channel, onClose, onSent }: {
  message: ChatMessage; channel: Channel; onClose: () => void; onSent: (count: number) => void;
}) {
  const t = useT(forward);
  const tc = useT(common);
  const ref = useRef<HTMLDialogElement>(null);
  const [loaded, setLoaded] = useState<{ conversations: DirectConversation[]; servers: Server[]; channels: Channel[]; partial: boolean } | null>(null);
  const [reload, setReload] = useState(0);
  const [loadError, setLoadError] = useState("");
  const [query, setQuery] = useState("");
  const [picked, setPicked] = useState<Destination[]>([]);
  const [comment, setComment] = useState("");
  const [busy, setBusy] = useState(false);
  const [errors, setErrors] = useState<string[]>([]);
  const delivered = useRef(0);
  // The same try again repeats the ids, so a lost answer never sends the message twice.
  const clientIds = useRef(new Map<string, string>());
  const blocked = useBlockedList();

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  useEffect(() => {
    const controller = new AbortController();
    setLoadError("");
    loadDestinations(controller.signal).then(result => { if (!controller.signal.aborted) setLoaded(result); },
      cause => { if (!controller.signal.aborted) setLoadError(errorText(cause)); });
    return () => controller.abort();
  }, [reload]);

  const { people, channels } = useMemo(() => {
    const names = new Map(loaded?.servers.map(server => [server.id, server.name]));
    const hidden = new Set(blocked.map(item => item.user.id));
    return {
      people: (loaded?.conversations ?? []).filter(c => !hidden.has(c.user.id)).map((c): Destination => ({ id: c.channel.id, name: c.user.name, user: c.user })),
      channels: (loaded?.channels ?? []).filter(c => c.type === "text" && !c.readOnly)
        .map((c): Destination => ({ id: c.id, name: c.name, server: names.get(c.serverId ?? "") ?? "", private: c.private })),
    };
  }, [loaded, blocked]);
  const q = plain(query.replace(/^\s*#/, ""));
  const matches = (item: Destination) => !q || plain(item.name).includes(q) || (!!item.server && plain(item.server).includes(q));
  const groups = [{ title: t("directs"), items: people.filter(matches) }, { title: t("channels"), items: channels.filter(matches) }].filter(group => group.items.length);
  const full = picked.length >= MAX_FORWARD_DESTINATIONS;

  const toggle = (item: Destination) => setPicked(current => current.some(p => p.id === item.id) ? current.filter(p => p.id !== item.id)
    : current.length < MAX_FORWARD_DESTINATIONS ? [...current, item] : current);
  const close = () => { if (busy) return; if (delivered.current) onSent(delivered.current); onClose(); };

  async function send() {
    if (busy || !picked.length) return;
    setBusy(true);
    setErrors([]);
    const text = comment.trim();
    const idFor = (channelId: string) => {
      const key = `${channelId}\n${text}`;
      const id = clientIds.current.get(key) ?? crypto.randomUUID();
      clientIds.current.set(key, id);
      return id;
    };
    try {
      const { results } = await api.forwardMessage(message.channelId, message.id, picked.map(item => ({ channelId: item.id, clientId: idFor(item.id) })), text);
      const failed = results.flatMap(result => "error" in result ? [result] : []);
      delivered.current += results.length - failed.length;
      if (!failed.length) { onSent(delivered.current); onClose(); return; }
      // Only the ones that failed stay chosen, to try again.
      setPicked(current => current.filter(item => failed.some(result => result.channelId === item.id)));
      setErrors(failed.map(result => t("failed", { name: picked.find(item => item.id === result.channelId)?.name ?? "", error: result.error })));
    } catch (cause) { setErrors([errorText(cause)]); }
    finally { setBusy(false); }
  }

  const source = message.forwarded ?? message;
  const author = message.forwarded ? message.forwarded.author : message.author;
  const snippet = mentionText(source.content, source.mentions).replace(/\s+/g, " ").trim() || t("media");
  const place = channel.type === "dm" ? t("direct")
    : [`#${channel.name}`, loaded?.servers.find(server => server.id === channel.serverId)?.name].filter(Boolean).join(" · ");

  // In the body: opened from a message, it must not depend on it.
  return createPortal(<dialog ref={ref} className={`action-dialog ${styles.dialog}`} aria-labelledby="forward-title" onCancel={event => { event.preventDefault(); close(); }}
    // React events cross the portal: Escape here must not close the conversations window too.
    onKeyDown={event => { if (event.key === "Escape") event.stopPropagation(); }}>
    <form method="dialog" className={styles.form} onSubmit={event => { event.preventDefault(); void send(); }}>
      <div className="dialog-heading"><h2 id="forward-title">{t("title")}</h2>
        <button type="button" className="icon-button" aria-label={tc("close")} title={tc("close")} disabled={busy} onClick={close}><X size={18} /></button></div>
      <blockquote className={styles.source}><small>{[author?.name, place].filter(Boolean).join(" · ")}</small><span>{snippet}</span></blockquote>
      <div className="search-field"><Search size={16} /><label className="sr-only" htmlFor="forward-search">{t("search")}</label>
        <input id="forward-search" className="search-input" autoFocus autoComplete="off" placeholder={t("search")} value={query}
          onChange={event => setQuery(event.target.value)} onKeyDown={event => { if (event.key === "Enter") event.preventDefault(); }} /></div>
      {!!picked.length && <div className={styles.picked}>
        <ul aria-label={t("chosenList")}>{picked.map(item => <li key={item.id}><span>{item.user ? item.name : `#${item.name}`}</span>
          <button type="button" aria-label={t("remove", { name: item.name })} title={t("remove", { name: item.name })} disabled={busy} onClick={() => toggle(item)}><X size={13} /></button></li>)}</ul>
        <small role="status">{t("chosen", { count: picked.length, max: MAX_FORWARD_DESTINATIONS })}</small>
      </div>}
      <div className={styles.list}>
        {loadError ? <p className="inline-error" role="alert">{loadError} <button type="button" className="link-button" onClick={() => setReload(n => n + 1)}>{tc("retry")}</button></p>
          : !loaded ? <p className="dialog-empty" role="status">{tc("loading")}</p>
          : !groups.length ? <p className="dialog-empty" role="status">{t(q ? "none" : "nowhere")}</p>
          : groups.map(group => <fieldset key={group.title} className={styles.group}><legend>{group.title}</legend>
            {group.items.map(item => {
              const checked = picked.some(p => p.id === item.id);
              return <label key={item.id} className={styles.option}>
                {item.user ? <Avatar name={item.name} src={item.user.avatar} still={item.user.avatarStill} size="sm" />
                  : <span className={styles.channelIcon}><Hash size={16} aria-hidden="true" /></span>}
                <span className="choice-text"><strong>{item.name}{item.private && <Lock size={12} role="img" aria-label={t("privateChannel")} />}</strong>
                  <small>{item.user ? t("direct") : item.server}</small></span>
                <input type="checkbox" checked={checked} disabled={busy || (full && !checked)} onChange={() => toggle(item)} />
              </label>;
            })}
          </fieldset>)}
        {loaded?.partial && <p className="dialog-empty">{t("partial")} <button type="button" className="link-button" onClick={() => setReload(n => n + 1)}>{tc("retry")}</button></p>}
      </div>
      <p className={styles.hint}>{t("hint")}</p>
      <label className="sr-only" htmlFor="forward-comment">{t("comment")}</label>
      <input id="forward-comment" autoComplete="off" maxLength={MAX_FORWARD_COMMENT} placeholder={t("comment")} value={comment} disabled={busy} onChange={event => setComment(event.target.value)} />
      {errors.map(error => <p key={error} className="inline-error" role="alert">{error}</p>)}
      <button type="submit" className="button primary" disabled={busy || !picked.length}><Forward size={16} />
        {busy ? t("sending") : picked.length ? t("send", { count: picked.length }) : t("choose")}</button>
    </form>
  </dialog>, document.body);
}

/** The dialog and the notice after it: `open` starts, `element` goes anywhere in the screen. */
export function useForward(channel: Channel) {
  const t = useT(forward);
  const [message, setMessage] = useState<ChatMessage | null>(null);
  const [sent, setSent] = useState(0);
  useEffect(() => {
    if (!sent) return;
    const timer = setTimeout(() => setSent(0), 4000);
    return () => clearTimeout(timer);
  }, [sent]);
  return {
    open: (item: ChatMessage) => { setSent(0); setMessage(item); },
    element: <>
      {message && <ForwardDialog message={message} channel={channel} onClose={() => setMessage(null)} onSent={setSent} />}
      {!!sent && createPortal(<p className="floating-notice success" role="status">{t("sent", { count: sent })}</p>, document.body)}
    </>,
  };
}
