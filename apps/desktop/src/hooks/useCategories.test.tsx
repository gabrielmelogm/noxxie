import { act, renderHook, waitFor } from "@testing-library/react";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Channel, ChannelCategory, RealtimeEvent } from "@noxxie/shared";
import { api, ApiError } from "@/lib/api";
import type { Realtime } from "@/lib/realtime";
import { loadCategories, useCategories } from "./useCategories";

const channel = (id: string, categoryId?: string): Channel => ({ id, serverId: "s", name: id, type: "text", ...(categoryId ? { categoryId } : {}) });
const category = (id: string): ChannelCategory => ({ id, serverId: "s", name: id, private: false, collapsed: false });

function setup() {
  let listener: (event: RealtimeEvent) => void = () => {};
  const realtime = { onEvent: (next: typeof listener) => { listener = next; return () => {}; } } as unknown as Realtime;
  const onGone = vi.fn();
  const hook = renderHook(({ serverId }) => {
    const [channels, setChannels] = useState([channel("a"), channel("b"), channel("c")]);
    return { channels, ...useCategories({ realtime, serverId, channels, setChannels, onGone }) };
  }, { initialProps: { serverId: "s" as string | null } });
  act(() => hook.result.current.setCategories([category("X"), category("Y")]));
  const ids = () => hook.result.current.channels.map(c => c.id).join("");
  return { hook, onGone, ids, emit: (event: RealtimeEvent) => act(() => listener(event)) };
}

describe("useCategories", () => {
  beforeEach(() => { vi.useFakeTimers({ shouldAdvanceTime: true }); });
  afterEach(() => { vi.useRealTimers(); });

  it("shows a move at once and sends only where it ended up", async () => {
    const send = vi.spyOn(api, "moveChannel").mockResolvedValue(undefined);
    const { hook, ids } = setup();
    act(() => hook.result.current.move({ type: "channel", id: "c", categoryId: null, beforeId: "b" }));
    act(() => hook.result.current.move({ type: "channel", id: "c", categoryId: null, beforeId: "a" }));
    expect(ids()).toBe("cab");
    expect(send).not.toHaveBeenCalled();
    await act(() => vi.advanceTimersByTimeAsync(500));
    expect(send).toHaveBeenCalledExactlyOnceWith("s", { type: "channel", id: "c", categoryId: null, beforeId: "a" });
  });

  it("goes back to the API's order when a move is refused", async () => {
    vi.spyOn(api, "moveChannel").mockRejectedValue(new ApiError("Os canais mudaram enquanto você organizava. Tente de novo.", 409));
    vi.spyOn(api, "channels").mockResolvedValue([channel("a", "X"), channel("b")]);
    vi.spyOn(api, "categories").mockResolvedValue([category("X")]);
    const { hook, ids, onGone } = setup();
    act(() => hook.result.current.move({ type: "channel", id: "c", categoryId: null, beforeId: "a" }));
    await act(() => vi.advanceTimersByTimeAsync(500));
    await waitFor(() => expect(ids()).toBe("ab"));
    expect(hook.result.current.error).toMatch("mudaram");
    expect(hook.result.current.categories.map(c => c.id)).toEqual(["X"]);
    expect(onGone).toHaveBeenCalledWith("c");
  });

  it("sends what was waiting when leaving the server", async () => {
    const send = vi.spyOn(api, "moveChannel").mockResolvedValue(undefined);
    const { hook } = setup();
    act(() => hook.result.current.move({ type: "category", id: "Y", beforeId: "X" }));
    hook.rerender({ serverId: null });
    await waitFor(() => expect(send).toHaveBeenCalledWith("s", { type: "category", id: "Y", beforeId: "X" }));
  });

  it("follows changes made elsewhere, leaving no category behind", async () => {
    const list = vi.spyOn(api, "channels").mockResolvedValueOnce([channel("a", "X")]).mockResolvedValueOnce([channel("a")]);
    vi.spyOn(api, "categories").mockResolvedValue([category("X")]);
    const { hook, emit } = setup();
    emit({ type: "category.collapsed", serverId: "s", categoryId: "X", collapsed: true });
    expect(hook.result.current.categories[0].collapsed).toBe(true);
    emit({ type: "categories.changed", serverId: "outro" });
    expect(list).not.toHaveBeenCalled();
    emit({ type: "categories.changed", serverId: "s" });
    await waitFor(() => expect(hook.result.current.channels[0].categoryId).toBe("X"));
    emit({ type: "channels.changed", serverId: "s" });
    await waitFor(() => expect(hook.result.current.channels[0].categoryId).toBeUndefined());
  });

  it("undoes a collapse that failed", async () => {
    vi.spyOn(api, "collapseCategory").mockRejectedValue(new Error("offline"));
    const { hook } = setup();
    act(() => hook.result.current.collapse("X", true));
    expect(hook.result.current.categories[0].collapsed).toBe(true);
    await waitFor(() => expect(hook.result.current.categories[0].collapsed).toBe(false));
  });

  it("has no categories on an older API, and keeps the current ones on a failure", async () => {
    vi.spyOn(api, "categories").mockRejectedValueOnce(new ApiError("", 404)).mockRejectedValueOnce(new ApiError("", 500));
    expect(await loadCategories("s")).toEqual([]);
    expect(await loadCategories("s")).toBeNull();
  });
});
