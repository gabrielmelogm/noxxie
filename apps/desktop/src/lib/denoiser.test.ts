import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { DENOISER_RATE, denoiserNode, loadDenoiser } from "./denoiser";

function context(sampleRate = DENOISER_RATE, addModule = vi.fn().mockResolvedValue(undefined)) {
  return { sampleRate, audioWorklet: { addModule } } as unknown as AudioContext & { audioWorklet: { addModule: typeof addModule } };
}

/** The smallest valid module: the header alone. */
const wasm = new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0]).buffer;

beforeEach(() => {
  vi.stubGlobal("AudioWorkletNode", class {
    port = { postMessage: vi.fn() };
    constructor(public context: unknown, public name: string, public options: unknown) {}
  });
  vi.stubGlobal("fetch", vi.fn().mockResolvedValue({ ok: true, arrayBuffer: () => Promise.resolve(wasm) }));
  vi.spyOn(console, "warn").mockImplementation(() => {});
});
afterEach(() => { vi.unstubAllGlobals(); vi.restoreAllMocks(); });

describe("RNNoise in the webview", () => {
  it("loads its worklet and binary once per context", async () => {
    const audio = context();
    const first = await loadDenoiser(audio);
    expect(first?.wasmBinary).toBe(wasm);
    expect(await loadDenoiser(audio)).toBe(first);
    expect(audio.audioWorklet.addModule).toHaveBeenCalledTimes(1);
    expect(fetch).toHaveBeenCalledTimes(1);
    expect(String(vi.mocked(fetch).mock.calls[0][0])).toMatch(/rnnoise(_simd)?\.wasm/);
  });

  it("is unavailable without AudioWorklet, at another sample rate or when its files fail", async () => {
    expect(await loadDenoiser(undefined)).toBeUndefined();
    expect(await loadDenoiser({ sampleRate: DENOISER_RATE } as AudioContext)).toBeUndefined();
    expect(await loadDenoiser(context(44_100))).toBeUndefined();
    expect(await loadDenoiser(context(DENOISER_RATE, vi.fn().mockRejectedValue(new Error("CSP"))))).toBeUndefined();
    vi.mocked(fetch).mockResolvedValueOnce({ ok: false, status: 404 } as Response);
    expect(await loadDenoiser(context())).toBeUndefined();
    // The CSP forbids WebAssembly: the worklet would only send silence.
    vi.spyOn(WebAssembly, "compile").mockRejectedValueOnce(new WebAssembly.CompileError("CSP"));
    expect(await loadDenoiser(context())).toBeUndefined();
  });

  it("creates a mono node with the binary and frees it on destroy", async () => {
    const audio = context();
    const denoiser = (await loadDenoiser(audio))!;
    const { node, destroy } = denoiserNode(audio, denoiser);
    const created = node as unknown as { name: string; options: { processorOptions: unknown; channelCount: number } };
    expect(created.name).toBe("@sapphi-red/web-noise-suppressor/rnnoise");
    expect(created.options).toMatchObject({ channelCount: 1, processorOptions: { maxChannels: 1, wasmBinary: wasm } });
    destroy();
    expect(node.port.postMessage).toHaveBeenCalledWith("destroy");
  });
});
