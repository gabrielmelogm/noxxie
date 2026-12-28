import { act, render, renderHook, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatMessage, OwnTimeout, RealtimeEvent, Server, ServerFilter, ServerMember, ServerTimeout, User } from "@noxxie/shared";
import { TextChannel } from "@/features/chat/TextChannel";
import { ServerRolesProvider } from "@/features/servers/ServerRoles";
import { useTimeouts } from "@/hooks/useTimeouts";
import { api, ApiError } from "@/lib/api";
import { settingsPages } from "@/lib/serverSettingsPages";
import type { Realtime } from "@/lib/realtime";
import { leftText, resetTimeouts, setOwnTimeout, setServerTimeouts, useOwnTimeout, whenText } from "@/lib/timeouts";
import { everyone, role, serverRoles } from "@/test/serverRoles";
import { FilterPage, parseSite, parseWord } from "./FilterPage";
import { TimeoutsPage } from "./TimeoutsPage";
import { ModerationNotice, TimeoutActions } from "./index";

const person = (id: string, name: string): User => ({ id, email: "", name });
const member = (user: User, roles: string[], owner = false): ServerMember => ({ user, owner, roles, status: "online", joinedAt: "2026-11-01T00:00:00Z" });
const dono = person("dono", "Dona Ana"), bia = person("bia", "Bia"), caio = person("caio", "Caio"), leo = person("leo", "Leo");
const roles = [role("admin", "Admin", 3), role("mod", "Moderação", 2, 2048 | 16), role("helper", "Ajuda", 1), everyone()];
const members = [member(dono, [], true), member(bia, ["mod"]), member(caio, ["mod"]), member(leo, [])];
const server: Server = { id: "server", name: "Estúdio", ownerId: "dono" };
const channel = { id: "channel-1", serverId: "server", name: "geral", type: "text" as const };
const soon = (ms = 3_600_000) => new Date(Date.now() + ms).toISOString();
const own = (expiresAt = soon()): OwnTimeout => ({ serverId: "server", serverName: "Estúdio", reason: "ofensas", createdAt: new Date().toISOString(), expiresAt });
const given = (user: User, changes: Partial<ServerTimeout> = {}): ServerTimeout => ({
  id: `t-${user.id}`, user, by: dono, reason: "ofensas", durationSeconds: 3600, createdAt: "2026-12-01T10:00:00Z", expiresAt: soon(), endedAt: null, endedBy: null, ...changes,
});
const as = (self: string, children: React.ReactNode) => <ServerRolesProvider value={serverRoles(self, members, roles)}>{children}</ServerRolesProvider>;
function live() {
  const listeners = new Set<(event: RealtimeEvent) => void>();
  return {
    client: { onEvent: (fn: (event: RealtimeEvent) => void) => { listeners.add(fn); return () => listeners.delete(fn); }, send: () => {} } as unknown as Realtime,
    emit: (event: RealtimeEvent) => act(() => listeners.forEach(fn => fn(event))),
  };
}
const written = (author: User): ChatMessage => ({ id: "1", channelId: channel.id, clientId: "c1", author, content: "oi", createdAt: "2026-11-17T10:00:00Z",
  reactions: [{ emoji: "👍", count: 1, users: ["dono"] }] });

beforeEach(() => {
  vi.restoreAllMocks();
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", { configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); } });
  Object.defineProperty(HTMLDialogElement.prototype, "close", { configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); } });
});
afterEach(() => act(() => resetTimeouts()));

describe("permissions", () => {
  it("opens the filter only for the owner and the timeouts for Dar castigo", () => {
    expect(settingsPages({ owner: false, permissions: 1, top: 1 })).toEqual(["overview"]);
    expect(settingsPages({ owner: false, permissions: 4095, top: 3 })).not.toContain("filter");
    expect(settingsPages({ owner: true, permissions: 0, top: 0 })).toContain("filter");
    expect(settingsPages({ owner: false, permissions: 2048, top: 1 })).toEqual(["timeouts"]);
  });
});

describe("word filter page", () => {
  it("reads words and sites as the API keeps them", () => {
    expect(parseWord("  OTÁRIO ")).toBe("otário");
    expect(parseWord("a!")).toBeNull();
    expect(parseSite("https://www.Exemplo.com/a?b=1")).toBe("exemplo.com");
    expect(parseSite("exemplo.com")).toBe("exemplo.com");
    expect(parseSite("exemplo")).toBeNull();
    expect(parseSite("ftp://exemplo.com")).toBeNull();
  });

  it("only saves when asked, and discards", async () => {
    const saved: ServerFilter = { enabled: true, words: ["otário"], links: [], roles: [], channels: [] };
    vi.spyOn(api, "serverFilter").mockResolvedValue(saved);
    vi.spyOn(api, "channels").mockResolvedValue([channel]);
    const save = vi.spyOn(api, "saveServerFilter").mockImplementation(async (_, filter) => filter);
    const user = userEvent.setup();
    render(as("dono", <FilterPage server={server} />));
    const words = await screen.findByRole("textbox", { name: "Palavras bloqueadas" });
    await user.type(words, "OTARIO{Enter}");
    expect(screen.getByRole("alert")).toHaveTextContent("\"otario\" já está na lista.");
    await user.clear(words);
    await user.type(words, "chato{Enter}");
    expect(screen.getByText("2 palavras")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Descartar" }));
    expect(screen.queryByText("chato")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Salvar" })).not.toBeInTheDocument();

    await user.type(screen.getByRole("textbox", { name: "Links bloqueados" }), "https://www.golpe.com/x{Enter}");
    await user.click(screen.getByRole("button", { name: "Moderação" }));
    await user.click(screen.getByRole("switch", { name: "geral" }));
    await user.click(screen.getByRole("switch", { name: "Filtro ligado" }));
    expect(screen.getByText(/As listas ficam guardadas/)).toBeVisible();
    expect(save).not.toHaveBeenCalled();
    await user.click(screen.getByRole("button", { name: "Salvar" }));
    expect(save).toHaveBeenCalledWith("server", { enabled: false, words: ["otário"], links: ["golpe.com"], roles: ["mod"], channels: ["channel-1"] });
    expect(await screen.findByText(/Filtro salvo/)).toBeVisible();
  });

  it("tries a message against the lists on screen", async () => {
    vi.spyOn(api, "serverFilter").mockResolvedValue({ enabled: true, words: ["otário"], links: [], roles: [], channels: [] });
    vi.spyOn(api, "channels").mockResolvedValue([]);
    const test = vi.spyOn(api, "testServerFilter").mockResolvedValue({ matches: [{ kind: "word", term: "otário" }] });
    const user = userEvent.setup();
    render(as("dono", <FilterPage server={server} />));
    await user.type(await screen.findByRole("textbox", { name: "Testar uma mensagem" }), "seu OTARIO");
    expect(await screen.findByText("Seria recusada: \"otário\" está na lista.")).toBeVisible();
    expect(test).toHaveBeenCalledWith("server", { content: "seu OTARIO", words: ["otário"], links: [] }, expect.any(AbortSignal));
  });
});

describe("a refused message", () => {
  const refused = () => new ApiError("Recusada", 400, "server_filter", { kind: "word", term: "otário" });

  it("goes back to the composer with why", async () => {
    vi.spyOn(api, "messages").mockResolvedValue({ messages: [], hasMore: false });
    vi.spyOn(api, "sendMessage").mockRejectedValue(refused());
    const user = userEvent.setup();
    render(as("leo", <TextChannel channel={channel} realtime={live().client} revision={1} self={leo} />));
    const field = screen.getByRole("textbox");
    await user.type(field, "seu otario");
    await user.click(screen.getByRole("button", { name: "Enviar mensagem" }));
    const notice = await screen.findByRole("alert");
    expect(notice).toHaveTextContent("\"otário\" está na lista de palavras bloqueadas de Estúdio.");
    expect(field).toHaveValue("seu otario");
    expect(screen.queryByText("Não enviada")).not.toBeInTheDocument();
    await user.type(field, "!");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not run over what was typed meanwhile", async () => {
    vi.spyOn(api, "messages").mockResolvedValue({ messages: [], hasMore: false });
    let refuse = (_: unknown) => {};
    vi.spyOn(api, "sendMessage").mockImplementation(() => new Promise((_, reject) => { refuse = reject; }));
    const user = userEvent.setup();
    render(as("leo", <TextChannel channel={channel} realtime={live().client} revision={1} self={leo} />));
    const field = screen.getByRole("textbox");
    await user.type(field, "seu otario");
    await user.click(screen.getByRole("button", { name: "Enviar mensagem" }));
    await user.type(field, "outra");
    await act(async () => refuse(refused()));
    expect(field).toHaveValue("outra");
    expect(screen.getByText("Não enviada")).toBeVisible();
    expect(screen.getByRole("alert")).toHaveTextContent("está na lista de palavras bloqueadas");
  });
});

describe("under a timeout", () => {
  it("shows why and until when instead of the composer, and brings it back at the end", async () => {
    vi.spyOn(api, "messages").mockResolvedValue({ messages: [written(leo)], hasMore: false });
    act(() => setOwnTimeout("server", own(soon(700))));
    render(as("leo", <TextChannel channel={channel} realtime={live().client} revision={1} self={leo} />));
    expect(await screen.findByText("oi")).toBeVisible();
    expect(screen.getByText(/Você está de castigo em Estúdio até/)).toBeVisible();
    expect(screen.getByText(/Motivo: ofensas\./)).toBeVisible();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Editar mensagem" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Adicionar reação" })).not.toBeInTheDocument();
    expect(await screen.findByRole("textbox", {}, { timeout: 3000 })).toBeInTheDocument();
  });

  it("leaves direct conversations alone", async () => {
    vi.spyOn(api, "messages").mockResolvedValue({ messages: [], hasMore: false });
    act(() => setOwnTimeout("server", own()));
    render(<ServerRolesProvider value={null}><TextChannel channel={{ ...channel, type: "dm", serverId: null }} realtime={live().client} revision={1} self={leo} peer={bia} /></ServerRolesProvider>);
    expect(screen.getByRole("textbox")).toBeInTheDocument();
  });

  it("follows the events and tells the person", async () => {
    vi.spyOn(api, "ownTimeouts").mockResolvedValue([]);
    const realtime = live();
    const { result } = renderHook(() => { useTimeouts(realtime.client, 1, 1, "server", false); return useOwnTimeout("server"); });
    render(<ModerationNotice />);
    await act(async () => {});
    realtime.emit({ type: "timeout.updated", serverId: "server", serverName: "Estúdio", timeout: own() });
    expect(result.current?.reason).toBe("ofensas");
    expect(screen.getByRole("alert")).toHaveTextContent("Motivo: ofensas");
    realtime.emit({ type: "timeout.updated", serverId: "server", serverName: "Estúdio", timeout: null });
    expect(result.current).toBeNull();
    expect(screen.getByRole("status")).toHaveTextContent("Seu castigo em Estúdio foi encerrado");
  });
});

describe("giving a timeout", () => {
  it("asks for a reason and sends the duration chosen", async () => {
    const give = vi.spyOn(api, "giveTimeout").mockResolvedValue(own());
    vi.spyOn(api, "timeouts").mockResolvedValue({ active: [given(leo)], history: [] });
    const user = userEvent.setup();
    render(as("bia", <><TimeoutActions user={leo} /><ModerationNotice /></>));
    await user.click(screen.getByRole("button", { name: "Dar castigo" }));
    expect(screen.getByRole("radio", { name: "1 hora" })).toBeChecked();
    const confirm = screen.getByRole("button", { name: "Dar castigo de 1 hora" });
    await user.type(screen.getByRole("textbox", { name: "Motivo" }), " a ");
    expect(confirm).toBeDisabled();
    await user.type(screen.getByRole("textbox", { name: "Motivo" }), "bc");
    await user.click(screen.getByRole("radio", { name: "10 minutos" }));
    await user.click(screen.getByRole("button", { name: "Dar castigo de 10 minutos" }));
    expect(give).toHaveBeenCalledWith("server", "leo", 600, "a bc");
    expect(await screen.findByRole("button", { name: "Encerrar castigo agora" })).toBeEnabled();
    expect(screen.getByRole("status")).toHaveTextContent("Leo está de castigo até");
    expect(screen.getByRole("note")).toHaveTextContent("Motivo: ofensas · por Dona Ana");
  });

  it("explains when the hierarchy is in the way, and hides without the permission", () => {
    const view = render(as("bia", <TimeoutActions user={caio} />));
    expect(screen.getByRole("button", { name: "Dar castigo" })).toBeDisabled();
    expect(screen.getByText(/Caio tem o mesmo cargo que você \(Moderação\)\./)).toBeVisible();
    view.rerender(as("bia", <TimeoutActions user={dono} />));
    expect(screen.getByText(/Dona Ana é dono do servidor\./)).toBeVisible();
    view.rerender(as("leo", <TimeoutActions user={bia} />));
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });

  it("marks who is under one in the chat, for moderators", async () => {
    vi.spyOn(api, "messages").mockResolvedValue({ messages: [written(leo)], hasMore: false });
    act(() => setServerTimeouts("server", { active: [given(leo, { expiresAt: soon(12 * 60_000 - 500) })], history: [] }));
    render(as("bia", <TextChannel channel={channel} realtime={live().client} revision={1} self={bia} />));
    expect(await screen.findByText("de castigo · 12 min")).toBeVisible();
  });
});

describe("timeouts page", () => {
  it("ends one, tells how the others ended and gives the permission to a role", async () => {
    vi.spyOn(api, "timeouts").mockResolvedValueOnce({ active: [given(leo)], history: [
      given(caio, { id: "h1", expiresAt: "2026-12-01T11:00:00Z", endedAt: "2026-12-01T10:30:00Z", endedBy: bia }),
      given(leo, { id: "h2", expiresAt: "2026-11-01T11:00:00Z" }),
    ] }).mockResolvedValue({ active: [], history: [] });
    const end = vi.spyOn(api, "endTimeout").mockResolvedValue();
    const update = vi.spyOn(api, "updateRole").mockResolvedValue(roles[2]);
    const user = userEvent.setup();
    const access = serverRoles("dono", members, roles).self;
    render(as("dono", <TimeoutsPage server={server} access={access} />));
    const history = await screen.findByRole("list", { name: "Histórico" });
    expect(within(history).getAllByRole("listitem")[0]).toHaveTextContent("Encerrado antes por Bia");
    expect(within(history).getAllByRole("listitem")[1]).toHaveTextContent("Terminou no prazo");
    await user.click(screen.getByRole("button", { name: "Encerrar agora o castigo de Leo" }));
    expect(end).toHaveBeenCalledWith("server", "leo");
    await waitFor(() => expect(screen.getByText("Ninguém está de castigo agora.")).toBeVisible());
    expect(screen.getByRole("button", { name: "Moderação" })).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "Ajuda" }));
    expect(update).toHaveBeenCalledWith("server", "helper", { permissions: 2048 });
  });

  it("does not let a moderator without Gerenciar cargos change the roles", async () => {
    vi.spyOn(api, "timeouts").mockResolvedValue({ active: [given(caio)], history: [] });
    render(as("bia", <TimeoutsPage server={server} access={serverRoles("bia", members, roles).self} />));
    expect(await screen.findByRole("button", { name: "Encerrar agora o castigo de Caio" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Ajuda" })).toBeDisabled();
  });
});

describe("times", () => {
  it("says when and how long is left", () => {
    const now = new Date(2026, 11, 10, 9, 0);
    expect(whenText(new Date(2026, 11, 10, 22, 30).toISOString(), now)).toBe("hoje às 22:30");
    expect(whenText(new Date(2026, 11, 11, 8, 5).toISOString(), now)).toBe("amanhã às 08:05");
    expect(whenText(new Date(2026, 11, 17, 8, 5).toISOString(), now)).toBe("17/12 às 08:05");
    const left = (minutes: number) => leftText(new Date(now.getTime() + minutes * 60_000).toISOString(), now.getTime());
    expect([left(0.5), left(59.5), left(125), left(24 * 60), left(7 * 24 * 60 - 30)]).toEqual(["1 min", "1 h", "2 h 5 min", "1 dia", "7 dias"]);
  });
});
