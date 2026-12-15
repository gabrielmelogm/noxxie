import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Check, Copy, ImagePlus, Plus, Trash2, X } from "lucide-react";
import type { OwnPlugin, PluginFeatureInfo, Server, User } from "@noxxie/shared";
import { api, message } from "@/lib/api";
import { forgetServerCommands } from "@/lib/commands";
import { fileProblem, isImage, uploadFile } from "@/lib/files";
import {
  actionProblem, commandProblem, declared, emptyDraft, fromPlugin, GRANT_FEATURES, LIMITS, monogram, PLUGIN_STEPS, problems,
  savedDraft, slugify, toManifest, type GrantFeature, type PluginDraft, type PluginStep,
} from "@/lib/plugins";
import { Avatar, SoonTag } from "@/shared/ui";
import styles from "./PluginEditor.module.css";

/** How a plugin checks that a delivery came from noxxie (shown in the Código step). */
const SIGNATURE_EXAMPLE = `import { createHash, createHmac, timingSafeEqual } from "node:crypto";

// Chave = SHA-256 (hex) da chave de assinatura do plugin.
const key = createHash("sha256").update(process.env.NOXXIE_SECRET).digest("hex");

function fromNoxxie(timestamp, body, signature) {
  const expected = "sha256=" + createHmac("sha256", key).update(\`\${timestamp}.\${body}\`).digest("hex");
  return timingSafeEqual(Buffer.from(expected), Buffer.from(signature));
}`;

/**
 * Creates a plugin, or a new version of one the user develops, in five
 * steps. The manifest only reaches the API in the last one; until then a new
 * plugin's draft stays on this computer.
 */
export function PluginEditor({ user, plugin, onClose, onSaved }: {
  user: User;
  /** A plugin of the user, for a new version; absent to create one. */
  plugin?: OwnPlugin;
  onClose: () => void;
  onSaved: (plugin: OwnPlugin) => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState<PluginDraft>(() => plugin ? fromPlugin(plugin) : savedDraft.get() ?? emptyDraft(user.name));
  const [step, setStep] = useState<PluginStep>(1);
  const [catalog, setCatalog] = useState<PluginFeatureInfo[] | null>(null);
  const [catalogError, setCatalogError] = useState("");
  const [saved, setSaved] = useState<OwnPlugin | null>(plugin ?? null);
  const [secret, setSecret] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [published, setPublished] = useState(false);
  const editing = !!plugin;

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    api.pluginFeatures(controller.signal).then(setCatalog).catch(cause => { if (!controller.signal.aborted) setCatalogError(message(cause)); });
    return () => controller.abort();
  }, []);

  // A new plugin's draft survives closing the editor, until it is created.
  useEffect(() => { if (!editing && !published) savedDraft.set(draft); }, [draft, editing, published]);

  const change = (changes: Partial<PluginDraft>) => { setDraft(current => ({ ...current, ...changes })); setPublished(false); };
  const info = useMemo(() => new Map(catalog?.map(item => [item.key, item]) ?? []), [catalog]);
  const found = problems(draft);
  const last = step === 5;

  async function publish() {
    const first = found[0];
    if (first) { setStep(first.step); setError(first.message); return; }
    setBusy(true);
    setError("");
    try {
      const result = saved ? await api.updatePlugin(saved.id, toManifest(draft)) : await api.createPlugin(toManifest(draft));
      if (result.secret) setSecret(result.secret);
      setSaved(result);
      setPublished(true);
      if (!editing) savedDraft.clear();
      onSaved(result);
    } catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }

  async function rotate() {
    if (!saved) return;
    setBusy(true);
    setError("");
    try {
      const result = await api.rotatePluginSecret(saved.id);
      setSecret(result.secret ?? "");
      setSaved(result);
      onSaved(result);
    } catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }

  const title = editing ? `Editar ${plugin.manifest.name}` : "Criar plugin";
  const finalLabel = busy ? "Salvando…" : saved ? "Salvar nova versão" : "Criar plugin";

  return createPortal(<dialog ref={ref} className={styles.editor} aria-labelledby="plugin-editor-title"
    onCancel={event => { event.preventDefault(); onClose(); }}
    // The editor opens over the settings, which also close with Esc.
    onKeyDown={event => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); onClose(); } }}>
    <nav className={styles.steps} aria-label="Etapas">
      <h2 id="plugin-editor-title">{title}</h2>
      <ol>
        {PLUGIN_STEPS.map((label, index) => {
          const number = (index + 1) as PluginStep;
          const done = number < step;
          return <li key={label}>
            <button type="button" className={`${styles.step} ${done ? styles.done : ""}`} aria-current={number === step ? "step" : undefined}
              onClick={() => { setStep(number); setError(""); }}>
              <span className={styles.stepNumber}>{done ? <Check size={14} aria-label="Concluída" /> : number}</span>{label}
            </button>
          </li>;
        })}
      </ol>
      <p className={styles.draftNote}>{editing
        ? <>As mudanças só valem quando você salvar a nova versão.</>
        : <>Rascunho salvo neste computador. Você pode voltar depois em <b>Configurações · Meus plugins</b>.</>}</p>
    </nav>

    <div className={styles.main}>
      <div className={styles.topbar}>
        <p className={styles.eyebrow}>Etapa {step} de {PLUGIN_STEPS.length}</p>
        <button type="button" className="icon-button" aria-label="Fechar" title="Fechar (Esc)" onClick={onClose}><X size={20} /></button>
      </div>

      <div className={styles.body}>
        <div className={styles.form}>
          {step === 1 && <Identity draft={draft} editing={editing} onChange={change} onError={setError} />}
          {step === 2 && <Permissions draft={draft} catalog={catalog} error={catalogError} onChange={change} />}
          {step === 3 && <Commands draft={draft} info={info} onChange={change} />}
          {step === 4 && <Code draft={draft} saved={saved} secret={secret} busy={busy} onChange={change} onRotate={() => void rotate()} />}
          {step === 5 && <Publish draft={draft} saved={saved} secret={secret} published={published}
            problems={found} onStep={target => { setStep(target); setError(""); }} />}
          {error && <p className="inline-error" role="alert">{error}</p>}
        </div>
        <Preview draft={draft} info={info} />
      </div>

      <div className={styles.footer}>
        <button type="button" className="button secondary" disabled={step === 1} onClick={() => { setStep((step - 1) as PluginStep); setError(""); }}>Voltar</button>
        <span className={styles.spacer} />
        {last
          ? <button type="button" className="button primary" disabled={busy} onClick={() => void publish()}>{finalLabel}</button>
          : <button type="button" className="button primary" onClick={() => { setStep((step + 1) as PluginStep); setError(""); }}>Continuar</button>}
      </div>
    </div>
  </dialog>, document.body);
}

function Heading({ title, children }: { title: string; children: ReactNode }) {
  return <div className={styles.heading}><h3>{title}</h3><p>{children}</p></div>;
}

function Identity({ draft, editing, onChange, onError }: {
  draft: PluginDraft;
  editing: boolean;
  onChange: (changes: Partial<PluginDraft>) => void;
  onError: (error: string) => void;
}) {
  const picker = useRef<HTMLInputElement>(null);
  const [progress, setProgress] = useState<number | null>(null);
  const upload = useRef<AbortController | null>(null);
  useEffect(() => () => upload.current?.abort(), []);

  function pickIcon(file: File | undefined) {
    if (!file) return;
    const problem = fileProblem(file) ?? (isImage(file.type) ? null : "O ícone deve ser uma imagem (PNG, JPG, GIF ou WebP).");
    if (problem) { onError(problem); return; }
    onError("");
    upload.current?.abort();
    const controller = new AbortController();
    upload.current = controller;
    setProgress(0);
    uploadFile(file, setProgress, controller.signal)
      .then(uploaded => { onChange({ icon: { id: uploaded.id, url: uploaded.url } }); setProgress(null); })
      .catch(cause => { if (!controller.signal.aborted) { onError(message(cause)); setProgress(null); } });
  }

  return <div className={styles.section}>
    <Heading title="Identidade">Como o plugin aparece para quem instala e no chat.</Heading>
    <div className="field"><span className="field-label" id="plugin-icon-label">Ícone</span>
      <div className={styles.iconField} role="group" aria-labelledby="plugin-icon-label">
        <Avatar name={draft.name || "?"} src={draft.icon?.url} size="xl" square />
        <input ref={picker} type="file" hidden accept="image/png,image/jpeg,image/gif,image/webp" aria-label="Arquivo do ícone"
          onChange={event => { pickIcon(event.target.files?.[0]); event.target.value = ""; }} />
        <button type="button" className="button secondary small" disabled={progress !== null} onClick={() => picker.current?.click()}><ImagePlus size={16} />Enviar imagem</button>
        {draft.icon && <button type="button" className="button danger-soft small" onClick={() => onChange({ icon: null })}><Trash2 size={16} />Remover</button>}
        <small className="field-help" role="status">{progress !== null ? `Enviando… ${Math.round(progress * 100)}%` : "PNG, JPG, GIF ou WebP. Sem imagem, aparecem as iniciais."}</small>
      </div>
    </div>
    <div className="field"><label htmlFor="plugin-name">Nome</label>
      <input id="plugin-name" maxLength={LIMITS.name} value={draft.name}
        onChange={event => onChange({ name: event.target.value, ...(draft.idEdited ? {} : { id: slugify(event.target.value) }) })} />
      <small>Até {LIMITS.name} caracteres. É o nome das mensagens que o plugin envia.</small></div>
    <div className="field"><label htmlFor="plugin-id">Identificador</label>
      <input id="plugin-id" maxLength={LIMITS.id} value={draft.id} disabled={editing} spellCheck={false}
        onChange={event => onChange({ id: event.target.value.toLowerCase(), idEdited: true })} />
      <small>{editing ? "O identificador não muda depois que o plugin existe." : "Único entre todos os plugins. Não dá para trocar depois."}</small></div>
    <div className="field"><label htmlFor="plugin-description">Descrição</label>
      <textarea id="plugin-description" rows={3} maxLength={LIMITS.description} value={draft.description}
        placeholder="O que o plugin faz, em uma ou duas frases."
        onChange={event => onChange({ description: event.target.value })} />
      <small>Aparece na tela em que o servidor aprova a instalação.</small></div>
    <div className={styles.row2}>
      <div className="field"><label htmlFor="plugin-version">Versão</label>
        <input id="plugin-version" value={draft.version} spellCheck={false} onChange={event => onChange({ version: event.target.value })} />
        <small>{editing ? "Suba a versão a cada mudança." : "No formato 1.0.0."}</small></div>
      <div className="field"><label htmlFor="plugin-author">Quem desenvolve</label>
        <input id="plugin-author" maxLength={LIMITS.author} value={draft.authorName} onChange={event => onChange({ authorName: event.target.value })} /></div>
    </div>
    <div className="field"><label htmlFor="plugin-site">Site (opcional)</label>
      <input id="plugin-site" type="url" inputMode="url" placeholder="https://" value={draft.authorUrl} onChange={event => onChange({ authorUrl: event.target.value })} /></div>
  </div>;
}

function Permissions({ draft, catalog, error, onChange }: {
  draft: PluginDraft;
  catalog: PluginFeatureInfo[] | null;
  error: string;
  onChange: (changes: Partial<PluginDraft>) => void;
}) {
  const shown = (catalog ?? []).filter(item => (GRANT_FEATURES as string[]).includes(item.key));
  const sensitive = shown.some(item => item.risk === "high" && draft.grants[item.key as GrantFeature]);
  const toggle = (feature: GrantFeature) => {
    const grants = { ...draft.grants };
    if (grants[feature]) delete grants[feature]; else grants[feature] = { reason: "" };
    onChange({ grants });
  };
  const reason = (feature: GrantFeature, value: string) => onChange({ grants: { ...draft.grants, [feature]: { reason: value } } });

  return <div className={styles.section}>
    <Heading title="Permissões">Peça só o que precisa. Quem instala vê esta lista antes de aceitar, e o plugin não consegue fazer nada fora dela.</Heading>
    {error && <p className="inline-error" role="alert">{error}</p>}
    {!catalog && !error && <p className="muted" role="status">Carregando permissões…</p>}
    {shown.map(item => {
      const feature = item.key as GrantFeature;
      const grant = draft.grants[feature];
      return <div key={item.key} className={styles.permission}>
        <label className={styles.check}>
          <input type="checkbox" checked={!!grant} onChange={() => toggle(feature)} />
          <span><b>{item.label}</b><code>{item.key}</code></span>
          {item.risk === "high" && <span className={styles.sensitive}>Sensível</span>}
        </label>
        {grant && <input className={styles.reason} aria-label={`Por que o plugin precisa de ${item.label.toLowerCase()}`} maxLength={LIMITS.reason}
          placeholder="Por que o plugin precisa disso? (opcional)" value={grant.reason} onChange={event => reason(feature, event.target.value)} />}
      </div>;
    })}
    {sensitive && <p role="note" className={styles.note}>Só o dono do servidor pode aprovar permissões sensíveis. Quem tem Gerenciar servidor não consegue instalar este plugin sozinho.</p>}
  </div>;
}

function Commands({ draft, info, onChange }: {
  draft: PluginDraft;
  info: Map<string, PluginFeatureInfo>;
  onChange: (changes: Partial<PluginDraft>) => void;
}) {
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [option, setOption] = useState("");
  const [commandError, setCommandError] = useState("");
  const [label, setLabel] = useState("");
  const [actionError, setActionError] = useState("");
  const events = [...new Set(declared(draft).flatMap(feature => info.get(feature)?.events ?? []))];

  function addCommand() {
    const clean = name.trim().replace(/^\//, "");
    const asks = option.trim().toLowerCase();
    const problem = commandProblem(clean, description, draft.commands, asks);
    setCommandError(problem ?? "");
    if (problem) return;
    // The text typed after the command, e.g. `/tocar <musica>`.
    const options = asks ? [{ name: asks, type: "string" as const, required: true, maxLength: 200 }] : undefined;
    onChange({ commands: [...draft.commands, { name: clean, description: description.trim(), ...(options ? { options } : {}) }] });
    setName("");
    setDescription("");
    setOption("");
  }

  function addAction() {
    const problem = actionProblem(label, draft.actions);
    setActionError(problem ?? "");
    if (problem) return;
    onChange({ actions: [...draft.actions, { id: slugify(label), label: label.trim() }] });
    setLabel("");
  }

  return <div className={styles.section}>
    <Heading title="Comandos e ações">O que as pessoas usam para falar com o plugin. Os comandos e as ações chegam ao plugin como interações.</Heading>
    <h4 className={styles.eyebrow}>Comandos</h4>
    {draft.commands.length ? <ul className={styles.list} aria-label="Comandos">
      {draft.commands.map(command => <li key={command.name} className={styles.item}>
        <code>/{command.name}{command.options?.[0] ? ` <${command.options[0].name}>` : ""}</code>
        <span>{command.description}{command.options?.length ? ` · ${command.options.length} ${command.options.length === 1 ? "opção" : "opções"}` : ""}</span>
        <button type="button" className="icon-button small" aria-label={`Remover /${command.name}`}
          onClick={() => onChange({ commands: draft.commands.filter(other => other !== command) })}><Trash2 size={16} /></button>
      </li>)}
    </ul> : <p className="muted">Nenhum comando ainda.</p>}
    <form className={styles.addRow} onSubmit={event => { event.preventDefault(); addCommand(); }}>
      <input aria-label="Nome do novo comando" placeholder="/placar" value={name} spellCheck={false} onChange={event => setName(event.target.value)} />
      <input aria-label="Descrição do novo comando" placeholder="O que o comando faz" maxLength={LIMITS.commandDescription} value={description} onChange={event => setDescription(event.target.value)} />
      <input aria-label="Texto pedido pelo novo comando (opcional)" title="O que a pessoa escreve depois do comando, como /tocar musica" placeholder="Texto pedido (opcional)"
        maxLength={32} value={option} spellCheck={false} onChange={event => setOption(event.target.value)} />
      <button type="submit" className="button secondary"><Plus size={16} />Adicionar</button>
    </form>
    {commandError && <p className="field-error" role="alert">{commandError}</p>}

    <h4 className={styles.eyebrow}>Ações no menu da mensagem</h4>
    {draft.actions.length ? <ul className={styles.list} aria-label="Ações de mensagem">
      {draft.actions.map(action => <li key={action.id} className={styles.item}>
        <span><b>{action.label}</b></span>
        <button type="button" className="icon-button small" aria-label={`Remover ${action.label}`}
          onClick={() => onChange({ actions: draft.actions.filter(other => other !== action) })}><Trash2 size={16} /></button>
      </li>)}
    </ul> : <p className="muted">Nenhuma ação ainda.</p>}
    <form className={styles.addRow} onSubmit={event => { event.preventDefault(); addAction(); }}>
      <input aria-label="Nome da nova ação" placeholder="Encerrar enquete" maxLength={LIMITS.actionLabel} value={label} onChange={event => setLabel(event.target.value)} />
      <button type="submit" className="button secondary"><Plus size={16} />Adicionar</button>
    </form>
    {actionError && <p className="field-error" role="alert">{actionError}</p>}

    <h4 className={styles.eyebrow}>Eventos que o plugin recebe</h4>
    {events.length
      ? <ul className={styles.events}>{events.map(event => <li key={event}><code>{event}</code></li>)}</ul>
      : <p className="muted">Nenhum. Os eventos vêm das permissões escolhidas, como Ler as mensagens dos canais.</p>}
  </div>;
}

function CopyButton({ text, label }: { text: string; label: string }) {
  const [copied, setCopied] = useState(false);
  return <button type="button" className="button secondary small" onClick={() => {
    void navigator.clipboard.writeText(text).then(() => setCopied(true), () => setCopied(false));
  }}>{copied ? <Check size={16} /> : <Copy size={16} />}{copied ? "Copiada" : label}</button>;
}

function Code({ draft, saved, secret, busy, onChange, onRotate }: {
  draft: PluginDraft;
  saved: OwnPlugin | null;
  secret: string;
  busy: boolean;
  onChange: (changes: Partial<PluginDraft>) => void;
  onRotate: () => void;
}) {
  const [confirming, setConfirming] = useState(false);
  return <div className={styles.section}>
    <Heading title="Código">O plugin roda no seu servidor. O noxxie avisa o endereço abaixo quando alguém instala o plugin e entrega a chave de acesso daquele servidor.</Heading>
    <div role="radiogroup" aria-label="Onde o plugin roda" className={styles.hosts}>
      <button type="button" role="radio" aria-checked="true" className={styles.host}>
        <b>Meu servidor (webhook)</b><span>O noxxie manda os avisos para uma URL sua, assinados.</span>
      </button>
      <button type="button" role="radio" aria-checked="false" className={styles.host} disabled>
        <b>Hospedado pelo noxxie <SoonTag /></b><span>Envie um pacote e o plugin roda isolado, sem servidor seu.</span>
      </button>
    </div>
    <div className="field"><label htmlFor="plugin-endpoint">Endereço do plugin</label>
      <input id="plugin-endpoint" type="url" inputMode="url" spellCheck={false} placeholder="https://meu-plugin.exemplo.dev/noxxie" value={draft.endpoint}
        onChange={event => onChange({ endpoint: event.target.value })} />
      <small>Só https, num domínio público. O plugin precisa responder com sucesso em até 10 segundos.</small></div>
    <div className={styles.secretRow}>
      <span><b>Chave de assinatura</b><br />
        {secret ? <code>{secret}</code>
          : <small>{saved ? "Guardada só com você. Se perdeu, gere outra." : "Aparece quando você criar o plugin, na última etapa."}</small>}
      </span>
      {secret && <CopyButton text={secret} label="Copiar" />}
      {saved && !confirming && <button type="button" className="button secondary small" disabled={busy} onClick={() => setConfirming(true)}>Gerar nova</button>}
      {saved && confirming && <>
        <button type="button" className="button secondary small" onClick={() => setConfirming(false)}>Cancelar</button>
        <button type="button" className="button danger small" disabled={busy} onClick={() => { setConfirming(false); onRotate(); }}>Trocar chave</button>
      </>}
    </div>
    {secret && <p role="note" className={styles.note}>Guarde esta chave agora: ela não aparece de novo. A chave antiga para de valer.</p>}
    {confirming && <p role="note" className={styles.note}>A chave atual para de valer na hora. Atualize o seu servidor com a nova.</p>}
    <h4 className={styles.eyebrow}>Como conferir a assinatura</h4>
    <pre className={styles.code}>{SIGNATURE_EXAMPLE}</pre>
  </div>;
}

function Publish({ draft, saved, secret, published, problems: found, onStep }: {
  draft: PluginDraft;
  saved: OwnPlugin | null;
  secret: string;
  published: boolean;
  problems: { step: PluginStep; message: string }[];
  onStep: (step: PluginStep) => void;
}) {
  return <div className={styles.section}>
    <Heading title="Testar e publicar">{saved
      ? "Instale num servidor seu para experimentar antes de mostrar para os outros."
      : "Revise o que falta e crie o plugin. Depois, instale num servidor seu para testar."}</Heading>
    {found.length > 0 && <div className={styles.problems} role="group" aria-label="O que falta">
      <p><b>Antes de {saved ? "salvar" : "criar"}, falta:</b></p>
      <ul>{found.map(problem => <li key={problem.message}>
        <button type="button" className="link-button" onClick={() => onStep(problem.step)}>{PLUGIN_STEPS[problem.step - 1]}</button>: {problem.message}
      </li>)}</ul>
    </div>}
    {published && <p role="status" className={styles.success}>{secret ? "Plugin criado." : "Nova versão salva."} Já dá para instalar num servidor seu.</p>}
    {published && secret && <div className={styles.secretRow}>
      <span><b>Chave de assinatura</b><br /><code>{secret}</code></span>
      <CopyButton text={secret} label="Copiar" />
    </div>}
    {published && secret && <p role="note" className={styles.note}>Guarde esta chave agora: ela não aparece de novo.</p>}
    {saved && <TestInstall plugin={saved} draft={draft} />}
    <h4 className={styles.eyebrow}>Quem pode instalar</h4>
    <div className={styles.hosts}>
      <div className={`${styles.host} ${styles.hostOn}`}><b>Quem tiver o link</b><span>Qualquer pessoa com Gerenciar servidor e o identificador do plugin pode instalar.</span></div>
      <div className={styles.host} aria-disabled="true"><b>Loja da comunidade <SoonTag /></b><span>Aparece na loja para todo mundo depois da revisão.</span></div>
    </div>
  </div>;
}

/** Installs the plugin on one of the user's servers, with every feature it declares. */
function TestInstall({ plugin, draft }: { plugin: OwnPlugin; draft: PluginDraft }) {
  const [servers, setServers] = useState<Server[] | null>(null);
  const [status, setStatus] = useState<Record<string, { busy?: boolean; done?: boolean; error?: string }>>({});
  useEffect(() => {
    const controller = new AbortController();
    api.servers(controller.signal).then(setServers).catch(() => setServers([]));
    return () => controller.abort();
  }, []);

  async function install(server: Server) {
    setStatus(current => ({ ...current, [server.id]: { busy: true } }));
    try {
      await api.installPlugin(server.id, plugin.id, declared(draft));
      // The server's channels offer the plugin's commands right away.
      forgetServerCommands(server.id);
      setStatus(current => ({ ...current, [server.id]: { done: true } }));
    } catch (cause) {
      setStatus(current => ({ ...current, [server.id]: { error: message(cause) } }));
    }
  }

  return <>
    <h4 className={styles.eyebrow}>Testar num servidor seu</h4>
    {servers === null && <p className="muted" role="status">Carregando seus servidores…</p>}
    {servers?.length === 0 && <p className="muted">Você ainda não participa de nenhum servidor.</p>}
    {servers && servers.length > 0 && <ul className={styles.list} aria-label="Seus servidores">
      {servers.map(server => {
        const state = status[server.id] ?? {};
        return <li key={server.id} className={styles.item}>
          <Avatar name={server.name} src={server.icon} size="md" square />
          <span><b>{server.name}</b><br /><small className={state.error ? "field-error" : "muted"} role={state.error ? "alert" : undefined}>
            {state.error ?? (state.done ? "Instalado. O plugin já recebeu a chave deste servidor." : "Quem tem Gerenciar servidor pode instalar.")}
          </small></span>
          <button type="button" className="button secondary small" disabled={state.busy} onClick={() => void install(server)}>
            {state.busy ? "Instalando…" : state.done ? "Instalar de novo" : "Instalar para testar"}
          </button>
        </li>;
      })}
    </ul>}
  </>;
}

/** How the plugin will look to whoever installs it and in the chat. */
function Preview({ draft, info }: { draft: PluginDraft; info: Map<string, PluginFeatureInfo> }) {
  const name = draft.name.trim() || "Seu plugin";
  const asks = declared(draft).map(feature => info.get(feature)?.label ?? feature);
  return <aside className={styles.preview} aria-label="Prévia">
    <h4 className={styles.eyebrow}>Prévia na instalação</h4>
    <div className={styles.card}>
      <div className={styles.cardHead}>
        {draft.icon ? <Avatar name={name} src={draft.icon.url} size="lg" square /> : <span className={styles.mono} aria-hidden="true">{monogram(name)}</span>}
        <div><p className={styles.cardName}>{name}</p><p className={styles.cardMeta}>por {draft.authorName.trim() || "você"} · v{draft.version.trim() || "1.0.0"}</p></div>
      </div>
      <p className={styles.cardText}>{draft.description.trim() || "A descrição aparece aqui."}</p>
    </div>
    <h4 className={styles.eyebrow}>Prévia no chat</h4>
    <div className={styles.chat}>
      {draft.icon ? <Avatar name={name} src={draft.icon.url} size="md" /> : <span className={`${styles.mono} ${styles.monoRound}`} aria-hidden="true">{monogram(name)}</span>}
      <div>
        <p className={styles.chatMeta}><b>{name}</b><span className={styles.tag}>Plugin</span><time>Hoje às 11:02</time></p>
        <p className={styles.chatText}>{draft.commands[0] ? `Resposta ao /${draft.commands[0].name}.` : `Olá! Eu sou o ${name}.`}</p>
      </div>
    </div>
    <h4 className={styles.eyebrow}>Vai pedir</h4>
    {asks.length ? <ul className={styles.asks}>{asks.map(label => <li key={label}>{label}</li>)}</ul> : <p className="muted">Nada ainda.</p>}
  </aside>;
}
