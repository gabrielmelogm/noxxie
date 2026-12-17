import { invoke, isTauri } from "@tauri-apps/api/core";
import { voice } from "@/locales/voice";

export type MediaKind = "microphone" | "camera";
/** A page of System Settings › Privacy & Security. */
export type PrivacyPane = MediaKind | "screen";

/**
 * The macOS app. There the system's privacy permissions (TCC) gate the
 * webview's getUserMedia, and denying one only changes in System Settings.
 */
export const isMacApp = () => isTauri() && typeof navigator !== "undefined" && /Mac/.test(navigator.userAgent);

/** The system blocks the microphone or the camera for this app (macOS). */
export class MediaBlockedError extends Error {
  constructor(readonly kind: MediaKind, readonly restricted: boolean) {
    super(kind === "microphone"
      ? voice.t(restricted ? "micRestrictedMac" : "micBlockedMac")
      : voice.t(restricted ? "cameraRestrictedMac" : "cameraBlockedMac"));
    this.name = "MediaBlockedError";
  }
}

/**
 * Asks macOS for the microphone or the camera before getUserMedia opens it
 * (the system dialog shows only the first time), and throws a
 * `MediaBlockedError` when it is denied. Elsewhere, or if asking fails,
 * getUserMedia decides alone.
 */
export async function ensureMediaPermission(kind: MediaKind): Promise<void> {
  if (!isMacApp()) return;
  let status: unknown;
  try {
    status = await invoke<string>("media_permission", { kind });
  } catch {
    return;
  }
  if (status === "denied" || status === "restricted") throw new MediaBlockedError(kind, status === "restricted");
}

/**
 * Which privacy page fixes `error`, if any: a permission macOS denied (ours,
 * the screen engines' code, or the webview's NotAllowedError when opening
 * `kind`). A restriction by policy has no page the user can change.
 */
export function privacyPane(error: unknown, kind?: MediaKind): PrivacyPane | null {
  if (error instanceof MediaBlockedError) return error.restricted ? null : error.kind;
  if (!isMacApp()) return null;
  if (error === "screen_capture_denied") return "screen";
  const name = typeof error === "object" && error !== null && "name" in error ? String(error.name) : "";
  return kind && name === "NotAllowedError" ? kind : null;
}

/** Opens System Settings at `pane` (macOS only; rejects with a native error code elsewhere). */
export function openPrivacySettings(pane: PrivacyPane) {
  return invoke<void>("open_privacy_settings", { kind: pane });
}
