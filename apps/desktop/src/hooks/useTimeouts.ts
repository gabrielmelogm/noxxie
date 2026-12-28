import { useEffect } from "react";
import type { Realtime } from "@/lib/realtime";
import {
  announce, clearServerTimeouts, loadOwnTimeouts, loadServerTimeouts, resetTimeouts, setOwnTimeout, useNow, useServerTimeouts, whenText,
} from "@/lib/timeouts";
import { serverModeration } from "@/locales/serverModeration";

/** Wait before reloading the list, so a burst of changes asks once. */
const RELOAD_DELAY = 200;

/**
 * Keeps the timeouts up to date: the user's own on each (re)connection
 * (`account`), and the open server's when the user can give them (`moderates`).
 */
export function useTimeouts(realtime: Realtime, account: number, server: number, serverId: string | null, moderates: boolean) {
  useEffect(() => {
    if (!account) return;
    const controller = new AbortController();
    void loadOwnTimeouts(controller.signal).catch(() => {});
    return () => controller.abort();
  }, [account]);

  useEffect(() => realtime.onEvent(event => {
    if (event.type !== "timeout.updated") return;
    const { serverName, timeout } = event;
    setOwnTimeout(event.serverId, timeout);
    if (timeout) announce(serverModeration.t("gotNotice", { server: serverName, when: whenText(timeout.expiresAt), reason: timeout.reason }), false);
    else announce(serverModeration.t("endedNotice", { server: serverName }));
  }), [realtime]);

  // One that ends by itself has no event: the list is read again to move it to the history.
  const ends = useServerTimeouts(serverId)?.active.map(item => item.expiresAt) ?? [];
  const now = useNow(ends);
  const expired = ends.filter(end => Date.parse(end) <= now).length > 0;

  useEffect(() => {
    if (!serverId || !moderates) { clearServerTimeouts(); return; }
    if (!server) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const load = () => void loadServerTimeouts(serverId, controller.signal).catch(() => {});
    load();
    const stop = realtime.onEvent(event => {
      if (event.type !== "timeouts.changed" || event.serverId !== serverId) return;
      clearTimeout(timer);
      timer = setTimeout(load, RELOAD_DELAY);
    });
    return () => { stop(); clearTimeout(timer); controller.abort(); };
  }, [realtime, server, serverId, moderates]);

  useEffect(() => {
    if (!expired || !serverId || !moderates) return;
    // A little later, in case this device's clock runs ahead of the API's.
    const timer = setTimeout(() => void loadServerTimeouts(serverId).catch(() => {}), 1500);
    return () => clearTimeout(timer);
  }, [expired, serverId, moderates]);

  // Another account may sign in next.
  useEffect(() => () => resetTimeouts(), []);
}
