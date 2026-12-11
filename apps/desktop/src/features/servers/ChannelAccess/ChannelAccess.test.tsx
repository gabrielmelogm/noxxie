import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Channel, Role, ServerMember } from "@noxxie/shared";
import { api } from "@/lib/api";
import { ServerDialog } from "@/features/servers/ServerDialog";
import { audienceOf } from "./ChannelAccess";

const server = { id: "server-1", name: "Estúdio Norte", ownerId: "ana", icon: null };
const member = (id: string, name: string, extra: Partial<ServerMember> = {}): ServerMember =>
  ({ user: { id, name, email: "" }, owner: false, roles: [], status: "online", joinedAt: "2026-12-01T00:00:00Z", ...extra });
const members = [
  member("ana", "Ana", { owner: true }),
  member("me", "Bia"),
  member("diego", "Diego"),
  member("caio", "Caio", { roles: ["mods"] }),
  member("elisa", "Elisa"),
];
const roles: Role[] = [
  { id: "server-1", name: "@everyone", color: null, position: 0, permissions: 0, everyone: true },
  { id: "mods", name: "Moderação", color: 0x2ecc71, position: 1, permissions: 0, everyone: false },
];

beforeEach(() => {
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
    configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); },
  });
  Object.defineProperty(HTMLDialogElement.prototype, "close", {
    configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); },
  });
});

describe("who sees a channel", () => {
  it("counts the owner, the people chosen, those with a role and the creator", () => {
    expect(audienceOf({ private: false, roles: [], members: [] }, members)).toBe(5);
    expect(audienceOf({ private: true, roles: [], members: [] }, members)).toBe(1);
    expect(audienceOf({ private: true, roles: ["mods"], members: ["diego"] }, members, "me")).toBe(4);
  });

  it("creates a private channel for the roles and people chosen", async () => {
    const user = userEvent.setup();
    const created: Channel = { id: "c1", serverId: server.id, name: "diretoria", type: "text", private: true };
    const create = vi.spyOn(api, "createChannel").mockResolvedValue(created);
    const onChannel = vi.fn();
    render(<ServerDialog mode={{ kind: "channel", server }} onClose={() => {}} onServer={() => {}} onChannel={onChannel}
      members={members} roles={roles} selfId="me" />);
    await user.type(screen.getByLabelText("Nome do canal"), "diretoria");
    // Public by default: nothing to choose.
    expect(screen.queryByText("Cargos com acesso")).toBeNull();
    await user.click(screen.getByRole("radio", { name: /Privado/ }));
    expect(screen.getByRole("status")).toHaveTextContent("2 pessoas vão ver este canal.");
    // @everyone is not a choice: that is what a public channel is.
    expect(screen.queryByRole("button", { name: "@everyone" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Moderação" }));
    await user.click(screen.getByRole("checkbox", { name: /Diego/ }));
    expect(screen.getByRole("status")).toHaveTextContent("4 pessoas vão ver este canal.");
    // The owner and whoever creates it always keep access.
    expect(screen.getByRole("checkbox", { name: /Ana/ })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: /Bia/ })).toBeChecked();
    await user.click(screen.getByRole("button", { name: "Criar canal privado" }));
    expect(create).toHaveBeenCalledWith(server.id, "diretoria", "text", { roles: ["mods"], members: ["diego"] });
    expect(onChannel).toHaveBeenCalledWith(created);
  });

  it("changes who sees an existing channel only when it changed", async () => {
    const user = userEvent.setup();
    const channel: Channel = { id: "c1", serverId: server.id, name: "diretoria", type: "voice", private: true };
    vi.spyOn(api, "channelAccess").mockResolvedValue({ private: true, roles: [], members: ["diego"] });
    const save = vi.spyOn(api, "setChannelAccess").mockResolvedValue({ private: false, roles: [], members: [] });
    const rename = vi.spyOn(api, "renameChannel");
    const onChannel = vi.fn();
    render(<ServerDialog mode={{ kind: "edit-channel", server, channel }} onClose={() => {}} onServer={() => {}} onChannel={onChannel}
      members={members} roles={roles} selfId="me" />);
    await waitFor(() => expect(screen.getByRole("checkbox", { name: /Diego/ })).toBeChecked());
    expect(screen.getByText(/Quem estiver na sala sai da chamada/)).toBeInTheDocument();
    await user.click(screen.getByRole("radio", { name: /Público/ }));
    await user.click(screen.getByRole("button", { name: "Salvar" }));
    expect(save).toHaveBeenCalledWith("c1", { private: false, roles: [], members: ["diego"] });
    expect(rename).not.toHaveBeenCalled();
    expect(onChannel).toHaveBeenCalledWith({ ...channel, private: false });
  });
});
