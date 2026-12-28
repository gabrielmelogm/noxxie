import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Channel, ChatMessage, ForwardedMessage, User } from "@noxxie/shared";
import { TextChannel } from "@/features/chat/TextChannel";
import { api } from "@/lib/api";
import type { Realtime } from "@/lib/realtime";
import { ForwardedCard, ForwardDialog, OpenOriginalProvider } from ".";

// jsdom has no modal dialogs.
beforeEach(() => {
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function () { this.open = false; };
});

const ana: User = { id: "ana", name: "Ana" };
const bia: User = { id: "bia", name: "Bia" };
const channel: Channel = { id: "c1", serverId: "s1", name: "geral", type: "text" };
const original: ChatMessage = { id: "1", channelId: "c1", clientId: "x", author: ana, content: "Olá", createdAt: "2026-12-01T10:00:00Z" };
const copy = (changes: Partial<ForwardedMessage> = {}): ForwardedMessage => ({
  comment: "", content: "Olá", author: ana, sentAt: "2026-12-01T10:00:00Z",
  origin: { type: "channel", channelId: "c1", channelName: "geral", channelType: "text", serverId: "s1", serverName: "Clube", messageId: "1" }, ...changes,
});

function destinations(channels: Channel[] = [channel, { ...channel, id: "c2", name: "avisos", private: true }]) {
  vi.spyOn(api, "servers").mockResolvedValue([{ id: "s1", name: "Clube", description: "", ownerId: "ana" } as never]);
  vi.spyOn(api, "channels").mockResolvedValue([...channels, { ...channel, id: "voz", name: "sala", type: "voice" }, { ...channel, id: "lendo", name: "importando", readOnly: true }]);
  vi.spyOn(api, "dms").mockResolvedValue([{ channel: { id: "d1", serverId: null, name: "", type: "dm" }, user: bia, lastMessageId: null }]);
}

describe("forwarding a message", () => {
  it("sends to the chosen destinations with the comment", async () => {
    destinations();
    const send = vi.spyOn(api, "forwardMessage").mockResolvedValue({ results: [{ channelId: "d1", message: original }, { channelId: "c2", message: original }] });
    const onSent = vi.fn(), onClose = vi.fn();
    const user = userEvent.setup();
    render(<ForwardDialog message={original} channel={channel} onClose={onClose} onSent={onSent} />);
    expect(screen.getByRole("button", { name: "Escolha um destino", hidden: true })).toBeDisabled();
    await user.click(await screen.findByRole("checkbox", { name: /Bia/, hidden: true }));
    expect(screen.queryByText("sala")).not.toBeInTheDocument();
    expect(screen.queryByText("importando")).not.toBeInTheDocument();
    await user.type(screen.getByLabelText("Buscar pessoas e canais"), "avis");
    await user.click(screen.getByRole("checkbox", { name: /avisos/, hidden: true }));
    await user.type(screen.getByLabelText("Adicionar um comentário (opcional)"), " vejam ");
    await user.click(screen.getByRole("button", { name: "Encaminhar para 2 destinos", hidden: true }));
    await waitFor(() => expect(onSent).toHaveBeenCalledWith(2));
    expect(onClose).toHaveBeenCalled();
    expect(send).toHaveBeenCalledWith("c1", "1", [{ channelId: "d1", clientId: expect.any(String) }, { channelId: "c2", clientId: expect.any(String) }], "vejam");
  });

  it("stops at five destinations", async () => {
    destinations(["a", "b", "c", "d", "e", "f"].map(name => ({ ...channel, id: name, name: `canal-${name}` })));
    const user = userEvent.setup();
    render(<ForwardDialog message={original} channel={channel} onClose={vi.fn()} onSent={vi.fn()} />);
    for (const name of ["a", "b", "c", "d", "e"]) await user.click(await screen.findByRole("checkbox", { name: new RegExp(`canal-${name}`), hidden: true }));
    expect(screen.getByText("5 de 5")).toBeInTheDocument();
    expect(screen.getByRole("checkbox", { name: /canal-f/, hidden: true })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "Tirar canal-a", hidden: true }));
    expect(screen.getByRole("checkbox", { name: /canal-f/, hidden: true })).toBeEnabled();
  });

  it("keeps only the destinations that failed and repeats their id", async () => {
    destinations();
    const send = vi.spyOn(api, "forwardMessage")
      .mockResolvedValueOnce({ results: [{ channelId: "d1", error: "Você não pode conversar com esta pessoa.", status: 403 }, { channelId: "c2", message: original }] })
      .mockResolvedValueOnce({ results: [{ channelId: "d1", message: original }] });
    const onSent = vi.fn();
    const user = userEvent.setup();
    render(<ForwardDialog message={original} channel={channel} onClose={vi.fn()} onSent={onSent} />);
    await user.click(await screen.findByRole("checkbox", { name: /Bia/, hidden: true }));
    await user.click(screen.getByRole("checkbox", { name: /avisos/, hidden: true }));
    await user.click(screen.getByRole("button", { name: "Encaminhar para 2 destinos", hidden: true }));
    expect(await screen.findByText("Não foi para Bia: Você não pode conversar com esta pessoa.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Encaminhar para 1 destino", hidden: true }));
    await waitFor(() => expect(onSent).toHaveBeenCalledWith(2));
    expect(send.mock.calls[1][2]).toEqual([send.mock.calls[0][2][0]]);
  });
});

describe("a forwarded message", () => {
  it("opens the original from its origin", async () => {
    const open = vi.fn();
    render(<OpenOriginalProvider value={open}><ForwardedCard forwarded={copy()} onView={vi.fn()} /></OpenOriginalProvider>);
    await userEvent.setup().click(screen.getByRole("button", { name: "#geral · Clube" }));
    expect(open).toHaveBeenCalledWith({ kind: "channel", serverId: "s1", channelId: "c1", messageId: "1" });
  });

  it("does not link to an original that is gone", () => {
    const { type, ...origin } = copy().origin as Extract<ForwardedMessage["origin"], { type: "channel" }>;
    render(<OpenOriginalProvider value={vi.fn()}><ForwardedCard forwarded={copy({ origin: { type, ...origin, messageId: undefined } })} onView={vi.fn()} /></OpenOriginalProvider>);
    expect(screen.getByText("#geral · Clube")).toBeVisible();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("says a private channel without naming it, and that deleted media is gone", () => {
    const file = { id: "f", filename: "segredo.png", url: "", size: 1, contentType: "image/png", width: 1, height: 1, deleted: true };
    render(<ForwardedCard forwarded={copy({ origin: { type: "private" }, attachments: [file] })} onView={vi.fn()} />);
    expect(screen.getByText("Encaminhada de um canal privado")).toBeVisible();
    expect(screen.getByText("Esta mídia foi excluída por quem enviou.")).toBeVisible();
    expect(screen.queryByRole("img", { name: "segredo.png" })).not.toBeInTheDocument();
  });

  it("shows the comment and the card, not the text for older apps, and edits only the comment", async () => {
    const message: ChatMessage = { ...original, id: "9", content: "vejam\n\n↪ Mensagem encaminhada:\nOlá", forwarded: copy({ comment: "vejam", author: bia }) };
    vi.spyOn(api, "messages").mockResolvedValue({ messages: [message], hasMore: false });
    const edit = vi.spyOn(api, "editMessage").mockResolvedValue({ ...message, forwarded: copy() });
    const user = userEvent.setup();
    render(<TextChannel channel={channel} self={ana} revision={1} realtime={{ onEvent: () => () => {}, send: vi.fn() } as unknown as Realtime} />);
    const row = (await screen.findByText("vejam")).closest("article")!;
    expect(within(row).getByText("Olá")).toBeVisible();
    expect(row).not.toHaveTextContent("Mensagem encaminhada:");
    await user.click(within(row).getByRole("button", { name: "Editar mensagem", hidden: true }));
    const box = within(row).getByRole("textbox");
    expect(box).toHaveValue("vejam");
    await user.clear(box);
    await user.keyboard("{Enter}");
    await waitFor(() => expect(edit).toHaveBeenCalledWith("c1", "9", ""));
  });
});
