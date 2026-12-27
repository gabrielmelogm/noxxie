import { act, renderHook, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { RealtimeEvent, User } from "@noxxie/shared";
import { api } from "@/lib/api";
import type { Realtime } from "@/lib/realtime";
import { useAccountSync } from "./useAccountSync";

const limits = { screenMaxHeight: 720, screenMaxFps: 30, storageBytes: 524288000, roomCapacity: 10, roomScreens: 2 } as const;
const account: User = { id: "ana", email: "ana@example.com", name: "Ana", plan: "free", admin: false, showProBadge: true, proUntil: null, limits };

function realtime() {
  const listeners = new Set<(event: RealtimeEvent) => void>();
  return {
    client: { onEvent: (fn: (event: RealtimeEvent) => void) => { listeners.add(fn); return () => listeners.delete(fn); } } as unknown as Realtime,
    emit: (event: RealtimeEvent) => act(() => listeners.forEach(fn => fn(event))),
  };
}

describe("account sync", () => {
  it("reloads the account when the plan or its limits change", async () => {
    const pro: User = { ...account, plan: "pro", pro: true, limits: { ...limits, screenMaxHeight: 1080, screenMaxFps: 60 } };
    const me = vi.spyOn(api, "me").mockResolvedValue(pro);
    const onUserChange = vi.fn();
    const live = realtime();
    renderHook(() => useAccountSync(live.client, account, onUserChange));
    live.emit({ type: "plan.updated" });
    await waitFor(() => expect(onUserChange).toHaveBeenCalledWith(pro));
    live.emit({ type: "config.updated" });
    await waitFor(() => expect(me).toHaveBeenCalledTimes(2));
  });

  it("keeps what only /me tells when the profile is broadcast", () => {
    const onUserChange = vi.fn();
    const live = realtime();
    renderHook(() => useAccountSync(live.client, account, onUserChange));
    live.emit({ type: "user.updated", user: { id: "ana", name: "Ana Lima" } });
    expect(onUserChange).toHaveBeenCalledWith({ ...account, name: "Ana Lima" });
    live.emit({ type: "user.updated", user: { id: "bia", name: "Bia" } });
    expect(onUserChange).toHaveBeenCalledTimes(1);
  });

  it("keeps the space of the photo only while the photo is the same", () => {
    const sent: User = { ...account, avatar: "/api/files/a/avatar.webp", avatarSource: "upload", avatarBytes: 2048 };
    const onUserChange = vi.fn();
    const live = realtime();
    renderHook(() => useAccountSync(live.client, sent, onUserChange));
    live.emit({ type: "user.updated", user: { id: "ana", name: "Ana", avatar: sent.avatar, avatarSource: "upload" } });
    expect(onUserChange).toHaveBeenLastCalledWith({ ...sent, name: "Ana" });
    live.emit({ type: "user.updated", user: { id: "ana", name: "Ana", avatar: "/api/files/b/avatar.webp", avatarSource: "upload" } });
    expect(onUserChange.mock.lastCall![0]).not.toHaveProperty("avatarBytes");
  });

  it("keeps where the badge shows while the broadcast hides it, and takes new places", () => {
    const pro: User = { ...account, plan: "pro", proSince: "2026-12-17T12:00:00Z", proBadgeIn: ["profile", "messages"] };
    const onUserChange = vi.fn();
    const live = realtime();
    renderHook(() => useAccountSync(live.client, pro, onUserChange));
    live.emit({ type: "user.updated", user: { id: "ana", name: "Ana" } });
    expect(onUserChange).toHaveBeenLastCalledWith({ ...pro, name: "Ana" });
    live.emit({ type: "user.updated", user: { id: "ana", name: "Ana", pro: true, proBadgeIn: ["members"] } });
    expect(onUserChange).toHaveBeenLastCalledWith({ ...pro, name: "Ana", pro: true, proBadgeIn: ["members"] });
  });
});
