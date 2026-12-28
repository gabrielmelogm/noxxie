import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi, type MockInstance } from "vitest";
import type { ChatMessage, LinkPreview, RealtimeEvent } from "@noxxie/shared";
import tauri from "../../../../src-tauri/tauri.conf.json";
import { mergeMessages, TextChannel } from "@/features/chat/TextChannel";
import { firstLink } from "@/features/chat/MessageContent";
import { api, ApiError } from "@/lib/api";
import { openExternal } from "@/lib/external";
import type { Realtime } from "@/lib/realtime";
import { DRAFT_DELAY, durationLabel, LinkPreviewCard, LOADING_LIMIT, playerUrl } from ".";

vi.mock("@/lib/external", () => ({ openExternal: vi.fn(async () => {}) }));

const NOW = "2026-12-28T12:00:00Z";
const video: LinkPreview = {
  url: "https://www.youtube.com/watch?v=abc123", site: "youtube.com", kind: "video", title: "Um vídeo", duration: 187,
  image: { url: "/api/files/capa", width: 1280, height: 720 }, player: "/api/embed/youtube/abc123",
};
const article: LinkPreview = { url: "https://example.com/a", site: "example.com", kind: "article", title: "Um artigo", description: "O resumo",
  image: { url: "/api/files/foto", width: 1200, height: 630 }, icon: "/api/files/icone" };
const frames = () => [...document.querySelectorAll("iframe")];
const card = (preview: LinkPreview) => render(<LinkPreviewCard preview={preview} createdAt={NOW} />);

describe("link preview card", () => {
  afterEach(() => vi.useRealTimers());

  it("gives up on a preview that never finishes, on its own", () => {
    vi.useFakeTimers({ now: new Date(NOW) });
    card({ ...article, kind: "loading", title: undefined, description: undefined, image: undefined });
    expect(screen.getByRole("status", { name: "Buscando prévia do link" })).toBeVisible();
    act(() => { vi.advanceTimersByTime(LOADING_LIMIT - 1); });
    expect(screen.getByRole("status")).toBeVisible();
    act(() => { vi.advanceTimersByTime(1); });
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    expect(screen.getByRole("link")).toHaveTextContent("example.com");
    expect(screen.getByText("Sem prévia · abre no navegador")).toBeVisible();
  });

  it("does not wait for an old one, nor longer than the limit with the clock behind", () => {
    vi.useFakeTimers({ now: new Date("2026-12-28T12:01:00Z") });
    const { unmount } = card({ ...article, kind: "loading" });
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
    unmount();
    vi.setSystemTime(new Date("2026-12-28T11:00:00Z"));
    card({ ...article, kind: "loading" });
    act(() => { vi.advanceTimersByTime(LOADING_LIMIT); });
    expect(screen.queryByRole("status")).not.toBeInTheDocument();
  });

  it("loads the player only after the click", async () => {
    card(video);
    expect(frames()).toHaveLength(0);
    expect(screen.getByText("3:07")).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Tocar no noxxie: Um vídeo" }));
    expect(frames()).toHaveLength(1);
    expect(frames()[0].src).toBe(`${window.location.origin}/api/embed/youtube/abc123`);
    expect(frames()[0].getAttribute("sandbox")).toBe("allow-scripts allow-same-origin");
    await userEvent.click(screen.getByRole("link"));
    expect(openExternal).toHaveBeenCalledWith(video.url);
  });

  it("says who made the video, or its description", () => {
    const { rerender } = card({ ...video, description: "Links e mais links", author: { name: "Estúdio Caseiro", handle: "caseiro" } });
    expect(screen.getByRole("link")).toHaveTextContent("Estúdio Caseiro");
    expect(screen.queryByText("Links e mais links")).not.toBeInTheDocument();
    rerender(<LinkPreviewCard preview={{ ...video, description: "O resumo" }} createdAt={NOW} />);
    expect(screen.getByText("O resumo")).toBeVisible();
  });

  it("plays one at a time", async () => {
    render(<><LinkPreviewCard preview={video} createdAt={NOW} />
      <LinkPreviewCard preview={{ ...video, title: "Outro", player: "/api/embed/youtube/xyz" }} createdAt={NOW} /></>);
    await userEvent.click(screen.getByRole("button", { name: /Um vídeo/ }));
    await userEvent.click(screen.getByRole("button", { name: /Outro/ }));
    expect(frames().map(frame => new URL(frame.src).pathname)).toEqual(["/api/embed/youtube/xyz"]);
    // The first one can be played again.
    await userEvent.click(screen.getByRole("button", { name: /Um vídeo/ }));
    expect(frames().map(frame => new URL(frame.src).pathname)).toEqual(["/api/embed/youtube/abc123"]);
  });

  it("plays a reel that came with nothing but the player", async () => {
    const { container } = card({ url: "https://www.instagram.com/reel/Cx_1-a/", site: "instagram.com", kind: "reel", player: "/api/embed/instagram/Cx_1-a" });
    expect(container.firstChild).toHaveClass("reel");
    expect(container.querySelector("img")).toBeNull();
    await userEvent.click(screen.getByRole("button", { name: "Tocar no noxxie: instagram.com" }));
    expect(frames()).toHaveLength(1);
  });

  it("accepts only the API's embed pages as a player", () => {
    for (const bad of ["https://evil.example/api/embed/youtube/a", "//evil.example/api/embed/a/b", "/api/files/x", "/api/embed/../files/x", "/api/embed/youtube/../../files/x", "javascript:alert(1)", undefined]) {
      expect(playerUrl(bad)).toBeUndefined();
    }
    card({ ...video, player: "https://evil.example/" });
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    expect(screen.getByRole("link")).toHaveTextContent("Um vídeo");
  });

  it("shows a post with its author, text and date", () => {
    card({ url: "https://x.com/ana/status/1", site: "x.com", kind: "post", description: "Lançamos hoje", author: { name: "Ana", handle: "@ana" }, publishedAt: "2026-12-20T12:00:00Z" });
    const link = screen.getByRole("link");
    expect(link).toHaveTextContent("Ana@ana");
    expect(link).toHaveTextContent("Lançamos hoje");
    expect(link).toHaveTextContent(/20 de dez\. de 2026 · x\.com/);
  });

  it("opens a page in the browser and ignores images from outside the API", async () => {
    const { container, rerender } = card(article);
    expect([...container.querySelectorAll("img")].map(img => new URL(img.src).pathname)).toEqual(["/api/files/foto", "/api/files/icone"]);
    await userEvent.click(screen.getByRole("link"));
    expect(openExternal).toHaveBeenCalledWith(article.url);
    rerender(<LinkPreviewCard preview={{ ...article, icon: "https://example.com/i.png", image: { url: "https://example.com/p.png", width: 1, height: 1 } }} createdAt={NOW} />);
    expect(container.querySelector("img")).toBeNull();
  });

  it("shows only the domain when there is nothing else, and never opens other schemes", async () => {
    card({ url: "javascript:alert(1)", site: "example.com", kind: "none" });
    await userEvent.click(screen.getByText("example.com"));
    expect(openExternal).not.toHaveBeenCalled();
  });

  it("formats durations", () => {
    expect([5, 187, 3729].map(durationLabel)).toEqual(["0:05", "3:07", "1:02:09"]);
  });

  it("lets the desktop app frame only the API", () => {
    for (const csp of [tauri.app.security.csp, tauri.app.security.devCsp]) {
      expect(csp).toContain("frame-src https://api.noxxie.io http://127.0.0.1:3001 http://localhost:3001;");
    }
  });
});

describe("link previews in the chat", () => {
  const channel = { id: "channel-1", serverId: "server-1", name: "geral", type: "text" as const };
  const me = { id: "me", email: "eu@example.com", name: "Eu" };
  const chat = (id: string, content: string, more: Partial<ChatMessage> = {}): ChatMessage => ({
    id, channelId: channel.id, clientId: `client-${id}`, author: me, content, createdAt: new Date().toISOString(), ...more });
  const open = async (messages: ChatMessage[] = []) => {
    const listeners = new Set<(event: RealtimeEvent) => void>();
    const client = { onEvent: (fn: (event: RealtimeEvent) => void) => { listeners.add(fn); return () => listeners.delete(fn); }, send: vi.fn() } as unknown as Realtime;
    vi.spyOn(api, "messages").mockResolvedValue({ messages, hasMore: false });
    render(<TextChannel channel={channel} realtime={client} revision={1} self={me} />);
    await waitFor(() => expect(screen.queryByText("Sincronizando mensagens…")).not.toBeInTheDocument());
    return { emit: (event: RealtimeEvent) => act(() => listeners.forEach(fn => fn(event))) };
  };
  const type = (value: string) => fireEvent.change(screen.getByRole("textbox"), { target: { value } });
  const draft = () => screen.findByRole("group", { name: "Prévia do link que vai junto da mensagem" }, { timeout: DRAFT_DELAY + 1500 });
  let preview: MockInstance<typeof api.linkPreview>;
  beforeEach(() => { preview = vi.spyOn(api, "linkPreview").mockResolvedValue(article); });

  it("finds the link to preview", () => {
    expect(firstLink("sem link")).toBeNull();
    expect(firstLink("`https://a.com` veja **https://b.com/x**. e https://c.com")).toBe("https://b.com/x");
    expect(firstLink(`${window.location.origin}/?invite=0b0f7a52-54a5-4d3e-9a9b-1f1a1f0e7a11 https://c.com`)).toBe("https://c.com");
  });

  it("goes from loading to the finished card, and keeps it when the send is answered late", async () => {
    const loading = chat("1", article.url, { linkPreview: { url: article.url, site: article.site, kind: "loading" } });
    const live = await open([loading]);
    expect(screen.getByRole("status", { name: "Buscando prévia do link" })).toBeVisible();
    const done = { ...loading, linkPreview: article };
    live.emit({ type: "message.updated", message: done });
    expect(screen.getByText("Um artigo")).toBeVisible();
    expect(mergeMessages([done], [loading])[0].linkPreview).toEqual(article);
  });

  it("shows no card from an older server, for a removed message or for a direct image link", async () => {
    const image = "https://example.com/foto.png";
    await open([chat("1", article.url), chat("2", article.url, { linkPreview: article, moderated: "message" }),
      chat("3", image, { linkPreview: { ...article, url: image } })]);
    expect(screen.queryByText("Um artigo")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ver imagem foto.png" })).toBeVisible();
  });

  it("previews the draft once the typing stops, and sends as before", async () => {
    const send = vi.spyOn(api, "sendMessage").mockImplementation(async (_, clientId, content) => ({ ...chat("5", content), clientId }));
    await open();
    type("veja https://example.com/");
    type("veja https://example.com/a");
    expect(await draft()).toHaveTextContent("Um artigo");
    expect(preview).toHaveBeenCalledTimes(1);
    expect(preview).toHaveBeenCalledWith(article.url, expect.any(AbortSignal));
    // The rest of the text does not ask again.
    type("veja https://example.com/a que legal");
    await userEvent.click(screen.getByRole("button", { name: "Enviar mensagem" }));
    expect(send.mock.calls[0]).toEqual([channel.id, expect.any(String), "veja https://example.com/a que legal"]);
    expect(screen.queryByRole("group", { name: /Prévia do link/ })).not.toBeInTheDocument();
    expect(preview).toHaveBeenCalledTimes(1);
  });

  it("sends and resends without the preview when it was taken out", async () => {
    const send = vi.spyOn(api, "sendMessage").mockRejectedValueOnce(new Error("Sem conexão"));
    await open();
    type(article.url);
    await draft();
    await userEvent.click(screen.getByRole("button", { name: "Enviar sem a prévia" }));
    expect(screen.getByText(/O link vai sem prévia/)).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Enviar mensagem" }));
    await screen.findByText(/Sem conexão/);
    send.mockImplementation(async (_, clientId, content) => ({ ...chat("5", content), clientId }));
    await userEvent.click(screen.getByRole("button", { name: "Reenviar" }));
    await waitFor(() => expect(send).toHaveBeenCalledTimes(2));
    for (const call of send.mock.calls) expect(call[6]).toBe(false);
    expect(send.mock.calls[1][1]).toBe(send.mock.calls[0][1]);
  });

  it("brings the preview back, and another link starts over", async () => {
    await open();
    type(article.url);
    await draft();
    await userEvent.click(screen.getByRole("button", { name: "Enviar sem a prévia" }));
    await userEvent.click(screen.getByRole("button", { name: "Mostrar prévia" }));
    expect(await draft()).toHaveTextContent("Um artigo");
    expect(preview).toHaveBeenCalledTimes(1);
    await userEvent.click(screen.getByRole("button", { name: "Enviar sem a prévia" }));
    type("https://example.com/b");
    expect(screen.queryByText(/O link vai sem prévia/)).not.toBeInTheDocument();
    await draft();
    expect(preview).toHaveBeenCalledTimes(2);
  });

  it("says nothing when the server has no previews", async () => {
    preview.mockRejectedValue(new ApiError("Não encontrado", 404));
    await open();
    type(article.url);
    await waitFor(() => expect(preview).toHaveBeenCalled(), { timeout: DRAFT_DELAY + 1500 });
    await waitFor(() => expect(screen.queryByRole("group", { name: /Prévia do link/ })).not.toBeInTheDocument());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("asks for no draft while a message is edited", async () => {
    await open([chat("1", "oi")]);
    await userEvent.click(screen.getByRole("button", { name: "Editar mensagem" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Editar mensagem" }), { target: { value: article.url } });
    await act(() => new Promise(resolve => setTimeout(resolve, DRAFT_DELAY + 100)));
    expect(preview).not.toHaveBeenCalled();
  });

  it("puts linkPreview in the request only to refuse it", async () => {
    const fetched = vi.fn(async (_url: string, _init: RequestInit) => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetched);
    await api.sendMessage("c", "id", "oi");
    await api.sendMessage("c", "id", "oi", undefined, undefined, undefined, false);
    const bodies = fetched.mock.calls.map(call => JSON.parse(call[1].body as string));
    expect(bodies).toEqual([{ clientId: "id", content: "oi" }, { clientId: "id", content: "oi", linkPreview: false }]);
  });
});
