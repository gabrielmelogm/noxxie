import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { User } from "@noxxie/shared";
import { Settings, type SettingsPage } from "@/features/settings/Settings";
import { sessionToken } from "@/lib/api";
import type { Realtime } from "@/lib/realtime";
import { betaPricing, betaProUser, defaultPlans, defaultPricing, fakeRealtime, freeUser, mockProApi, proUser, stubDialogs } from "@/test/proPlan";

vi.mock("@tauri-apps/api/core", async original => ({ ...await original<object>(), isTauri: () => false, invoke: vi.fn(async () => undefined) }));

/** Settings on `page`, keeping the account and the page as the app does. */
function setup(initial: User, initialPage: SettingsPage = "pro", realtime?: Realtime) {
  let user = initial;
  let page = initialPage;
  const onPage = vi.fn((next: SettingsPage) => { page = next; rerender(view()); });
  const onUserChange = vi.fn((next: User) => { user = next; rerender(view()); });
  const view = () => <Settings user={user} page={page} onPage={onPage} onClose={() => {}} onLogout={() => {}} onDeleteAccount={async () => {}}
    leaving={false} error="" inCall={false} callDevices={null} onUserChange={onUserChange} realtime={realtime} />;
  const { rerender } = render(view());
  return { onPage, onUserChange };
}

function open(user: User, page: SettingsPage = "pro", realtime?: Realtime) {
  const onPage = vi.fn();
  render(<Settings user={user} page={page} onPage={onPage} onClose={() => {}} onLogout={() => {}} onDeleteAccount={async () => {}}
    leaving={false} error="" inCall={false} callDevices={null} onUserChange={() => {}} realtime={realtime} />);
  return onPage;
}

const withBeta = (path: string) => path.endsWith("/config") ? { body: { plans: defaultPlans, pricing: betaPricing } } : undefined;
const trials = (fetch: ReturnType<typeof mockProApi>) =>
  fetch.mock.calls.filter(([input, init]) => init?.method === "POST" && String(input).endsWith("/me/pro/trial"));

const nav = () => screen.getByRole("navigation", { name: "Configurações" });

beforeEach(() => {
  localStorage.clear();
  sessionToken.set("session-token");
  stubDialogs();
});

describe("Noxxie Pro page", () => {
  it("is in the menu for everyone, with the Pro badge", () => {
    mockProApi();
    open(freeUser, "overview");
    const link = within(nav()).getByRole("button", { name: /Noxxie Pro/ });
    expect(within(link).getByTitle("Plano Pro")).toBeVisible();
    expect(within(nav()).queryByRole("button", { name: "Selo Pro" })).not.toBeInTheDocument();
  });

  it("shows the price and the limits from the remote configuration", async () => {
    mockProApi(path => path.endsWith("/config") ? { body: {
      plans: { ...defaultPlans, pro: { ...defaultPlans.pro, roomCapacity: 22, roomScreens: 4 } },
      pricing: { ...defaultPricing, priceCents: 790, periodDays: 15 },
    } } : undefined);
    open(freeUser);
    const hero = await screen.findByRole("region", { name: "Sua tela em alta, suas salas maiores" });
    expect(within(hero).getByText(/R\$\s7,90/)).toBeVisible();
    expect(within(hero).getByText("a cada 15 dias")).toBeVisible();
    expect(hero).toHaveTextContent("Compartilhe em 1080p a 60 fps, guarde até 5 GB na nuvem e receba até 22 pessoas por sala nos seus servidores.");
    expect(within(hero).getByText("Renova 15 dias após a contratação. Cancele quando quiser.")).toBeVisible();

    const table = screen.getByRole("table");
    const row = (name: string) => within(table).getByRole("row", { name: new RegExp(name) });
    expect(row("Resolução da tela compartilhada")).toHaveTextContent("720p1080p");
    expect(row("Quadros por segundo")).toHaveTextContent("30 fps60 fps");
    expect(row("Armazenamento na nuvem")).toHaveTextContent("500 MB5 GB");
    expect(row("Pessoas por sala")).toHaveTextContent("10Até 22");
    expect(row("Telas compartilhadas")).toHaveTextContent("2Até 4");
    expect(row("Selo Pro no perfil")).toHaveTextContent("Sim, se quiser");
    expect(screen.getByText("Sem o Pro, toda tela compartilhada fica em até 720p e fixa em 30 fps.")).toBeVisible();
    expect(screen.getByText("Até 22 pessoas e 4 telas ao mesmo tempo nas salas dos seus servidores.")).toBeVisible();
  });

  it("keeps the subscribe button off while there is no payment", async () => {
    mockProApi();
    open(freeUser);
    const subscribe = await screen.findByRole("button", { name: "Assinar Noxxie Pro" });
    expect(subscribe).toBeDisabled();
    expect(subscribe).toHaveAccessibleDescription("Em breve");
  });

  it("tells subscriptions are coming soon when an administrator turns them on", async () => {
    mockProApi(path => path.endsWith("/config") ? { body: { plans: defaultPlans, pricing: { ...defaultPricing, checkoutAvailable: true } } } : undefined);
    open(freeUser);
    const subscribe = await screen.findByRole("button", { name: "Assinar Noxxie Pro" });
    expect(subscribe).toBeEnabled();
    await userEvent.click(subscribe);
    expect(screen.getByRole("status")).toHaveTextContent("A assinatura chega em breve.");
  });

  it("shows Pro members that they already subscribe, with a way to the badge", async () => {
    mockProApi();
    const onPage = open(proUser);
    expect(await screen.findByText("Você já assina o Noxxie Pro")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Assinar Noxxie Pro" })).not.toBeInTheDocument();
    expect(screen.getByText(/R\$\s5,00/)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Configurar o selo Pro" }));
    expect(onPage).toHaveBeenCalledWith("proBadge");
  });

  it("loads the price again when an administrator changes it", async () => {
    let price = 500;
    mockProApi(path => path.endsWith("/config") ? { body: { plans: defaultPlans, pricing: { ...defaultPricing, priceCents: price } } } : undefined);
    const live = fakeRealtime();
    open(freeUser, "pro", live.client);
    expect(await screen.findByText(/R\$\s5,00/)).toBeVisible();
    price = 1000;
    live.emit({ type: "config.updated" });
    expect(await screen.findByText(/R\$\s10,00/)).toBeVisible();
  });

  it("shows why it could not load", async () => {
    mockProApi(path => path.endsWith("/config") ? { status: 500, body: { error: "Não foi possível carregar." } } : undefined);
    open(freeUser);
    expect(await screen.findByRole("alert")).toHaveTextContent("Não foi possível carregar.");
  });
});

describe("free Pro during the beta", () => {
  it("offers a free try with the beta note, and the price only for after the beta", async () => {
    mockProApi(withBeta);
    open(freeUser);
    const hero = await screen.findByRole("region", { name: "Sua tela em alta, suas salas maiores" });
    const tryFree = within(hero).getByRole("button", { name: "Experimente grátis" });
    expect(tryFree).toBeEnabled();
    expect(tryFree).toHaveAccessibleDescription("O Noxxie Pro fica grátis enquanto durar a versão beta do app.");
    expect(within(hero).getByText("Depois do beta, R$ 5,00 a cada 30 dias.")).toBeVisible();
    expect(within(hero).queryByRole("button", { name: "Assinar Noxxie Pro" })).not.toBeInTheDocument();
    expect(hero).not.toHaveTextContent("Cancele quando quiser");
  });

  it("is not offered when the beta's free Pro is off", async () => {
    mockProApi();
    open(freeUser);
    expect(await screen.findByRole("button", { name: "Assinar Noxxie Pro" })).toBeVisible();
    expect(screen.queryByRole("button", { name: "Experimente grátis" })).not.toBeInTheDocument();
    expect(screen.queryByText("O Noxxie Pro fica grátis enquanto durar a versão beta do app.")).not.toBeInTheDocument();
  });

  it("is not offered to who already has Pro", async () => {
    mockProApi(withBeta);
    open(betaProUser);
    expect(await screen.findByText("Você tem o Noxxie Pro grátis durante o beta")).toBeVisible();
    expect(screen.queryByRole("button", { name: "Experimente grátis" })).not.toBeInTheDocument();
    expect(screen.queryByText("O Noxxie Pro fica grátis enquanto durar a versão beta do app.")).not.toBeInTheDocument();
  });

  it("turns Pro on, keeps the account and opens the badge page", async () => {
    const fetch = mockProApi((path, init) => init?.method === "POST" && path.endsWith("/me/pro/trial")
      ? { body: { ...betaProUser, proSince: "2026-12-17T15:00:00Z" } } : withBeta(path));
    const { onPage, onUserChange } = setup(freeUser);
    await userEvent.click(await screen.findByRole("button", { name: "Experimente grátis" }));
    await waitFor(() => expect(onPage).toHaveBeenCalledWith("proBadge"));
    expect(trials(fetch)).toHaveLength(1);
    expect(trials(fetch)[0][1]!.body).toBeUndefined();
    expect(onUserChange).toHaveBeenCalledWith(expect.objectContaining({ plan: "pro", proSource: "beta" }));
    expect(screen.getByRole("heading", { level: 1, name: "Selo Pro" })).toBeVisible();
    const card = screen.getByRole("region", { name: "Assinatura" });
    expect(within(card).getByText("Grátis durante o beta")).toBeVisible();
    await within(card).findByText("1,2 GB de 5 GB");
  });

  it("shows why the API refused, and stays on the page", async () => {
    mockProApi((path, init) => init?.method === "POST" && path.endsWith("/me/pro/trial")
      ? { status: 409, body: { error: "O Pro grátis da versão beta terminou." } } : withBeta(path));
    const { onPage, onUserChange } = setup(freeUser);
    const tryFree = await screen.findByRole("button", { name: "Experimente grátis" });
    await userEvent.click(tryFree);
    expect(await screen.findByRole("alert")).toHaveTextContent("O Pro grátis da versão beta terminou.");
    expect(tryFree).toBeEnabled();
    expect(onUserChange).not.toHaveBeenCalled();
    expect(onPage).not.toHaveBeenCalledWith("proBadge");
  });
});
