import { describe, expect, it } from "vitest";
import { awayFromEnd, guideAt, openingBatch, startsAbove, withArrivals } from "./chatScroll";

const read = (lastReadId: string, unread: number, firstUnreadId?: string | null) => ({ channelId: "c", serverId: null, lastReadId, unread, firstUnreadId });

describe("chat scrolling", () => {
  it("opens at the first unread message, or at the end without one", () => {
    expect(openingBatch(null)).toBeNull();
    expect(openingBatch(undefined)).toBeNull();
    expect(openingBatch(read("5", 0))).toBeNull();
    expect(openingBatch(read("5", 2, "8"))).toEqual({ from: "5", count: 2, seen: false });
  });

  it("opens a chat never read where its unread messages start, when the server tells", () => {
    expect(openingBatch(read("0", 4, "12"))).toEqual({ from: "11", count: 4, seen: false });
    expect(openingBatch(read("0", 4))).toBeNull();
    expect(openingBatch(read("0", 4, null))).toBeNull();
  });

  it("counts what arrives only while the user reads further up", () => {
    const waiting = { from: "5", count: 2, seen: false };
    expect(withArrivals(null, ["9"], true)).toBeNull();
    expect(withArrivals(waiting, ["9"], true)).toBe(waiting);
    expect(withArrivals(waiting, [], false)).toBe(waiting);
    expect(withArrivals(waiting, ["9", "10"], false)).toEqual({ from: "5", count: 4, seen: false });
    expect(withArrivals({ ...waiting, count: 99 }, ["9", "10"], false)?.count).toBe(100);
    // Everything before was seen: the guide goes to the first of the new ones.
    expect(withArrivals({ ...waiting, seen: true }, ["10", "9"], false)).toEqual({ from: "8", count: 2, seen: false });
    expect(withArrivals(null, ["9"], false)).toEqual({ from: "8", count: 1, seen: false });
  });

  it("guides from three unread messages, on the side they are", () => {
    const batch = { from: "5", count: 3, seen: false };
    expect(guideAt(batch, "above")).toBe("top");
    expect(guideAt(batch, "below")).toBe("bottom");
    expect(guideAt(batch, "visible")).toBeNull();
    expect(guideAt({ ...batch, count: 2 }, "above")).toBeNull();
    expect(guideAt({ ...batch, seen: true }, "above")).toBeNull();
    expect(guideAt(null, "above")).toBeNull();
  });

  it("knows when the first unread message is in an older page", () => {
    const batch = { from: "5", count: 3, seen: false };
    expect(startsAbove(batch, "9", true)).toBe(true);
    expect(startsAbove(batch, "5", true)).toBe(false);
    // Nothing older: the first one loaded is the first one there is.
    expect(startsAbove(batch, "9", false)).toBe(false);
    expect(startsAbove(batch, undefined, true)).toBe(false);
  });

  it("offers the way back to the end more than one screen away", () => {
    expect(awayFromEnd(600, 600, false)).toBe(false);
    expect(awayFromEnd(601, 600, false)).toBe(true);
    // Newer messages still to load: the real end is further.
    expect(awayFromEnd(0, 600, true)).toBe(true);
  });
});
