import { useCallback, useEffect, useState } from "react";
import { Check, Copy, Pencil, Plus, Puzzle, Trash2 } from "lucide-react";
import type { OwnPlugin, User } from "@noxxie/shared";
import { api, message } from "@/lib/api";
import { savedDraft } from "@/lib/plugins";
import { PluginEditor } from "@/features/plugins/PluginEditor";
import { Avatar } from "@/shared/ui";
import styles from "./MyPlugins.module.css";

/** What the editor is open for: a new plugin, or a new version of one. */
type Editing = { plugin?: OwnPlugin } | null;

/** Settings › Meus plugins: the plugins the user develops. */
export function MyPlugins({ user }: { user: User }) {
  const [plugins, setPlugins] = useState<OwnPlugin[] | null>(null);
  const [error, setError] = useState("");
  const [editing, setEditing] = useState<Editing>(null);
  const [draft, setDraft] = useState(() => savedDraft.get());

  const load = useCallback((signal?: AbortSignal) => {
    setError("");
    api.myPlugins(signal).then(setPlugins).catch(cause => { if (!signal?.aborted) setError(message(cause)); });
  }, []);
  useEffect(() => {
    const controller = new AbortController();
    load(controller.signal);
    return () => controller.abort();
  }, [load]);

  const saved = (plugin: OwnPlugin) => setPlugins(current => {
    const list = current ?? [];
    return list.some(item => item.id === plugin.id) ? list.map(item => item.id === plugin.id ? plugin : item) : [...list, plugin];
  });
  const close = () => { setEditing(null); setDraft(savedDraft.get()); };

  return <div className={styles.page}>
    <div className={styles.intro}>
      <p className="lede">Crie plugins que enviam mensagens, respondem a comandos e aparecem no menu das mensagens dos servidores que os instalarem.</p>
      <button type="button" className="button primary" onClick={() => setEditing({})}><Plus size={16} />Criar plugin</button>
    </div>
    {draft && <div className={styles.draft} role="group" aria-label="Rascunho">
      <span><b>Rascunho: {draft.name.trim() || "plugin sem nome"}</b><small>Ainda não foi criado. Ele fica salvo só neste computador.</small></span>
      <button type="button" className="button secondary small" onClick={() => setEditing({})}>Continuar</button>
      <button type="button" className="button danger-soft small" onClick={() => { savedDraft.clear(); setDraft(null); }}>Descartar</button>
    </div>}
    {error && <div className="inline-error" role="alert">{error} <button type="button" className="link-button" onClick={() => load()}>Tentar de novo</button></div>}
    {!plugins && !error && <p className="muted" role="status">Carregando seus plugins…</p>}
    {plugins?.length === 0 && !draft && <div className="empty-state">
      <Puzzle size={28} aria-hidden="true" />
      <p>Você ainda não criou nenhum plugin.</p>
    </div>}
    {plugins && plugins.length > 0 && <ul className={styles.list} aria-label="Seus plugins">
      {plugins.map(plugin => <PluginRow key={plugin.id} plugin={plugin} onEdit={() => setEditing({ plugin })} onChange={saved}
        onDeleted={() => setPlugins(current => current?.filter(item => item.id !== plugin.id) ?? null)} />)}
    </ul>}
    {editing && <PluginEditor user={user} plugin={editing.plugin} onClose={close} onSaved={saved} />}
  </div>;
}

function PluginRow({ plugin, onEdit, onChange, onDeleted }: {
  plugin: OwnPlugin;
  onEdit: () => void;
  onChange: (plugin: OwnPlugin) => void;
  onDeleted: () => void;
}) {
  const { manifest } = plugin;
  const [secret, setSecret] = useState("");
  const [copied, setCopied] = useState(false);
  const [confirm, setConfirm] = useState<"secret" | "delete" | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const servers = plugin.installations === 1 ? "1 servidor" : `${plugin.installations} servidores`;

  async function rotate() {
    setBusy(true);
    setError("");
    try {
      const result = await api.rotatePluginSecret(plugin.id);
      setSecret(result.secret ?? "");
      setCopied(false);
      onChange(result);
    } catch (cause) { setError(message(cause)); }
    finally { setBusy(false); setConfirm(null); }
  }

  async function remove() {
    setBusy(true);
    setError("");
    try { await api.deletePlugin(plugin.id); onDeleted(); }
    catch (cause) { setError(message(cause)); setBusy(false); setConfirm(null); }
  }

  return <li className={styles.plugin}>
    <div className={styles.row}>
      <Avatar name={manifest.name} src={plugin.icon} size="lg" square />
      <span className={styles.info}>
        <b>{manifest.name}</b>
        <small><code>{manifest.id}</code> · v{manifest.version} · instalado em {servers}</small>
      </span>
      <div className={styles.actions}>
        <button type="button" className="button secondary small" onClick={onEdit}><Pencil size={16} />Editar</button>
        <button type="button" className="button secondary small" disabled={busy} onClick={() => setConfirm("secret")}>Nova chave</button>
        <button type="button" className="icon-button small danger" aria-label={`Excluir ${manifest.name}`} disabled={busy} onClick={() => setConfirm("delete")}><Trash2 size={16} /></button>
      </div>
    </div>
    {confirm === "secret" && <div className={styles.confirm} role="group" aria-label="Trocar a chave">
      <p>A chave atual para de valer na hora. Atualize o seu servidor com a nova.</p>
      <button type="button" className="button secondary small" onClick={() => setConfirm(null)}>Cancelar</button>
      <button type="button" className="button danger small" disabled={busy} onClick={() => void rotate()}>Trocar chave</button>
    </div>}
    {confirm === "delete" && <div className={styles.confirm} role="group" aria-label={`Excluir ${manifest.name}`}>
      <p>O plugin sai de {servers}, e as mensagens que ele enviou são apagadas. Não dá para desfazer.</p>
      <button type="button" className="button secondary small" onClick={() => setConfirm(null)}>Cancelar</button>
      <button type="button" className="button danger small" disabled={busy} onClick={() => void remove()}><Trash2 size={16} />{busy ? "Excluindo…" : "Excluir plugin"}</button>
    </div>}
    {secret && <div className={styles.secret}>
      <span><b>Nova chave de assinatura</b><code>{secret}</code><small>Guarde agora: ela não aparece de novo.</small></span>
      <button type="button" className="button secondary small" onClick={() => void navigator.clipboard.writeText(secret).then(() => setCopied(true), () => setCopied(false))}>
        {copied ? <Check size={16} /> : <Copy size={16} />}{copied ? "Copiada" : "Copiar"}
      </button>
    </div>}
    {error && <p className="inline-error" role="alert">{error}</p>}
  </li>;
}
