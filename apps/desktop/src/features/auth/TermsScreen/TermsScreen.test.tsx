import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { User } from "@noxxie/shared";
import { api, ApiError } from "@/lib/api";
import { TermsScreen } from "./index";

const ana: User = { id: "ana", email: "ana@example.com", name: "Ana", termsPending: true, termsVersion: "2026-12-22" };

function setup() {
  const props = { onAccepted: vi.fn(), onLogout: vi.fn(async () => {}), onAccountDeleted: vi.fn() };
  render(<TermsScreen user={ana} version="2026-12-22" {...props} />);
  return props;
}

beforeEach(() => {
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); } });
  Object.defineProperty(HTMLDialogElement.prototype, "close", { configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); } });
});

describe("accepting the terms", () => {
  it("needs both confirmations, then records the version shown", async () => {
    const accepted = { ...ana, termsPending: false };
    const send = vi.spyOn(api, "acceptTerms").mockResolvedValue(accepted);
    const user = userEvent.setup();
    const { onAccepted } = setup();
    const button = screen.getByRole("button", { name: "Aceitar e continuar" });
    expect(button).toBeDisabled();
    await user.click(screen.getByLabelText("Li e aceito."));
    expect(button).toBeDisabled();
    await user.click(screen.getByLabelText(/13 anos ou mais/));
    await user.click(button);
    expect(send).toHaveBeenCalledWith("2026-12-22");
    expect(onAccepted).toHaveBeenCalledWith(accepted);
  });

  it("opens the terms on the site", async () => {
    const open = vi.spyOn(window, "open").mockReturnValue(null);
    setup();
    await userEvent.click(screen.getByRole("button", { name: "Termos de Serviço" }));
    expect(open).toHaveBeenCalledWith("https://noxxie.io/pt-BR/terms", "_blank", "noopener,noreferrer");
  });

  it("lets who refuses sign out or delete the account", async () => {
    const remove = vi.spyOn(api, "deleteAccount").mockRejectedValueOnce(new ApiError("Passe a posse do servidor.", 409)).mockResolvedValue();
    const user = userEvent.setup();
    const { onAccountDeleted, onLogout } = setup();
    await user.click(screen.getByRole("button", { name: "Excluir conta" }));
    const dialog = await screen.findByRole("dialog");
    await user.click(screen.getByLabelText("Entendi que não dá para desfazer."));
    const confirm = Array.from(dialog.querySelectorAll("button")).at(-1)!;
    await user.click(confirm);
    expect(await screen.findByRole("alert")).toHaveTextContent("Passe a posse do servidor.");
    expect(onAccountDeleted).not.toHaveBeenCalled();
    await user.click(confirm);
    expect(remove).toHaveBeenCalledTimes(2);
    expect(onAccountDeleted).toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Sair da conta" }));
    expect(onLogout).toHaveBeenCalled();
  });
});
