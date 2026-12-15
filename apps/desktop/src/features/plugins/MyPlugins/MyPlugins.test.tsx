import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { OwnPlugin, PluginFeatureInfo, PluginManifest } from "@noxxie/shared";
import { api } from "@/lib/api";
import { MyPlugins } from "./MyPlugins";

const user = { id: "user-1", name: "Levi" };
const catalog: PluginFeatureInfo[] = [
  { key: "messages.send", label: "Enviar mensagens nos canais, com o selo Plugin", risk: "low", events: [] },
  { key: "messages.read", label: "Ler as mensagens dos canais", risk: "medium", events: ["message.created"] },
  { key: "messages.manage", label: "Apagar e fixar mensagens de outras pessoas", risk: "high", events: [] },
  { key: "commands", label: "Adicionar comandos ao campo de mensagem", risk: "low", events: ["interaction.create"] },
];
const plugin = (manifest: PluginManifest, extra: Partial<OwnPlugin> = {}): OwnPlugin =>
  ({ id: "plugin-1", icon: null, manifest, installations: 0, createdAt: "", updatedAt: "", ...extra });

function editor() {
  return screen.getByRole("dialog", { name: /plugin|Editar/ });
}

describe("my plugins", () => {
  beforeEach(() => {
    localStorage.clear();
    vi.restoreAllMocks();
    vi.spyOn(api, "pluginFeatures").mockResolvedValue(catalog);
    Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
      configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); },
    });
    Object.defineProperty(HTMLDialogElement.prototype, "close", {
      configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); },
    });
  });

  it("creates a plugin step by step and shows its secret once", async () => {
    const ui = userEvent.setup();
    vi.spyOn(api, "myPlugins").mockResolvedValue([]);
    const create = vi.spyOn(api, "createPlugin").mockImplementation(async manifest => plugin(manifest, { secret: "nxs_segredo" }));
    vi.spyOn(api, "servers").mockResolvedValue([{ id: "server-1", name: "Estúdio Norte", ownerId: user.id }]);
    const install = vi.spyOn(api, "installPlugin").mockResolvedValue({} as never);
    render(<MyPlugins user={user} />);
    expect(await screen.findByText("Você ainda não criou nenhum plugin.")).toBeVisible();

    await ui.click(screen.getByRole("button", { name: "Criar plugin" }));
    const dialog = editor();
    expect(within(dialog).getByText("Etapa 1 de 5")).toBeVisible();
    await ui.type(within(dialog).getByLabelText("Nome"), "Placar de fala");
    expect(within(dialog).getByLabelText("Identificador")).toHaveValue("placar-de-fala");
    await ui.type(within(dialog).getByLabelText("Descrição"), "Mostra quem mais falou.");
    // The preview follows the form.
    expect(within(within(dialog).getByRole("complementary", { name: "Prévia" })).getAllByText("Placar de fala")).toHaveLength(2);

    await ui.click(within(dialog).getByRole("button", { name: "Continuar" }));
    await ui.click(await within(dialog).findByRole("checkbox", { name: /Ler as mensagens/ }));
    await ui.type(within(dialog).getByRole("textbox", { name: /precisa de ler as mensagens/ }), "Contar votos.");
    await ui.click(within(dialog).getByRole("checkbox", { name: /Apagar e fixar/ }));
    expect(within(dialog).getByRole("note")).toHaveTextContent("Só o dono do servidor");
    await ui.click(within(dialog).getByRole("checkbox", { name: /Apagar e fixar/ }));

    await ui.click(within(dialog).getByRole("button", { name: "Continuar" }));
    await ui.type(within(dialog).getByRole("textbox", { name: "Nome do novo comando" }), "/placar");
    await ui.type(within(dialog).getByRole("textbox", { name: "Descrição do novo comando" }), "Mostra o placar");
    await ui.type(within(dialog).getByRole("textbox", { name: "Texto pedido pelo novo comando (opcional)" }), "sala");
    await ui.click(within(dialog).getAllByRole("button", { name: "Adicionar" })[0]);
    expect(within(within(dialog).getByRole("list", { name: "Comandos" })).getByText("/placar <sala>")).toBeVisible();
    expect(within(dialog).getByText("interaction.create")).toBeVisible();

    // Creating without an endpoint points to the step that misses it.
    await ui.click(within(dialog).getByRole("button", { name: /Testar e publicar/ }));
    expect(within(dialog).getByRole("group", { name: "O que falta" })).toHaveTextContent("O endereço do plugin deve ser https");
    await ui.click(within(dialog).getByRole("button", { name: "Criar plugin" }));
    expect(within(dialog).getByText("Etapa 4 de 5")).toBeVisible();
    expect(create).not.toHaveBeenCalled();
    await ui.type(within(dialog).getByLabelText("Endereço do plugin"), "https://placar.exemplo.dev/noxxie");

    await ui.click(within(dialog).getByRole("button", { name: "Continuar" }));
    await ui.click(within(dialog).getByRole("button", { name: "Criar plugin" }));
    await waitFor(() => expect(create).toHaveBeenCalledTimes(1));
    expect(create.mock.calls[0][0]).toEqual({
      manifestVersion: 1, id: "placar-de-fala", name: "Placar de fala", version: "1.0.0", description: "Mostra quem mais falou.",
      author: { name: "Levi" }, endpoint: "https://placar.exemplo.dev/noxxie",
      features: { "messages.send": {}, "messages.read": { reason: "Contar votos." }, commands: [{ name: "placar", description: "Mostra o placar", options: [{ name: "sala", type: "string", required: true, maxLength: 200 }] }] },
    });
    expect(await within(dialog).findByText("nxs_segredo")).toBeVisible();
    // The draft is gone once the plugin exists.
    expect(localStorage.getItem("noxxie.pluginDraft")).toBeNull();

    await ui.click(await within(dialog).findByRole("button", { name: "Instalar para testar" }));
    await waitFor(() => expect(install).toHaveBeenCalledWith("server-1", "plugin-1", ["messages.send", "messages.read", "commands"]));
    expect(await within(dialog).findByText(/Instalado/)).toBeVisible();

    await ui.click(within(dialog).getByRole("button", { name: "Fechar" }));
    expect(within(screen.getByRole("list", { name: "Seus plugins" })).getByText("Placar de fala")).toBeVisible();
  }, 15_000);

  it("keeps an unfinished plugin as a draft on this computer", async () => {
    const ui = userEvent.setup();
    vi.spyOn(api, "myPlugins").mockResolvedValue([]);
    render(<MyPlugins user={user} />);
    await ui.click(await screen.findByRole("button", { name: "Criar plugin" }));
    await ui.type(within(editor()).getByLabelText("Nome"), "Enquetes");
    await ui.keyboard("{Escape}");
    const draft = await screen.findByRole("group", { name: "Rascunho" });
    expect(draft).toHaveTextContent("Rascunho: Enquetes");
    await ui.click(within(draft).getByRole("button", { name: "Continuar" }));
    expect(within(editor()).getByLabelText("Nome")).toHaveValue("Enquetes");
  });

  it("edits a plugin as a new version and deletes it", async () => {
    const ui = userEvent.setup();
    const manifest: PluginManifest = {
      manifestVersion: 1, id: "enquetes", name: "Enquetes", version: "1.2.0", description: "Enquetes nos canais.",
      author: { name: "Levi" }, endpoint: "https://enquetes.exemplo.dev/noxxie", features: { "messages.send": {} },
    };
    vi.spyOn(api, "myPlugins").mockResolvedValue([plugin(manifest, { installations: 3 })]);
    const update = vi.spyOn(api, "updatePlugin").mockImplementation(async (_id, next) => plugin(next, { installations: 3 }));
    const remove = vi.spyOn(api, "deletePlugin").mockResolvedValue();
    render(<MyPlugins user={user} />);
    const row = (await screen.findByText("Enquetes")).closest("li")!;
    expect(row).toHaveTextContent("v1.2.0 · instalado em 3 servidores");

    await ui.click(within(row).getByRole("button", { name: "Editar" }));
    expect(within(editor()).getByLabelText("Identificador")).toBeDisabled();
    expect(within(editor()).getByLabelText("Versão")).toHaveValue("1.2.1");
    await ui.click(within(editor()).getByRole("button", { name: /Testar e publicar/ }));
    await ui.click(within(editor()).getByRole("button", { name: "Salvar nova versão" }));
    await waitFor(() => expect(update).toHaveBeenCalledWith("plugin-1", { ...manifest, version: "1.2.1" }));
    await ui.click(within(editor()).getByRole("button", { name: "Fechar" }));
    expect(screen.getByText("Enquetes").closest("li")).toHaveTextContent("v1.2.1");

    await ui.click(screen.getByRole("button", { name: "Excluir Enquetes" }));
    expect(screen.getByRole("group", { name: "Excluir Enquetes" })).toHaveTextContent("O plugin sai de 3 servidores");
    await ui.click(screen.getByRole("button", { name: "Excluir plugin" }));
    await waitFor(() => expect(remove).toHaveBeenCalledWith("plugin-1"));
    expect(screen.queryByText("Enquetes")).not.toBeInTheDocument();
  });
});
