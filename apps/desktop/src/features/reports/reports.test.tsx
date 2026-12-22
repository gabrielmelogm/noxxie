import { render, screen, waitFor, within } from "@testing-library/react";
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
  it("suspends only after confirming, and removes the message with it", async () => {
    vi.spyOn(api, "adminReports").mockResolvedValueOnce([report]).mockResolvedValue([]);
    const resolve = vi.spyOn(api, "resolveReport").mockResolvedValue();
    const user = userEvent.setup();
    render(<AdminReports />);
    expect(await screen.findByText("algo ofensivo")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Suspender conta" }));
    expect(resolve).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Confirmar suspensão" }));
    expect(resolve).toHaveBeenCalledWith("r1", { suspend: true, removeMessage: true });
    await waitFor(() => expect(screen.getByText("Nenhuma denúncia por aqui.")).toBeInTheDocument());
  });
});
