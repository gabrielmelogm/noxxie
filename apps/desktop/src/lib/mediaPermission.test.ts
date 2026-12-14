import { afterEach, describe, expect, it, vi } from "vitest";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { ensureMediaPermission, isMacApp, MediaBlockedError, openPrivacySettings, privacyPane } from "./mediaPermission";

const MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)";
const WINDOWS = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36 Edg/130.0";

function platform(userAgent: string, tauri = true) {
  vi.stubGlobal("isTauri", tauri);
  vi.spyOn(navigator, "userAgent", "get").mockReturnValue(userAgent);
}

function permission(answer: string | (() => never)) {
  const calls: { cmd: string; args: unknown }[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args });
    if (cmd !== "media_permission") return null;
    return typeof answer === "function" ? answer() : answer;
  });
  return calls;
}

afterEach(() => {
  clearMocks();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("isMacApp", () => {
  it("is only the desktop app on a Mac", () => {
    platform(MAC);
    expect(isMacApp()).toBe(true);
    platform(MAC, false);
    expect(isMacApp()).toBe(false);
    platform(WINDOWS);
    expect(isMacApp()).toBe(false);
  });
});

describe("ensureMediaPermission", () => {
  it("asks macOS for the device and lets a granted one through", async () => {
    platform(MAC);
    const calls = permission("granted");
    await expect(ensureMediaPermission("microphone")).resolves.toBeUndefined();
    expect(calls).toEqual([{ cmd: "media_permission", args: { kind: "microphone" } }]);
  });

  it("throws with the settings page when the user denied it", async () => {
    platform(MAC);
    permission("denied");
    const error = await ensureMediaPermission("camera").catch((cause: unknown) => cause);
    expect(error).toBeInstanceOf(MediaBlockedError);
    expect((error as MediaBlockedError).message).toMatch(/Privacidade e Segurança › Câmera/);
    expect(privacyPane(error, "camera")).toBe("camera");
  });

  it("offers no settings page for a restriction by policy", async () => {
    platform(MAC);
    permission("restricted");
    const error = await ensureMediaPermission("microphone").catch((cause: unknown) => cause);
    expect((error as MediaBlockedError).message).toMatch(/política/);
    expect(privacyPane(error, "microphone")).toBeNull();
  });

  it("leaves it to getUserMedia when asking fails", async () => {
    platform(MAC);
    permission(() => { throw "media_permission_failed"; });
    await expect(ensureMediaPermission("microphone")).resolves.toBeUndefined();
  });

  it("asks nothing on Windows, Linux or the browser", async () => {
    const calls = permission("denied");
    platform(WINDOWS);
    await ensureMediaPermission("microphone");
    platform(MAC, false);
    await ensureMediaPermission("camera");
    expect(calls).toEqual([]);
  });
});

describe("privacyPane", () => {
  it("points the webview's and the screen engine's denials to their page on macOS", () => {
    platform(MAC);
    expect(privacyPane(new DOMException("denied", "NotAllowedError"), "microphone")).toBe("microphone");
    expect(privacyPane(new DOMException("denied", "NotAllowedError"))).toBeNull();
    expect(privacyPane("screen_capture_denied")).toBe("screen");
    expect(privacyPane(new DOMException("busy", "NotReadableError"), "camera")).toBeNull();
  });

  it("has no page elsewhere", () => {
    platform(WINDOWS);
    expect(privacyPane(new DOMException("denied", "NotAllowedError"), "microphone")).toBeNull();
    expect(privacyPane("screen_capture_denied")).toBeNull();
  });
});

it("opens the privacy page through the app", async () => {
  const calls = permission("granted");
  await openPrivacySettings("screen");
  expect(calls).toEqual([{ cmd: "open_privacy_settings", args: { kind: "screen" } }]);
});
