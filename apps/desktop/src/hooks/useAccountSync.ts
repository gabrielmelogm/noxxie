import { useEffect, useRef } from "react";
import type { User } from "@noxxie/shared";
import { api } from "@/lib/api";
import type { Realtime } from "@/lib/realtime";

/** Fields the API sends only about the user's own account (sign-in and /me), never in broadcasts. */
const OWN_FIELDS = ["email", "language", "plan", "proUntil", "proSince", "showProBadge", "admin", "limits"] as const satisfies readonly (keyof User)[];

/** A profile broadcast about the user, keeping what only /me tells. */
export function mergeOwnProfile(current: User, update: User): User {
  const next: User = { ...update };
  for (const key of OWN_FIELDS) {
    if (current[key] !== undefined) Object.assign(next, { [key]: current[key] });
  }
  // Broadcasts leave the places out while the badge is hidden: keep the account's own.
  if (next.proBadgeIn === undefined && current.proBadgeIn !== undefined) next.proBadgeIn = current.proBadgeIn;
  // The space of a photo is only known for that photo.
  if (current.avatarBytes !== undefined && next.avatar === current.avatar) next.avatarBytes = current.avatarBytes;
  return next;
}

/**
 * Keeps the signed-in account current: profile broadcasts about the user, and
 * a fresh /me when the plan or the plan limits change (`plan.updated`,
 * `config.updated`).
 */
export function useAccountSync(realtime: Realtime, user: User, onUserChange: (user: User) => void) {
  const latest = useRef(user);
  latest.current = user;
  useEffect(() => {
    let controller: AbortController | null = null;
    const off = realtime.onEvent(event => {
      if (event.type === "user.updated" && event.user.id === latest.current.id) {
        onUserChange(mergeOwnProfile(latest.current, event.user));
      }
      if (event.type === "plan.updated" || event.type === "config.updated") {
        // Only the last reload counts when several arrive together.
        controller?.abort();
        const current = controller = new AbortController();
        void api.me(current.signal)
          .then(next => { if (!current.signal.aborted && next.id === latest.current.id) onUserChange(next); })
          .catch(() => {});
      }
    });
    return () => { off(); controller?.abort(); };
  }, [realtime, onUserChange]);
}
