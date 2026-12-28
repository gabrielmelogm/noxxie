import { describe, expect, it } from "vitest";
import type { Channel, ChannelCategory } from "@noxxie/shared";
import { applyMove, dropMove, groupChannels, stepMove } from "./channelOrder";

const channel = (id: string, categoryId?: string): Channel => ({ id, serverId: "s", name: id, type: "text", categoryId });
const category = (id: string, extra: Partial<ChannelCategory> = {}): ChannelCategory =>
  ({ id, serverId: "s", name: id, private: false, collapsed: false, ...extra });

const channels = [channel("avisos"), channel("geral", "A"), channel("random", "A"), channel("cofre", "C")];
const categories = [category("A"), category("B"), category("C", { private: true })];
const groups = groupChannels(channels, categories);
const rows = ["avisos", "A", "geral", "random", "B", "C", "cofre"];
const shown = (list: Channel[], cats: ChannelCategory[]) =>
  groupChannels(list, cats).flatMap(g => [...(g.category ? [g.category.id] : []), ...g.channels.map(c => c.id)]).join(" ");
const step = (id: string, direction: -1 | 1) => {
  const move = stepMove(groups, rows, id, direction);
  if (!move) return null;
  const next = applyMove(channels, categories, move);
  return shown(next.channels, next.categories);
};

describe("channel order", () => {
  it("groups channels, leaving out of the categories the ones whose category isn't seen", () => {
    expect(groupChannels([...channels, channel("solto", "oculta")], categories)[0].channels.map(c => c.id)).toEqual(["avisos", "solto"]);
  });

  it("works out where a channel is dropped", () => {
    expect(dropMove(groups, "avisos", "random", "before")).toEqual({ type: "channel", id: "avisos", categoryId: "A", beforeId: "random" });
    expect(dropMove(groups, "avisos", "random", "after")).toEqual({ type: "channel", id: "avisos", categoryId: "A", beforeId: null });
    expect(dropMove(groups, "random", "B", "after")).toEqual({ type: "channel", id: "random", categoryId: "B", beforeId: null });
    expect(dropMove(groups, "cofre", "A", "before")).toEqual({ type: "channel", id: "cofre", categoryId: null, beforeId: null });
    expect(dropMove(groups, "avisos", "A", "after")).toEqual({ type: "channel", id: "avisos", categoryId: "A", beforeId: "geral" });
    const closed = groupChannels(channels, [category("A", { collapsed: true }), ...categories.slice(1)]);
    expect(dropMove(closed, "avisos", "A", "after")).toMatchObject({ categoryId: "A", beforeId: null });
    // Where it already is.
    expect(dropMove(groups, "geral", "random", "before")).toBeNull();
    expect(dropMove(groups, "geral", "A", "after")).toBeNull();
    expect(dropMove(groups, "geral", "geral", "after")).toBeNull();
  });

  it("works out where a category is dropped", () => {
    expect(dropMove(groups, "C", "A", "before")).toEqual({ type: "category", id: "C", beforeId: "A" });
    expect(dropMove(groups, "C", "avisos", "after")).toEqual({ type: "category", id: "C", beforeId: "A" });
    expect(dropMove(groups, "A", "cofre", "before")).toEqual({ type: "category", id: "A", beforeId: null });
    expect(dropMove(groups, "A", "B", "before")).toBeNull();
    expect(dropMove(groups, "A", "geral", "after")).toBeNull();
  });

  it("steps with the keyboard, in and out of categories", () => {
    expect(step("avisos", -1)).toBeNull();
    expect(step("avisos", 1)).toBe("A avisos geral random B C cofre");
    expect(step("geral", -1)).toBe("avisos geral A random B C cofre");
    expect(step("random", 1)).toBe("avisos A geral B random C cofre");
    expect(step("cofre", 1)).toBeNull();
    expect(step("B", -1)).toBe("avisos B A geral random C cofre");
    expect(step("B", 1)).toBe("avisos A geral random C cofre B");
    expect(step("C", 1)).toBeNull();
  });

  it("follows a private category's access when entering it, and keeps it when leaving", () => {
    const into = applyMove(channels, categories, { type: "channel", id: "avisos", categoryId: "C", beforeId: null });
    expect(into.channels.at(-1)).toMatchObject({ id: "avisos", categoryId: "C", private: true });
    const out = applyMove(into.channels, categories, { type: "channel", id: "avisos", categoryId: null, beforeId: null });
    expect(out.channels.at(-1)).toMatchObject({ id: "avisos", categoryId: undefined, private: true });
  });
});
