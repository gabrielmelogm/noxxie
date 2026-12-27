import { describe, expect, it } from "vitest";
import { clampOffset, clampZoom, cropSquare, photoSize, zoomOffset } from "./crop";

const wide = { width: 1200, height: 600 };

describe("avatar crop", () => {
  it("fits the shorter side in the circle and crops the middle", () => {
    expect(photoSize(wide, 300, 1)).toEqual({ width: 600, height: 300 });
    expect(cropSquare(wide, 300, 1, { x: 0, y: 0 })).toEqual({ x: 300, y: 0, side: 600 });
  });

  it("never lets the photo's edge inside the circle", () => {
    expect(clampOffset({ x: 999, y: 40 }, wide, 300, 1)).toEqual({ x: 150, y: 0 });
    // Pulled to the right, the circle shows the left end.
    expect(cropSquare(wide, 300, 1, { x: 150, y: 0 })).toEqual({ x: 0, y: 0, side: 600 });
    expect(cropSquare(wide, 300, 1, { x: -150, y: 0 })).toEqual({ x: 600, y: 0, side: 600 });
  });

  it("zooms around the middle of the circle, from 1 to 3 times", () => {
    expect(cropSquare(wide, 300, 2, { x: 0, y: 0 })).toEqual({ x: 450, y: 150, side: 300 });
    expect(zoomOffset({ x: 100, y: 0 }, wide, 300, 1, 2)).toEqual({ x: 200, y: 0 });
    expect(zoomOffset({ x: 450, y: 150 }, wide, 300, 2, 1)).toEqual({ x: 150, y: 0 });
    expect(clampZoom(0.5)).toBe(1);
    expect(clampZoom(3.4)).toBe(3);
  });
});
