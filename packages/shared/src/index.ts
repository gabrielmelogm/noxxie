/** IPC contracts. Keep in sync with src-tauri/src/audio.rs. */
export interface AudioDevice {
  id: string;
  name: string;
  isDefault: boolean;
}

export interface AudioDevices {
  inputs: AudioDevice[];
  outputs: AudioDevice[];
}

export interface AudioStatus {
  sequence: number;
  inputActive: boolean;
  outputActive: boolean;
  peak: number;
  recordedSeconds: number;
  recordingReady: boolean;
  sampleRate: number | null;
  error: string | null;
}

export type AudioAction =
  | { type: "startMicrophone"; deviceId: string }
  | { type: "stopMicrophone" }
  | { type: "playTone"; deviceId: string; volume: number }
  | { type: "playRecording"; deviceId: string; volume: number }
  | { type: "stopOutput" }
  | { type: "stopAll" }
  | { type: "discardRecording" };

export const MAX_RECORDING_SECONDS = 10;

export const INITIAL_AUDIO_STATUS: AudioStatus = {
  sequence: 0,
  inputActive: false,
  outputActive: false,
  peak: 0,
  recordedSeconds: 0,
  recordingReady: false,
  sampleRate: null,
  error: null,
};

/** Native camera (Linux). Keep in sync with packages/video-engine/src/linux.rs. */
export interface CameraDevice {
  id: string;
  name: string;
}

export interface CameraInfo {
  deviceId: string;
  width: number;
  height: number;
  frameRate: number;
  passthrough: boolean;
}

/** Native screen capture (Windows and Linux). Keep in sync with packages/video-engine/src/screen.rs. */
export type ScreenSourceKind = "monitor" | "window" | "virtual" | "unknown";

export interface ScreenRequest {
  /** Larger sources are scaled down to fit, keeping their aspect ratio. */
  maxWidth: number;
  maxHeight: number;
  /** Upper bound; an unchanged screen sends fewer frames. */
  frameRate: number;
  cursor: boolean;
}

export interface ScreenInfo {
  source: ScreenSourceKind;
  /** Native size of the shared source; 0 when the system does not report it. */
  width: number;
  height: number;
  maxWidth: number;
  maxHeight: number;
  frameRate: number;
  cursor: boolean;
  /** Where a shared monitor sits on the desktop, in logical pixels; absent when unknown. */
  position?: [number, number];
}

/** Banner colors from the design system palette. */
export type BannerColor = "brand" | "green" | "amber" | "red" | "graphite";

export interface User {
  id: string;
  /** Only on your own account (sign-in, /me): never sent about other people. */
  email?: string;
  name: string;
  /** Profile fields; absent from older servers. */
  pronouns?: string;
  bio?: string;
  banner?: BannerColor;
  /**
   * Profile photo URL (from Google or Discord, or a GIF from Klipy), or null for
   * initials. A photo the person sent is a path of the API (`/api/files/...`).
   */
  avatar?: string | null;
  /** The account the photo follows, `gif` for a GIF from Klipy or `upload` for a photo the person sent. */
  avatarSource?: "google" | "discord" | "gif" | "upload" | null;
  /** Only on your own account: the cloud space your sent photo takes, or null for any other photo. */
  avatarBytes?: number | null;
  /** Still frame of a GIF avatar, shown when the user prefers reduced motion. */
  avatarStill?: string | null;
  /** A GIF from Klipy shown as the banner, over the banner color. */
  bannerGif?: string | null;
  bannerStill?: string | null;
  /** Discord username of an author known only from imported Discord messages. */
  discord?: string;
  /** Only on your own account: the interface language, or null to follow the system. */
  language?: Language | null;
  /** Shows the "Pro" badge: the person is Pro and chose to show it. Absent otherwise. */
  pro?: boolean;
  /** Only on your own account: the plan in effect (expired Pro is back to free). Absent from older servers. */
  plan?: PlanName;
  /** Only on your own account: when Pro ends (ISO), or null with no end date. */
  proUntil?: string | null;
  /** Only on your own account: show the "Pro" badge on the profile while Pro. */
  showProBadge?: boolean;
  /** Only on your own account: closed the explanation of the table mode for good. Absent from older servers. */
  tableTipHidden?: boolean;
  /** Only on your own account: may open the administration page. */
  admin?: boolean;
  /** Only on your own account: the limits of the plan in effect. Absent from older servers: no limits. */
  limits?: PlanLimits;
  /** Only on your own account: since when Pro is on (ISO), or null. Present only while Pro. */
  proSince?: string | null;
  /** Only on your own account: how Pro was given (the beta's free Pro or an administrator), or null. Present only while Pro. */
  proSource?: ProSource | null;
  /**
   * Where the "Pro" badge shows. On other people, sent only with `pro`; on your own
   * account, always. Absent from older servers: the badge shows on the profile only.
   */
  proBadgeIn?: ProBadgePlace[];
  /** Only on your own account: the terms in force still wait to be accepted. Absent from older servers. */
  termsPending?: boolean;
  /** Only on your own account: the version of the terms in force. */
  termsVersion?: string;
}

/** How an account got Pro: free during the beta, or granted by an administrator. */
export type ProSource = "beta" | "admin";

/** Places where the "Pro" badge may show. */
export type ProBadgePlace = "profile" | "messages" | "members";

/** The price of Pro, from the remote configuration (`app_config`). */
export interface Pricing {
  /** In cents of `currency` (1 to 100000). */
  priceCents: number;
  currency: "BRL";
  /** How long each payment lasts (1 to 365 days). */
  periodDays: number;
  /** Whether people can subscribe in the app; false while there is no payment. */
  checkoutAvailable: boolean;
  /** Whether anyone may turn Pro on for free while the app is in beta (`POST /me/pro/trial`). */
  betaFree: boolean;
}

/** The remote configuration everyone signed in can read (`GET /config`). */
export interface RemoteConfig {
  plans: Plans;
  pricing: Pricing;
}

export type PlanName = "free" | "pro";

/** What a plan allows; the values come from the remote configuration (`app_config`). */
export interface PlanLimits {
  /** Tallest screen share (360p, 720p or 1080p). */
  screenMaxHeight: 360 | 720 | 1080;
  screenMaxFps: 30 | 60;
  /** Space in the cloud gallery, in bytes (up to 100 GB). */
  storageBytes: number;
  /** People in a voice room of a server the person owns (2 to 25). */
  roomCapacity: number;
  /** Screens shared at once in such a room (1 to `roomCapacity`). */
  roomScreens: number;
}

export interface Plans {
  free: PlanLimits;
  pro: PlanLimits;
}

/** The remote configuration as the administration page edits it. */
export interface AdminConfig {
  plans: Plans;
  pricing: Pricing;
  /** Last saved (ISO), or null while the defaults are in use. */
  updatedAt: string | null;
}

/** People signing up, per calendar month, for the administration page. */
export interface AdminSignups {
  /** The current month ("2026-12"). */
  month: string;
  current: number;
  /** The whole month before. */
  previous: number;
  /** The month before, up to the same day as today. */
  previousToDate: number;
  /** New accounts per day, from day 1 to today. */
  currentDaily: number[];
  /** New accounts per day of the whole month before. */
  previousDaily: number[];
}

/** The numbers of the app (`GET /admin/overview`): only counts, nothing about anyone. */
export interface AdminOverview {
  users: { total: number; free: number; pro: number; proBeta: number; proAdmin: number };
  online: number;
  inVoice: number;
  signups: AdminSignups;
  /** `capacityBytes` is the size of the bucket's plan; null when it could not be read. */
  storage: { usedBytes: number; capacityBytes: number | null; attachmentsBytes: number; avatarsBytes: number; otherBytes: number };
  /** `oldestAt`: the open report waiting the longest. */
  reports: { open: number; resolved: number; oldestAt: string | null };
  updatedAt: string;
}

/** An account as the administration page lists it: never with the e-mail. */
export interface ProUser {
  id: string;
  name: string;
  avatar: string | null;
  /** The plan in effect, the end date considered. */
  plan: PlanName;
  /** Pro was granted (it may have expired). */
  pro: boolean;
  proUntil: string | null;
  /** Since when Pro is on (ISO), or null. */
  proSince: string | null;
  /** How Pro was given, or null without Pro. Absent from older servers. */
  proSource?: ProSource | null;
  /** Why an administrator gave it; only administrators see it. */
  proReason?: string | null;
  /** When the account was created: tells apart people with the same name. */
  createdAt: string;
}

/** Languages the app is translated into. */
export type Language = "pt-BR" | "en" | "es";

export type ActivityKind = "playing" | "streaming" | "listening" | "watching" | "competing";

/** What a user is doing right now, e.g. playing a game. */
export interface Activity {
  kind: ActivityKind;
  name: string;
  details: string | null;
  state: string | null;
  startedAt: string | null;
  /** Thumbnail (album cover, game art or app icon); absent from older servers. */
  image?: string | null;
  /** Tooltip of the thumbnail, e.g. the album name. */
  imageText?: string | null;
  /** Where it came from; Discord is the only source for now. */
  source: "discord";
}

export interface DiscordAccount {
  id: string;
  username: string;
  displayName: string | null;
  avatar: string | null;
  shareActivity: boolean;
  /** The profile photo is the Discord one. Absent from older servers. */
  useAvatar?: boolean;
  /** Signed in with Discord and not yet asked what the integration may use. */
  consentPending?: boolean;
  /** Discord servers can be listed (and imported) with this account. */
  canListGuilds?: boolean;
  /** The bot saw this account in a Discord server it is in. */
  presenceSeen: boolean;
}

/** A Discord server the user manages, which they may import. */
export interface DiscordGuildOption {
  id: string;
  name: string;
  icon: string | null;
  /** The bot is already there: the channels come right away. */
  botInstalled: boolean;
  /** Already imported into this noxxie server. */
  importedServerId: string | null;
}

export interface DiscordGuildImport {
  server: Invite;
  /** Open to add the bot to the Discord server; the channels come after. */
  installUrl: string | null;
  channels: number;
  /** The server was created but its channels could not be read. */
  warning: string | null;
}

export interface DiscordStatus {
  /** The integration is configured on the API. */
  enabled: boolean;
  /** The bot is receiving Discord presences right now. */
  presence: boolean;
  account: DiscordAccount | null;
  /** Discord application used for the desktop app's Rich Presence. */
  clientId?: string | null;
}

export interface DiscordImport {
  channelId: string;
  serverId: string;
  guildId: string;
  discordChannelId: string;
  discordChannelName: string;
  /** `history` while importing; `done` once the channel belongs to noxxie. */
  phase: "history" | "done";
  status: "queued" | "running" | "idle" | "error";
  imported: number;
  error: string | null;
  syncedAt: string | null;
}

export interface DiscordChannel {
  id: string;
  name: string;
  category: string | null;
  /** The bot can view the channel and read its history. */
  readable: boolean;
  import: DiscordImport | null;
  /** Empty channel of the server with this name: the history goes there. */
  target?: string | null;
}

export interface DiscordGuild {
  id: string;
  name: string;
  icon: string | null;
  available: boolean;
  error: string | null;
  channels: DiscordChannel[];
}

export interface DiscordServer {
  /** Message Content intent of the bot; null when unknown. */
  messageContent: boolean | null;
  guilds: DiscordGuild[];
  imports: DiscordImport[];
}

/** A file attached to a message: media imported from Discord, or a GIF from Klipy. */
export interface Attachment {
  id: string;
  filename: string;
  /** `/api/files/...` for files kept by the API (resolve with `mediaUrl`). */
  url: string;
  /** Could not be copied from Discord: the link may no longer open. */
  unavailable?: boolean;
  size: number;
  contentType: string | null;
  width: number | null;
  height: number | null;
  /** `klipy` for a GIF sent from the picker. */
  provider?: "klipy";
  /** Still frame of an animated image, for reduced motion. */
  still?: string | null;
  /** The sender deleted the file from their gallery: only the name is left. */
  deleted?: boolean;
}

/** A file the user sent, kept in their space in the cloud. */
export interface CloudFile {
  id: string;
  name: string;
  /** `/api/files/...` (resolve with `mediaUrl`). */
  url: string;
  size: number;
  contentType: string;
  width: number | null;
  height: number | null;
  createdAt: string;
}

/** Everything the user sent, and how much of their space it takes. */
export interface FileGallery {
  files: CloudFile[];
  used: number;
  quota: number;
  maxFileSize: number;
}

/** A GIF in the Klipy picker. */
export interface Gif {
  id: string;
  slug: string;
  title: string;
  /** Animated, for messages and the preview. */
  url: string;
  /** Animated and small, for the picker grid. */
  thumbnail: string;
  /** Still frame, for reduced motion. */
  still: string | null;
  width: number;
  height: number;
}

export interface GifPage {
  results: Gif[];
  page: number;
  hasNext: boolean;
}

/** A GIF chosen in the picker, as the API keeps it. */
export type GifChoice = Pick<Gif, "slug" | "title" | "url" | "still" | "width" | "height">;

export type ProfileUpdate = Partial<Pick<User, "name" | "pronouns" | "bio" | "banner" | "language" | "showProBadge" | "proBadgeIn" | "tableTipHidden">> & {
  /** A GIF as the photo, or null to remove it. */
  avatarGif?: GifChoice | null;
  /** A GIF as the banner, or null to go back to the color. */
  bannerGif?: GifChoice | null;
};

export interface ChannelHit {
  id: string;
  serverId: string;
  serverName: string;
  name: string;
  type: Channel["type"];
}

export interface MessageHit {
  id: string;
  channelId: string;
  channelName: string;
  serverId: string;
  serverName: string;
  author: User;
  content: string;
  createdAt: string;
  /** People mentioned as `<@id>` in the text. */
  mentions?: User[];
  moderated?: Moderated | null;
}

export interface SearchResults {
  channels: ChannelHit[];
  people: User[];
  messages: MessageHit[];
  /** Pass as `before` for older messages; null on the last page. */
  nextCursor: string | null;
  /** Messages of the user's own conversations. Absent on older servers. */
  directMessages?: DirectMessageHit[];
  /** Pass as `beforeDirect` for older direct messages; null on the last page. */
  nextDirectCursor?: string | null;
}

/** A message found in a direct conversation. */
export interface DirectMessageHit {
  id: string;
  channelId: string;
  /** The other person of the conversation, whoever wrote the message. */
  user: User;
  author: User;
  content: string;
  createdAt: string;
  mentions?: User[];
}

/** OAuth client IDs; null when that platform isn't configured on the server. */
export interface GoogleConfig {
  desktopClientId: string | null;
  webClientId: string | null;
}

export interface GoogleLogin {
  code: string;
  codeVerifier: string;
  redirectUri: string;
  platform: "desktop" | "web";
}

export type ReportReason = "spam" | "harassment" | "hate" | "sexual" | "minors" | "violence" | "impersonation" | "other";

/** A server as administrators see it in a report. */
export interface ReportServer {
  id: string;
  name: string;
  members: number;
}

/** What to do about a report; with nothing, it is archived. */
export interface ReportActions {
  removeMessage?: boolean;
  /** Servers the reported person is banned from. */
  banServerIds?: string[];
  suspend?: boolean;
}

/** The reports about one message or person, as administrators see them. */
export interface Report {
  id: string;
  reason: ReportReason;
  details: string;
  /** A copy of the message or profile when it was reported. */
  snapshot: {
    name: string;
    avatar?: string | null;
    content?: string;
    attachments?: Partial<Attachment>[] | null;
    sentAt?: string;
    bio?: string;
    pronouns?: string;
  };
  /** Null for a report of a person. */
  messageId: string | null;
  messageExists: boolean;
  serverName: string | null;
  /** Null when the account no longer exists. */
  reportedId: string | null;
  reportedName: string | null;
  reportedSuspended: boolean;
  reporterName: string | null;
  createdAt: string;
  resolvedAt: string | null;
  removed: boolean;
  suspended: boolean;
  /** How many people reported it. */
  count: number;
  /** Every reason given, with how many people gave it. */
  reasons: { reason: ReportReason; count: number }[];
  /** What the people who reported it wrote. */
  allDetails: string[];
  channelName: string | null;
  /** When the reported account was created; null when it no longer exists. */
  reportedCreatedAt: string | null;
  /** Other things reported about the same person. */
  previousReports: number;
  /** Servers the reported person is in and can be banned from. */
  reportedServers: ReportServer[];
  resolvedByName: string | null;
  /** How many servers the person was banned from because of it. */
  bannedServers: number;
}

export interface AuthSession {
  user: User;
  token: string;
  /** Signed in with Discord: ask what the integration may use. */
  discordConsent?: boolean;
}

export interface Server {
  id: string;
  name: string;
  ownerId: string;
  /** Icon URL (servers imported from Discord), or null for initials. */
  icon?: string | null;
  /** Absent from older servers. */
  description?: string;
  /** How many people are in the server; only in the list of the user's servers. */
  memberCount?: number;
  /** How many of them have the app open; only in the list of the user's servers. */
  onlineCount?: number;
}

/** Bits of `Role.permissions`. */
export const PERMISSIONS = {
  manageServer: 1,
  manageChannels: 2,
  manageRoles: 4,
  createInvite: 8,
  manageMessages: 16,
  mentionEveryone: 32,
  banMembers: 64,
  pinMessages: 128,
  callMembers: 256,
  /** Silence someone in the server's voice rooms, and lift it. */
  muteMembers: 512,
  /** Move someone to another voice room, or take them out of the call. */
  moveMembers: 1024,
  /** Keep someone from writing, reacting and joining voice rooms for a while ("castigo"). */
  timeoutMembers: 2048,
} as const;

export type Permission = keyof typeof PERMISSIONS;

/** A server role. `everyone` is @everyone, which every member has. */
export interface Role {
  id: string;
  name: string;
  /** `0xRRGGBB`, or null for the default name color. */
  color: number | null;
  /** Higher is above in the hierarchy; @everyone is 0. */
  position: number;
  permissions: number;
  everyone: boolean;
}

/** What a server does not want in its messages, on top of the filter that holds everywhere. */
export interface ServerFilter {
  enabled: boolean;
  words: string[];
  /** Sites, such as `site.com`. */
  links: string[];
  /** Roles and channels (ids) the filter leaves alone. */
  roles: string[];
  channels: string[];
}

export interface FilterMatch {
  kind: "word" | "link";
  /** The word or site of the list. */
  term: string;
}

/** Seconds a timeout may last. */
export const TIMEOUT_DURATIONS = [60, 300, 600, 3600, 86_400, 604_800] as const;
export type TimeoutDuration = (typeof TIMEOUT_DURATIONS)[number];

/** A timeout ("castigo") as the person under it sees it. */
export interface OwnTimeout {
  serverId: string;
  serverName: string;
  reason: string;
  createdAt: string;
  expiresAt: string;
}

/** A timeout as who can give them sees it. */
export interface ServerTimeout {
  id: string;
  user: User;
  /** Who gave it; null when the account is gone. */
  by: User | null;
  reason: string;
  durationSeconds: number;
  createdAt: string;
  expiresAt: string;
  /** Only when it was ended before its time. */
  endedAt: string | null;
  endedBy: User | null;
}

export interface ServerTimeouts {
  active: ServerTimeout[];
  /** The latest ones that ended, most recent first. */
  history: ServerTimeout[];
}

/** Someone banned from a server. */
export interface Ban {
  user: User;
  reason: string;
  createdAt: string;
}

export interface Invite {
  code: string;
  url: string;
  /** When the link stops working; null when it never expires. */
  expiresAt: string | null;
  /** How many people may join with it; null for no limit. */
  maxUses: number | null;
  uses: number;
  server: Server;
}

/** How long a new invite works. */
export type InviteLifetime = "1h" | "1d" | "7d" | "30d" | "never";

/** What a new invite allows; missing fields use the defaults (30 days, no use limit). */
export interface InviteOptions {
  expiresIn?: InviteLifetime;
  /** 1 to 100 people; null for no limit. */
  maxUses?: number | null;
}

/** An invite in the server's list, with who made it. */
export interface ServerInvite {
  code: string;
  url: string;
  createdAt: string;
  /** Null when it never expires. */
  expiresAt: string | null;
  /** How many people may join with it; null for no limit. */
  maxUses: number | null;
  /** How many people joined with it. */
  uses: number;
  /** Null when the account no longer exists. */
  author: User | null;
}

export interface Channel {
  id: string;
  /** Null for direct message conversations (`type: "dm"`). */
  serverId: string | null;
  name: string;
  type: "text" | "voice" | "dm";
  /** `discord` for channels imported from Discord. Absent from older servers. */
  source?: "local" | "discord";
  /** Still importing its Discord history: nobody can send messages yet. */
  readOnly?: boolean;
  /** Seen only by the owner and the roles and people chosen for it. Absent from older servers. */
  private?: boolean;
  /** The user silenced it (only in the user's own channel list). */
  mute?: ChannelMute;
  /**
   * The category it is in, when the user sees that category: in the channel list and in
   * `channel.created`. Absent in the list means none; absent in other events means unchanged.
   */
  categoryId?: string;
  /** Voice rooms: people sit at tables and the other tables sound lower. Absent from older servers. */
  tableMode?: boolean;
}

/** A chair in a room in table mode: table from 1 to 6, chair from 0 to 5. */
export interface TableSeat {
  table: number;
  chair: number;
}

/** A room in table mode. `by`: who turned it on, or null if their account is gone. */
export interface TableRoom {
  by: User | null;
}

/** A group of a server's channels. The API lists them, and the channels, in the order to show. */
export interface ChannelCategory {
  id: string;
  serverId: string;
  name: string;
  /** Seen only by the owner and the roles and people chosen for it; its channels follow that access. */
  private: boolean;
  /** How many people see it; only on private ones. */
  people?: number;
  /** The user keeps it closed, on all their devices. */
  collapsed: boolean;
}

/**
 * A change of place in a server's channel list. `beforeId` is what it goes before, null to go last;
 * a channel's `categoryId` null takes it out of the categories.
 */
export type ChannelMove =
  | { type: "channel"; id: string; categoryId: string | null; beforeId: string | null }
  | { type: "category"; id: string; beforeId: string | null };

/** A channel the user silenced: `until` null lasts until they turn it back on. */
export interface ChannelMute {
  until: string | null;
}

/** How long to silence a channel. */
export type MuteDuration = "8h" | "1d" | "7d" | "forever";

/** A silenced channel in any of the user's servers (`GET /mutes`). */
export interface ChannelMuteEntry extends ChannelMute {
  channelId: string;
  serverId: string;
}

/** Who sees a channel: roles (never @everyone) and people, besides the owner. */
export interface ChannelAccess {
  private: boolean;
  roles: string[];
  members: string[];
}

/**
 * The preview of the first link of a message, made by the server. `loading` while
 * it reads the page (`message.updated` brings the rest), `none` when there is
 * nothing to show but the domain.
 */
export interface LinkPreview {
  url: string;
  /** The domain, without `www.`. */
  site: string;
  kind: "loading" | "none" | "article" | "video" | "reel" | "post";
  title?: string;
  /** For a post, its text. */
  description?: string;
  /** Copies kept by the API (`/api/files/...`), like `icon`. */
  image?: { url: string; width: number; height: number };
  icon?: string;
  author?: { name: string; handle: string };
  publishedAt?: string;
  /** In seconds. */
  duration?: number;
  /** The API page that plays it inside the app: `/api/embed/youtube/<id>`. */
  player?: string;
}

export interface ChatMessage {
  id: string;
  channelId: string;
  clientId: string;
  author: User;
  content: string;
  createdAt: string;
  /** Present on messages imported from Discord. */
  discordId?: string;
  attachments?: Attachment[];
  /** When the author last changed the text: shows "(editado)". */
  editedAt?: string;
  /** People mentioned as `<@id>` in the text, to show their names. */
  mentions?: User[];
  reactions?: Reaction[];
  /** The message this one answers. */
  replyTo?: ReplyPreview;
  /** When the message was pinned to its channel. */
  pinnedAt?: string;
  /**
   * A system notice instead of something someone wrote: `member_left` is
   * posted when the author leaves the server. Absent on regular messages.
   */
  kind?: "member_left";
  /** Removed by an administrator for breaking the rules: a notice stays in its place. */
  moderated?: Moderated | null;
  /** Absent without links, when sent without the preview, and from older servers. */
  linkPreview?: LinkPreview;
  /**
   * The message this one forwards. When present, show it instead of `content` and
   * `attachments`, which only repeat it for older apps, the search and notifications.
   */
  forwarded?: ForwardedMessage;
}

/** Destinations of one forward, at most. */
export const MAX_FORWARD_DESTINATIONS = 5;
/** The longest comment sent with a forwarded message. */
export const MAX_FORWARD_COMMENT = 500;

/** A copy of the message as it was when forwarded. */
export interface ForwardedMessage {
  /** What the person who forwarded it wrote, or empty. Editing the message changes only this. */
  comment: string;
  content: string;
  mentions?: User[];
  /** The ones the sender deleted come with `deleted` and no address. */
  attachments?: Attachment[];
  /** Null when it came from a conversation the reader is not in. */
  author: User | null;
  sentAt: string;
  /** The original was removed by an administrator: nothing of it is left here either. */
  moderated?: Moderated | null;
  origin: ForwardOrigin;
}

/** Where a forwarded message came from, as far as the reader may know. `messageId` is absent once the original is gone. */
export type ForwardOrigin =
  | { type: "channel"; channelId: string; channelName: string; channelType: Channel["type"]; serverId: string; serverName: string; messageId?: string }
  /** A private channel the reader has no access to. */
  | { type: "private" }
  /** A server the reader is not in. */
  | { type: "server" }
  /** A direct conversation: the ids come only to its two people. */
  | { type: "direct"; channelId?: string; messageId?: string }
  /** The channel no longer exists. */
  | { type: "unknown" };

/** One destination's answer: they succeed or fail on their own. */
export type ForwardResult = { channelId: string; message: ChatMessage } | { channelId: string; error: string; status: number };

/** What was removed by an administrator: a message, or one that was only media. */
export type Moderated = "message" | "media";

/** The message a reply answers, shown above it. */
export interface ReplyPreview {
  id: string;
  /** The original (or its author's account) was deleted: only the id is left. */
  deleted?: boolean;
  author?: User;
  content?: string;
  mentions?: User[];
  /** It has files or a GIF, which the preview names when there is no text. */
  attachments?: boolean;
  moderated?: Moderated | null;
}

/** An emoji on a message, in the order of the first reaction. */
export interface Reaction {
  emoji: string;
  count: number;
  /** Who reacted, by user id. */
  users: string[];
}

export interface MessagePage {
  messages: ChatMessage[];
  hasMore: boolean;
}

/** A private conversation between the user and one other person. */
export interface DirectConversation {
  channel: Channel;
  /** The other person. */
  user: User;
  /** Newest message, or null while the conversation is empty. */
  lastMessageId: string | null;
  /** Preview of the newest message. Absent from older servers. */
  lastMessage?: MessagePreview | null;
  /** When the conversation was opened. Absent from older servers. */
  startedAt?: string;
}

export interface MessagePreview {
  id: string;
  authorId: string | null;
  content: string;
  createdAt: string;
  moderated?: Moderated | null;
}

/** `offline` without the app open; otherwise the status the person chose. */
export type PresenceStatus = "online" | "idle" | "dnd" | "offline";

/** A status the user can choose for themselves. */
export type ChosenStatus = Exclude<PresenceStatus, "offline">;

/** Someone in a server, with their roles and presence. */
export interface ServerMember {
  user: User;
  /** The server's owner, who can do everything. */
  owner: boolean;
  /** Ids of the member's roles, without @everyone. */
  roles: string[];
  status: PresenceStatus;
  joinedAt: string;
}

/** A server both people are in, with the other person's place in it. */
export interface MutualServer extends Server {
  /** Absent from older servers. */
  owner?: boolean;
  /** The person's roles there, highest first. Absent from older servers. */
  roles?: Role[];
}

export interface Friend {
  user: User;
  status: PresenceStatus;
  /** When the friendship started. */
  since: string;
}

export interface FriendRequest {
  user: User;
  createdAt: string;
}

export interface Friends {
  friends: Friend[];
  /** Requests waiting for the user's answer. */
  incoming: FriendRequest[];
  /** Requests the user sent. */
  outgoing: FriendRequest[];
}

/** Where the user stands with someone: `outgoing` means the user asked. */
export type Friendship = "none" | "outgoing" | "incoming" | "friends";

/** Someone's profile as the user sees it. */
export interface UserProfile {
  user: User;
  memberSince: string;
  /** Servers both people are in. */
  mutualServers: MutualServer[];
  friendship: Friendship;
  /** Shared between friends and people in a mutual server. */
  status: PresenceStatus | null;
  /** The user blocked this person. Absent from older servers. */
  blocked?: boolean;
}

/** Someone the user blocked. */
export interface BlockedUser {
  user: User;
  createdAt: string;
}

/** How far the user has read a text channel or conversation. */
export interface ReadState {
  channelId: string;
  /** Null for direct message conversations. */
  serverId: string | null;
  /** Last message read, as a message id; "0" when nothing was read. */
  lastReadId: string;
  /** Messages from other people after it, capped at 100. */
  unread: number;
  /** The oldest unread message, or null. Absent on older servers and once the marker moves here. */
  firstUnreadId?: string | null;
}

export interface VoiceParticipant {
  peerId: string;
  user: User;
  /** The microphone is off: by the person, or by the moderation (`serverMuted`). */
  muted: boolean;
  /**
   * Silenced by the moderation: the person can't turn the microphone back on,
   * and apps drop their voice meanwhile. Absent from older servers.
   */
  serverMuted?: boolean;
  deafened: boolean;
  /** Sharing the screen; the video arrives over the peer connection. */
  screen: boolean;
  /** Webcam on; the video arrives over the peer connection. Absent from older servers. */
  camera?: boolean;
  /** The shared screen carries the computer's audio. Absent from older servers. */
  screenAudio?: boolean;
  /** Who may draw on the shared screen (only while `screen`). Absent from older servers. */
  draw?: DrawPolicy;
  /** Their app knows the table mode; an older one plays everyone at the normal volume. Absent from older servers. */
  tables?: boolean;
  /** Where they sit, while the room is in table mode. */
  seat?: TableSeat;
}

/**
 * Who may draw on a shared screen, as the person sharing it chose: anyone in
 * the room, the people in `allowed` (the others may ask), or nobody else.
 */
export type DrawMode = "everyone" | "chosen" | "onlyMe";
export interface DrawPolicy {
  mode: DrawMode;
  /** Accounts picked in `chosen`. */
  allowed: string[];
}

/** What someone may react with in a call (`voice.react`); the API accepts only these. */
export type CallReaction = "thumbsUp" | "heart" | "laugh" | "party" | "clap" | "fire" | "wow" | "sad";

export type DrawTool = "pen" | "marker";
export type DrawColor = "red" | "lime" | "blue" | "yellow" | "white";
/**
 * A spot on a shared screen: x and y from 0 to 10 000, left to right and top
 * to bottom, whatever its size.
 */
export type ScreenPoint = [number, number];
export interface ScreenStroke {
  /** Chosen by the app drawing it; unique among the strokes of its account. */
  id: number;
  userId: string;
  tool: DrawTool;
  color: DrawColor;
  points: ScreenPoint[];
}

/**
 * WebRTC signaling between two call peers, relayed as is by the API.
 * Descriptions name the sender's video streams, since browsers cannot
 * choose stream IDs.
 */
export interface SignalPayload {
  description?: RTCSessionDescriptionInit;
  candidate?: RTCIceCandidateInit;
  streams?: Record<string, "screen" | "camera">;
  /**
   * From a receiver to whoever shares a screen: stop (`true`) or resume
   * (`false`) sending it the screen and its audio, to save its connection.
   */
  screenPaused?: boolean;
  /**
   * From a receiver to whoever shares a screen: stop (`true`) or resume
   * (`false`) sending it the screen's audio only, which it would not play
   * (another screen is in focus, or it is silenced there).
   */
  screenAudioPaused?: boolean;
}

export type RealtimeEvent =
  /** `resume` proves `peerId` belongs to this session: sent back on reconnect, it keeps the id after the API restarts. */
  | { type: "ready"; peerId: string; resume?: string }
  | { type: "pong" }
  | { type: "session.expired" }
  /** A new desktop version was released on these update channels. */
  | { type: "app.update"; version: string; channels: ("alpha" | "beta" | "stable")[] }
  /** `code` tells apart what the app treats differently, such as `timed_out`. */
  | { type: "error"; operation: string; message: string; code?: string; serverId?: string; expiresAt?: string; reason?: string }
  /** An administrator changed the remote configuration (plan limits): reload the account. */
  | { type: "config.updated" }
  /** The user's plan changed (Pro granted or taken): reload the account. */
  | { type: "plan.updated" }
  | { type: "channel.created"; channel: Channel }
  /** A channel was renamed. */
  | { type: "channel.updated"; channel: Channel }
  /** A channel was deleted with its messages (reaches every member of the server who saw it). */
  | { type: "channel.deleted"; serverId: string; channelId: string }
  /** Who sees the server's private channels changed: reload its channel list. */
  | { type: "channels.changed"; serverId: string }
  /** The server's categories, or the order of its channels, changed: reload both lists. */
  | { type: "categories.changed"; serverId: string }
  /** The user closed or opened a category, possibly on another device. */
  | { type: "category.collapsed"; serverId: string; categoryId: string; collapsed: boolean }
  /** The user silenced a channel (`mute`) or turned it back on (null), possibly on another device. */
  | { type: "channel.mute"; serverId: string; channelId: string; mute: ChannelMute | null }
  /**
   * In a server channel, also names the server and channel (it reaches members with any server open)
   * and its type: `voice` for the chat of a voice room. Absent in direct messages.
   */
  | { type: "message.created"; message: ChatMessage; serverId?: string; serverName?: string; channelName?: string; channelType?: Channel["type"] }
  /** The author edited a message (in the server on screen, or a conversation of the user). */
  | { type: "message.updated"; message: ChatMessage }
  /** The author deleted a message. */
  | { type: "message.deleted"; channelId: string; messageId: string }
  /** Someone added or removed a reaction: the message's reactions now. */
  | { type: "message.reactions"; channelId: string; messageId: string; reactions: Reaction[] }
  | { type: "user.updated"; user: User }
  | { type: "server.snapshot"; serverId: string | null; channels: Record<string, VoiceParticipant[]> }
  /** `table`: the room is in table mode. Absent from older servers. */
  | { type: "voice.participants"; serverId: string; channelId: string; participants: VoiceParticipant[]; table?: TableRoom | null }
  /** `boards`: the drawings on each screen shared in the room, by the sharer's peer. Absent from older servers. */
  | { type: "voice.joined"; channelId: string; peerId: string; participants: VoiceParticipant[]; boards?: Record<string, ScreenStroke[]>; table?: TableRoom | null }
  /** Someone in the room (the user too) sat at a chair. Also the answer to `voice.seat` and `voice.table.new`. */
  | { type: "voice.seat"; channelId: string; peerId: string; seat: TableSeat }
  /** Someone in the room moved their pointer on the screen `screenId` shares, or hid it (`at` null). */
  | { type: "screen.point"; channelId: string; screenId: string; peerId: string; userId: string; at: ScreenPoint | null }
  /** Someone started a stroke on a shared screen or drew more of it: `points` go at its end. */
  | { type: "screen.draw"; channelId: string; screenId: string; stroke: Omit<ScreenStroke, "points">; points: ScreenPoint[] }
  /**
   * Drawings were erased: stroke `stroke` of `userId`, every stroke of
   * `userId` (no `stroke`), or everyone's (`userId` null, by the sharer).
   */
  | { type: "screen.erase"; channelId: string; screenId: string; userId: string | null; stroke: number | null }
  /** Someone asks to draw on the screen the user shares. */
  | { type: "screen.asked"; channelId: string; screenId: string; user: User }
  /** Someone in the call (the user too) reacted: shown over their tile for a few seconds. */
  | { type: "voice.reaction"; channelId: string; peerId: string; userId: string; reaction: CallReaction }
  /**
   * `removed`: the user left or was banned, or the server was deleted.
   * `moved`: `by` moved the user to the room `to`, which the app joins next.
   * `disconnected`: `by` took the user out of the call.
   * `access`: the room is private and the user no longer has access to it.
   */
  | { type: "voice.left"; channelId: string; reason: "left" | "replaced" | "removed" | "access" }
  | { type: "voice.left"; channelId: string; reason: "moved"; by: User; to: Channel }
  | { type: "voice.left"; channelId: string; reason: "disconnected"; by: User }
  | { type: "voice.signal"; channelId: string; peerId: string; data: SignalPayload }
  /** Someone entered a voice room of one of the user's servers (sent to every online member). */
  | { type: "voice.member.joined"; serverId: string; serverName: string; channelId: string; channelName: string; user: User }
  /** Someone in a voice room is calling the user into it; it rings for `expiresInMs`. */
  | { type: "voice.ring"; caller: User; serverId: string; serverName: string; channelId: string; channelName: string; expiresInMs: number }
  /** The user's call to `user` is ringing (sent to the caller's devices). */
  | { type: "voice.ring.started"; user: User; channelId: string }
  /** A call from `caller` to `user` stopped ringing (sent to both). */
  | { type: "voice.ring.ended"; caller: User; user: User; channelId: string; reason: VoiceRingEnd }
  | { type: "activity.updated"; userId: string; activity: Activity | null }
  /** The user's Discord account or a server's Discord connections changed. */
  | { type: "discord.updated"; serverId: string | null }
  | { type: "discord.import"; serverId: string; import: DiscordImport }
  /** Someone is typing; repeated every few seconds while they keep typing. */
  | { type: "typing"; channelId: string; user: User }
  /** The user read a channel, possibly on another device. */
  | { type: "read.updated"; channelId: string; lastReadId: string; /** What is still unread after it; absent on older servers. */ unread?: number }
  /** A conversation with the user was started. */
  | { type: "dm.created"; conversation: DirectConversation }
  /** A friend request was sent, answered or removed: reload the friends list. */
  | { type: "friends.changed" }
  /** The user blocked or unblocked someone, perhaps on another device: reload the list. */
  | { type: "blocks.changed" }
  /** A friend or someone in a shared server opened or closed the app, or changed status. */
  | { type: "presence.updated"; userId: string; status: PresenceStatus }
  /** Someone joined a server the user has open. */
  | { type: "member.joined"; serverId: string; member: ServerMember }
  /** A member's roles changed in a server the user has open. */
  | { type: "member.updated"; serverId: string; member: ServerMember }
  /** Someone left or was banned from a server the user has open. */
  | { type: "member.left"; serverId: string; userId: string }
  /** The roles of a server the user has open changed: all of them, highest first. */
  | { type: "roles.updated"; serverId: string; roles: Role[] }
  /** A server of the user was renamed or described. */
  | { type: "server.updated"; server: Server }
  /** The owner deleted a server of the user. */
  | { type: "server.deleted"; serverId: string; serverName: string }
  /** The user was banned from a server. */
  | { type: "server.banned"; serverId: string; serverName: string }
  /** The user left a server, possibly on another device. */
  | { type: "server.left"; serverId: string; serverName: string }
  /** The user got a timeout in a server, or it was ended before its time (`timeout` null). */
  | { type: "timeout.updated"; serverId: string; serverName: string; timeout: OwnTimeout | null }
  /** Someone's timeout began or ended: only for who can give them, to reload the list. */
  | { type: "timeouts.changed"; serverId: string };

/** Why a call stopped ringing: the person joined, declined or did not answer, or the caller left the room. */
export type VoiceRingEnd = "accepted" | "declined" | "timeout" | "cancelled";

export type RealtimeCommand =
  | { type: "ping" }
  | { type: "server.watch"; serverId: string | null }
  /** `resume`: back in the call it was in before the API restarted, without announcing an arrival. */
  | {
    type: "voice.join"; channelId: string; muted: boolean; deafened: boolean; resume?: boolean;
    /** This app knows the table mode. */
    tables?: boolean;
    /** The chair it had before the connection dropped. */
    seat?: TableSeat;
  }
  /** Sits at a chair of the room's tables; a taken one becomes the next free one of the same table. */
  | { type: "voice.seat"; table: number; chair: number }
  /** Sits at a new table, which the server numbers. */
  | { type: "voice.table.new" }
  | { type: "voice.leave" }
  | { type: "voice.state"; muted: boolean; deafened: boolean; screen: boolean; camera: boolean; screenAudio?: boolean }
  | { type: "voice.signal"; peerId: string; data: SignalPayload }
  | { type: "typing.start"; channelId: string }
  | { type: "presence.set"; status: ChosenStatus }
  /** Calls a member of the server into the voice room the user is in. */
  | { type: "voice.ring"; userId: string }
  | { type: "voice.ring.decline"; callerId: string }
  /** Moves (or hides, with `at` null) the user's pointer on the screen `screenId` (a peer) shares. */
  | { type: "screen.point"; screenId: string; at: ScreenPoint | null }
  /** Starts stroke `stroke` on a shared screen, or adds points to it (at most 64 at once). */
  | { type: "screen.draw"; screenId: string; stroke: number; tool: DrawTool; color: DrawColor; points: ScreenPoint[] }
  /** Erases one of the user's strokes, all of them, or (`all`, the sharer only) everyone's. */
  | { type: "screen.erase"; screenId: string; stroke?: number; all?: boolean }
  /** Who may draw on the screen the user shares. */
  | { type: "screen.policy"; mode: DrawMode; allowed: string[] }
  /** Asks the person sharing a screen to let the user draw on it. */
  | { type: "screen.ask"; screenId: string }
  /** Shows a reaction over the user's tile to everyone in their call (at most one a second). */
  | { type: "voice.react"; reaction: CallReaction };
