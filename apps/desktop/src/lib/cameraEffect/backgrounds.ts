import type { PresetImage } from "./settings";

type Ctx = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

function vertical(ctx: Ctx, h: number, stops: [number, string][]) {
  const gradient = ctx.createLinearGradient(0, 0, 0, h);
  stops.forEach(([at, color]) => gradient.addColorStop(at, color));
  return gradient;
}

/** Hard bands, like the CSS gradients of the design. */
function bands(ctx: Ctx, w: number, h: number, list: [number, number, string][]) {
  list.forEach(([from, to, color]) => {
    ctx.fillStyle = color;
    ctx.fillRect(0, Math.round(from * h), w, Math.ceil((to - from) * h));
  });
}

function glow(ctx: Ctx, x: number, y: number, r: number, color: string) {
  const gradient = ctx.createRadialGradient(x, y, 0, x, y, r);
  gradient.addColorStop(0, color);
  gradient.addColorStop(1, "rgba(0,0,0,0)");
  ctx.fillStyle = gradient;
  ctx.fillRect(x - r, y - r, r * 2, r * 2);
}

/** Deterministic stars, so every frame (and thumbnail) matches. */
function stars(ctx: Ctx, w: number, h: number) {
  let seed = 7;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  ctx.fillStyle = "#fff";
  for (let i = 0; i < 90; i++) {
    const size = random() < 0.15 ? 2 : 1;
    ctx.globalAlpha = 0.4 + random() * 0.6;
    ctx.fillRect(random() * w, random() * h * 0.85, size * w / 640, size * w / 640);
  }
  ctx.globalAlpha = 1;
}

const PAINTERS: Record<PresetImage, (ctx: Ctx, w: number, h: number) => void> = {
  office(ctx, w, h) {
    bands(ctx, w, h, [[0, 0.58, "#2d3a4a"], [0.58, 1, "#6b4f3a"]]);
    // Two lit windows.
    ctx.fillStyle = "#f0c66e";
    ctx.fillRect(w * 0.08, h * 0.18, w * 0.06, h * 0.3);
    ctx.fillRect(w * 0.52, h * 0.18, w * 0.06, h * 0.3);
    // Shelf and desk.
    ctx.fillStyle = "#8b6a4a";
    ctx.fillRect(w * 0.68, h * 0.2, w * 0.24, h * 0.02);
    ctx.fillStyle = "#4e3a2a";
    ctx.fillRect(0, h * 0.82, w, h * 0.04);
  },
  beach(ctx, w, h) {
    bands(ctx, w, h, [[0, 0.52, "#7ec8f0"], [0.52, 0.68, "#2f8fc4"], [0.68, 1, "#f1d9a8"]]);
    glow(ctx, w * 0.78, h * 0.18, h * 0.16, "rgba(255,248,214,.9)");
  },
  mountains(ctx, w, h) {
    ctx.fillStyle = vertical(ctx, h, [[0, "#f6c7a1"], [1, "#e98f6c"]]);
    ctx.fillRect(0, 0, w, h);
    ctx.fillStyle = "#4f6f58";
    ctx.beginPath();
    ctx.moveTo(w * 0.35, h); ctx.lineTo(w * 0.7, h * 0.3); ctx.lineTo(w, h * 0.55); ctx.lineTo(w, h);
    ctx.fill();
    ctx.fillStyle = "#3e5a4a";
    ctx.beginPath();
    ctx.moveTo(0, h); ctx.lineTo(0, h * 0.5); ctx.lineTo(w * 0.25, h * 0.4); ctx.lineTo(w * 0.6, h);
    ctx.fill();
  },
  noxxie(ctx, w, h) {
    ctx.fillStyle = "#1a1a1a";
    ctx.fillRect(0, 0, w, h);
    glow(ctx, w * 0.25, h * 0.3, w * 0.32, "rgba(212,245,66,.35)");
    glow(ctx, w * 0.8, h * 0.7, w * 0.36, "rgba(212,245,66,.25)");
  },
  space(ctx, w, h) {
    ctx.fillStyle = "#0b0b1e";
    ctx.fillRect(0, 0, w, h);
    glow(ctx, w * 0.7, h * 1.2, w * 0.6, "rgba(75,42,122,1)");
    stars(ctx, w, h);
  },
};

/** Draws `image` filling a `w` × `h` canvas. */
export function paintPreset(ctx: Ctx, image: PresetImage, w: number, h: number) {
  ctx.save();
  PAINTERS[image](ctx, w, h);
  ctx.restore();
}

const thumbs = new Map<PresetImage, string>();

/** A small picture of the preset for the settings, or "" without canvas support. */
export function presetThumbnail(image: PresetImage): string {
  const cached = thumbs.get(image);
  if (cached !== undefined) return cached;
  let url = "";
  try {
    const canvas = document.createElement("canvas");
    canvas.width = 192;
    canvas.height = 120;
    const ctx = canvas.getContext("2d");
    if (ctx) {
      paintPreset(ctx, image, canvas.width, canvas.height);
      url = canvas.toDataURL("image/png");
    }
  } catch { /* No canvas (tests). */ }
  thumbs.set(image, url);
  return url;
}
