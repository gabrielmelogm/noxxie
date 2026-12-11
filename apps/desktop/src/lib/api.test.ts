import { afterEach, describe, expect, it, vi } from "vitest";
import { api, cachedInvite, INVITE_PREVIEWS_MAX, sessionToken } from "./api";
import type { Invite } from "@noxxie/shared";
import { setLanguagePreference } from "@/i18n";

describe("cachedInvite", () => {
  afterEach(() => {
    vi.restoreAllMocks();
    sessionToken.clear();
  });

  it("keeps only the most recently shown previews", async () => {
    const preview = vi.spyOn(api, "previewInvite").mockImplementation(code => Promise.resolve({ code } as unknown as Invite));
    await cachedInvite("first");
    for (let i = 0; i < INVITE_PREVIEWS_MAX - 1; i++) await cachedInvite(`code-${i}`);
    // Shown again: now the most recent, so the next one pushes out code-0.
    await cachedInvite("FIRST");
    await cachedInvite("one-more");
    expect(preview).toHaveBeenCalledTimes(INVITE_PREVIEWS_MAX + 1);

    await cachedInvite("first");
    expect(preview).toHaveBeenCalledTimes(INVITE_PREVIEWS_MAX + 1);
    await cachedInvite("code-0");
    expect(preview).toHaveBeenCalledTimes(INVITE_PREVIEWS_MAX + 2);
  });
});

describe("runCommand", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    setLanguagePreference(null);
  });

  it("sends the app's language, so the plugin answers in it", async () => {
    const fetch = vi.fn().mockResolvedValue(new Response(JSON.stringify({ id: "i1" }), { status: 202, headers: { "Content-Type": "application/json" } }));
    vi.stubGlobal("fetch", fetch);
    setLanguagePreference("es");
    await api.runCommand("channel-1", "plugin-1", "agenda", { dias: 3 });
    const [url, init] = fetch.mock.calls[0];
    expect(String(url)).toContain("/channels/channel-1/commands");
    expect(JSON.parse(init.body)).toEqual({ pluginId: "plugin-1", command: "agenda", options: { dias: 3 }, locale: "es" });
  });
});
