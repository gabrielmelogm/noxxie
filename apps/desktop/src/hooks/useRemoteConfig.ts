import { useEffect, useState } from "react";
import type { RemoteConfig } from "@noxxie/shared";
import { api, message } from "@/lib/api";
import type { Realtime } from "@/lib/realtime";

/**
 * The remote configuration (plan limits and the price of Pro), loaded again
 * when an administrator changes it (`config.updated`).
 */
export function useRemoteConfig(realtime?: Realtime) {
  const [config, setConfig] = useState<RemoteConfig | null>(null);
  const [error, setError] = useState("");
  const [revision, setRevision] = useState(0);

  useEffect(() => realtime?.onEvent(event => {
    if (event.type === "config.updated") setRevision(n => n + 1);
  }), [realtime]);

  useEffect(() => {
    const controller = new AbortController();
    api.config(controller.signal)
      .then(result => { if (!controller.signal.aborted) { setConfig(result); setError(""); } })
      .catch(cause => { if (!controller.signal.aborted) setError(message(cause)); });
    return () => controller.abort();
  }, [revision]);

  return { config, error };
}
