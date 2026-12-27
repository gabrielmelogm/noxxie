import { useCallback, useEffect, useRef, useState } from "react";
import type { AdminOverview } from "@noxxie/shared";
import { api, message } from "@/lib/api";

export const OVERVIEW_INTERVAL_MS = 30_000;

/**
 * The app's numbers. While `live` (the overview is open) they refresh every 30
 * seconds with the window visible, and at once when it comes back into view.
 */
export function useAdminOverview(live: boolean) {
  const [overview, setOverview] = useState<AdminOverview | null>(null);
  const [error, setError] = useState("");
  const request = useRef<AbortController | null>(null);

  const refresh = useCallback(async () => {
    // Only the newest answer counts.
    request.current?.abort();
    const controller = request.current = new AbortController();
    try {
      const result = await api.adminOverview(controller.signal);
      if (controller.signal.aborted) return;
      setOverview(result); setError("");
    } catch (cause) {
      if (!controller.signal.aborted) setError(message(cause));
    }
  }, []);

  useEffect(() => { void refresh(); return () => request.current?.abort(); }, [refresh]);
  const opened = useRef(false);
  useEffect(() => {
    if (!live) return;
    // The first load is the effect above; coming back to the tab loads again.
    if (opened.current) void refresh();
    opened.current = true;
    const update = () => { if (document.visibilityState === "visible") void refresh(); };
    const timer = setInterval(update, OVERVIEW_INTERVAL_MS);
    document.addEventListener("visibilitychange", update);
    return () => { clearInterval(timer); document.removeEventListener("visibilitychange", update); };
  }, [live, refresh]);

  return { overview, error, refresh };
}
