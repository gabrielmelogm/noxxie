import type { ChannelMute, MuteDuration } from "@noxxie/shared";
import { formatDate, formatTime } from "@/i18n";
import { workspace } from "@/locales/workspace";

const HOUR = 60 * 60 * 1000;

/** The choices of "Silenciar canal", in order. */
export const MUTE_DURATIONS: MuteDuration[] = ["8h", "1d", "7d", "forever"];

/** When a silence chosen now ends (the API decides the exact time); null lasts until turned off. */
export function muteEnd(duration: MuteDuration, now = Date.now()): Date | null {
  const hours = { "8h": 8, "1d": 24, "7d": 24 * 7, forever: 0 }[duration];
  return hours ? new Date(now + hours * HOUR) : null;
}

/** Whether a silence still holds: it ends by itself, even with the app closed. */
export function isActive(mute: ChannelMute | undefined | null, now = Date.now()): mute is ChannelMute {
  return !!mute && (mute.until === null || Date.parse(mute.until) > now);
}

function sameDay(a: Date, b: Date) {
  return a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();
}

/** "22:30", "amanhã, 14:30" or "18 de dez., 14:30": when a silence ends, as short as it stays clear. */
export function untilText(until: Date, now = new Date()) {
  const time = formatTime(until);
  if (sameDay(until, now)) return time;
  const tomorrow = new Date(now);
  tomorrow.setDate(now.getDate() + 1);
  if (sameDay(until, tomorrow)) return workspace.t("tomorrowAt", { time });
  return workspace.t("dayAt", { day: formatDate(until, { day: "numeric", month: "short" }), time });
}

/** "Silenciado até amanhã, 14:30", or until the user turns it back on. */
export function mutedLabel(mute: ChannelMute, now = new Date()) {
  return mute.until === null ? workspace.t("mutedForever") : workspace.t("mutedUntil", { when: untilText(new Date(mute.until), now) });
}

/** Whether the message names the user directly (`<@id>`): that still notifies in a silenced channel. */
export function mentionsUser(content: string, userId: string) {
  return content.toLowerCase().includes(`<@${userId.toLowerCase()}>`);
}
