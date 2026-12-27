import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatMessage, Report, User } from "@noxxie/shared";
import { ProfileButton, ProfileCardProvider } from "@/features/profile/ProfileCard";
import { api } from "@/lib/api";
import { AdminReports, ReportDialog } from "./index";

const bia: User = { id: "bia", email: "", name: "Bia" };
const message: ChatMessage = { id: "7", channelId: "geral", clientId: "c", author: bia, content: "algo ofensivo", createdAt: "2026-12-20T10:00:00Z" };
const report: Report = {
  id: "r1", reason: "hate", details: "Veja isso", snapshot: { name: "Bia", content: "algo ofensivo", attachments: [] }, messageId: "7", messageExists: true,
  serverName: "Clube", reportedId: "bia", reportedName: "Bia", reportedSuspended: false, reporterName: "Ana", createdAt: "2026-12-20T10:00:00Z", resolvedAt: null, removed: false, suspended: false,
  count: 3, reasons: [{ reason: "hate", count: 2 }, { reason: "spam", count: 1 }], allDetails: ["Veja isso", "De novo"], channelName: "geral", reportedCreatedAt: "2026-11-03T12:00:00Z",
  previousReports: 1, reportedServers: [{ id: "s1", name: "Clube", members: 12 }, { id: "s2", name: "Jogos", members: 1 }], resolvedByName: null, bannedServers: 0,
};

beforeEach(() => {
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); } });
  Object.defineProperty(HTMLDialogElement.prototype, "close", { configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); } });
});

describe("reporting", () => {
  it("sends a message's report once a reason is chosen", async () => {
    const send = vi.spyOn(api, "reportMessage").mockResolvedValue();
    const user = userEvent.setup();
    render(<ReportDialog user={bia} message={message} onClose={() => {}} />);
    expect(screen.getByRole("button", { name: "Enviar denúncia" })).toBeDisabled();
    await user.selectOptions(screen.getByLabelText("Motivo"), "hate");
    await user.type(screen.getByLabelText("Detalhes (opcional)"), " de novo ");
    await user.click(screen.getByRole("button", { name: "Enviar denúncia" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Denúncia enviada");
    expect(send).toHaveBeenCalledWith("geral", "7", "hate", "de novo");
  });

  it("offers it in someone else's card, not in one's own", async () => {
    const user = userEvent.setup();
    const { unmount } = render(<ProfileCardProvider profiles={{}} selfId="ana"><ProfileButton user={bia} /></ProfileCardProvider>);
    await user.click(screen.getByRole("button", { name: "Bia" }));
    await user.click(within(screen.getByRole("dialog", { name: "Perfil de Bia" })).getByRole("button", { name: "Denunciar" }));
    expect(screen.getByRole("dialog", { name: "Denunciar Bia" })).toBeInTheDocument();
    unmount();
    render(<ProfileCardProvider profiles={{}} selfId="bia"><ProfileButton user={bia} /></ProfileCardProvider>);
    await user.click(screen.getByRole("button", { name: "Bia" }));
    expect(screen.queryByRole("button", { name: "Denunciar" })).not.toBeInTheDocument();
  });
});

describe("answering reports", () => {
  function open(first: Report[], then: Report[] = []) {
    const list = vi.spyOn(api, "adminReports").mockResolvedValueOnce(first).mockResolvedValue(then);
    const resolve = vi.spyOn(api, "resolveReport").mockResolvedValue();
    const onChange = vi.fn();
    render(<AdminReports counts={{ open: first.length, resolved: 4, oldestAt: null }} onChange={onChange} />);
    return { list, resolve, onChange, user: userEvent.setup() };
  }
  const detail = () => screen.findByRole("article", { name: "Discurso de ódio" });

  it("shows everything said about the same message at once", async () => {
    open([report]);
    const article = await detail();
    expect(article).toHaveTextContent("3 denúncias");
    expect(article).toHaveTextContent("Clube · #geral");
    expect(within(article).getByText("Discurso de ódio · 2")).toBeInTheDocument();
    expect(within(article).getByText("Spam ou golpe · 1")).toBeInTheDocument();
    expect(within(article).getByText("De novo")).toBeInTheDocument();
    expect(within(article).getByText("Conta criada em 3 de novembro de 2026")).toBeInTheDocument();
    expect(within(article).getByText("1 outro conteúdo desta conta já foi denunciado")).toBeInTheDocument();
  });

  it("deletes a message after showing the notice that stays", async () => {
    const { resolve, onChange, user } = open([report]);
    await user.click(within(await detail()).getByRole("button", { name: "Excluir mensagem" }));
    const panel = screen.getByRole("group", { name: "Excluir a mensagem?" });
    expect(panel).toHaveTextContent("Mensagem excluída por burlar as regras.");
    expect(resolve).not.toHaveBeenCalled();
    await user.click(within(panel).getByRole("button", { name: "Excluir mensagem" }));
    expect(resolve).toHaveBeenCalledWith("r1", { removeMessage: true });
    expect(await screen.findByText("Nenhuma denúncia aberta")).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("Denúncia resolvida.");
    expect(onChange).toHaveBeenCalled();
  });

  it("bans from the chosen servers, deleting the message too unless told not to", async () => {
    const { resolve, user } = open([report]);
    await user.click(within(await detail()).getByRole("button", { name: "Banir dos servidores" }));
    const panel = screen.getByRole("group", { name: "Banir Bia de quais servidores?" });
    expect(within(panel).getByRole("button", { name: "Banir de todos (2)" })).toBeEnabled();
    const [clube, jogos] = [/Clube/, /Jogos/].map(name => within(panel).getByRole("checkbox", { name }));
    await user.click(clube);
    await user.click(jogos);
    expect(within(panel).getByRole("button", { name: "Escolha um servidor" })).toBeDisabled();
    await user.click(clube);
    await user.click(within(panel).getByRole("button", { name: "Banir de Clube" }));
    expect(resolve).toHaveBeenLastCalledWith("r1", { banServerIds: ["s1"], removeMessage: true });
  });

  it("leaves the message out of the ban when unchecked", async () => {
    const { resolve, user } = open([report]);
    await user.click(within(await detail()).getByRole("button", { name: "Banir dos servidores" }));
    await user.click(screen.getByRole("checkbox", { name: "Excluir também a mensagem denunciada" }));
    await user.click(screen.getByRole("button", { name: "Banir de todos (2)" }));
    expect(resolve).toHaveBeenCalledWith("r1", { banServerIds: ["s1", "s2"] });
  });

  it("suspends only after confirming, and removes the message with it", async () => {
    const { resolve, user } = open([report]);
    await user.click(within(await detail()).getByRole("button", { name: "Suspender conta" }));
    expect(resolve).not.toHaveBeenCalled();
    await user.click(within(screen.getByRole("group", { name: "Suspender a conta de Bia?" })).getByRole("button", { name: "Suspender conta" }));
    expect(resolve).toHaveBeenCalledWith("r1", { suspend: true, removeMessage: true });
  });

  it("archives with no action, and keeps the report when the API refuses", async () => {
    const { resolve, user } = open([report], [report]);
    resolve.mockRejectedValueOnce(new Error("Sem conexão"));
    const archive = within(await detail()).getByRole("button", { name: "Arquivar sem ação" });
    await user.click(archive);
    expect(await screen.findByRole("alert")).toHaveTextContent("Sem conexão");
    await user.click(archive);
    expect(resolve).toHaveBeenLastCalledWith("r1", {});
    expect(await screen.findByRole("status")).toHaveTextContent("Denúncia resolvida.");
  });

  it("offers neither deleting nor banning when there is nothing to act on", async () => {
    open([{ ...report, messageExists: false, reportedServers: [] }]);
    const article = await detail();
    expect(within(article).queryByRole("button", { name: "Excluir mensagem" })).not.toBeInTheDocument();
    expect(within(article).getByRole("button", { name: "Banir dos servidores" })).toBeDisabled();
    expect(article).toHaveTextContent("Essa pessoa não está em nenhum servidor de onde possa ser banida.");
    expect(article).toHaveTextContent("Esta mensagem já não existe no app.");
  });

  it("keeps a reported image blurred until asked, and opens only http(s) links", async () => {
    const image = { id: "f1", filename: "foto.png", url: "https://files.example/foto.png", contentType: "image/png" };
    const { user } = open([{ ...report, snapshot: { name: "Bia", content: "", attachments: [image, { id: "f2", filename: "ruim.txt", url: "javascript:alert(1)", contentType: "text/plain" }] } }]);
    const article = await detail();
    expect(within(article).getByRole("button", { name: "Excluir mídia" })).toBeInTheDocument();
    expect(within(article).queryByRole("img", { name: /foto\.png/ })).not.toBeInTheDocument();
    expect(within(article).queryByRole("link")).not.toBeInTheDocument();
    expect(within(article).getByText("ruim.txt")).toBeInTheDocument();
    await user.click(within(article).getByRole("button", { name: "Ver imagem" }));
    expect(within(article).getByRole("img", { name: "Imagem denunciada: foto.png" })).toBeInTheDocument();
    await user.click(within(article).getByRole("button", { name: "Ocultar de novo" }));
    expect(within(article).queryByRole("img", { name: /foto\.png/ })).not.toBeInTheDocument();
  });

  it("reopens a resolved one, warning that nothing is undone", async () => {
    const reopen = vi.spyOn(api, "reopenReport").mockResolvedValue();
    const { list, user } = open([], [{ ...report, resolvedAt: "2026-12-21T10:00:00Z", resolvedByName: "Ana", removed: true, bannedServers: 2 }]);
    await screen.findByText("Nenhuma denúncia aberta");
    await user.click(screen.getByRole("button", { name: /Resolvidas/ }));
    const article = await detail();
    expect(list).toHaveBeenLastCalledWith(true, expect.anything());
    expect(article).toHaveTextContent("Mensagem excluída · Pessoa banida de 2 servidores");
    expect(article).toHaveTextContent(/Por Ana em 21 de dez/);
    const button = within(article).getByRole("button", { name: "Reabrir" });
    expect(button).toHaveAccessibleDescription("Reabrir não desfaz a exclusão nem o banimento.");
    await user.click(button);
    expect(reopen).toHaveBeenCalledWith("r1");
    expect(await screen.findByRole("status")).toHaveTextContent("Denúncia reaberta.");
  });
});
