import { act, render, renderHook, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatMessage, RealtimeEvent, User } from "@noxxie/shared";
import { TextChannel } from "@/features/chat/TextChannel";
import { useBlocks } from "@/hooks/useBlocks";
import { api } from "@/lib/api";
import { isBlocked, setBlocked } from "@/lib/blocks";
import type { Realtime } from "@/lib/realtime";
import { BlockButton, BlockedPeople } from "./index";

const me: User = { id: "me", email: "", name: "Eu" };
const bia: User = { id: "bia", email: "", name: "Bia" };
const entry = { user: bia, createdAt: "2026-12-20T10:00:00Z" };
const quiet = { onEvent: () => () => {}, send: () => {} } as unknown as Realtime;

beforeEach(() => {
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); } });
  Object.defineProperty(HTMLDialogElement.prototype, "close", { configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); } });
});
afterEach(() => act(() => setBlocked([])));

describe("blocking people", () => {
  it("asks before blocking, then offers to undo it", async () => {
    const send = vi.spyOn(api, "block").mockResolvedValue();
    vi.spyOn(api, "blocks").mockResolvedValue([entry]);
    const user = userEvent.setup();
    render(<BlockButton user={bia} />);
    await user.click(screen.getByRole("button", { name: "Bloquear" }));
    expect(send).not.toHaveBeenCalled();
    await user.click(screen.getAllByRole("button", { name: "Bloquear" }).at(-1)!);
    expect(await screen.findByRole("button", { name: "Desbloquear Bia" })).toBeInTheDocument();
    expect(send).toHaveBeenCalledWith("bia");
  });

  it("lists who is blocked and unblocks", async () => {
    act(() => setBlocked([entry]));
    const undo = vi.spyOn(api, "unblock").mockResolvedValue();
    vi.spyOn(api, "blocks").mockResolvedValue([]);
    render(<BlockedPeople />);
    await userEvent.click(screen.getByRole("button", { name: "Desbloquear Bia" }));
    expect(undo).toHaveBeenCalledWith("bia");
    expect(await screen.findByText("Você não bloqueou ninguém.")).toBeInTheDocument();
  });

  it("follows the other devices and forgets everything on sign out", async () => {
    let listener: (event: RealtimeEvent) => void = () => {};
    const realtime = { onEvent: (fn: typeof listener) => { listener = fn; return () => {}; } } as unknown as Realtime;
    vi.spyOn(api, "blocks").mockResolvedValueOnce([]).mockResolvedValue([entry]);
    const { unmount } = renderHook(() => useBlocks(realtime, 1));
    await act(async () => {});
    expect(isBlocked("bia")).toBe(false);
    act(() => listener({ type: "blocks.changed" }));
    await waitFor(() => expect(isBlocked("bia")).toBe(true));
    unmount();
    expect(isBlocked("bia")).toBe(false);
  });

  it("hides their messages in the chat until asked", async () => {
    act(() => setBlocked([entry]));
    const message: ChatMessage = { id: "1", channelId: "geral", clientId: "c", author: bia, content: "olha eu aqui", createdAt: "2026-12-20T10:00:00Z" };
    const reply: ChatMessage = { ...message, id: "2", clientId: "d", author: me, content: "resposta", replyTo: { id: "1", author: bia, content: "olha eu aqui" } as ChatMessage["replyTo"] };
    vi.spyOn(api, "messages").mockResolvedValue({ messages: [message, reply], hasMore: false });
    render(<TextChannel channel={{ id: "geral", serverId: "s", name: "geral", type: "text" }} realtime={quiet} revision={1} self={me} />);
    expect(await screen.findByText("resposta")).toBeInTheDocument();
    expect(screen.queryByText("olha eu aqui")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Mostrar" }));
    expect(screen.getByText("olha eu aqui")).toBeInTheDocument();
  });
});
