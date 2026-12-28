import type { ReadState } from "@noxxie/shared";

/**
 * What the chat decides while the user scrolls: where it opens, when it guides to the
 * first unread message and when it offers the way back to the end. The iPhone and
 * Android apps follow the same rules.
 */

/** The guide to the first unread message shows from this many on; fewer are easy to find. */
export const GUIDE_FROM = 3;
/** The API's cap: past it, the count reads "100+". */
const UNREAD_CAP = 100;

/** The unread messages the chat guides to. */
export interface UnreadBatch {
  /** The unread ones come after this id. */
  from: string;
  count: number;
  /** The user reached the end of the chat: the divider stays, the guide goes. */
  seen: boolean;
}

/** Where the message is in relation to the visible part of the list. */
export type Side = "above" | "visible" | "below";

/** The marker right before a message, for a chat where the user has read nothing yet. */
const before = (id: string) => (BigInt(id) - 1n).toString();

/** The unread messages waiting when the chat opens: it opens at them, or at the end when there are none. */
export function openingBatch(read: ReadState | null | undefined): UnreadBatch | null {
  if (!read || read.unread <= 0) return null;
  const from = read.lastReadId !== "0" ? read.lastReadId : read.firstUnreadId ? before(read.firstUnreadId) : null;
  return from === null ? null : { from, count: read.unread, seen: false };
}

/**
 * After messages from other people arrive with the chat open. `following`: the user is at
 * the end, and sees them come. Otherwise they add to the ones still unread, or start
 * a new batch when the user had already seen everything.
 */
export function withArrivals(batch: UnreadBatch | null, ids: string[], following: boolean): UnreadBatch | null {
  if (following || !ids.length) return batch;
  if (batch && !batch.seen) return { ...batch, count: Math.min(batch.count + ids.length, UNREAD_CAP) };
  const first = ids.reduce((a, b) => BigInt(b) < BigInt(a) ? b : a);
  return { from: before(first), count: Math.min(ids.length, UNREAD_CAP), seen: false };
}

/**
 * Whether the loaded messages start after the unread ones do: the first of them
 * is in an older page, and no divider can be drawn.
 */
export function startsAbove(batch: UnreadBatch, firstLoaded: string | undefined, hasOlder: boolean): boolean {
  return hasOlder && !!firstLoaded && BigInt(firstLoaded) > BigInt(batch.from);
}

/** Where the guide goes: at the top for unread messages above, at the bottom for the ones that came below. */
export function guideAt(batch: UnreadBatch | null, side: Side): "top" | "bottom" | null {
  if (!batch || batch.seen || batch.count < GUIDE_FROM || side === "visible") return null;
  return side === "above" ? "top" : "bottom";
}

/** "Ir para o final" shows more than one screen away from the newest message. */
export function awayFromEnd(distance: number, screen: number, hasNewer: boolean): boolean {
  return hasNewer || distance > screen;
}
