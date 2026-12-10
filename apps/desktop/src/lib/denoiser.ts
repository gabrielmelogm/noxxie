/**
 * The advanced noise suppression of webview calls (Windows and the browser):
 * RNNoise compiled to WebAssembly, in an AudioWorklet before the gate. The
 * native engine (Linux) runs the same network in Rust (`nnnoiseless`, see
 * `packages/call-engine/src/processing.rs`), so both sound alike.
 *
 * The package's main module defines its nodes as subclasses of
 * AudioWorkletNode when it loads, which breaks where Web Audio is missing:
 * only its worklet and binaries are used, and the node is created here.
 */
import workletUrl from "@sapphi-red/web-noise-suppressor/rnnoiseWorklet.js?url";
import wasmUrl from "@sapphi-red/web-noise-suppressor/rnnoise.wasm?url";
import simdUrl from "@sapphi-red/web-noise-suppressor/rnnoise_simd.wasm?url";

/** RNNoise works on 10 ms at 48 kHz: the call's AudioContext runs at it. */
export const DENOISER_RATE = 48_000;
const PROCESSOR = "@sapphi-red/web-noise-suppressor/rnnoise";

/** The smallest module with a SIMD instruction (from `wasm-feature-detect`). */
const SIMD_PROBE = new Uint8Array([
  0, 97, 115, 109, 1, 0, 0, 0, 1, 5, 1, 96, 0, 1, 123, 3, 2, 1, 0, 10, 10, 1, 8, 0, 65, 0, 253, 15, 253, 98, 11,
]);

/** RNNoise's binary, ready for nodes in a context whose worklet loaded it. */
export interface Denoiser {
  wasmBinary: ArrayBuffer;
}

const loaded = new WeakMap<BaseAudioContext, Promise<Denoiser | undefined>>();

async function load(context: AudioContext): Promise<Denoiser | undefined> {
  try {
    const simd = WebAssembly.validate(SIMD_PROBE);
    const [response] = await Promise.all([
      fetch(simd ? simdUrl : wasmUrl),
      context.audioWorklet.addModule(workletUrl),
    ]);
    if (!response.ok) throw new Error(`RNNoise: HTTP ${response.status}`);
    const wasmBinary = await response.arrayBuffer();
    // Compiled here first: where the CSP forbids WebAssembly (no
    // 'wasm-unsafe-eval') the worklet would fail without a word and send
    // silence, so the browser's noise suppression stays instead.
    await WebAssembly.compile(wasmBinary);
    return { wasmBinary };
  } catch (error) {
    console.warn("RNNoise indisponível, usando a supressão de ruído padrão", error);
    return undefined;
  }
}

/**
 * Loads RNNoise into `context`, once. `undefined` where it cannot run (no
 * AudioWorklet or WebAssembly, another sample rate, the files failed): the
 * microphone then keeps WebRTC's noise suppression.
 */
export function loadDenoiser(context: AudioContext | undefined): Promise<Denoiser | undefined> {
  if (!context?.audioWorklet || typeof AudioWorkletNode === "undefined" || typeof WebAssembly === "undefined"
    || context.sampleRate !== DENOISER_RATE) {
    return Promise.resolve(undefined);
  }
  let denoiser = loaded.get(context);
  if (!denoiser) {
    denoiser = load(context);
    loaded.set(context, denoiser);
  }
  return denoiser;
}

/** A mono RNNoise node; `destroy` frees its state in the worklet. */
export function denoiserNode(context: AudioContext, { wasmBinary }: Denoiser) {
  const node = new AudioWorkletNode(context, PROCESSOR, {
    numberOfInputs: 1, numberOfOutputs: 1, outputChannelCount: [1], channelCount: 1, channelCountMode: "explicit",
    processorOptions: { maxChannels: 1, wasmBinary },
  });
  return { node, destroy: () => node.port.postMessage("destroy") };
}
