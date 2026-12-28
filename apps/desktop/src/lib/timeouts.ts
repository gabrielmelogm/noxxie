import { useEffect, useState, useSyncExternalStore } from "react";
import type { OwnTimeout, ServerTimeout, ServerTimeouts, TimeoutDuration, User } from "@noxxie/shared";
import { formatDate, formatTime } from "@/i18n";
import { serverModeration } from "@/locales/serverModeration";
import { api, ApiError } from "./api";

/**
 * Timeouts ("castigos"): the user's own, in every server, and everyone's in
 * the open server for who can give them. `useTimeouts` keeps both up to date.
 */
interface Snapshot {
  own: Record<string, OwnTimeout>;
  /** The open server's; null while it loads, or without the permission. */
  server: { id: string; list: ServerTimeouts } | null;
  /** A passing notice about what just happened. */
  notice: { id: number; text: string; success: boolean } | null;
}
const EMPTY: Snapshot = { own: {}, server: null, notice: null };
let current = EMPTY;
const listeners = new Set<() => void>();

function update(changes: Partial<Snapshot>) {
  current = { ...current, ...changes };
  listeners.forEach(listener => listener());
}
function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export const resetTimeouts = () => update(EMPTY);

let notices = 0;
export const announce = (text: string, success = true) => update({ notice: { id: ++notices, text, success } });
export const clearNotice = (id: number) => { if (current.notice?.id === id) update({ notice: null }); };
export const useModerationNotice = () => useSyncExternalStore(subscribe, () => current.notice);

const byServer = (list: OwnTimeout[]) => Object.fromEntries(list.map(item => [item.serverId, item]));
export const setOwnTimeouts = (list: OwnTimeout[]) => update({ own: byServer(list) });
export function setOwnTimeout(serverId: string, timeout: OwnTimeout | null) {
  const { [serverId]: _, ...rest } = current.own;
  update({ own: timeout ? { ...rest, [serverId]: timeout } : rest });
}
export const setServerTimeouts = (id: string, list: ServerTimeouts) => update({ server: { id, list } });
export const clearServerTimeouts = () => { if (current.server) update({ server: null }); };

// Only the newest answer counts: an older one could undo a change just made.
let latestOwn = 0;
export async function loadOwnTimeouts(signal?: AbortSignal) {
  const request = ++latestOwn;
  const list = await api.ownTimeouts(signal);
  if (request === latestOwn && !signal?.aborted) setOwnTimeouts(list);
}
let latestServer = 0;
export async function loadServerTimeouts(serverId: string, signal?: AbortSignal) {
  const request = ++latestServer;
  const list = await api.timeouts(serverId, signal);
  if (request === latestServer && !signal?.aborted) setServerTimeouts(serverId, list);
}

export async function giveTimeout(serverId: string, user: User, duration: TimeoutDuration, reason: string) {
  const given = await api.giveTimeout(serverId, user.id, duration, reason);
  announce(serverModeration.t("given", { name: user.name, when: whenText(given.expiresAt) }));
  // The list also follows the event; a failed reload only leaves it a bit stale.
  await loadServerTimeouts(serverId).catch(() => {});
}
export async function endTimeout(serverId: string, user: User) {
  await api.endTimeout(serverId, user.id);
  announce(serverModeration.t("ended", { name: user.name }));
  await loadServerTimeouts(serverId).catch(() => {});
}

/** Whether the API refused something because of a timeout; the notice shows even if its event was lost. */
export function refusedByTimeout(error: unknown) {
  if (!(error instanceof ApiError) || error.code !== "timed_out") return false;
  void loadOwnTimeouts().catch(() => {});
  return true;
}

/** The word or site a server's filter refused a message for. */
export function filterRefusal(error: unknown): { kind: "word" | "link"; term: string } | null {
  if (!(error instanceof ApiError) || error.code !== "server_filter") return null;
  return { kind: error.details.kind === "link" ? "link" : "word", term: String(error.details.term ?? "") };
}
export function refusalText({ kind, term }: { kind: "word" | "link"; term: string }, server: string) {
  return serverModeration.t(kind === "link" ? "refusedLink" : "refusedWord", { term, server });
}

const MINUTE = 60_000;
/** Now, renewed at each minute left and when the last of these ends. */
export function useNow(ends: string[]) {
  const [now, setNow] = useState(() => Date.now());
  const key = ends.join();
  useEffect(() => setNow(Date.now()), [key]);
  useEffect(() => {
    const at = Date.now();
    const left = key ? key.split(",").map(end => Date.parse(end) - at).filter(ms => ms > 0) : [];
    if (!left.length) return;
    // The texts round up, so they change when a whole minute is left.
    const timer = setTimeout(() => setNow(Date.now()), Math.min(...left.map(ms => ms % MINUTE || MINUTE)) + 30);
    return () => clearTimeout(timer);
  }, [key, now]);
  return now;
}

const holds = (timeout: { expiresAt: string } | undefined | null, now: number) => !!timeout && Date.parse(timeout.expiresAt) > now;

/** The user's own timeout in a server, while it lasts. */
export function useOwnTimeout(serverId: string | null | undefined): OwnTimeout | null {
  const timeout = useSyncExternalStore(subscribe, () => serverId ? current.own[serverId] : undefined);
  const now = useNow(timeout ? [timeout.expiresAt] : []);
  return holds(timeout, now) ? timeout! : null;
}

/** Everyone's timeouts in a server, for who can give them; null while unknown. */
export function useServerTimeouts(serverId: string | null | undefined): ServerTimeouts | null {
  return useSyncExternalStore(subscribe, () => serverId && current.server?.id === serverId ? current.server.list : null);
}

/** Someone's timeout in a server while it lasts, for who can give them. */
export function usePersonTimeout(serverId: string | null | undefined, userId: string): ServerTimeout | null {
  const find = () => serverId && current.server?.id === serverId ? current.server.list.active.find(item => item.user.id === userId) : undefined;
  const timeout = useSyncExternalStore(subscribe, find);
  const now = useNow(timeout ? [timeout.expiresAt] : []);
  return holds(timeout, now) ? timeout! : null;
}

/** "hoje às 22:30", "amanhã às 14:30" or "18/12 às 14:30". */
export function whenText(iso: string | number, now = new Date()) {
  const at = new Date(iso);
  const time = formatTime(at);
  if (at.toDateString() === now.toDateString()) return serverModeration.t("todayAt", { time });
  const tomorrow = new Date(now);
  tomorrow.setDate(now.getDate() + 1);
  if (at.toDateString() === tomorrow.toDateString()) return serverModeration.t("tomorrowAt", { time });
  return serverModeration.t("dayAt", { day: formatDate(at, { day: "2-digit", month: "2-digit" }), time });
}

/** "12 min", "3 h 5 min" or "2 dias e 4 h", rounded up. */
export function leftText(iso: string, now = Date.now()) {
  const total = Math.max(1, Math.ceil((Date.parse(iso) - now) / MINUTE));
  if (total < 60) return serverModeration.t("leftMinutes", { minutes: total });
  if (total < 24 * 60) {
    const hours = Math.floor(total / 60), minutes = total % 60;
    return minutes ? serverModeration.t("leftHoursMinutes", { hours, minutes }) : serverModeration.t("leftHours", { hours });
  }
  const rounded = Math.ceil(total / 60), count = Math.floor(rounded / 24), hours = rounded % 24;
  return hours ? serverModeration.t("leftDaysHours", { count, hours }) : serverModeration.t("leftDays", { count });
}

export function durationText(seconds: number) {
  return serverModeration.t(`duration${seconds as TimeoutDuration}`);
}
