import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, describe, expect, it, vi } from "vitest";
import type { Channel, ChannelCategory, Role, ServerMember } from "@noxxie/shared";
import { ChannelSidebar } from "@/features/workspace/ChannelSidebar";
import { ServerDialog } from "@/features/servers/ServerDialog";
import { api, ApiError } from "@/lib/api";
import type { VoiceState } from "@/lib/voice";
import { CategoryDialog, DeleteCategoryDialog } from ".";

const server = { id: "server-1", name: "Amigos", ownerId: "user-1", icon: null };
const channels: Channel[] = [
  { id: "avisos", serverId: server.id, name: "avisos", type: "text" },
  { id: "geral", serverId: server.id, name: "geral", type: "text", categoryId: "conversas" },
  { id: "sala", serverId: server.id, name: "sala", type: "voice", categoryId: "conversas" },
];
const categories: ChannelCategory[] = [
  { id: "conversas", serverId: server.id, name: "Conversas", private: false, collapsed: false },
  { id: "staff", serverId: server.id, name: "Staff", private: true, people: 3, collapsed: false },
];
const voiceState = { channel: null, status: "idle", participants: [], voiceVolumes: {} } as unknown as VoiceState;

function sidebar(props: Partial<Parameters<typeof ChannelSidebar>[0]> = {}) {
  return render(<ChannelSidebar server={server} channels={channels} channelId={null} participants={{}} voiceState={voiceState}
    loading={false} error="" onSelect={() => {}} onJoin={() => {}} onReload={() => {}} categories={categories} {...props} />);
}
const manage = () => ({ onCreate: vi.fn(), onMove: vi.fn(), onCollapse: vi.fn(), onCreateCategory: vi.fn(), onEditCategory: vi.fn(), onDeleteCategory: vi.fn() });

beforeAll(() => {
  // jsdom has no dialog methods.
  HTMLDialogElement.prototype.showModal = function () { this.open = true; };
  HTMLDialogElement.prototype.close = function () { this.open = false; };
});

describe("categories in the channel list", () => {
  it("lets a member only see and collapse", async () => {
    const onCollapse = vi.fn();
    sidebar({ onCollapse });
    expect(screen.queryByRole("button", { name: /^Mover|^Opções|^Criar/ })).toBeNull();
    expect(screen.getByText(/Você pode recolher e expandir/)).toBeInTheDocument();
    expect(screen.getByText("Privada · 3 pessoas")).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Recolher Conversas" }));
    expect(onCollapse).toHaveBeenCalledWith(categories[0], true);
  });

  it("hides a collapsed category's channels and tells there is something new", () => {
    sidebar({ categories: [{ ...categories[0], collapsed: true }, categories[1]], unread: { geral: 2 } });
    expect(screen.queryByText("geral")).toBeNull();
    expect(screen.getByText("avisos")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Expandir Conversas" })).toHaveAttribute("aria-expanded", "false");
    expect(screen.getByText("2 canais")).toBeInTheDocument();
    expect(screen.getByRole("img", { name: "Novas mensagens" })).toBeInTheDocument();
  });

  it("moves with the arrow keys on the handle", () => {
    const actions = manage();
    sidebar(actions);
    fireEvent.keyDown(screen.getByRole("button", { name: /^Mover avisos/ }), { key: "ArrowDown" });
    expect(actions.onMove).toHaveBeenLastCalledWith({ type: "channel", id: "avisos", categoryId: "conversas", beforeId: "geral" });
    expect(screen.getByText("avisos foi para Conversas, posição 1.")).toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole("button", { name: /^Mover a categoria Staff/ }), { key: "ArrowUp" });
    expect(actions.onMove).toHaveBeenLastCalledWith({ type: "category", id: "staff", beforeId: "conversas" });
  });

  it("moves by dragging, telling what will happen, and Escape gives up", () => {
    const actions = manage();
    const { container } = sidebar(actions);
    const over = container.querySelector<HTMLElement>('[data-row="staff"]')!;
    over.getBoundingClientRect = () => ({ top: 100, bottom: 140, height: 40 }) as DOMRect;
    document.elementFromPoint = () => over;
    const grip = screen.getByRole("button", { name: /^Mover geral/ });
    fireEvent.pointerDown(grip, { button: 0 });
    fireEvent(window, new MouseEvent("pointermove", { clientY: 130 }));
    expect(screen.getByText("Solte para mover geral para Staff · passa a seguir o acesso privado dela")).toBeInTheDocument();
    fireEvent.keyDown(window, { key: "Escape" });
    fireEvent(window, new MouseEvent("pointerup"));
    expect(actions.onMove).not.toHaveBeenCalled();
    fireEvent.pointerDown(grip, { button: 0 });
    fireEvent(window, new MouseEvent("pointermove", { clientY: 130 }));
    fireEvent(window, new MouseEvent("pointerup"));
    expect(actions.onMove).toHaveBeenCalledExactlyOnceWith({ type: "channel", id: "geral", categoryId: "staff", beforeId: null });
  });

  it("keeps text and voice apart when there are no categories", () => {
    const onMove = vi.fn();
    const { container } = sidebar({ categories: [], onMove, channels: channels.map(c => ({ ...c, categoryId: undefined })) });
    expect(screen.getByRole("navigation", { name: "Canais de texto" })).toBeInTheDocument();
    const over = container.querySelector<HTMLElement>('[data-row="sala"]')!;
    document.elementFromPoint = () => over;
    fireEvent.pointerDown(screen.getByRole("button", { name: /^Mover avisos/ }), { button: 0 });
    fireEvent(window, new MouseEvent("pointermove", { clientY: 1 }));
    fireEvent(window, new MouseEvent("pointerup"));
    expect(onMove).not.toHaveBeenCalled();
    fireEvent.keyDown(screen.getByRole("button", { name: /^Mover sala/ }), { key: "ArrowUp" });
    expect(onMove).not.toHaveBeenCalled();
  });

  it("offers the category's actions in its menu", async () => {
    const user = userEvent.setup();
    const actions = manage();
    sidebar(actions);
    const open = () => user.click(screen.getByRole("button", { name: "Opções da categoria Staff" }));
    await open();
    expect(screen.queryByRole("menuitem", { name: "Mover para baixo" })).toBeNull();
    await user.click(screen.getByRole("menuitem", { name: "Criar canal nesta categoria" }));
    expect(actions.onCreate).toHaveBeenCalledWith("text", "staff");
    await open();
    await user.click(screen.getByRole("menuitem", { name: "Excluir categoria" }));
    expect(actions.onDeleteCategory).toHaveBeenCalledWith(categories[1]);
    await user.click(screen.getByRole("button", { name: "Criar canal ou categoria" }));
    await user.click(screen.getByRole("menuitem", { name: "Criar categoria" }));
    expect(actions.onCreateCategory).toHaveBeenCalled();
  });
});

const roles: Role[] = [{ id: "mods", name: "Mods", color: null, position: 1, permissions: 0, everyone: false }];
const member = (id: string, name: string, extra: Partial<ServerMember> = {}): ServerMember =>
  ({ user: { id, name, email: "" }, owner: false, roles: [], status: "online", joinedAt: "2026-12-01T00:00:00Z", ...extra });
const members = [member("user-1", "Ana", { owner: true }), member("user-2", "Bia", { roles: ["mods"] })];

describe("category dialogs", () => {
  const dialog = (category?: ChannelCategory) => {
    const onSaved = vi.fn();
    const onClose = vi.fn();
    render(<CategoryDialog server={server} category={category} channelCount={2} members={members} roles={roles} selfId="user-1" onSaved={onSaved} onClose={onClose} />);
    return { onSaved, onClose };
  };

  it("creates a private category", async () => {
    const user = userEvent.setup();
    const create = vi.spyOn(api, "createCategory").mockResolvedValue(categories[1]);
    const { onSaved, onClose } = dialog();
    await user.type(screen.getByLabelText("Nome da categoria"), "Staff");
    await user.click(screen.getByRole("radio", { name: /Privada/ }));
    await user.click(screen.getByRole("button", { name: "Mods" }));
    await user.click(screen.getByRole("button", { name: "Criar categoria privada" }));
    expect(create).toHaveBeenCalledWith(server.id, "Staff", expect.objectContaining({ private: true, roles: ["mods"] }));
    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(onSaved).toHaveBeenCalled();
  });

  it("renames without touching the access", async () => {
    const user = userEvent.setup();
    vi.spyOn(api, "categoryAccess").mockResolvedValue({ private: true, roles: ["mods"], members: [] });
    const update = vi.spyOn(api, "updateCategory").mockResolvedValue(categories[1]);
    dialog(categories[1]);
    const name = screen.getByLabelText("Nome da categoria");
    await user.clear(name);
    await user.type(name, "Equipe");
    await screen.findByRole("radio", { name: /Privada/ });
    await user.click(screen.getByRole("button", { name: "Salvar alterações" }));
    expect(update).toHaveBeenCalledWith("staff", { name: "Equipe" });
  });

  it("warns that the channels follow a new access, and shows why it was refused", async () => {
    const user = userEvent.setup();
    vi.spyOn(api, "categoryAccess").mockResolvedValue({ private: false, roles: [], members: [] });
    const update = vi.spyOn(api, "updateCategory").mockRejectedValue(new ApiError("Você não pode gerenciar canais.", 403));
    const { onClose } = dialog(categories[0]);
    await user.click(await screen.findByRole("radio", { name: /Privada/ }));
    expect(screen.getByText(/Os 2 canais desta categoria passam a seguir este acesso/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Salvar alterações" }));
    expect(update).toHaveBeenCalledWith("conversas", { access: { private: true, roles: [], members: [] } });
    expect(await screen.findByRole("alert")).toHaveTextContent("Você não pode gerenciar canais.");
    expect(onClose).not.toHaveBeenCalled();
  });

  it("deletes only the category unless asked to delete its channels", async () => {
    const user = userEvent.setup();
    const remove = vi.spyOn(api, "deleteCategory").mockResolvedValue(undefined);
    const inside = channels.slice(1);
    const { unmount } = render(<DeleteCategoryDialog category={categories[0]} channels={inside} onDeleted={() => {}} onClose={() => {}} />);
    expect(screen.getByRole("radio", { name: /Excluir só a categoria/ })).toBeChecked();
    await user.click(screen.getByRole("button", { name: "Excluir categoria" }));
    expect(remove).toHaveBeenLastCalledWith("conversas", "keep");
    unmount();
    render(<DeleteCategoryDialog category={categories[0]} channels={inside} onDeleted={() => {}} onClose={() => {}} />);
    await user.click(screen.getByRole("radio", { name: /Excluir a categoria e os canais/ }));
    await user.click(screen.getByRole("button", { name: "Excluir categoria e 2 canais" }));
    expect(remove).toHaveBeenLastCalledWith("conversas", "delete");
  });

  it("creates a channel in a private category, whose access it follows", async () => {
    const user = userEvent.setup();
    const create = vi.spyOn(api, "createChannel").mockResolvedValue(channels[0]);
    render(<ServerDialog mode={{ kind: "channel", server, categoryId: "staff" }} categories={categories} members={members} roles={roles} selfId="user-1"
      onClose={() => {}} onServer={() => {}} onChannel={() => {}} />);
    expect(screen.getByLabelText("Categoria")).toHaveValue("staff");
    expect(screen.getByText("Categoria privada: o canal segue o acesso de Staff.")).toBeInTheDocument();
    expect(screen.queryByRole("radio", { name: /Privado/ })).toBeNull();
    await user.type(screen.getByLabelText("Nome do canal"), "cofre");
    await user.click(screen.getByRole("button", { name: "Criar canal privado" }));
    expect(create).toHaveBeenCalledWith(server.id, "cofre", "text", undefined, "staff");
  });
});
