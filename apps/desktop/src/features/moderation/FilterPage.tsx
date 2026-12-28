import { useEffect, useState } from "react";
import { Hash, Lock, Plus, Volume2, X } from "lucide-react";
import type { Channel, FilterMatch, Server, ServerFilter } from "@noxxie/shared";
import { useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { colorHex } from "@/lib/roles";
import { useServerRoles } from "@/features/servers/ServerRoles";
import { common } from "@/locales/common";
import { serverModeration } from "@/locales/serverModeration";
import { Switch } from "@/shared/ui";
import styles from "./Moderation.module.css";

/** The API's limits. */
const LIST_MAX = 200;
const WORD_MAX = 50;
const TEST_DELAY = 500;

/** How two words are the same to the filter: without case or accents. */
export const fold = (word: string) => word.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();

/** A word as it goes to the list, or null when it is too short to match anything sensible. */
export function parseWord(value: string) {
  const word = value.trim().replace(/\s+/g, " ").toLowerCase();
  return (word.match(/[\p{L}\p{N}]/gu)?.length ?? 0) >= 2 ? word : null;
}

/** The site of an address typed with or without https, www and a path; null when it is not one. */
export function parseSite(value: string) {
  const text = value.trim();
  if (!text || /\s/.test(text)) return null;
  try {
    const url = new URL(/^[a-z][a-z\d+.-]*:\/\//i.test(text) ? text : `https://${text}`);
    if (!["http:", "https:"].includes(url.protocol)) return null;
    const host = url.hostname.replace(/^www\./, "").replace(/\.$/, "");
    return /^([a-z\d]([a-z\d-]*[a-z\d])?\.)+(xn--[a-z\d-]+|[a-z]{2,})$/.test(host) ? host : null;
  } catch { return null; }
}

const same = (a: ServerFilter, b: ServerFilter) => a.enabled === b.enabled
  && (["words", "links", "roles", "channels"] as const).every(key => JSON.stringify([...a[key]].sort()) === JSON.stringify([...b[key]].sort()));

/** Server settings → Filtro de palavras. Nothing changes for the server until it is saved. */
export function FilterPage({ server }: { server: Server }) {
  const t = useT(serverModeration);
  const { roles } = useServerRoles();
  const [saved, setSaved] = useState<ServerFilter | null>(null);
  const [draft, setDraft] = useState<ServerFilter | null>(null);
  const [channels, setChannels] = useState<Channel[]>([]);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [done, setDone] = useState(false);

  useEffect(() => {
    const controller = new AbortController();
    void Promise.all([api.serverFilter(server.id, controller.signal), api.channels(server.id, controller.signal)])
      .then(([filter, list]) => {
        if (controller.signal.aborted) return;
        setSaved(filter);
        setDraft(filter);
        setChannels(list);
      })
      .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    return () => controller.abort();
  }, [server.id]);

  if (!saved || !draft) {
    return error ? <p className="inline-error" role="alert">{error}</p> : <p className="muted" role="status">{t("loadingFilter")}</p>;
  }
  const change = (changes: Partial<ServerFilter>) => { setDone(false); setDraft(current => current && { ...current, ...changes }); };
  const toggle = (key: "roles" | "channels", id: string) =>
    change({ [key]: draft[key].includes(id) ? draft[key].filter(item => item !== id) : [...draft[key], id] });
  const changed = !same(saved, draft);
  const exemptable = roles.filter(role => !role.everyone);

  async function save() {
    setBusy(true);
    setError("");
    try {
      const next = await api.saveServerFilter(server.id, draft!);
      setSaved(next);
      setDraft(next);
      setDone(true);
    } catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }

  return <div className={styles.page}>
    <p className={styles.lede}>{t("filterLede", { server: server.name })}</p>
    <Switch id="filter-enabled" checked={draft.enabled} disabled={busy} label={t("filterOn")} onChange={enabled => change({ enabled })} />
    {!draft.enabled && <p className={styles.offNote} role="note">{t("filterOff")}</p>}

    <TermList id="filter-words" title={t("words")} count={t("wordCount", { count: draft.words.length })} terms={draft.words} disabled={busy} maxLength={WORD_MAX}
      placeholder={t("wordPlaceholder")} help={t("wordHelp")} invalid={t("wordTooShort")} parse={parseWord} keyOf={fold} onChange={words => change({ words })} />
    <TermList id="filter-links" title={t("links")} count={t("linkCount", { count: draft.links.length })} terms={draft.links} disabled={busy} maxLength={300}
      placeholder={t("linkPlaceholder")} help={t("linkHelp")} invalid={t("linkInvalid")} parse={parseSite} keyOf={site => site} onChange={links => change({ links })} />

    <section className={styles.card} aria-labelledby="filter-exempt">
      <h3 id="filter-exempt">{t("exempt")}</h3>
      <p className="field-help">{t("exemptHelp")}</p>
      <span className="field-label" id="filter-roles">{t("exemptRoles")}</span>
      {!exemptable.length ? <p className="muted">{t("noRoles")}</p> : <div className={styles.roles} role="group" aria-labelledby="filter-roles">
        {exemptable.map(role => <button key={role.id} type="button" className={styles.roleToggle} aria-pressed={draft.roles.includes(role.id)} disabled={busy}
          onClick={() => toggle("roles", role.id)}>
          <span className={styles.dot} style={role.color !== null ? { background: colorHex(role.color) } : undefined} aria-hidden="true" />{role.name}</button>)}
      </div>}
      <span className="field-label">{t("exemptChannels")}</span>
      {channels.map(channel => {
        const Icon = channel.private ? Lock : channel.type === "voice" ? Volume2 : Hash;
        return <Switch key={channel.id} id={`filter-channel-${channel.id}`} checked={draft.channels.includes(channel.id)} disabled={busy} onChange={() => toggle("channels", channel.id)}
          label={<span className={styles.channel}><Icon size={15} aria-hidden="true" />{channel.name}{channel.private && <span className="sr-only">{t("privateChannel")}</span>}</span>} />;
      })}
    </section>

    <FilterTest serverId={server.id} filter={draft} />

    {error && <p className="inline-error" role="alert">{error}</p>}
    {done && !changed && <p className="field-success" role="status">{t("filterSaved")}</p>}
    {changed && <div className={styles.saveBar} role="group" aria-label={t("unsaved")}>
      <span>{t("unsaved")}</span>
      <button type="button" className="button secondary small" disabled={busy} onClick={() => { setDraft(saved); setError(""); }}>{t("discard")}</button>
      <button type="button" className="button primary small" disabled={busy} onClick={() => void save()}>{busy ? common.t("saving") : common.t("save")}</button>
    </div>}
  </div>;
}

function TermList({ id, title, count, terms, placeholder, help, invalid, maxLength, disabled, parse, keyOf, onChange }: {
  id: string; title: string; count: string; terms: string[]; placeholder: string; help: string; invalid: string; maxLength: number; disabled: boolean;
  /** The text as it goes to the list; null when it is not valid. */
  parse: (value: string) => string | null;
  /** What makes two terms the same. */
  keyOf: (term: string) => string;
  onChange: (terms: string[]) => void;
}) {
  const t = useT(serverModeration);
  const [value, setValue] = useState("");
  const [error, setError] = useState("");
  function add() {
    const term = parse(value);
    if (!term) { setError(invalid); return; }
    if (terms.some(item => keyOf(item) === keyOf(term))) { setError(t("alreadyListed", { term })); return; }
    if (terms.length >= LIST_MAX) { setError(t("listFull", { max: LIST_MAX })); return; }
    onChange([...terms, term]);
    setValue("");
    setError("");
  }
  return <section className={styles.card} aria-labelledby={`${id}-title`}>
    <div className={styles.cardHeading}><h3 id={`${id}-title`}>{title}</h3><span className={styles.count}>{count}</span></div>
    <form className={styles.add} onSubmit={event => { event.preventDefault(); add(); }}>
      <input id={id} aria-labelledby={`${id}-title`} aria-describedby={`${id}-help`} aria-invalid={!!error || undefined} autoComplete="off" spellCheck={false}
        value={value} maxLength={maxLength} placeholder={placeholder} disabled={disabled} onChange={event => { setValue(event.target.value); setError(""); }} />
      <button type="submit" className="button secondary" disabled={disabled || !value.trim()}><Plus size={16} />{t("add")}</button>
    </form>
    {error ? <p id={`${id}-help`} className="inline-error" role="alert">{error}</p> : <p id={`${id}-help`} className="field-help">{help}</p>}
    {terms.length > 0 && <ul className={styles.terms} aria-label={title}>
      {terms.map(term => <li key={term} className={styles.term}>{term}
        <button type="button" className="icon-button small" aria-label={t("removeTerm", { term })} disabled={disabled} onClick={() => onChange(terms.filter(item => item !== term))}><X size={14} /></button></li>)}
    </ul>}
  </section>;
}

/** Tries a message against the lists on screen, saved or not. */
function FilterTest({ serverId, filter }: { serverId: string; filter: ServerFilter }) {
  const t = useT(serverModeration);
  const [content, setContent] = useState("");
  const [matches, setMatches] = useState<FilterMatch[] | null>(null);
  const [error, setError] = useState("");
  const { enabled, words, links } = filter;
  useEffect(() => {
    setMatches(null);
    setError("");
    if (!content.trim() || !enabled) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      void api.testServerFilter(serverId, { content, words, links }, controller.signal)
        .then(result => { if (!controller.signal.aborted) setMatches(result.matches); })
        .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    }, TEST_DELAY);
    return () => { clearTimeout(timer); controller.abort(); };
  }, [serverId, content, enabled, words, links]);
  const typed = !!content.trim();
  return <section className={styles.card} aria-labelledby="filter-test-title">
    <h3 id="filter-test-title">{t("test")}</h3>
    <textarea id="filter-test" aria-labelledby="filter-test-title" rows={2} maxLength={4000} value={content} placeholder={t("testPlaceholder")} onChange={event => setContent(event.target.value)} />
    <div aria-live="polite">
      {typed && !enabled && <p className={styles.testPass}>{t("testPassOff")}</p>}
      {matches && !matches.length && <p className={styles.testPass}>{t("testPass")}</p>}
      {!!matches?.length && <p className={styles.testFail}>{t("testRefused", { count: matches.length, terms: matches.map(match => `"${match.term}"`).join(", ") })}</p>}
      {error && <p className="inline-error" role="alert">{error}</p>}
    </div>
  </section>;
}
