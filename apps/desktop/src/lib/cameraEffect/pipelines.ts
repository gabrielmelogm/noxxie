import { EffectCompositor } from "./compositor";
import { rgbaToI420 } from "./i420";

/** Frames a second the fallback track pipeline draws. */
const FALLBACK_FPS = 30;
/** How long a native pull waits for a processed frame before answering empty. */
const PULL_WAIT_MS = 250;
/** Pause after the source answered with no frame. */
const IDLE_DELAY_MS = 30;

// Insertable streams (Chromium, so WebView2): not in TypeScript's DOM types yet.
interface TrackProcessor { readable: ReadableStream<VideoFrame> }
interface TrackGenerator extends MediaStreamTrack { writable: WritableStream<VideoFrame> }
declare const MediaStreamTrackProcessor: { new(init: { track: MediaStreamTrack }): TrackProcessor } | undefined;
declare const MediaStreamTrackGenerator: { new(init: { kind: "video" }): TrackGenerator } | undefined;

export interface EffectTrack {
  /** The camera with the effect, to send and to show. */
  track: MediaStreamTrack;
  stream: MediaStream;
  compositor: EffectCompositor;
  /** Stops the effect and the original camera track. */
  stop: () => void;
}

const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

/**
 * Runs a webcam track through the background effect. With insertable
 * streams each camera frame is processed as it arrives, without depending
 * on the page being painted; otherwise a hidden video is drawn on a canvas
 * on a timer and the canvas is captured.
 */
export function effectTrack(source: MediaStreamTrack): EffectTrack {
  const compositor = new EffectCompositor();
  if (typeof MediaStreamTrackProcessor === "function" && typeof MediaStreamTrackGenerator === "function" && typeof VideoFrame === "function") {
    const processor = new MediaStreamTrackProcessor({ track: source });
    const generator = new MediaStreamTrackGenerator({ kind: "video" });
    const abort = new AbortController();
    const transform = new TransformStream<VideoFrame, VideoFrame>({
      transform(frame, controller) {
        try {
          compositor.draw(frame, frame.displayWidth, frame.displayHeight);
          controller.enqueue(new VideoFrame(compositor.output, { timestamp: frame.timestamp }));
        } finally {
          frame.close();
        }
      },
    });
    void processor.readable.pipeThrough(transform, { signal: abort.signal }).pipeTo(generator.writable, { signal: abort.signal }).catch(() => {});
    // The original ending (webcam unplugged) ends the processed track too.
    source.addEventListener("ended", () => generator.stop(), { once: true });
    const stream = new MediaStream([generator]);
    return {
      track: generator, stream, compositor,
      stop: () => {
        abort.abort();
        source.stop();
        generator.stop();
        compositor.dispose();
      },
    };
  }

  const video = document.createElement("video");
  video.muted = true;
  video.playsInline = true;
  video.srcObject = new MediaStream([source]);
  void video.play().catch(() => {});
  let running = true;
  void (async () => {
    while (running) {
      const started = performance.now();
      if (video.readyState >= 2 && video.videoWidth) compositor.draw(video, video.videoWidth, video.videoHeight);
      await sleep(Math.max(0, 1000 / FALLBACK_FPS - (performance.now() - started)));
    }
  })();
  // Some engines only capture a canvas that was drawn on: draw before capturing.
  compositor.output.getContext("2d")?.fillRect(0, 0, 1, 1);
  const stream = compositor.output.captureStream(FALLBACK_FPS);
  const track = stream.getVideoTracks()[0];
  source.addEventListener("ended", () => track.stop(), { once: true });
  return {
    track, stream, compositor,
    stop: () => {
      running = false;
      source.stop();
      track.stop();
      video.pause();
      video.srcObject = null;
      compositor.dispose();
    },
  };
}

export interface NativeEffectOptions {
  /** Largest height drawn (the call's quality); the frame's own when absent. */
  maxHeight?: number;
  /** Receives every processed frame as I420 (the call). */
  push?: (i420: Uint8Array, width: number, height: number) => Promise<void>;
  /** The source failed: the capture ended. */
  onError?: (message: string) => void;
}

/** Even size no taller than `maxHeight`, keeping the frame's proportions. */
export function effectSize(width: number, height: number, maxHeight?: number) {
  const scale = maxHeight && height > maxHeight ? maxHeight / height : 1;
  const even = (value: number) => Math.max(2, Math.round(value * scale / 2) * 2);
  return { width: even(width), height: even(height) };
}

/**
 * Pulls JPEG frames from the native camera, applies the effect and keeps the
 * result: for our own tile (`pull`) and, with `push`, for the call. Runs on
 * timers, not animation frames, so a minimized window keeps sending.
 */
export class NativeEffectLoop {
  readonly compositor: EffectCompositor;
  private running = true;
  private sequence = 0;
  private delivered = 0;
  private waiters: (() => void)[] = [];
  private i420?: Uint8Array;
  private pushing = false;

  constructor(private source: () => Promise<ArrayBuffer>, private options: NativeEffectOptions = {}) {
    this.compositor = new EffectCompositor(!!options.push);
    void this.run();
  }

  private async run() {
    while (this.running) {
      let jpeg: ArrayBuffer;
      try { jpeg = await this.source(); }
      catch (error) {
        if (this.running) this.options.onError?.(error instanceof Error ? error.message : String(error));
        return;
      }
      if (!this.running) return;
      if (!jpeg.byteLength) {
        await sleep(IDLE_DELAY_MS);
        continue;
      }
      let image: ImageBitmap;
      try { image = await createImageBitmap(new Blob([jpeg], { type: "image/jpeg" })); }
      catch { continue; }
      if (!this.running) { image.close(); return; }
      const size = effectSize(image.width, image.height, this.options.maxHeight);
      this.compositor.draw(image, image.width, image.height, size.width, size.height);
      image.close();
      this.sequence++;
      this.waiters.splice(0).forEach(wake => wake());
      this.send(size.width, size.height);
    }
  }

  /** Hands the frame to the call, skipping it while the previous one is still on its way. */
  private send(width: number, height: number) {
    const push = this.options.push;
    if (!push || this.pushing) return;
    const ctx = this.compositor.output.getContext("2d");
    if (!ctx) return;
    const pixels = ctx.getImageData(0, 0, width, height).data;
    this.i420 = rgbaToI420(pixels, width, height, this.i420);
    this.pushing = true;
    const frame = this.i420;
    // A new buffer for the next frame while this one is sent.
    this.i420 = undefined;
    void push(frame, width, height).catch(() => {}).finally(() => {
      this.pushing = false;
      this.i420 ??= frame;
    });
  }

  /** The next processed frame, or an empty buffer when none came in time (like the native pulls). */
  pull = async (): Promise<ImageBitmap | ArrayBuffer> => {
    if (this.running && this.sequence === this.delivered) {
      await new Promise<void>(resolve => {
        const timer = setTimeout(() => {
          this.waiters = this.waiters.filter(wake => wake !== done);
          resolve();
        }, PULL_WAIT_MS);
        const done = () => { clearTimeout(timer); resolve(); };
        this.waiters.push(done);
      });
    }
    if (!this.running || this.sequence === this.delivered) return new ArrayBuffer(0);
    this.delivered = this.sequence;
    // Stopping clears the canvas: an empty answer rather than an error, which would read as a failed capture.
    try { return await createImageBitmap(this.compositor.output); }
    catch { return new ArrayBuffer(0); }
  };

  stop() {
    this.running = false;
    this.waiters.splice(0).forEach(wake => wake());
    this.compositor.dispose();
  }
}
