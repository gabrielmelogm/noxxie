import { useEffect } from "react";
import { loadBlocked, setBlocked } from "@/lib/blocks";
import type { Realtime } from "@/lib/realtime";

/** Loads who the user blocked on each (re)connection and when another device changes it. */
export function useBlocks(realtime: Realtime, revision: number) {
  useEffect(() => {
    if (!revision) return;
    const controller = new AbortController();
    const load = () => void loadBlocked(controller.signal).catch(() => {});
    load();
    const stop = realtime.onEvent(event => { if (event.type === "blocks.changed") load(); });
    return () => { stop(); controller.abort(); };
  }, [realtime, revision]);
  // Another account may sign in next.
  useEffect(() => () => setBlocked([]), []);
}
