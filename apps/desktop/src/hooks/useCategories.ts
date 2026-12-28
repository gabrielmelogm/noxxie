import { useCallback, useEffect, useRef, useState, type Dispatch, type SetStateAction } from "react";
import type { Channel, ChannelCategory, ChannelMove } from "@noxxie/shared";
import { api, ApiError, message } from "@/lib/api";
import { applyMove } from "@/lib/channelOrder";
import type { Realtime } from "@/lib/realtime";

/** Steps with the arrow keys come one after the other: only where the item ends up is sent. */
const MOVE_DELAY = 400;

/** The categories; none on an API older than them, and null when they could not be loaded. */
export function loadCategories(serverId: string, signal?: AbortSignal): Promise<ChannelCategory[] | null> {
  return api.categories(serverId, signal)
    .then(list => Array.isArray(list) ? list : [])
    .catch(cause => cause instanceof ApiError && cause.status === 404 ? [] : null);
}

/**
 * The categories of the open server and the order of its channels. A move
 * shows at once and is sent a moment later; meanwhile what comes from the API
 * waits, so the list doesn't jump back under the pointer.
 */
export function useCategories({ realtime, serverId, channels, setChannels, onGone }: {
  realtime: Realtime;
  serverId: string | null;
  channels: Channel[];
  setChannels: Dispatch<SetStateAction<Channel[]>>;
  /** A channel the user no longer sees. */
  onGone: (channelId: string) => void;
}) {
  const [categories, setCategories] = useState<ChannelCategory[]>([]);
  const [error, setError] = useState("");
  const latest = useRef({ serverId, channels, categories, setChannels, onGone });
  latest.current = { serverId, channels, categories, setChannels, onGone };
  /** Counts loads: only the last one asked for is shown. */
  const load = useRef(0);
  const loading = useRef(0);
  const pending = useRef<{ serverId: string; move: ChannelMove; timer: ReturnType<typeof setTimeout> } | null>(null);
  const sending = useRef(0);
  const stale = useRef(false);
  const queue = useRef(Promise.resolve());

  const reload = useCallback(async () => {
    const server = latest.current.serverId;
    if (!server) return;
    if (pending.current || sending.current) { stale.current = true; return; }
    stale.current = false;
    const turn = ++load.current;
    loading.current += 1;
    try {
      const [list, found] = await Promise.all([api.channels(server), loadCategories(server)]);
      if (turn !== load.current || latest.current.serverId !== server) return;
      if (pending.current || sending.current) { stale.current = true; return; }
      for (const gone of latest.current.channels.filter(c => !list.some(next => next.id === c.id))) latest.current.onGone(gone.id);
      // The list is the word on categories: one left out is one the channel is not in.
      latest.current.setChannels(current => list.map(next => ({ ...current.find(c => c.id === next.id), categoryId: undefined, ...next })));
      if (found) setCategories(found);
    } catch { /* The next change or connection brings it. */ } finally { loading.current -= 1; }
  }, []);

  const flush = useCallback(() => {
    const next = pending.current;
    if (!next) return;
    clearTimeout(next.timer);
    pending.current = null;
    sending.current += 1;
    queue.current = queue.current.then(() => api.moveChannel(next.serverId, next.move)).catch(cause => {
      if (latest.current.serverId === next.serverId) setError(message(cause));
      stale.current = true;
    }).finally(() => {
      sending.current -= 1;
      if (stale.current) void reload();
    });
  }, [reload]);

  useEffect(() => {
    setCategories([]);
    setError("");
    // Leaving the server sends what was still waiting.
    return flush;
  }, [serverId, flush]);

  useEffect(() => realtime.onEvent(event => {
    if (event.type === "category.collapsed") {
      setCategories(all => all.map(c => c.id === event.categoryId ? { ...c, collapsed: event.collapsed } : c));
    }
    if ((event.type === "channels.changed" || event.type === "categories.changed") && event.serverId === latest.current.serverId) void reload();
  }), [realtime, reload]);

  const move = useCallback((next: ChannelMove) => {
    const { serverId: server, channels: list, categories: all } = latest.current;
    if (!server) return;
    setError("");
    // A load under way is from before this move: it is made again after it.
    if (loading.current) stale.current = true;
    load.current += 1;
    if (pending.current && pending.current.move.id !== next.id) flush();
    if (pending.current) clearTimeout(pending.current.timer);
    pending.current = { serverId: server, move: next, timer: setTimeout(flush, MOVE_DELAY) };
    const moved = applyMove(list, all, next);
    // The next step may come before React draws this one.
    latest.current = { ...latest.current, ...moved };
    latest.current.setChannels(moved.channels);
    setCategories(moved.categories);
  }, [flush]);

  const collapse = useCallback((id: string, collapsed: boolean) => {
    const show = (value: boolean) => setCategories(all => all.map(c => c.id === id ? { ...c, collapsed: value } : c));
    setError("");
    show(collapsed);
    void api.collapseCategory(id, collapsed).catch(cause => { show(!collapsed); setError(message(cause)); });
  }, []);

  const dismissError = useCallback(() => setError(""), []);

  return { categories, setCategories, error, dismissError, move, collapse, reload };
}
