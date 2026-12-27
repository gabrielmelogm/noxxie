import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AdminOverview, Plans, Pricing, ProUser, User } from "@noxxie/shared";
import { Settings, type SettingsPage } from "@/features/settings/Settings";
import { sessionToken } from "@/lib/api";
import { proBelowFree } from "./PlansEditor";
import { proUntil } from "./ProUsers";
import { axisTicks, runningTotal } from "./SignupsChart";

vi.mock("@tauri-apps/api/core", async original => ({ ...await original<object>(), isTauri: () => false, invoke: vi.fn(async () => undefined) }));

const free = { screenMaxHeight: 720, screenMaxFps: 30, storageBytes: 524288000, roomCapacity: 10, roomScreens: 2 } as const;
const pro = { screenMaxHeight: 1080, screenMaxFps: 60, storageBytes: 5368709120, roomCapacity: 20, roomScreens: 5 } as const;
const plans: Plans = { free, pro };
const pricing: Pricing = { priceCents: 500, currency: "BRL", periodDays: 30, checkoutAvailable: false, betaFree: true };
const admin: User = { id: "admin", email: "admin@example.com", name: "Admin", plan: "free", admin: true, showProBadge: true, proUntil: null, limits: free };
const bia: ProUser = { id: "bia", name: "Bia", avatar: null, plan: "free", pro: false, proUntil: null, proSince: null, createdAt: "2026-05-03T12:00:00Z" };
const GB = 1024 ** 3;
const overview: AdminOverview = {
  users: { total: 120, free: 100, pro: 20, proBeta: 15, proAdmin: 5 }, online: 14, inVoice: 1,
  signups: { month: "2026-12", current: 6, previous: 9, previousToDate: 4, currentDaily: [1, 2, 3], previousDaily: [4, 0, 0, 5] },
  storage: { usedBytes: 25 * GB, capacityBytes: 100 * GB, attachmentsBytes: 20 * GB, avatarsBytes: 4 * GB, otherBytes: GB },
  reports: { open: 2, resolved: 7, oldestAt: null }, updatedAt: "2026-12-17T12:00:00Z",
};

type Handler = (path: string, init?: RequestInit) => { status?: number; body?: unknown } | undefined;
function mockApi(handler: Handler = () => undefined) {
  return vi.spyOn(globalThis, "fetch").mockImplementation(async (input, init) => {
    const path = String(input);
    const result = handler(path, init) ?? (
      path.endsWith("/admin/config") ? { body: { plans, pricing, updatedAt: null } }
      : path.endsWith("/admin/overview") ? { body: overview }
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

/** Opens the page at one of its tabs. */
async function openTab(name: string) {
  open(admin);
  const user = userEvent.setup();
  await user.click(screen.getByRole("tab", { name: new RegExp(name) }));
  return user;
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
    const user = await openTab("Planos e preço");
    expect(screen.getByRole("button", { name: "Administração" })).toBeInTheDocument();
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
    const user = await openTab("Planos e preço");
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
    const user = await openTab("Planos e preço");
    const capacity = await screen.findByRole("spinbutton", { name: "Pessoas por sala no plano Grátis" });
    await user.clear(capacity);
    await user.type(capacity, "12");
    await user.click(screen.getByRole("button", { name: "Salvar limites" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("Apenas administradores podem fazer isso.");
  });

  it("saves the price of Pro in cents", async () => {
    const fetch = mockApi((path, init) => init?.method === "PUT" && path.endsWith("/admin/config/pricing")
      ? { body: { plans, pricing: JSON.parse(String(init.body)), updatedAt: "2026-12-17T12:00:00Z" } } : undefined);
    const user = await openTab("Planos e preço");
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
    const user = await openTab("Planos e preço");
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
    const user = await openTab("Planos e preço");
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
    await openTab("Planos e preço");
    expect(await screen.findByRole("switch", { name: /Pro grátis durante o beta/ })).not.toBeChecked();
  });

  it("moves between tabs with the arrows and keeps unsaved limits", async () => {
    mockApi();
    const user = await openTab("Planos e preço");
    const capacity = await screen.findByRole("spinbutton", { name: "Pessoas por sala no plano Pro" });
    await user.clear(capacity);
    await user.type(capacity, "5");
    expect(screen.getByText(/O Pro está abaixo do grátis em: Pessoas por sala\./)).toBeInTheDocument();
    act(() => screen.getByRole("tab", { name: "Planos e preço" }).focus());
    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Visão geral" })).toHaveFocus();
    expect(screen.getByRole("tab", { name: "Visão geral" })).toHaveAttribute("aria-selected", "true");
    await user.keyboard("{ArrowLeft}");
    expect(screen.getByRole("spinbutton", { name: "Pessoas por sala no plano Pro" })).toHaveValue(5);
    await user.click(screen.getByRole("button", { name: "Descartar" }));
    expect(capacity).toHaveValue(20);
    expect(screen.queryByText(/O Pro está abaixo do grátis/)).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Descartar" })).not.toBeInTheDocument();
  });

  it("previews the price as the Noxxie Pro page shows it", async () => {
    mockApi();
    const user = await openTab("Planos e preço");
    expect(await screen.findByText(/R\$\s5,00 a cada 30 dias · grátis durante o beta/)).toBeInTheDocument();
    await user.click(screen.getByRole("switch", { name: /Pro grátis durante o beta/ }));
    expect(screen.getByText("Assinatura indisponível")).toBeInTheDocument();
    await user.click(screen.getByRole("switch", { name: /Assinatura disponível/ }));
    expect(screen.getByText("Assinar Noxxie Pro")).toBeInTheDocument();
  });

  it("tells how each person got Pro, without e-mails", async () => {
    const since = { plan: "pro" as const, pro: true, proUntil: null, proSince: "2026-12-17T12:00:00Z" };
    const fetch = mockApi(path => path.includes("/admin/users") ? { body: [
      { ...bia, ...since, proSource: "beta" },
      { ...bia, ...since, id: "caio", name: "Caio", proSource: "admin", proReason: "Sorteio" },
    ] } : undefined);
    const user = await openTab("Usuários Pro");
    const rows = within(await screen.findByRole("table", { name: "Usuários Pro" })).getAllByRole("row");
    expect(rows[1]).toHaveTextContent(/Conta criada em 3 de mai.*Beta grátis17 de dez.*Enquanto durar o beta/);
    expect(rows[2]).toHaveTextContent(/Motivo: SorteioConcedido.*Sem prazo/);
    expect(screen.getByRole("tabpanel")).not.toHaveTextContent("@");
    const total = screen.getByText("Total no Pro").parentElement!;
    expect(total).toHaveTextContent("20");
    await user.click(screen.getByRole("button", { name: "Beta grátis" }));
    await waitFor(() => expect(requests(fetch, "GET", "/admin/users?source=beta")).toHaveLength(1));
  });

  it("finds someone and grants Pro for a while, with a reason", async () => {
    const other = { ...bia, id: "bia2", createdAt: "2026-08-09T12:00:00Z" };
    const fetch = mockApi((path, init) => path.includes("/admin/users?") ? { body: [bia, other] }
      : init?.method === "PUT" && path.endsWith("/admin/users/bia2/pro") ? { body: { ...other, plan: "pro", pro: true } } : undefined);
    const user = await openTab("Usuários Pro");
    expect(await screen.findByText("Ninguém tem o plano Pro ainda.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Conceder Pro" }));
    const dialog = screen.getByRole("dialog", { name: "Conceder Pro" });
    expect(within(dialog).getByRole("button", { name: "Conceder Pro" })).toBeDisabled();
    await user.type(within(dialog).getByRole("searchbox", { name: "Pessoa" }), "bia");
    const people = await within(dialog).findByRole("list", { name: "Pessoas encontradas" });
    // Typed fast: one search, after the pause.
    expect(requests(fetch, "GET", "/admin/users?q=bia")).toHaveLength(1);
    // Same name: the creation date tells them apart.
    await user.click(within(people).getByRole("button", { name: /9 de ago/ }));
    await user.selectOptions(within(dialog).getByLabelText("Prazo"), "Sem prazo");
    await user.type(within(dialog).getByLabelText("Motivo (só admins veem)"), " Sorteio ");
    await user.click(within(dialog).getByRole("button", { name: "Conceder Pro" }));
    expect(await screen.findByText("Bia agora tem o Pro.")).toBeInTheDocument();
    const [[, init]] = requests(fetch, "PUT", "/admin/users/bia2/pro");
    expect(JSON.parse(String(init!.body))).toEqual({ until: null, reason: "Sorteio" });
    expect(screen.queryByRole("dialog", { name: "Conceder Pro" })).not.toBeInTheDocument();
  });

  it("revokes Pro only after confirming, and Escape closes just that dialog", async () => {
    const pro = { ...bia, plan: "pro" as const, pro: true, proSource: "admin" as const };
    const fetch = mockApi((path, init) => init?.method === "DELETE" ? { body: bia } : path.endsWith("/admin/users") ? { body: [pro] } : undefined);
    const user = await openTab("Usuários Pro");
    await user.click(await screen.findByRole("button", { name: "Revogar o Pro de Bia" }));
    expect(screen.getByRole("alertdialog", { name: "Revogar o Pro de Bia?" })).toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "Usuários Pro" })).toBeInTheDocument();
    expect(requests(fetch, "DELETE", "/admin/users/bia/pro")).toHaveLength(0);
    await user.click(screen.getByRole("button", { name: "Revogar o Pro de Bia" }));
    await user.click(screen.getByRole("button", { name: "Revogar Pro" }));
    expect(await screen.findByText("Pro de Bia revogado.")).toBeInTheDocument();
    expect(requests(fetch, "DELETE", "/admin/users/bia/pro")).toHaveLength(1);
  });

  it("counts the days of Pro from now, or gives no end", () => {
    const now = Date.parse("2026-12-17T12:00:00Z");
    expect(proUntil("30", now)).toBe("2027-01-16T12:00:00.000Z");
    expect(proUntil("none", now)).toBeNull();
  });

  it("names the fields where Pro is below Free", () => {
    expect(proBelowFree({ free, pro })).toEqual([]);
    expect(proBelowFree({ free, pro: { ...pro, screenMaxFps: 30, roomScreens: 1 } })).toEqual(["roomScreens"]);
  });
});

describe("overview", () => {
  afterEach(() => { vi.useRealTimers(); });

  it("shows the numbers and leads to the reports", async () => {
    mockApi();
    open(admin);
    const user = userEvent.setup();
    expect(await screen.findByRole("region", { name: "Usuários cadastrados" })).toHaveTextContent("120100 no grátis · 20 no Pro");
    expect(screen.getByRole("region", { name: "Online agora" })).toHaveTextContent("141 em sala de voz agora");
    expect(screen.getByRole("region", { name: "Novos usuários em dezembro" })).toHaveTextContent("50% a mais que em novembro");
    expect(screen.getByRole("region", { name: "Novos usuários em dezembro" })).toHaveTextContent("Até o dia 3 dos dois meses: 6 e 4");
    expect(screen.getByRole("region", { name: "Espaço no bucket" })).toHaveTextContent("25 GB de 100 GB · 75 GB livres");
    expect(within(screen.getByRole("table", { name: "Para onde vai o espaço do bucket" })).getAllByRole("row")[1]).toHaveTextContent("Anexos em conversas20 GB20%");
    expect(screen.getByRole("tab", { name: /Denúncias/ })).toHaveTextContent("2");
    await user.click(screen.getByRole("button", { name: "Revisar denúncias (2)" }));
    expect(screen.getByRole("tab", { name: /Denúncias/ })).toHaveFocus();
    expect(await screen.findByText("Nenhuma denúncia aberta")).toBeInTheDocument();
  });

  it("does without a capacity or a month to compare with", async () => {
    mockApi(path => path.endsWith("/admin/overview") ? { body: { ...overview,
      signups: { ...overview.signups, previous: 0, previousToDate: 0, previousDaily: [0, 0] },
      storage: { usedBytes: 0, capacityBytes: null, attachmentsBytes: 0, avatarsBytes: 0, otherBytes: 0 } } } : undefined);
    open(admin);
    expect(await screen.findByText("Ninguém se cadastrou em novembro até este dia")).toBeInTheDocument();
    expect(screen.getByText("Tamanho do plano indisponível")).toBeInTheDocument();
    expect(screen.queryByText("Livre")).not.toBeInTheDocument();
    expect(screen.getByRole("tabpanel")).not.toHaveTextContent(/NaN|Infinity|∞/);
  });

  it("reads the chart day by day with the keyboard", async () => {
    mockApi();
    open(admin);
    const chart = await screen.findByRole("group", { name: /dezembro: 6\. novembro: 9\./ });
    fireEvent.keyDown(chart, { key: "ArrowLeft" });
    expect(within(chart).getByRole("status")).toHaveTextContent("Dia 23 dezembro4 novembro");
    fireEvent.keyDown(chart, { key: "End" });
    expect(within(chart).getByRole("status")).toHaveTextContent("Dia 31– dezembro– novembro");
  });

  it("refreshes every 30 seconds, only open and visible", async () => {
    vi.useFakeTimers();
    const fetch = mockApi();
    const visibility = vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
    const count = () => requests(fetch, "GET", "/admin/overview").length;
    open(admin);
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(count()).toBe(1);
    await act(() => vi.advanceTimersByTimeAsync(30_000));
    expect(count()).toBe(2);
    visibility.mockReturnValue("hidden");
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(count()).toBe(2);
    visibility.mockReturnValue("visible");
    await act(async () => { document.dispatchEvent(new Event("visibilitychange")); await vi.advanceTimersByTimeAsync(0); });
    expect(count()).toBe(3);
    fireEvent.click(screen.getByRole("tab", { name: "Usuários Pro" }));
    await act(() => vi.advanceTimersByTimeAsync(60_000));
    expect(count()).toBe(3);
  });

  it("keeps the last numbers when an update fails", async () => {
    let fail = false;
    mockApi(path => path.endsWith("/admin/overview") && fail ? { status: 500, body: { error: "Erro interno." } } : undefined);
    open(admin);
    await screen.findByText("Ao vivo");
    fail = true;
    await act(async () => { document.dispatchEvent(new Event("visibilitychange")); });
    expect(await screen.findByRole("alert")).toHaveTextContent("Não deu para atualizar.");
    expect(screen.queryByText("Ao vivo")).not.toBeInTheDocument();
    expect(screen.getByRole("region", { name: "Usuários cadastrados" })).toHaveTextContent("120");
  });

  it("adds days up and rounds the axis", () => {
    expect(runningTotal([1, 0, 4])).toEqual([1, 1, 5]);
    expect(axisTicks(0)).toEqual([0, 1]);
    expect(axisTicks(9)).toEqual([0, 5, 10]);
    expect(axisTicks(318)).toEqual([0, 100, 200, 300, 400]);
  });
});
