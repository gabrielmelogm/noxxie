import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Plans, Pricing, ProUser, User } from "@noxxie/shared";
import { Settings, type SettingsPage } from "@/features/settings/Settings";
import { sessionToken } from "@/lib/api";
import { proUntil } from "./AdminSettings";

vi.mock("@tauri-apps/api/core", async original => ({ ...await original<object>(), isTauri: () => false, invoke: vi.fn(async () => undefined) }));

const free = { screenMaxHeight: 720, screenMaxFps: 30, storageBytes: 524288000, roomCapacity: 10, roomScreens: 2 } as const;
const pro = { screenMaxHeight: 1080, screenMaxFps: 60, storageBytes: 5368709120, roomCapacity: 20, roomScreens: 5 } as const;
const plans: Plans = { free, pro };
const pricing: Pricing = { priceCents: 500, currency: "BRL", periodDays: 30, checkoutAvailable: false, betaFree: true };
const admin: User = { id: "admin", email: "admin@example.com", name: "Admin", plan: "free", admin: true, showProBadge: true, proUntil: null, limits: free };
const bia: ProUser = { id: "bia", name: "Bia", email: "bia@example.com", avatar: null, plan: "free", pro: false, proUntil: null, proSince: null };

type Handler = (path: string, init?: RequestInit) => { status?: number; body?: unknown } | undefined;
function mockApi(handler: Handler = () => undefined) {
  return vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const path = String(input);
    const result = handler(path, init) ?? (
      path.endsWith("/admin/config") ? { body: { plans, pricing, updatedAt: null } }
      : path.endsWith("/admin/users") || path.endsWith("/admin/reports") ? { body: [] }
      : undefined);
    if (!result) throw new Error(`Unexpected request: ${init?.method || "GET"} ${path}`);
    return new Response(JSON.stringify(result.body), { status: result.status || 200, headers: { "Content-Type": "application/json" } });
  });
}

function open(user: User, page: SettingsPage = "admin", onPage = vi.fn()) {
  render(<Settings user={user} page={page} onPage={onPage} onClose={() => {}} onLogout={() => {}} onDeleteAccount={async () => {}}
    leaving={false} error="" inCall={false} callDevices={null} onUserChange={() => {}} />);
  return onPage;
}

const requests = (fetch: ReturnType<typeof mockApi>, method: string, end: string) =>
  fetch.mock.calls.filter(([input, init]) => (init?.method || "GET") === method && String(input).includes(end));

beforeEach(() => {
  localStorage.clear();
  sessionToken.set("session-token");
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
    configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); },
  });
  Object.defineProperty(HTMLDialogElement.prototype, "close", {
    configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); },
  });
});

describe("administration page", () => {
  it("shows only to administrators", () => {
    mockApi();
    const onPage = open({ ...admin, admin: false }, "overview");
    expect(screen.queryByRole("button", { name: "Administração" })).not.toBeInTheDocument();
    expect(onPage).not.toHaveBeenCalled();
  });

  it("sends whoever is not an administrator back to the overview", () => {
    mockApi();
    const onPage = open({ ...admin, admin: false }, "admin");
    expect(onPage).toHaveBeenCalledWith("overview");
  });

  it("saves the plan limits", async () => {
    const fetch = mockApi((path, init) => init?.method === "PUT" && path.endsWith("/admin/config/plans")
      ? { body: { plans: JSON.parse(String(init.body)), pricing, updatedAt: "2026-12-17T12:00:00Z" } } : undefined);
    open(admin);
    expect(screen.getByRole("button", { name: "Administração" })).toBeInTheDocument();
    const user = userEvent.setup();
    const capacity = await screen.findByRole("spinbutton", { name: "Pessoas por sala no plano Pro" });
    await user.clear(capacity);
    await user.type(capacity, "25");
    const storage = screen.getByRole("spinbutton", { name: "Espaço na nuvem (MB) no plano Grátis" });
    expect(storage).toHaveValue(500);
    await user.click(screen.getByRole("button", { name: "Salvar limites" }));
    expect(await screen.findByText("Limites salvos.")).toBeInTheDocument();
    const [[, init]] = requests(fetch, "PUT", "/admin/config/plans");
    expect(JSON.parse(String(init!.body))).toEqual({ free, pro: { ...pro, roomCapacity: 25 } });
  });

  it("refuses values out of range before calling the API", async () => {
    const fetch = mockApi();
    open(admin);
    const user = userEvent.setup();
    const screens = await screen.findByRole("spinbutton", { name: "Telas por sala no plano Grátis" });
    await user.clear(screens);
    await user.type(screens, "11");
    expect(screens).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText("Use de 1 até o número de pessoas por sala.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Salvar limites" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Corrija os campos marcados antes de salvar.");
    expect(requests(fetch, "PUT", "/admin/config/plans")).toHaveLength(0);
  });

  it("shows the API's refusal", async () => {
    mockApi((path, init) => init?.method === "PUT" && path.endsWith("/admin/config/plans")
      ? { status: 403, body: { error: "Apenas administradores podem fazer isso." } } : undefined);
    open(admin);
    const user = userEvent.setup();
    const capacity = await screen.findByRole("spinbutton", { name: "Pessoas por sala no plano Grátis" });
    await user.clear(capacity);
    await user.type(capacity, "12");
    await user.click(screen.getByRole("button", { name: "Salvar limites" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Apenas administradores podem fazer isso.");
  });

  it("searches accounts and grants Pro with an end date", async () => {
    const granted: ProUser = { ...bia, plan: "pro", pro: true, proUntil: "2027-01-31T23:59:59Z", proSince: "2026-12-17T12:00:00Z" };
    const fetch = mockApi((path, init) => path.includes("/admin/users?") ? { body: [bia] }
      : init?.method === "PUT" && path.endsWith("/admin/users/bia/pro") ? { body: granted } : undefined);
    open(admin);
    const user = userEvent.setup();
    expect(await screen.findByText("Ninguém tem o plano Pro ainda.")).toBeInTheDocument();
    await user.type(screen.getByRole("searchbox", { name: "Buscar contas" }), "bia");
    const results = await screen.findByRole("list", { name: "Resultados da busca" });
    // Typed fast: one search, after the pause.
    expect(requests(fetch, "GET", "/admin/users?")).toHaveLength(1);
    expect(String(requests(fetch, "GET", "/admin/users?")[0][0])).toContain("q=bia");
    const date = within(results).getByLabelText("Validade de Bia");
    await user.type(date, "2001-01-01");
    await user.click(within(results).getByRole("button", { name: "Dar Pro" }));
    expect(within(results).getByRole("alert")).toHaveTextContent("Escolha uma data no futuro");
    await user.clear(date);
    await user.click(within(results).getByRole("button", { name: "Dar Pro" }));
    await waitFor(() => expect(requests(fetch, "PUT", "/admin/users/bia/pro")).toHaveLength(1));
    expect(JSON.parse(String(requests(fetch, "PUT", "/admin/users/bia/pro")[0][1]!.body))).toEqual({ until: null });
    expect(await within(results).findByRole("button", { name: "Tirar Pro" })).toBeInTheDocument();
    expect(within(results).getByText(/desde 17 de dezembro de 2026/)).toBeInTheDocument();
  });

  it("saves the price of Pro in cents", async () => {
    const fetch = mockApi((path, init) => init?.method === "PUT" && path.endsWith("/admin/config/pricing")
      ? { body: { plans, pricing: JSON.parse(String(init.body)), updatedAt: "2026-12-17T12:00:00Z" } } : undefined);
    open(admin);
    const user = userEvent.setup();
    const price = await screen.findByRole("textbox", { name: "Valor (R$)" });
    expect(price).toHaveValue("5,00");
    await user.clear(price);
    await user.type(price, "7,9");
    const period = screen.getByRole("spinbutton", { name: "Período (dias)" });
    await user.clear(period);
    await user.type(period, "31");
    await user.click(screen.getByRole("switch", { name: /Assinatura disponível/ }));
    await user.click(screen.getByRole("button", { name: "Salvar preço" }));
    expect(await screen.findByText("Preço salvo.")).toBeInTheDocument();
    const [[, init]] = requests(fetch, "PUT", "/admin/config/pricing");
    expect(JSON.parse(String(init!.body))).toEqual({ priceCents: 790, currency: "BRL", periodDays: 31, checkoutAvailable: true, betaFree: true });
    expect(price).toHaveValue("7,90");
  });

  it("refuses a price out of range before calling the API", async () => {
    const fetch = mockApi();
    open(admin);
    const user = userEvent.setup();
    const price = await screen.findByRole("textbox", { name: "Valor (R$)" });
    await user.clear(price);
    await user.type(price, "0");
    expect(price).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByText("Use de 0,01 a 1000,00.")).toBeInTheDocument();
    const period = screen.getByRole("spinbutton", { name: "Período (dias)" });
    await user.clear(period);
    await user.type(period, "400");
    expect(screen.getByText("Use de 1 a 365 dias.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Salvar preço" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Corrija os campos marcados antes de salvar.");
    expect(requests(fetch, "PUT", "/admin/config/pricing")).toHaveLength(0);
  });

  it("turns the beta's free Pro off", async () => {
    const fetch = mockApi((path, init) => init?.method === "PUT" && path.endsWith("/admin/config/pricing")
      ? { body: { plans, pricing: JSON.parse(String(init.body)), updatedAt: "2026-12-17T12:00:00Z" } } : undefined);
    open(admin);
    const user = userEvent.setup();
    const betaFree = await screen.findByRole("switch", { name: /Pro grátis durante o beta/ });
    expect(betaFree).toBeChecked();
    await user.click(betaFree);
    expect(betaFree).not.toBeChecked();
    await user.click(screen.getByRole("button", { name: "Salvar preço" }));
    expect(await screen.findByText("Preço salvo.")).toBeInTheDocument();
    const [[, init]] = requests(fetch, "PUT", "/admin/config/pricing");
    expect(JSON.parse(String(init!.body))).toEqual({ ...pricing, betaFree: false });
    expect(betaFree).not.toBeChecked();
  });

  it("reads a configuration without betaFree as off", async () => {
    const { betaFree: _, ...older } = pricing;
    mockApi(path => path.endsWith("/admin/config") ? { body: { plans, pricing: older, updatedAt: null } } : undefined);
    open(admin);
    expect(await screen.findByRole("switch", { name: /Pro grátis durante o beta/ })).not.toBeChecked();
  });

  it("tells how each person got Pro", async () => {
    const since = { plan: "pro" as const, pro: true, proUntil: null, proSince: "2026-12-17T12:00:00Z" };
    mockApi(path => path.endsWith("/admin/users") ? { body: [
      { ...bia, ...since, proSource: "beta" },
      { ...bia, ...since, id: "caio", name: "Caio", email: "caio@example.com", proSource: "admin" },
    ] } : undefined);
    open(admin);
    const list = await screen.findByRole("list", { name: "Quem tem o plano Pro" });
    const [first, second] = within(list).getAllByRole("listitem");
    expect(first).toHaveTextContent("bia@example.com · Pro · desde 17 de dezembro de 2026 · beta");
    expect(second).toHaveTextContent("caio@example.com · Pro · desde 17 de dezembro de 2026 · admin");
  });

  it("reads the end date as the end of that day, in the future and within 10 years", () => {
    const now = new Date("2026-12-17T12:00:00").getTime();
    expect(proUntil("", now)).toEqual({ until: null });
    expect(proUntil("2027-01-31", now)).toEqual({ until: new Date("2027-01-31T23:59:59").toISOString() });
    expect(proUntil("2026-12-16", now)).toEqual({ error: true });
    expect(proUntil("2040-01-01", now)).toEqual({ error: true });
  });
});
