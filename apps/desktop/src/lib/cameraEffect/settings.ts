import { useSyncExternalStore } from "react";

/** What replaces the space behind the person on camera. */
export type BackgroundMode = "none" | "blur" | "image";
export type BlurStrength = "light" | "strong";
export const PRESET_IMAGES = ["office", "beach", "mountains", "noxxie", "space"] as const;
export type PresetImage = typeof PRESET_IMAGES[number];
/** A preset, or the picture the user sent (kept only on this device). */
export type BackgroundImage = PresetImage | "custom";

export interface CameraBackground {
  mode: BackgroundMode;
  blur: BlurStrength;
  image: BackgroundImage;
  /** Whether calls send the camera with this background (otherwise only the test preview shows it). */
  inCalls: boolean;
  /** "Modo leve": a simpler blur (one pass at 1/10) that spares the processor. */
  lite: boolean;
}

export const DEFAULT_BACKGROUND: CameraBackground = { mode: "none", blur: "strong", image: "beach", inCalls: true, lite: false };

/** Larger pictures are refused before decoding them. */
export const MAX_UPLOAD_BYTES = 5 * 1024 * 1024;
export const UPLOAD_TYPES = ["image/jpeg", "image/png"];

const KEY = "noxxie.camera.background";
const IMAGE_KEY = "noxxie.camera.backgroundImage";

const MODES: BackgroundMode[] = ["none", "blur", "image"];
const BLURS: BlurStrength[] = ["light", "strong"];

/** Reads saved settings, keeping only values this version knows. */
export function parseBackground(raw: string | null): CameraBackground {
  let saved: Record<string, unknown> = {};
  try {
    const value: unknown = raw ? JSON.parse(raw) : {};
    if (value && typeof value === "object" && !Array.isArray(value)) saved = value as Record<string, unknown>;
  } catch { /* Corrupt: defaults. */ }
  const pick = <T,>(value: unknown, allowed: readonly T[], fallback: T) => allowed.includes(value as T) ? value as T : fallback;
  return {
    mode: pick(saved.mode, MODES, DEFAULT_BACKGROUND.mode),
    blur: pick(saved.blur, BLURS, DEFAULT_BACKGROUND.blur),
    image: pick<BackgroundImage>(saved.image, [...PRESET_IMAGES, "custom"], DEFAULT_BACKGROUND.image),
    inCalls: typeof saved.inCalls === "boolean" ? saved.inCalls : DEFAULT_BACKGROUND.inCalls,
    lite: typeof saved.lite === "boolean" ? saved.lite : DEFAULT_BACKGROUND.lite,
  };
}

function read<T>(key: string, parse: (raw: string | null) => T): T {
  try { return parse(localStorage.getItem(key)); } catch { return parse(null); }
}

let current: CameraBackground = read(KEY, parseBackground);
let customImage: string | null = read(IMAGE_KEY, raw => raw?.startsWith("data:image/") ? raw : null);
if (current.image === "custom" && !customImage) current = { ...current, image: DEFAULT_BACKGROUND.image };
const listeners = new Set<() => void>();
const emit = () => listeners.forEach(listener => listener());

export const cameraBackground = {
  get: () => current,
  /** The user's picture as a data URL, or null. */
  customImage: () => customImage,
  set(change: Partial<CameraBackground>) {
    const next = { ...current, ...change };
    if (next.image === "custom" && !customImage) next.image = DEFAULT_BACKGROUND.image;
    current = next;
    try { localStorage.setItem(KEY, JSON.stringify(current)); } catch { /* Optional preference. */ }
    emit();
  },
  /**
   * Keeps the user's picture (already shrunk to a JPEG data URL) and picks
   * it. Throws when the device storage is full.
   */
  setCustomImage(dataUrl: string) {
    localStorage.setItem(IMAGE_KEY, dataUrl);
    customImage = dataUrl;
    cameraBackground.set({ mode: "image", image: "custom" });
  },
  subscribe(listener: () => void) {
    listeners.add(listener);
    return () => { listeners.delete(listener); };
  },
};

/** Whether `settings` changes the picture at all. */
export const hasEffect = (settings: CameraBackground) => settings.mode !== "none";

/** Whether a call should send the camera through the effect. */
export const effectInCalls = (settings = current) => hasEffect(settings) && settings.inCalls;

export function useCameraBackground(): CameraBackground {
  return useSyncExternalStore(cameraBackground.subscribe, cameraBackground.get, cameraBackground.get);
}

/** Re-reads storage (tests). */
export function reloadCameraBackground() {
  current = read(KEY, parseBackground);
  customImage = read(IMAGE_KEY, raw => raw?.startsWith("data:image/") ? raw : null);
  emit();
}
