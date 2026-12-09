/**
 * Finds the person in a camera frame (MediaPipe's selfie segmenter). The
 * runtime (~15 MB of WebAssembly) and the model ship with the app, served
 * from the app's own origin, and are only fetched the first time a
 * background effect is used. Everything runs on this device.
 */
import loaderUrl from "@mediapipe-wasm/vision_wasm_internal.js?url";
import wasmUrl from "@mediapipe-wasm/vision_wasm_internal.wasm?url";
import modelUrl from "@/assets/models/selfie_segmenter.tflite?url";
import type { ImageSegmenter } from "@mediapipe/tasks-vision";

/** The person's mask: one confidence (0–1) per pixel, row by row. */
export interface PersonMask {
  width: number;
  height: number;
  data: Float32Array;
}

export interface Segmenter {
  /** Segments `frame`; the mask is valid until the next call. */
  segment: (frame: TexImageSource) => PersonMask | null;
}

let loading: Promise<Segmenter> | null = null;

async function create(): Promise<Segmenter> {
  const { ImageSegmenter } = await import("@mediapipe/tasks-vision");
  const segmenter: ImageSegmenter = await ImageSegmenter.createFromOptions(
    { wasmLoaderPath: loaderUrl, wasmBinaryPath: wasmUrl },
    {
      // CPU: the GL delegate is not available everywhere (WebKitGTK without GL).
      baseOptions: { modelAssetPath: modelUrl, delegate: "CPU" },
      runningMode: "VIDEO",
      outputConfidenceMasks: true,
      outputCategoryMask: false,
    },
  );
  let last = 0;
  let mask: PersonMask | null = null;
  return {
    segment(frame) {
      // Timestamps must grow, even when two pipelines share the segmenter.
      last = Math.max(last + 1, Math.round(performance.now()));
      mask = null;
      segmenter.segmentForVideo(frame, last, result => {
        const masks = result.confidenceMasks;
        // One mask (the person) or one per class, the person last.
        const person = masks?.[masks.length - 1];
        if (!person) return;
        // Copied: the result is only valid inside the callback.
        mask = { width: person.width, height: person.height, data: person.getAsFloat32Array().slice() };
      });
      return mask;
    },
  };
}

/** The shared segmenter, loaded on first use. A failed load is retried on the next call. */
export function loadSegmenter(): Promise<Segmenter> {
  loading ??= create().catch(error => {
    loading = null;
    throw error;
  });
  return loading;
}
