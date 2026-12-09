/**
 * RGBA pixels (as `getImageData` gives them) to tightly packed I420 planes
 * (BT.601, limited range), the format the native call encodes. `width` and
 * `height` must be even. Reuses `out` when it has the right size.
 */
export function rgbaToI420(rgba: Uint8ClampedArray, width: number, height: number, out?: Uint8Array): Uint8Array {
  const lumaSize = width * height;
  const chromaWidth = width >> 1;
  const chromaSize = chromaWidth * (height >> 1);
  const size = lumaSize + chromaSize * 2;
  const i420 = out && out.length === size ? out : new Uint8Array(size);
  const uOffset = lumaSize;
  const vOffset = lumaSize + chromaSize;

  for (let y = 0; y < height; y += 2) {
    for (let x = 0; x < width; x += 2) {
      let r = 0, g = 0, b = 0;
      for (let dy = 0; dy < 2; dy++) {
        for (let dx = 0; dx < 2; dx++) {
          const pixel = (y + dy) * width + x + dx;
          const at = pixel * 4;
          const pr = rgba[at], pg = rgba[at + 1], pb = rgba[at + 2];
          i420[pixel] = ((66 * pr + 129 * pg + 25 * pb + 128) >> 8) + 16;
          r += pr; g += pg; b += pb;
        }
      }
      r >>= 2; g >>= 2; b >>= 2;
      const chroma = (y >> 1) * chromaWidth + (x >> 1);
      i420[uOffset + chroma] = ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
      i420[vOffset + chroma] = ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
    }
  }
  return i420;
}
