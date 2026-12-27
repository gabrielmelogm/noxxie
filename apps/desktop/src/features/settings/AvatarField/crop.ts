/** The geometry of the avatar crop: a circle fixed in the middle of the stage, and the photo moved and zoomed behind it. */

export const MIN_ZOOM = 1;
export const MAX_ZOOM = 3;
/** Side of the square sent; the API scales it down to the avatar's size. */
export const OUTPUT_SIDE = 512;

export interface Size { width: number; height: number }
/** How far the center of the photo is from the center of the circle, in pixels of the stage. */
export interface Offset { x: number; y: number }

export function clampZoom(zoom: number) {
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, Math.round(zoom * 100) / 100));
}

/** The photo's size on the stage: at zoom 1, its shorter side fits the circle. */
export function photoSize(photo: Size, circle: number, zoom: number): Size {
  const scale = circle / Math.min(photo.width, photo.height) * zoom;
  return { width: photo.width * scale, height: photo.height * scale };
}

/** Keeps the circle full: the photo's edges never come inside it. */
export function clampOffset(offset: Offset, photo: Size, circle: number, zoom: number): Offset {
  const size = photoSize(photo, circle, zoom);
  const limit = (value: number, side: number) => {
    const most = Math.max(0, (side - circle) / 2);
    return Math.min(most, Math.max(-most, value));
  };
  return { x: limit(offset.x, size.width), y: limit(offset.y, size.height) };
}

/** The offset after a zoom that keeps what is in the middle of the circle there. */
export function zoomOffset(offset: Offset, photo: Size, circle: number, from: number, to: number): Offset {
  return clampOffset({ x: offset.x * to / from, y: offset.y * to / from }, photo, circle, to);
}

/** The square of the photo behind the circle, in the photo's own pixels. */
export function cropSquare(photo: Size, circle: number, zoom: number, offset: Offset) {
  const size = photoSize(photo, circle, zoom);
  const scale = size.width / photo.width;
  return {
    x: (size.width / 2 - offset.x - circle / 2) / scale,
    y: (size.height / 2 - offset.y - circle / 2) / scale,
    side: circle / scale,
  };
}

/** Draws the square and encodes it. Webviews that can't write WebP (WebKit) give a PNG instead, as the canvas does by itself. */
export async function renderCrop(image: HTMLImageElement, square: { x: number; y: number; side: number }): Promise<Blob | null> {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = OUTPUT_SIDE;
  const context = canvas.getContext("2d");
  if (!context) return null;
  context.imageSmoothingQuality = "high";
  // The browser already turned the photo as its EXIF orientation says.
  context.drawImage(image, square.x, square.y, square.side, square.side, 0, 0, OUTPUT_SIDE, OUTPUT_SIDE);
  return new Promise(resolve => canvas.toBlob(resolve, "image/webp", 0.92));
}
