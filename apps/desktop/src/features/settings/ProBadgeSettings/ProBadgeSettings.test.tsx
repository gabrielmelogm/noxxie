import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { User } from "@noxxie/shared";
import { Settings, type SettingsPage } from "@/features/settings/Settings";
import { sessionToken } from "@/lib/api";
import { betaProUser, freeUser, mockProApi, proUser, stubDialogs } from "@/test/proPlan";

vi.mock("@tauri-apps/api/core", async original => ({ ...await original<object>(), isTauri: () => false, invoke: vi.fn(async () => undefined) }));

/** Settings on the badge page, keeping the account as the app does. */
function open(initial: User, page: SettingsPage = "proBadge") {
  const onPage = vi.fn();
  const onUserChange = vi.fn();
  const view = (user: User) => <Settings user={user} page={page} onPage={onPage} onClose={() => {}} onLogout={() => {}} onDeleteAccount={async () => {}}
    leaving={false} error="" inCall={false} callDevices={null} onUserChange={next => { onUserChange(next); rerender(view(next)); }} />;
  const { rerender } = render(view(initial));
  return { onPage, onUserChange };
}

const patches = (fetch: ReturnType<typeof mockProApi>) =>
  fetch.mock.calls.filter(([input, init]) => init?.method === "PATCH" && String(input).endsWith("/me")).map(([, init]) => JSON.parse(String(init!.body)));
const badgeIn = (id: string) => within(screen.getByTestId(id)).queryByTitle("Plano Pro");

beforeEach(() => {
  localStorage.clear();
  sessionToken.set("session-token");
  stubDialogs();
});

describe("Pro badge page", () => {
  it("is only for Pro members", () => {
    mockProApi();
    const { onPage } = open(freeUser);
    expect(within(screen.getByRole("navigation", { name: "Configurações" })).queryByRole("button", { name: "Selo Pro" })).not.toBeInTheDocument();
    expect(screen.queryByRole("switch", { name: /Mostrar selo Pro/ })).not.toBeInTheDocument();
    expect(onPage).toHaveBeenCalledWith("pro");
  });

  it("shows the choices and a preview that follows them", async () => {
    mockProApi();
    open(proUser);
    expect(screen.getByRole("heading", { level: 1, name: "Selo Pro" })).toBeVisible();
    expect(screen.getByText("Escolha se as outras pessoas veem que você assina o Noxxie Pro.")).toBeVisible();
    expect(screen.getByRole("switch", { name: /Mostrar selo Pro/ })).toBeChecked();
    expect(screen.getByRole("switch", { name: "No perfil" })).toBeChecked();
    expect(screen.getByRole("switch", { name: "Ao lado do nome nas mensagens" })).toBeChecked();
    expect(screen.getByRole("switch", { name: "Na lista de pessoas" })).not.toBeChecked();
    expect(badgeIn("badge-preview-profile")).toBeVisible();
    expect(badgeIn("badge-preview-message")).toBeVisible();
    expect(badgeIn("badge-preview-member")).toBeNull();
    expect(screen.getByText("Bom dia! Entro na sala às 10h.")).toBeVisible();
    await screen.findByText("1,2 GB de 5 GB");
  });

  it("saves where the badge shows, in the API's order", async () => {
    const fetch = mockProApi((path, init) => init?.method === "PATCH" && path.endsWith("/me")
      ? { body: { ...proUser, ...JSON.parse(String(init.body)) } } : undefined);
    const { onUserChange } = open(proUser);
    await userEvent.click(screen.getByRole("switch", { name: "Na lista de pessoas" }));
    expect(badgeIn("badge-preview-member")).toBeVisible();
    await waitFor(() => expect(onUserChange).toHaveBeenCalled());
    expect(patches(fetch)).toEqual([{ proBadgeIn: ["profile", "messages", "members"] }]);
    await userEvent.click(screen.getByRole("switch", { name: "No perfil" }));
    await waitFor(() => expect(patches(fetch)).toHaveLength(2));
    expect(patches(fetch)[1]).toEqual({ proBadgeIn: ["messages", "members"] });
    await waitFor(() => expect(badgeIn("badge-preview-profile")).toBeNull());
    expect(screen.getByRole("switch", { name: "Na lista de pessoas" })).toBeChecked();
  });

  it("hides the badge everywhere and turns the places off", async () => {
    const fetch = mockProApi((path, init) => init?.method === "PATCH" && path.endsWith("/me")
      ? { body: { ...proUser, pro: undefined, ...JSON.parse(String(init.body)) } } : undefined);
    open(proUser);
    await userEvent.click(screen.getByRole("switch", { name: /Mostrar selo Pro/ }));
    await waitFor(() => expect(patches(fetch)).toEqual([{ showProBadge: false }]));
    expect(screen.getByRole("switch", { name: /Mostrar selo Pro/ })).not.toBeChecked();
    for (const name of ["No perfil", "Ao lado do nome nas mensagens", "Na lista de pessoas"]) {
      await waitFor(() => expect(screen.getByRole("switch", { name })).toBeDisabled());
    }
    expect(badgeIn("badge-preview-profile")).toBeNull();
    expect(badgeIn("badge-preview-message")).toBeNull();
  });

  it("goes back to the saved choice when the API refuses", async () => {
    mockProApi((path, init) => init?.method === "PATCH" && path.endsWith("/me")
      ? { status: 400, body: { error: "Escolha onde o selo aparece: perfil, mensagens ou lista de pessoas." } } : undefined);
    const { onUserChange } = open(proUser);
    const messages = screen.getByRole("switch", { name: "Ao lado do nome nas mensagens" });
    await userEvent.click(messages);
    expect(await screen.findByRole("alert")).toHaveTextContent("Escolha onde o selo aparece");
    expect(messages).toBeChecked();
    expect(badgeIn("badge-preview-message")).toBeVisible();
    expect(onUserChange).not.toHaveBeenCalled();
  });

  it("shows the subscription from the configuration and the account", async () => {
    mockProApi();
    const { onPage } = open(proUser);
    const card = screen.getByRole("region", { name: "Assinatura" });
    expect(await within(card).findByText(/R\$\s5,00 a cada 30 dias/)).toBeVisible();
    expect(await within(card).findByText("1,2 GB de 5 GB")).toBeVisible();
    expect(within(card).getByRole("meter", { name: "Armazenamento" })).toHaveAttribute("aria-valuenow", "24");
    expect(card).toHaveTextContent("Assinado em 17 de dezembro de 2026 · renova em 16 de janeiro de 2027 (30 dias após a contratação). Se cancelar, você continua Pro até lá.");
    expect(within(card).getByRole("button", { name: "Gerenciar assinatura" })).toBeDisabled();
    await userEvent.click(within(card).getByRole("button", { name: "Ver o que o Pro inclui" }));
    expect(onPage).toHaveBeenCalledWith("pro");
  });

  it("shows Pro from the beta as free, with nothing to manage", async () => {
    mockProApi();
    open(betaProUser);
    const card = screen.getByRole("region", { name: "Assinatura" });
    await within(card).findByText("1,2 GB de 5 GB");
    expect(within(card).getByText("Grátis durante o beta")).toBeVisible();
    expect(card).toHaveTextContent("Ativado em 17 de dezembro de 2026. Grátis enquanto durar a versão beta do app.");
    expect(card).not.toHaveTextContent(/R\$/);
    expect(card).not.toHaveTextContent("Assinado em");
    expect(within(card).queryByRole("button", { name: "Gerenciar assinatura" })).not.toBeInTheDocument();
    expect(within(card).getByRole("button", { name: "Ver o que o Pro inclui" })).toBeVisible();
  });

  it("says when Pro has no end date", async () => {
    mockProApi();
    open({ ...proUser, proUntil: null, proSince: null });
    const card = screen.getByRole("region", { name: "Assinatura" });
    expect(card).toHaveTextContent("Sem data para acabar.");
    expect(card).not.toHaveTextContent("Assinado em");
    await within(card).findByText("1,2 GB de 5 GB");
  });
});
