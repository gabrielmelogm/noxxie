import type { Channel, ChannelCategory, ChannelMove } from "@noxxie/shared";

/**
 * The order of a server's channel list. The API sends categories and channels
 * already in order; what is here groups them and works out moves, shown at
 * once and then sent as one change of place (`api.moveChannel`).
 */
export interface ChannelGroup {
  /** Null for the channels without a category, which come first. */
  category: ChannelCategory | null;
  channels: Channel[];
}

export function groupChannels(channels: Channel[], categories: ChannelCategory[]): ChannelGroup[] {
  const known = new Set(categories.map(c => c.id));
  return [
    { category: null, channels: channels.filter(c => !c.categoryId || !known.has(c.categoryId)) },
    ...categories.map(category => ({ category, channels: channels.filter(c => c.categoryId === category.id) })),
  ];
}

/** Where something is dropped: over the top or bottom half of a row. */
export type Side = "before" | "after";

/** The change of place of dropping `id` on that side of the row `over`; null when it goes nowhere. */
export function dropMove(groups: ChannelGroup[], id: string, over: string, side: Side): ChannelMove | null {
  if (id === over) return null;
  const categories = groups.flatMap(g => g.category ? [g.category] : []);
  const header = groups.findIndex(g => g.category?.id === over);
  if (categories.some(c => c.id === id)) {
    const rest = categories.filter(c => c.id !== id);
    const from = categories.findIndex(c => c.id === id);
    const at = header >= 0 ? header : groups.findIndex(g => g.channels.some(c => c.id === over));
    const target = groups[at]?.category;
    if (at < 0 || target?.id === id) return null;
    // Over the channels without a category: first of all.
    if (!target) return from === 0 ? null : { type: "category", id, beforeId: rest[0]?.id ?? null };
    // Over a channel, it goes to the far side of that category.
    const after = header >= 0 ? side === "after" : categories.indexOf(target) > from;
    const place = rest.indexOf(target) + (after ? 1 : 0);
    return place === from ? null : { type: "category", id, beforeId: rest[place]?.id ?? null };
  }
  const source = groups.find(g => g.channels.some(c => c.id === id));
  if (!source) return null;
  let group: ChannelGroup | undefined;
  let beforeId: string | null = null;
  if (header >= 0) {
    // Above a category's title is the end of what comes before it; below, its start (or its end, closed).
    group = side === "before" ? groups[header - 1] : groups[header];
    if (side === "after" && !group.category?.collapsed) beforeId = group.channels.find(c => c.id !== id)?.id ?? null;
  } else {
    group = groups.find(g => g.channels.some(c => c.id === over));
    if (!group) return null;
    const rest = group.channels.filter(c => c.id !== id);
    beforeId = side === "before" ? over : rest[rest.findIndex(c => c.id === over) + 1]?.id ?? null;
  }
  if (!group) return null;
  if (group === source) {
    const next = source.channels[source.channels.findIndex(c => c.id === id) + 1]?.id ?? null;
    if (next === beforeId) return null;
  }
  return { type: "channel", id, categoryId: group.category?.id ?? null, beforeId };
}

/** The change of place of one step up (-1) or down (1) among the rows on screen. */
export function stepMove(groups: ChannelGroup[], rows: string[], id: string, direction: -1 | 1): ChannelMove | null {
  const side = direction < 0 ? "before" : "after";
  const categories = groups.flatMap(g => g.category ? [g.category.id] : []);
  const among = categories.includes(id) ? categories : rows;
  // A step that changes nothing (up from a category's first place to its title) goes on to the next.
  for (let at = among.indexOf(id) + direction; at >= 0 && at < among.length; at += direction) {
    const move = dropMove(groups, id, among[at], side);
    if (move) return move;
  }
  return null;
}

/** The lists after a move. */
export function applyMove(channels: Channel[], categories: ChannelCategory[], move: ChannelMove): { channels: Channel[]; categories: ChannelCategory[] } {
  const place = <T extends { id: string }>(list: T[], item: T) => {
    const rest = list.filter(other => other.id !== item.id);
    const at = move.beforeId ? rest.findIndex(other => other.id === move.beforeId) : -1;
    return at < 0 ? [...rest, item] : [...rest.slice(0, at), item, ...rest.slice(at)];
  };
  if (move.type === "category") {
    const category = categories.find(c => c.id === move.id);
    return { channels, categories: category ? place(categories, category) : categories };
  }
  const channel = channels.find(c => c.id === move.id);
  if (!channel) return { channels, categories };
  // Entering a private category it follows the category's access; leaving one, it keeps what it had.
  const enters = move.categoryId !== (channel.categoryId ?? null) && categories.find(c => c.id === move.categoryId)?.private;
  return { channels: place(channels, { ...channel, categoryId: move.categoryId ?? undefined, private: enters || channel.private }), categories };
}
