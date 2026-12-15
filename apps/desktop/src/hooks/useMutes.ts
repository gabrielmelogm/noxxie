import { useCallback, useEffect, useMemo, useState } from "react";
import type { ChannelMute, ChannelMuteEntry, MuteDuration } from "@noxxie/shared";
import { api } from "@/lib/api";
import { isActive } from "@/lib/mutes";
import type { Realtime } from "@/lib/realtime";

type Mutes = Record<string, ChannelMuteEntry>;

/** Longest wait for a timer (about 24 days); a later end is checked again then. */
const MAX_TIMER = 2 ** 31 - 1;

/**
 * The channels the user silenced, in all their servers. They live in the API,
 * so they follow the user across devices; this keeps a live copy, reloaded on
 * each (re)connection, and drops each silence when it ends.
 */
export function useMutes(realtime: Realtime, revision: number) {
  const [mutes, setMutes] = useState<Mutes>({});
  // Bumped when a silence ends, so whoever asks sees the channel as normal again.
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (!revision) return;
    const controller = new AbortController();
    void api.mutes(controller.signal)
      .then(list => { if (!controller.signal.aborted) setMutes(Object.fromEntries(list.map(mute => [mute.channelId, mute]))); })
      // Keep what we have: a failed reload only leaves a silence a bit stale.
      .catch(() => {});
    return () => controller.abort();
  }, [revision]);

  useEffect(() => realtime.onEvent(event => {
    if (event.type === "channel.mute") {
      setMutes(all => {
        const { [event.channelId]: _, ...rest } = all;
        return event.mute ? { ...rest, [event.channelId]: { channelId: event.channelId, serverId: event.serverId, until: event.mute.until } } : rest;
      });
    }
    if (event.type === "channel.deleted") {
      setMutes(all => {
        if (!all[event.channelId]) return all;
        const { [event.channelId]: _, ...rest } = all;
        return rest;
      });
    }
  }), [realtime]);

  // Wake up when the next silence ends.
  useEffect(() => {
    const ends = Object.values(mutes).flatMap(mute => mute.until ? [Date.parse(mute.until)] : []).filter(end => end > now);
    if (!ends.length) return;
    const timer = setTimeout(() => setNow(Date.now()), Math.min(Math.min(...ends) - Date.now() + 250, MAX_TIMER));
    return () => clearTimeout(timer);
  }, [mutes, now]);

  /** Channels silenced right now, with when each silence ends. */
  const active = useMemo(() => {
    const found: Record<string, ChannelMute> = {};
    for (const mute of Object.values(mutes)) if (isActive(mute, now)) found[mute.channelId] = { until: mute.until };
    return found;
  }, [mutes, now]);
  const muted = useMemo(() => new Set(Object.keys(active)), [active]);

  /** Silences a channel; the event updates the other devices, and this one right away. */
  const mute = useCallback(async (channelId: string, duration: MuteDuration) => {
    const saved = await api.muteChannel(channelId, duration);
    setMutes(all => ({ ...all, [channelId]: saved }));
  }, []);

  const unmute = useCallback(async (channelId: string) => {
    await api.unmuteChannel(channelId);
    setMutes(all => {
      const { [channelId]: _, ...rest } = all;
      return rest;
    });
  }, []);

  return { active, muted, mute, unmute };
}
