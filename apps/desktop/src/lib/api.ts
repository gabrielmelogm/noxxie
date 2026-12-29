import { isNativeErrorCode, nativeErrorMessage } from "./nativeError";
import type {
  Activity, AdminConfig, AdminOverview, AuthSession, Ban, BlockedUser, Channel, ChannelAccess, ChannelCategory, ChannelMove, ChannelMuteEntry, MuteDuration, ChatMessage, DirectConversation, DiscordGuildImport, DiscordGuildOption, DiscordImport, DiscordServer, DiscordStatus,
  FileGallery, ForwardResult, GifChoice, GifPage, GoogleConfig, GoogleLogin, Invite,
  FilterMatch, OwnTimeout, ServerFilter, ServerTimeouts, TimeoutDuration,
  Friends, LinkPreview, MessagePage, Plans, Pricing, ProfileUpdate, ProSource, ProUser, Reaction, ReadState, InviteOptions, RemoteConfig, Report, ReportActions, ReportReason, Role, SearchResults, Server, ServerInvite, ServerMember, User, UserProfile,
} from "@noxxie/shared";
import { errors } from "@/locales/errors";

/** Only the fields sent change; a null color goes back to the default. */
export type RoleChanges = { name?: string; color?: number | null; permissions?: number };

const TOKEN_KEY = "noxxie.session";
const INVITE_KEY = "noxxie.invite";
// Browser builds always use their own origin (Vite proxies /api locally and
// Caddy proxies it in production). Only the native app needs a remote API URL.
const env = (import.meta as ImportMeta & { env: Record<string, string | undefined> }).env;
const native = "__TAURI_INTERNALS__" in window;
const baseUrl = native ? (env.VITE_API_URL || "https://api.noxxie.io/api").replace(/\/$/, "") : "/api";
/** Only links from the web app may trigger the in-app invite flow. */
export function inviteLinkCode(value: string): string | null {
  try {
    const url = new URL(value);
    const site = new URL(native ? (env.VITE_WEB_URL || "https://app.noxxie.io") : window.location.origin);
    if (!["http:", "https:"].includes(url.protocol) || url.origin !== site.origin || url.pathname !== "/") return null;
    return parseInvite(url.searchParams.get("invite") || "");
  } catch { return null; }
}

const invitePreviews = new Map<string, Promise<Invite>>();
/** The most previews kept; the least recently shown go first. */
export const INVITE_PREVIEWS_MAX = 200;
/** Share in-flight and completed previews across messages during this account's session. */
export function cachedInvite(code: string): Promise<Invite> {
  const key = code.toLowerCase();
  let preview = invitePreviews.get(key);
  if (preview) {
    // A Map keeps insertion order: moving it to the end marks it as recent.
    invitePreviews.delete(key);
    invitePreviews.set(key, preview);
  } else {
    preview = api.previewInvite(key).catch(error => {
      // Unknown (404) and expired (410) links stay that way.
      if (!(error instanceof ApiError && [404, 410].includes(error.status)) && invitePreviews.get(key) === preview) {
        invitePreviews.delete(key);
      }
      throw error;
    });
    invitePreviews.set(key, preview);
    for (const oldest of invitePreviews.keys()) {
      if (invitePreviews.size <= INVITE_PREVIEWS_MAX) break;
      invitePreviews.delete(oldest);
    }
  }
  return preview;
}

export function realtimeUrl() {
  const url = new URL(`${baseUrl}/realtime`, window.location.href);
  url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
  return url.href;
}

export class ApiError extends Error {
  /** `code`: set by the API on the refusals the app treats differently; `details`: what else came with it. */
  constructor(message: string, public status: number, public code?: string, public details: Record<string, unknown> = {}) { super(message); }
}

// The session survives closing the app: localStorage persists in the Tauri
// webview and the browser. The server revokes it on logout or expiry.
export const sessionToken = {
  get: () => {
    // Sessions used to live in sessionStorage; carry them over once.
    const legacy = sessionStorage.getItem(TOKEN_KEY);
    if (legacy) {
      localStorage.setItem(TOKEN_KEY, legacy);
      sessionStorage.removeItem(TOKEN_KEY);
    }
    return localStorage.getItem(TOKEN_KEY);
  },
  set: (token: string) => { invitePreviews.clear(); localStorage.setItem(TOKEN_KEY, token); },
  clear: () => {
    invitePreviews.clear();
    localStorage.removeItem(TOKEN_KEY);
    sessionStorage.removeItem(TOKEN_KEY);
  },
};

export function pendingInvite(): string {
  const value = new URL(window.location.href).searchParams.get("invite");
  if (value) sessionStorage.setItem(INVITE_KEY, value);
  return value || sessionStorage.getItem(INVITE_KEY) || "";
}

export function clearPendingInvite() {
  sessionStorage.removeItem(INVITE_KEY);
  const url = new URL(window.location.href);
  url.searchParams.delete("invite");
  window.history.replaceState(null, "", url);
}

export function parseInvite(value: string): string {
  let code = value.trim();
  if (/^https?:\/\//i.test(code)) {
    try { code = new URL(code).searchParams.get("invite") || ""; }
    catch { code = ""; }
  }
  if (!/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(code)) {
    throw new Error(errors.t("invalidInvite"));
  }
  return code;
}

async function request<T>(path: string, options: {
  method?: "POST" | "PUT" | "PATCH" | "DELETE"; body?: unknown; /** Sent as it is, instead of `body`. */ file?: Blob; signal?: AbortSignal; public?: boolean;
} = {}): Promise<T> {
  const token = options.public ? null : sessionToken.get();
  const timeout = AbortSignal.timeout(options.file ? 60_000 : 20_000);
  let response: Response;
  try {
    response = await fetch(`${baseUrl}${path}`, {
      method: options.method || "GET",
      headers: {
        ...(options.body !== undefined ? { "Content-Type": "application/json" } : {}),
        ...(options.file ? { "Content-Type": options.file.type } : {}),
        ...(token ? { Authorization: `Bearer ${token}` } : {}),
      },
      body: options.file ?? (options.body !== undefined ? JSON.stringify(options.body) : undefined),
      signal: options.signal ? AbortSignal.any([options.signal, timeout]) : timeout,
    });
  } catch (error) {
    if (options.signal?.aborted) throw error;
    throw new Error(errors.t("connectionFailed"));
  }
  if (!response.ok) {
    const data = await response.json().catch(() => null) as { error?: string; code?: string } | null;
    // New terms were published while the app was open: ask for them.
    if (data?.code === "terms_required") window.dispatchEvent(new Event("noxxie:terms-required"));
    if (response.status === 401 && token && token === sessionToken.get()) {
      sessionToken.clear();
      window.dispatchEvent(new Event("noxxie:session-expired"));
    }
    throw new ApiError(data?.error || errors.t("operationFailedRetry"), response.status, data?.code, data ?? undefined);
  }
  if (response.status === 204) return undefined as T;
  return response.json() as Promise<T>;
}

export const api = {
  googleConfig: () => request<GoogleConfig>("/auth/google/config", { public: true }),
  googleLogin: (input: GoogleLogin) => request<AuthSession>("/auth/google", { method: "POST", body: input, public: true }),
  discordAuthConfig: () => request<{ enabled: boolean }>("/auth/discord/config", { public: true }),
  discordAuthStart: (input: { platform: "desktop"; port: number; state: string } | { platform: "web"; state: string; challenge: string }) =>
    request<{ url: string }>("/auth/discord/start", { method: "POST", body: input, public: true }),
  discordLogin: (ticket: string, verifier?: string) =>
    request<AuthSession>("/auth/discord", { method: "POST", body: { ticket, verifier }, public: true }),
  me: (signal?: AbortSignal) => request<User>("/me", { signal }),
  updateProfile: (changes: ProfileUpdate) => request<User>("/me", { method: "PATCH", body: changes }),
  /** The profile photo, already cropped in a square. */
  uploadAvatar: (photo: Blob) => request<User>("/me/avatar", { method: "PUT", file: photo }),
  /** Back to the initials, wherever the photo came from. */
  removeAvatar: () => request<User>("/me/avatar", { method: "DELETE" }),
  /** Turns Pro on for free while the app is in beta; answers with the account. */
  startProTrial: () => request<User>("/me/pro/trial", { method: "POST" }),
  /** The remote configuration: the limits of each plan and the price of Pro. */
  config: (signal?: AbortSignal) => request<RemoteConfig>("/config", { signal }),
  /** Administrators only, like everything under /admin. */
  adminConfig: (signal?: AbortSignal) => request<AdminConfig>("/admin/config", { signal }),
  saveAdminPlans: (plans: Plans) => request<AdminConfig>("/admin/config/plans", { method: "PUT", body: plans }),
  saveAdminPricing: (pricing: Pricing) => request<AdminConfig>("/admin/config/pricing", { method: "PUT", body: pricing }),
  /** The app's numbers. */
  adminOverview: (signal?: AbortSignal) => request<AdminOverview>("/admin/overview", { signal }),
  /** Accounts with `q` in the name or as the whole e-mail; without it, everyone granted Pro. `source` keeps those who got Pro that way. */
  adminUsers: ({ q, source }: { q?: string; source?: ProSource } = {}, signal?: AbortSignal) => {
    const params = new URLSearchParams({ ...(q ? { q } : {}), ...(source ? { source } : {}) }).toString();
    return request<ProUser[]>(`/admin/users${params ? `?${params}` : ""}`, { signal });
  },
  /** Grants Pro until `until` (ISO), or with no end date. Only administrators see `reason`; null leaves none. */
  grantPro: (userId: string, until: string | null, reason: string | null) =>
    request<ProUser>(`/admin/users/${encodeURIComponent(userId)}/pro`, { method: "PUT", body: { until, reason } }),
  revokePro: (userId: string) => request<ProUser>(`/admin/users/${encodeURIComponent(userId)}/pro`, { method: "DELETE" }),
  /** Records that the person accepted this version of the terms; answers with the account. */
  acceptTerms: (version: string) => request<User>("/me/terms", { method: "POST", body: { version } }),
  /** Reports waiting for an answer, oldest first, or the answered ones. */
  adminReports: (resolved: boolean, signal?: AbortSignal) =>
    request<Report[]>(`/admin/reports${resolved ? "?resolved=true" : ""}`, { signal }),
  /** With no action, archives the report. */
  resolveReport: (id: string, actions: ReportActions) =>
    request<void>(`/admin/reports/${id}/resolve`, { method: "POST", body: actions }),
  /** Back to the open ones; what was removed or banned stays so. */
  reopenReport: (id: string) => request<void>(`/admin/reports/${id}/reopen`, { method: "POST" }),
  /** Lets a suspended account sign in again. */
  unsuspend: (userId: string) => request<void>(`/admin/users/${encodeURIComponent(userId)}/suspension`, { method: "DELETE" }),
  /** Everything kept about the account, to save as a JSON file. */
  exportData: () => request<Record<string, unknown>>("/me/export"),
  /** Deletes the account for good; refused while it owns a server with other people. */
  deleteAccount: () => request<void>("/me", { method: "DELETE" }),
  search: (q: string, before?: string, signal?: AbortSignal) =>
    request<SearchResults>(`/search?${new URLSearchParams(before ? { q, before } : { q })}`, { signal }),
  /** The next page of the direct messages found, apart from the servers' ones. */
  searchDirect: (q: string, beforeDirect: string, signal?: AbortSignal) =>
    request<SearchResults>(`/search?${new URLSearchParams({ q, beforeDirect })}`, { signal }),
  logout: () => request<void>("/auth/logout", { method: "POST" }),
  servers: (signal?: AbortSignal) => request<Server[]>("/servers", { signal }),
  createServer: (name: string) => request<Invite>("/servers", { method: "POST", body: { name } }),
  /** A link to share: the user's own invite that still works, or a new one. */
  invite: (serverId: string) => request<Invite>(`/servers/${serverId}/invite`),
  /** Working invites, newest first: all of them with Gerenciar servidor, otherwise the user's own. */
  invites: (serverId: string, signal?: AbortSignal) => request<ServerInvite[]>(`/servers/${serverId}/invites`, { signal }),
  /** A new invite; by default valid for 30 days with no use limit. */
  createInvite: (serverId: string, options: InviteOptions = {}) =>
    request<ServerInvite>(`/servers/${serverId}/invites`, { method: "POST", body: options }),
  /** The author revokes their own; Gerenciar servidor revokes anyone's. */
  revokeInvite: (serverId: string, code: string) =>
    request<void>(`/servers/${serverId}/invites/${encodeURIComponent(code)}`, { method: "DELETE" }),
  previewInvite: (code: string) => request<Invite>(`/invites/${encodeURIComponent(code)}`),
  join: (code: string) => request<Server>(`/invites/${encodeURIComponent(code)}/join`, { method: "POST" }),
  /**
   * Changes the name, description or icon (Gerenciar servidor). `icon` is the
   * id of an image sent with `uploadFile`, or null to remove it.
   */
  updateServer: (serverId: string, changes: { name?: string; description?: string; icon?: string | null }) =>
    request<Server>(`/servers/${serverId}`, { method: "PATCH", body: changes }),
  /** The owner deletes the server for everyone. */
  deleteServer: (serverId: string) => request<void>(`/servers/${serverId}`, { method: "DELETE" }),
  /**
   * The user leaves the server. The owner names who takes it over; `silent`
   * skips the notice in the server's first text channel.
   */
  leaveServer: (serverId: string, options: { newOwnerId?: string; silent: boolean }) =>
    request<void>(`/servers/${serverId}/leave`, { method: "POST", body: options }),
  members: (serverId: string, signal?: AbortSignal) => request<ServerMember[]>(`/servers/${serverId}/members`, { signal }),
  /** The server's roles, highest first; @everyone is last. */
  roles: (serverId: string, signal?: AbortSignal) => request<Role[]>(`/servers/${serverId}/roles`, { signal }),
  createRole: (serverId: string, role: RoleChanges = {}) => request<Role>(`/servers/${serverId}/roles`, { method: "POST", body: role }),
  updateRole: (serverId: string, roleId: string, changes: RoleChanges) =>
    request<Role>(`/servers/${serverId}/roles/${roleId}`, { method: "PATCH", body: changes }),
  deleteRole: (serverId: string, roleId: string) => request<void>(`/servers/${serverId}/roles/${roleId}`, { method: "DELETE" }),
  /** Every role but @everyone, highest first. */
  reorderRoles: (serverId: string, ids: string[]) => request<Role[]>(`/servers/${serverId}/roles`, { method: "PUT", body: { ids } }),
  /** Gives or takes away a member's role. */
  assignRole: (serverId: string, userId: string, roleId: string, give: boolean) =>
    request<ServerMember>(`/servers/${serverId}/members/${userId}/roles/${roleId}`, { method: give ? "PUT" : "DELETE" }),
  bans: (serverId: string, signal?: AbortSignal) => request<Ban[]>(`/servers/${serverId}/bans`, { signal }),
  ban: (serverId: string, userId: string, reason = "") =>
    request<void>(`/servers/${serverId}/bans/${userId}`, { method: "PUT", body: { reason } }),
  unban: (serverId: string, userId: string) => request<void>(`/servers/${serverId}/bans/${userId}`, { method: "DELETE" }),
  /** The server's own list of refused words and sites (Gerenciar servidor). */
  serverFilter: (serverId: string, signal?: AbortSignal) => request<ServerFilter>(`/servers/${serverId}/filter`, { signal }),
  saveServerFilter: (serverId: string, filter: ServerFilter) =>
    request<ServerFilter>(`/servers/${serverId}/filter`, { method: "PUT", body: filter }),
  /** What these lists, saved or not, would refuse in a message. */
  testServerFilter: (serverId: string, test: { content: string; words: string[]; links: string[] }, signal?: AbortSignal) =>
    request<{ matches: FilterMatch[] }>(`/servers/${serverId}/filter/test`, { method: "POST", body: test, signal }),
  /** The user's own timeouts, in every server. */
  ownTimeouts: (signal?: AbortSignal) => request<OwnTimeout[]>("/me/timeouts", { signal }),
  /** The server's timeouts (Dar castigo). */
  timeouts: (serverId: string, signal?: AbortSignal) => request<ServerTimeouts>(`/servers/${serverId}/timeouts`, { signal }),
  giveTimeout: (serverId: string, userId: string, durationSeconds: TimeoutDuration, reason: string) =>
    request<OwnTimeout>(`/servers/${serverId}/timeouts/${userId}`, { method: "PUT", body: { durationSeconds, reason } }),
  endTimeout: (serverId: string, userId: string) => request<void>(`/servers/${serverId}/timeouts/${userId}`, { method: "DELETE" }),
  channels: (serverId: string, signal?: AbortSignal) => request<Channel[]>(`/servers/${serverId}/channels`, { signal }),
  /** `access`: a private channel, seen by the owner, these roles and people (and whoever creates it). */
  createChannel: (serverId: string, name: string, type: Channel["type"] = "text", access?: Omit<ChannelAccess, "private">, categoryId?: string) =>
    request<Channel>(`/servers/${serverId}/channels`, { method: "POST", body: { name, type, ...(access ? { private: true, ...access } : {}), ...(categoryId ? { categoryId } : {}) } }),
  /** The categories the user sees, in order. */
  categories: (serverId: string, signal?: AbortSignal) => request<ChannelCategory[]>(`/servers/${serverId}/categories`, { signal }),
  createCategory: (serverId: string, name: string, access: ChannelAccess) =>
    request<ChannelCategory>(`/servers/${serverId}/categories`, { method: "POST", body: { name, ...access } }),
  /** Only what is sent changes; a new access also goes to the category's channels. */
  updateCategory: (categoryId: string, changes: { name?: string; access?: ChannelAccess }) =>
    request<ChannelCategory>(`/categories/${categoryId}`, { method: "PATCH", body: changes }),
  categoryAccess: (categoryId: string, signal?: AbortSignal) => request<ChannelAccess>(`/categories/${categoryId}/access`, { signal }),
  /** Deletes the category; its channels stay without one, or go with it. */
  deleteCategory: (categoryId: string, channels: "keep" | "delete") =>
    request<void>(`/categories/${categoryId}?channels=${channels}`, { method: "DELETE" }),
  /** Closes or opens a category for the user, on all their devices. */
  collapseCategory: (categoryId: string, collapsed: boolean) =>
    request<void>(`/categories/${categoryId}/collapse`, { method: collapsed ? "PUT" : "DELETE" }),
  moveChannel: (serverId: string, move: ChannelMove) => request<void>(`/servers/${serverId}/channels/move`, { method: "POST", body: move }),
  /** Who sees the channel; anyone who sees it may ask. */
  channelAccess: (channelId: string, signal?: AbortSignal) => request<ChannelAccess>(`/channels/${channelId}/access`, { signal }),
  /** Makes the channel private or public and chooses who sees it (Gerenciar canais). */
  setChannelAccess: (channelId: string, access: ChannelAccess) =>
    request<ChannelAccess>(`/channels/${channelId}/access`, { method: "PUT", body: access }),
  /** Silences the channel's notifications for the user, on every device. */
  muteChannel: (channelId: string, duration: MuteDuration) =>
    request<ChannelMuteEntry>(`/channels/${channelId}/mute`, { method: "PUT", body: { duration } }),
  unmuteChannel: (channelId: string) => request<void>(`/channels/${channelId}/mute`, { method: "DELETE" }),
  /** The channels the user silenced, in all their servers. */
  mutes: (signal?: AbortSignal) => request<ChannelMuteEntry[]>("/mutes", { signal }),
  renameChannel: (channelId: string, name: string) => request<Channel>(`/channels/${channelId}`, { method: "PATCH", body: { name } }),
  deleteChannel: (channelId: string) => request<void>(`/channels/${channelId}`, { method: "DELETE" }),
  messages: (channelId: string, cursor: { before?: string; after?: string } = {}, signal?: AbortSignal) =>
    request<MessagePage>(`/channels/${channelId}/messages?${new URLSearchParams(cursor)}`, { signal }),
  /** `files`: ids from `uploadFile`, sent with the text (which may then be empty). `replyTo`: the message it answers. `linkPreview` false: without the link's preview. */
  sendMessage: (channelId: string, clientId: string, content: string, gif?: GifChoice, files?: string[], replyTo?: string, linkPreview?: false) =>
    request<ChatMessage>(`/channels/${channelId}/messages`, {
      method: "POST",
      body: { clientId, content, ...(gif ? { gif } : {}), ...(files?.length ? { files } : {}), ...(replyTo ? { replyTo } : {}),
        ...(linkPreview === false ? { linkPreview } : {}) },
    }),
  /** Copies a message to other channels and conversations; each destination answers on its own. */
  forwardMessage: (channelId: string, messageId: string, destinations: { channelId: string; clientId: string }[], comment: string) =>
    request<{ results: ForwardResult[] }>(`/channels/${channelId}/messages/${messageId}/forward`, { method: "POST", body: { destinations, comment } }),
  /** The preview a link will have in a message, to show while it is being written. */
  linkPreview: (url: string, signal?: AbortSignal) => request<LinkPreview>(`/link-preview?${new URLSearchParams({ url })}`, { signal }),
  /** The author changes the text (mentions as `<@id>`). */
  editMessage: (channelId: string, messageId: string, content: string) =>
    request<ChatMessage>(`/channels/${channelId}/messages/${messageId}`, { method: "PATCH", body: { content } }),
  /** The author, or someone with Gerenciar mensagens, deletes the message for everyone. */
  deleteMessage: (channelId: string, messageId: string) =>
    request<void>(`/channels/${channelId}/messages/${messageId}`, { method: "DELETE" }),
  reportMessage: (channelId: string, messageId: string, reason: ReportReason, details: string) =>
    request<void>(`/channels/${channelId}/messages/${messageId}/report`, { method: "POST", body: { reason, details } }),
  reportUser: (userId: string, reason: ReportReason, details: string) =>
    request<void>(`/users/${encodeURIComponent(userId)}/report`, { method: "POST", body: { reason, details } }),
  /** Adds or removes the user's reaction; returns the message's reactions. */
  react: (channelId: string, messageId: string, emoji: string, add: boolean) =>
    request<Reaction[]>(`/channels/${channelId}/messages/${messageId}/reactions/${encodeURIComponent(emoji)}`, { method: add ? "PUT" : "DELETE" }),
  /** Pins or unpins the message (Fixar or Gerenciar mensagens in a server; anyone in a DM); returns it. */
  pin: (channelId: string, messageId: string, pinned: boolean) =>
    request<ChatMessage>(`/channels/${channelId}/messages/${messageId}/pin`, { method: pinned ? "PUT" : "DELETE" }),
  /** The channel's pinned messages, most recently pinned first. */
  pins: (channelId: string, signal?: AbortSignal) => request<ChatMessage[]>(`/channels/${channelId}/pins`, { signal }),
  /** The files the user sent and the space they take. */
  files: (signal?: AbortSignal) => request<FileGallery>("/files", { signal }),
  /** Deletes one of the user's files, freeing its space. */
  deleteFile: (id: string) => request<void>(`/files/${id}`, { method: "DELETE" }),
  /** GIFs from Klipy, through the API (which holds the key): trending without `q`. */
  gifs: (q: string, page = 1, signal?: AbortSignal) =>
    request<GifPage>(`/gifs?${new URLSearchParams(q ? { q, page: String(page) } : { page: String(page) })}`, { signal }),
  reads: (signal?: AbortSignal) => request<ReadState[]>("/reads", { signal }),
  markRead: (channelId: string, messageId: string) =>
    request<{ channelId: string; lastReadId: string }>(`/channels/${channelId}/read`, { method: "POST", body: { messageId } }),
  dms: (signal?: AbortSignal) => request<DirectConversation[]>("/dms", { signal }),
  openDm: (userId: string) => request<DirectConversation>("/dms", { method: "POST", body: { userId } }),
  friends: (signal?: AbortSignal) => request<Friends>("/friends", { signal }),
  /** Sends a request, or accepts theirs when they had already asked. */
  addFriend: (userId: string) => request<{ status: "outgoing" | "friends" }>("/friends/requests", { method: "POST", body: { userId } }),
  acceptFriend: (userId: string) => request<{ status: "friends" }>(`/friends/requests/${userId}/accept`, { method: "POST" }),
  /** Declines or cancels a request, or ends a friendship. */
  removeFriend: (userId: string) => request<void>(`/friends/${userId}`, { method: "DELETE" }),
  /** Who the user blocked, most recent first. */
  blocks: (signal?: AbortSignal) => request<BlockedUser[]>("/blocks", { signal }),
  /** Also ends the friendship or request between them. */
  block: (userId: string) => request<void>(`/blocks/${encodeURIComponent(userId)}`, { method: "PUT" }),
  unblock: (userId: string) => request<void>(`/blocks/${encodeURIComponent(userId)}`, { method: "DELETE" }),
  profile: (userId: string, signal?: AbortSignal) => request<UserProfile>(`/users/${userId}/profile`, { signal }),
  voiceConfig: () => request<{ iceServers: RTCIceServer[] }>("/voice/config"),
  /** Silences someone in the server's voice rooms (needs "Silenciar membros"), or lifts it. */
  voiceMute: (channelId: string, userId: string, muted: boolean) =>
    request<void>(`/channels/${channelId}/voice/${userId}/mute`, { method: muted ? "PUT" : "DELETE" }),
  /** Puts a voice room in table mode, or back to the grid, for everyone (needs "Gerenciar canais"). */
  setTableMode: (channelId: string, on: boolean) =>
    request<Channel>(`/channels/${channelId}/table-mode`, { method: on ? "PUT" : "DELETE" }),
  /** Moves someone from this voice room to another one of the server (needs "Mover membros"). */
  voiceMove: (channelId: string, userId: string, to: string) =>
    request<void>(`/channels/${channelId}/voice/${userId}/move`, { method: "POST", body: { channelId: to } }),
  /** Takes someone out of the call (needs "Mover membros"). */
  voiceDisconnect: (channelId: string, userId: string) =>
    request<void>(`/channels/${channelId}/voice/${userId}`, { method: "DELETE" }),
  activities: (signal?: AbortSignal) => request<Record<string, Activity>>("/activities", { signal }),
  discord: (signal?: AbortSignal) => request<DiscordStatus>("/discord", { signal }),
  linkDiscord: () => request<{ url: string }>("/discord/link", { method: "POST" }),
  updateDiscord: (changes: { shareActivity?: boolean; useAvatar?: boolean }) => request<void>("/discord/account", { method: "PATCH", body: changes }),
  /** The answer, after signing in with Discord, about what the integration may use. */
  discordConsent: (choices: { useAvatar: boolean; shareActivity: boolean }) => request<void>("/discord/consent", { method: "POST", body: choices }),
  discordGuilds: (signal?: AbortSignal) => request<DiscordGuildOption[]>("/discord/guilds", { signal }),
  importDiscordGuild: (guildId: string) => request<DiscordGuildImport>(`/discord/guilds/${encodeURIComponent(guildId)}/import`, { method: "POST" }),
  unlinkDiscord: () => request<void>("/discord/account", { method: "DELETE" }),
  serverDiscord: (serverId: string, signal?: AbortSignal) => request<DiscordServer>(`/servers/${serverId}/discord`, { signal }),
  installDiscord: (serverId: string) => request<{ url: string }>(`/servers/${serverId}/discord/install`, { method: "POST" }),
  unlinkGuild: (serverId: string, guildId: string) => request<void>(`/servers/${serverId}/discord/guilds/${encodeURIComponent(guildId)}`, { method: "DELETE" }),
  importDiscord: (serverId: string, guildId: string, channelId: string) =>
    request<DiscordImport>(`/servers/${serverId}/discord/imports`, { method: "POST", body: { guildId, channelId } }),
  retryDiscord: (channelId: string) => request<DiscordImport>(`/discord/imports/${channelId}/retry`, { method: "POST" }),
  finishDiscord: (channelId: string) => request<DiscordImport>(`/discord/imports/${channelId}/finish`, { method: "POST" }),
};

/** The instance the app talks to, as people know it (`api.noxxie.io`, `localhost:1420`). */
export function apiHost() {
  return new URL(baseUrl, window.location.href).host;
}

/** Absolute URL of an API path such as `/files`. */
export function apiUrl(path: string) {
  return new URL(`${baseUrl}${path}`, window.location.href).href;
}

/** Files kept by the API come as `/api/files/...`; other URLs are absolute. */
export function mediaUrl(url: string) {
  return url.startsWith("/api/") ? new URL(`${baseUrl}${url.slice(4)}`, window.location.href).href : url;
}

export function message(error: unknown) {
  if (error instanceof Error) return error.message;
  // Native commands (src-tauri) reject with a code, translated here.
  if (isNativeErrorCode(error)) return nativeErrorMessage(error);
  return errors.t("operationFailed");
}
