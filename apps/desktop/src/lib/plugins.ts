import type { OwnPlugin, PluginCommand, PluginFeature, PluginManifest, PluginMessageAction } from "@noxxie/shared";

/** Features without settings, which a checkbox turns on (with an optional reason). */
export type GrantFeature = Exclude<PluginFeature, "commands" | "ui.messageAction">;

export const GRANT_FEATURES: GrantFeature[] = [
  "messages.send", "messages.read", "messages.manage", "reactions.read", "reactions.write", "channels.read", "members.read", "voice.speak",
];

/** The editor's steps, in order. */
export const PLUGIN_STEPS = ["Identidade", "Permissões", "Comandos e ações", "Código", "Testar e publicar"] as const;
export type PluginStep = 1 | 2 | 3 | 4 | 5;

/** Same limits as the API (`apps/api/src/plugins/manifest.rs`). */
export const LIMITS = { name: 32, description: 300, author: 64, reason: 200, id: 32, commands: 25, actions: 5, commandDescription: 100, actionLabel: 40 };

/** A plugin being written in the editor. */
export interface PluginDraft {
  id: string;
  /** The id follows the name until the person changes it. */
  idEdited: boolean;
  name: string;
  description: string;
  version: string;
  authorName: string;
  authorUrl: string;
  /** An image sent with `uploadFile`: its id goes in the manifest, the URL shows it. */
  icon: { id: string; url: string } | null;
  endpoint: string;
  /** Checked features, with why the plugin needs each. */
  grants: Partial<Record<GrantFeature, { reason: string }>>;
  commands: PluginCommand[];
  actions: PluginMessageAction[];
}

export function emptyDraft(authorName: string): PluginDraft {
  return {
    id: "", idEdited: false, name: "", description: "", version: "1.0.0", authorName, authorUrl: "",
    icon: null, endpoint: "", grants: { "messages.send": { reason: "" } }, commands: [], actions: [],
  };
}

/** A manifest identifier: lowercase letters, digits, `-` and `_`, starting with a letter. */
export const IDENTIFIER = /^[a-z][a-z0-9_-]*$/;

/** An identifier from free text, e.g. "Placar de fala" → `placar-de-fala`. */
export function slugify(text: string, max = LIMITS.id): string {
  const slug = text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase()
    .replace(/[^a-z0-9]+/g, "-").replace(/^[^a-z]+/, "").slice(0, max).replace(/-+$/, "");
  return slug;
}

/** The next patch version, for a new version of a plugin: 1.2.3 → 1.2.4. */
export function nextVersion(version: string): string {
  const parts = version.split(".").map(Number);
  if (parts.length !== 3 || parts.some(part => !Number.isInteger(part) || part < 0)) return version;
  return `${parts[0]}.${parts[1]}.${parts[2] + 1}`;
}

/** The features the draft declares, in catalog order. */
export function declared(draft: PluginDraft): PluginFeature[] {
  return [
    ...GRANT_FEATURES.filter(feature => draft.grants[feature]),
    ...(draft.commands.length ? ["commands" as const] : []),
    ...(draft.actions.length ? ["ui.messageAction" as const] : []),
  ];
}

export function toManifest(draft: PluginDraft): PluginManifest {
  const features: PluginManifest["features"] = {};
  for (const feature of GRANT_FEATURES) {
    const grant = draft.grants[feature];
    if (grant) features[feature] = grant.reason.trim() ? { reason: grant.reason.trim() } : {};
  }
  if (draft.commands.length) features.commands = draft.commands;
  if (draft.actions.length) features["ui.messageAction"] = draft.actions;
  return {
    manifestVersion: 1,
    id: draft.id,
    name: draft.name.trim(),
    version: draft.version.trim(),
    description: draft.description.trim(),
    author: draft.authorUrl.trim() ? { name: draft.authorName.trim(), url: draft.authorUrl.trim() } : { name: draft.authorName.trim() },
    ...(draft.icon ? { icon: draft.icon.id } : {}),
    endpoint: draft.endpoint.trim(),
    features,
  };
}

/** A plugin the person develops, back in the editor for a new version. */
export function fromPlugin(plugin: OwnPlugin): PluginDraft {
  const { manifest } = plugin;
  const grants: PluginDraft["grants"] = {};
  for (const feature of GRANT_FEATURES) {
    const grant = manifest.features[feature];
    if (grant) grants[feature] = { reason: grant.reason ?? "" };
  }
  return {
    id: manifest.id, idEdited: true, name: manifest.name, description: manifest.description,
    version: nextVersion(manifest.version), authorName: manifest.author.name, authorUrl: manifest.author.url ?? "",
    icon: manifest.icon && plugin.icon ? { id: manifest.icon, url: plugin.icon } : null,
    endpoint: manifest.endpoint, grants,
    commands: manifest.features.commands ?? [], actions: manifest.features["ui.messageAction"] ?? [],
  };
}

/** Initials for a plugin without an icon. */
export function monogram(name: string): string {
  return name.trim().split(/\s+/).filter(Boolean).map(word => word[0]).join("").slice(0, 2).toUpperCase() || "?";
}

const chars = (text: string) => [...text.trim()].length;
const hasControl = (text: string) => [...text].some(char => /\p{Cc}/u.test(char));
const textOk = (text: string, max: number) => chars(text) > 0 && chars(text) <= max && !hasControl(text);

/** Names that never reach the public internet, as the API sees them. */
function publicDomain(host: string): boolean {
  const domain = host.replace(/\.$/, "").toLowerCase();
  if (!domain.includes(".") || /^[\d.]+$/.test(domain) || domain.startsWith("[")) return false;
  return !["localhost", "local", "internal", "lan", "home.arpa", "localdomain"].some(suffix => domain === suffix || domain.endsWith(`.${suffix}`));
}

/** An `https` address with a public domain, as the API accepts. */
export function validHttpsUrl(value: string): boolean {
  try {
    const url = new URL(value.trim());
    return url.protocol === "https:" && publicDomain(url.hostname) && !url.username && !url.password && !url.hash && value.trim().length <= 512;
  } catch { return false; }
}

export interface Problem { step: PluginStep; message: string }

/** What keeps the draft from becoming a valid manifest, by step. */
export function problems(draft: PluginDraft): Problem[] {
  const found: Problem[] = [];
  const add = (step: PluginStep, message: string) => found.push({ step, message });
  if (!textOk(draft.name, LIMITS.name)) add(1, `Dê um nome de 1 a ${LIMITS.name} caracteres.`);
  if (draft.id.length < 3 || draft.id.length > LIMITS.id || !IDENTIFIER.test(draft.id)) {
    add(1, "O identificador deve ter de 3 a 32 letras minúsculas, números, hífens ou sublinhados, começando por uma letra.");
  }
  if (!textOk(draft.description, LIMITS.description)) add(1, `Escreva uma descrição de até ${LIMITS.description} caracteres.`);
  if (!/^\d{1,9}\.\d{1,9}\.\d{1,9}$/.test(draft.version.trim())) add(1, "A versão deve seguir o formato 1.2.3.");
  if (!textOk(draft.authorName, LIMITS.author)) add(1, "Informe quem desenvolve o plugin.");
  if (draft.authorUrl.trim() && !validHttpsUrl(draft.authorUrl)) add(1, "O site de quem desenvolve deve ser um endereço https.");
  for (const feature of GRANT_FEATURES) {
    const reason = draft.grants[feature]?.reason ?? "";
    if (chars(reason) > LIMITS.reason || hasControl(reason)) add(2, `Cada motivo pode ter até ${LIMITS.reason} caracteres.`);
  }
  if (!declared(draft).length) add(2, "Escolha pelo menos uma permissão, um comando ou uma ação.");
  if (draft.commands.length > LIMITS.commands) add(3, `Um plugin pode ter até ${LIMITS.commands} comandos.`);
  if (draft.actions.length > LIMITS.actions) add(3, `Um plugin pode ter até ${LIMITS.actions} ações de mensagem.`);
  if (!validHttpsUrl(draft.endpoint)) add(4, "O endereço do plugin deve ser https, com um domínio público.");
  return found.filter((problem, index) => found.findIndex(other => other.message === problem.message) === index);
}

/** Why a new command can't be added, or null. `option`: the text it asks for, if any. */
export function commandProblem(name: string, description: string, existing: PluginCommand[], option = ""): string | null {
  if (!IDENTIFIER.test(name) || name.length > 32) return "Use até 32 letras minúsculas, números, hífens ou sublinhados, começando por uma letra.";
  if (option && (!IDENTIFIER.test(option) || option.length > 32)) return "Nomeie o texto pedido com letras minúsculas, números, hífens ou sublinhados, como musica.";
  if (existing.some(command => command.name === name)) return "Já existe um comando com esse nome.";
  if (!textOk(description, LIMITS.commandDescription)) return `Descreva o comando em até ${LIMITS.commandDescription} caracteres.`;
  if (existing.length >= LIMITS.commands) return `Um plugin pode ter até ${LIMITS.commands} comandos.`;
  return null;
}

/** Why a new message action can't be added, or null. */
export function actionProblem(label: string, existing: PluginMessageAction[]): string | null {
  const id = slugify(label);
  if (!textOk(label, LIMITS.actionLabel)) return `Use de 1 a ${LIMITS.actionLabel} caracteres.`;
  if (!id) return "Comece o nome da ação com uma letra.";
  if (existing.some(action => action.id === id)) return "Já existe uma ação com esse nome.";
  if (existing.length >= LIMITS.actions) return `Um plugin pode ter até ${LIMITS.actions} ações de mensagem.`;
  return null;
}

const DRAFT_KEY = "noxxie.pluginDraft";

/** The unfinished new plugin, kept on this computer. */
export const savedDraft = {
  get(): PluginDraft | null {
    try {
      const value = localStorage.getItem(DRAFT_KEY);
      return value ? { ...emptyDraft(""), ...JSON.parse(value) as PluginDraft } : null;
    } catch { return null; }
  },
  set(draft: PluginDraft) {
    try { localStorage.setItem(DRAFT_KEY, JSON.stringify(draft)); } catch { /* storage full or blocked */ }
  },
  clear() {
    try { localStorage.removeItem(DRAFT_KEY); } catch { /* storage blocked */ }
  },
};
