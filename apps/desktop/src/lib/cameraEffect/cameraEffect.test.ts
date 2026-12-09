import { afterEach, describe, expect, it } from "vitest";
import { rgbaToI420 } from "./i420";
import { effectSize } from "./pipelines";
import { cameraBackground, DEFAULT_BACKGROUND, effectInCalls, parseBackground, reloadCameraBackground } from "./settings";

afterEach(() => {
  localStorage.clear();
  reloadCameraBackground();
});

describe("camera background settings", () => {
  it("keeps only known values from storage", () => {
    expect(parseBackground(null)).toEqual(DEFAULT_BACKGROUND);
    expect(parseBackground("not json")).toEqual(DEFAULT_BACKGROUND);
    expect(parseBackground("[1]")).toEqual(DEFAULT_BACKGROUND);
    expect(parseBackground(JSON.stringify({ mode: "image", blur: "light", image: "space", inCalls: false, lite: true })))
      .toEqual({ mode: "image", blur: "light", image: "space", inCalls: false, lite: true });
    expect(parseBackground(JSON.stringify({ mode: "video", blur: 3, image: "../x", inCalls: "yes", lite: 1 }))).toEqual(DEFAULT_BACKGROUND);
    // Saved before "Modo leve" existed: smooth blur.
    expect(parseBackground(JSON.stringify({ mode: "blur" })).lite).toBe(false);
  });

  it("saves changes and falls back to a preset when the user's picture is gone", () => {
    cameraBackground.set({ mode: "blur", blur: "light" });
    expect(parseBackground(localStorage.getItem("noxxie.camera.background"))).toMatchObject({ mode: "blur", blur: "light" });

    cameraBackground.set({ mode: "image", image: "custom" });
    expect(cameraBackground.get().image).toBe(DEFAULT_BACKGROUND.image);

    cameraBackground.setCustomImage("data:image/jpeg;base64,AAAA");
    expect(cameraBackground.get()).toMatchObject({ mode: "image", image: "custom" });
    localStorage.removeItem("noxxie.camera.backgroundImage");
    reloadCameraBackground();
    expect(cameraBackground.customImage()).toBeNull();
  });

  it("sends the effect in calls only when there is one and it is meant for calls", () => {
    expect(effectInCalls({ ...DEFAULT_BACKGROUND, mode: "none" })).toBe(false);
    expect(effectInCalls({ ...DEFAULT_BACKGROUND, mode: "blur", inCalls: false })).toBe(false);
    expect(effectInCalls({ ...DEFAULT_BACKGROUND, mode: "blur", inCalls: true })).toBe(true);
  });
});

describe("frames for the native call", () => {
  it("converts RGBA to limited-range I420 with averaged chroma", () => {
    // 2 × 2 white, then 2 × 2 red.
    const rgba = new Uint8ClampedArray([
      255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255, 255, 0, 0, 255,
      255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 255, 255, 0, 0, 255,
    ]);
    const i420 = rgbaToI420(rgba, 4, 2);
    expect(i420).toHaveLength(4 * 2 * 3 / 2);
    expect([...i420.subarray(0, 8)]).toEqual([235, 235, 82, 82, 235, 235, 82, 82]);
    // U then V, one sample per 2 × 2 block.
    expect([...i420.subarray(8, 10)]).toEqual([128, 90]);
    expect([...i420.subarray(10, 12)]).toEqual([128, 240]);
  });

  it("reuses the output buffer when it fits", () => {
    const out = new Uint8Array(6);
    expect(rgbaToI420(new Uint8ClampedArray(16), 2, 2, out)).toBe(out);
    expect(rgbaToI420(new Uint8ClampedArray(16), 2, 2, new Uint8Array(5))).toHaveLength(6);
  });

  it("scales frames down to the call's height, keeping even sizes", () => {
    expect(effectSize(1280, 720, 360)).toEqual({ width: 640, height: 360 });
    expect(effectSize(640, 480, 720)).toEqual({ width: 640, height: 480 });
    expect(effectSize(1281, 721)).toEqual({ width: 1282, height: 722 });
  });
});
