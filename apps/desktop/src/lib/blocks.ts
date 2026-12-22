import { useSyncExternalStore } from "react";
import type { BlockedUser } from "@noxxie/shared";
import { api } from "./api";

/**
 * The people the user blocked, shared by everything that hides or silences
 * them. `useBlocks` keeps it up to date while signed in.
 */
let current: BlockedUser[] = [];
let ids: ReadonlySet<string> = new Set();
const listeners = new Set<() => void>();

export function setBlocked(list: BlockedUser[]) {
  current = list;
  ids = new Set(list.map(item => item.user.id));
  listeners.forEach(listener => listener());
}

export const isBlocked = (userId: string) => ids.has(userId);

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => { listeners.delete(listener); };
}

export const useBlockedList = () => useSyncExternalStore(subscribe, () => current);
export const useIsBlocked = (userId: string) => useSyncExternalStore(subscribe, () => ids.has(userId));

// Only the newest answer counts: an older one could undo a change just made.
let latest = 0;
export async function loadBlocked(signal?: AbortSignal) {
  const request = ++latest;
  const list = await api.blocks(signal);
  if (request === latest && !signal?.aborted) setBlocked(list);
}

export async function block(userId: string) {
  await api.block(userId);
  await loadBlocked();
}

export async function unblock(userId: string) {
  await api.unblock(userId);
  await loadBlocked();
}
