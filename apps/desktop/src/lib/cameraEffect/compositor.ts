import { paintPreset } from "./backgrounds";
import { loadSegmenter, type PersonMask, type Segmenter } from "./segmenter";
import { cameraBackground, type CameraBackground } from "./settings";

/*
 * Blur without `ctx.filter`, which WebKitGTK lacks: shrinking the frame and
 * enlarging it back with smoothing.
 *
 * Smooth (default): halves the frame `BLUR_LEVELS` times, then doubles it
 * back one step at a time. Each enlargement smooths the one before, which
 * approaches a Gaussian blur, with no visible squares.
 *
 * "Modo leve": one shrink to `LITE_SCALE` and one stretch back. Two draws
 * instead of about a dozen, but the enlarged pixels show as soft squares.
 */
const BLUR_LEVELS: Record<CameraBackground["blur"], number> = { light: 3, strong: 5 };
const LITE_SCALE = 1 / 10;

/** Width the segmenter sees (the model works at 256 × 256 anyway). */
const SEGMENT_WIDTH = 256;

export type EffectStatus = "loading" | "ready" | "failed";

function canvas(width = 1, height = 1): HTMLCanvasElement {
  const element = document.createElement("canvas");
  element.width = width;
  element.height = height;
  return element;
}

function context(element: HTMLCanvasElement) {
  const ctx = element.getContext("2d");
  if (!ctx) throw new Error("canvas 2d unavailable");
  return ctx;
}

function fit(element: HTMLCanvasElement, width: number, height: number) {
  if (element.width !== width || element.height !== height) {
    element.width = width;
    element.height = height;
  }
}

/** Draws `image` covering a `width` × `height` area, cropping what is left over. */
function drawCover(ctx: CanvasRenderingContext2D, image: CanvasImageSource & { width: number; height: number }, width: number, height: number) {
  const scale = Math.max(width / image.width, height / image.height);
  const w = image.width * scale, h = image.height * scale;
  ctx.drawImage(image, (width - w) / 2, (height - h) / 2, w, h);
}

/**
 * Composes camera frames with the current background effect on `output`.
 * The frame is drawn unchanged until the segmenter has loaded, or if it
 * failed to (the error is in `status`).
 */
export class EffectCompositor {
  readonly output = canvas();
  status: EffectStatus = "loading";
  onStatus?: (status: EffectStatus) => void;
  private segmenter: Segmenter | null = null;
  private small = canvas();
  private maskCanvas = canvas();
  private maskData: ImageData | null = null;
  private person = canvas();
  private blurred = canvas();
  /** Levels of the smooth blur, from half size down. */
  private pyramid: HTMLCanvasElement[] = [];
  private backdrop = canvas();
  private backdropKey = "";
  private customImage: HTMLImageElement | null = null;
  private customUrl: string | null = null;
  private disposed = false;

  /** `readBack`: the output is read every frame (`getImageData`), so it is kept in memory. */
  constructor(readBack = false) {
    if (readBack) this.output.getContext("2d", { willReadFrequently: true });
    loadSegmenter().then(segmenter => {
      if (this.disposed) return;
      this.segmenter = segmenter;
      this.setStatus("ready");
    }, error => {
      console.warn("Efeito de fundo indisponível:", error);
      if (!this.disposed) this.setStatus("failed");
    });
  }

  private setStatus(status: EffectStatus) {
    this.status = status;
    this.onStatus?.(status);
  }

  /**
   * Draws `frame` (`width` × `height`) on `output` at `outWidth` ×
   * `outHeight`, with `settings`' effect.
   */
  draw(frame: CanvasImageSource, width: number, height: number, outWidth = width, outHeight = height, settings = cameraBackground.get()) {
    const out = context(this.output);
    fit(this.output, outWidth, outHeight);
    const mask = settings.mode !== "none" && this.segmenter ? this.segment(frame, width, height) : null;
    if (!mask) {
      out.drawImage(frame, 0, 0, outWidth, outHeight);
      return;
    }
    // Background.
    if (settings.mode === "blur") {
      const blurred = settings.lite
        ? this.liteBlur(frame, outWidth, outHeight)
        : this.smoothBlur(frame, outWidth, outHeight, BLUR_LEVELS[settings.blur]);
      out.imageSmoothingEnabled = true;
      out.imageSmoothingQuality = "high";
      out.drawImage(blurred, 0, 0, outWidth, outHeight);
    } else {
      out.drawImage(this.background(settings, outWidth, outHeight), 0, 0);
    }
    // The person, cut out with the (smoothly enlarged) mask.
    fit(this.person, outWidth, outHeight);
    const person = context(this.person);
    person.globalCompositeOperation = "copy";
    person.imageSmoothingEnabled = true;
    person.imageSmoothingQuality = "high";
    person.drawImage(mask, 0, 0, outWidth, outHeight);
    person.globalCompositeOperation = "source-in";
    person.drawImage(frame, 0, 0, outWidth, outHeight);
    person.globalCompositeOperation = "source-over";
    out.drawImage(this.person, 0, 0);
  }

  /** One shrink to `LITE_SCALE`; the caller stretches it back. */
  private liteBlur(frame: CanvasImageSource, width: number, height: number): HTMLCanvasElement {
    fit(this.blurred, Math.max(2, Math.round(width * LITE_SCALE)), Math.max(2, Math.round(height * LITE_SCALE)));
    const ctx = context(this.blurred);
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(frame, 0, 0, this.blurred.width, this.blurred.height);
    return this.blurred;
  }

  /**
   * Halves `frame` `levels` times, then doubles it back to half its size;
   * the caller draws the result (half size) at full size.
   */
  private smoothBlur(frame: CanvasImageSource, width: number, height: number, levels: number): HTMLCanvasElement {
    const sizes: { width: number; height: number }[] = [];
    let w = width, h = height;
    for (let level = 0; level < levels; level++) {
      w = Math.max(2, Math.round(w / 2));
      h = Math.max(2, Math.round(h / 2));
      sizes.push({ width: w, height: h });
    }
    let source: CanvasImageSource = frame;
    sizes.forEach((size, level) => {
      const target = this.pyramid[level] ??= canvas();
      fit(target, size.width, size.height);
      const ctx = context(target);
      ctx.globalCompositeOperation = "copy";
      ctx.imageSmoothingEnabled = true;
      ctx.imageSmoothingQuality = "high";
      ctx.drawImage(source, 0, 0, size.width, size.height);
      source = target;
    });
    for (let level = levels - 2; level >= 0; level--) {
      const target = this.pyramid[level];
      context(target).drawImage(this.pyramid[level + 1], 0, 0, target.width, target.height);
    }
    return this.pyramid[0];
  }

  /** The mask of `frame` as an alpha-only canvas, or null when segmenting failed. */
  private segment(frame: CanvasImageSource, width: number, height: number): HTMLCanvasElement | null {
    const w = SEGMENT_WIDTH;
    const h = Math.max(2, Math.round(SEGMENT_WIDTH * height / width));
    fit(this.small, w, h);
    context(this.small).drawImage(frame, 0, 0, w, h);
    let mask: PersonMask | null;
    try { mask = this.segmenter!.segment(this.small); }
    catch (error) {
      console.warn("Falha ao segmentar o quadro da câmera:", error);
      return null;
    }
    if (!mask) return null;
    fit(this.maskCanvas, mask.width, mask.height);
    const ctx = context(this.maskCanvas);
    if (!this.maskData || this.maskData.width !== mask.width || this.maskData.height !== mask.height) {
      this.maskData = ctx.createImageData(mask.width, mask.height);
    }
    const pixels = this.maskData.data;
    const { data } = mask;
    for (let i = 0, j = 3; i < data.length; i++, j += 4) {
      // Sharpens the soft edge a little, so the background does not bleed in.
      const alpha = (data[i] - 0.25) * 2;
      pixels[j] = alpha <= 0 ? 0 : alpha >= 1 ? 255 : alpha * 255;
    }
    ctx.putImageData(this.maskData, 0, 0);
    return this.maskCanvas;
  }

  /** The chosen picture at the output's size, redrawn only when it changes. */
  private background(settings: CameraBackground, width: number, height: number): HTMLCanvasElement {
    const custom = settings.image === "custom" ? cameraBackground.customImage() : null;
    if (custom && custom !== this.customUrl) {
      this.customUrl = custom;
      this.customImage = new Image();
      this.customImage.onload = () => { this.backdropKey = ""; };
      this.customImage.src = custom;
    }
    const ready = !custom || (this.customImage?.complete && this.customImage.naturalWidth > 0);
    const key = `${custom ? custom.length + custom.slice(-32) : settings.image}:${width}x${height}:${ready}`;
    if (key === this.backdropKey) return this.backdrop;
    this.backdropKey = key;
    fit(this.backdrop, width, height);
    const ctx = context(this.backdrop);
    if (custom && this.customImage && ready) drawCover(ctx, this.customImage, width, height);
    else if (settings.image !== "custom") paintPreset(ctx, settings.image, width, height);
    else {
      ctx.fillStyle = "#1a1a1a";
      ctx.fillRect(0, 0, width, height);
    }
    return this.backdrop;
  }

  dispose() {
    this.disposed = true;
    this.onStatus = undefined;
    for (const element of [this.output, this.small, this.maskCanvas, this.person, this.blurred, this.backdrop, ...this.pyramid]) {
      element.width = 0;
      element.height = 0;
    }
    if (this.customImage) this.customImage.src = "";
  }
}
