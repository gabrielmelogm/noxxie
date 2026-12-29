import { describe, expect, it } from "vitest";
import { chairTowards, gridLayout, nearestChair, newTableNumber, roomVolumes, stackLayout, tablesOf, tableVolume } from "./tables";

const seat = (table: number, chair = 0) => ({ table, chair });

describe("table volumes", () => {
  // The same numbers are in the iPhone and Android tests: keep them together.
  it.each([
    [2, 1, 2, 0.33], [3, 1, 2, 0.319], [3, 1, 3, 0.392], [3, 2, 3, 0.405],
    [4, 1, 2, 0.33], [4, 1, 3, 0.437], [4, 1, 4, 0.273],
    [6, 1, 2, 0.419], [6, 1, 3, 0.203], [6, 1, 4, 0.437], [6, 1, 5, 0.357], [6, 1, 6, 0.174],
  ])("with %i tables, table %i hears table %i at %f", (count, from, to, volume) => {
    const tables = Array.from({ length: count }, (_, i) => i + 1);
    expect(tableVolume(tables, from, to)).toBeCloseTo(volume, 2);
    expect(tableVolume(tables, to, from)).toBe(tableVolume(tables, from, to));
  });

  it("goes by the order of the tables, not their numbers, and never under 15%", () => {
    expect(tableVolume([1, 5], 1, 5)).toBe(tableVolume([1, 2], 1, 2));
    for (let count = 1; count <= 6; count++) {
      const tables = Array.from({ length: count }, (_, i) => i + 1);
      for (const a of tables) for (const b of tables) {
        const volume = tableVolume(tables, a, b);
        expect(volume).toBeGreaterThanOrEqual(0.15);
        expect(volume).toBeLessThanOrEqual(a === b ? 1 : 0.45);
      }
    }
  });

  it("two pairs hear their own table louder, and older apps stay at the normal volume", () => {
    const people = [
      { peerId: "a", seat: seat(1, 0), tables: true }, { peerId: "b", seat: seat(1, 1), tables: true },
      { peerId: "c", seat: seat(2, 0), tables: true }, { peerId: "old", seat: seat(2, 1), tables: false },
    ];
    const volumes = roomVolumes(people, "a");
    expect(volumes).toMatchObject({ a: 1, b: 1, old: 1 });
    expect(volumes.c).toBeCloseTo(0.33, 2);
    expect(roomVolumes(people, "a", seat(2, 2))).toMatchObject({ c: 1, b: volumes.c });
    expect(roomVolumes(people.map(({ peerId }) => ({ peerId })), "a")).toEqual({ a: 1, b: 1, c: 1, old: 1 });
  });
});

describe("tables and chairs", () => {
  it("keeps the first table and those with someone, and numbers a new one with the lowest free", () => {
    expect(tablesOf([])).toEqual([1]);
    expect(tablesOf([seat(4), undefined, seat(2), seat(4, 1)])).toEqual([1, 2, 4]);
    expect(newTableNumber([seat(1), seat(3)])).toBe(2);
    expect(newTableNumber([2, 3, 4, 5, 6].map(n => seat(n)))).toBeNull();
  });

  it("finds the free chair nearest to the pointer", () => {
    const layout = gridLayout([1, 2], 900, 560);
    const [first, second] = layout.tables;
    const at = second.chairs[0];
    expect(nearestChair(layout, [], at)?.seat).toEqual(seat(2, 0));
    expect(nearestChair(layout, [seat(2, 0)], at)?.seat).toEqual(seat(2, 1));
    expect(nearestChair(layout, [], { x: 0, y: first.y })?.seat).toEqual(seat(1, 5));
  });

  it("walks with the arrows to free chairs only, across tables", () => {
    const layout = gridLayout([1, 2], 900, 560);
    expect(chairTowards(layout, [], seat(1, 0), "right")).toEqual(seat(1, 1));
    expect(chairTowards(layout, [], seat(1, 0), "down")).toEqual(seat(1, 4));
    expect(chairTowards(layout, [], seat(1, 2), "right")?.table).toBe(2);
    expect(chairTowards(layout, [], seat(1, 5), "left")).toBeNull();
    const stack = stackLayout([1, 2], 360, false);
    expect(chairTowards(stack, [], seat(1, 4), "down")).toEqual(seat(2, 1));
  });

  it("every chair can be reached with the arrows, and none overlaps another", () => {
    for (let count = 1; count <= 6; count++) {
      const tables = Array.from({ length: count }, (_, i) => i + 1);
      for (const layout of [gridLayout(tables, 900, 560), gridLayout(tables, 620, 460), gridLayout(tables, 1500, 900), stackLayout(tables, 360, false), stackLayout(tables, 340, true)]) {
        const chairs = layout.tables.flatMap(t => t.chairs);
        const seen = new Set(["1:0"]);
        const queue = [seat(1, 0)];
        while (queue.length) {
          const from = queue.pop()!;
          for (const direction of ["left", "right", "up", "down"] as const) {
            const to = chairTowards(layout, [], from, direction);
            if (to && !seen.has(`${to.table}:${to.chair}`)) { seen.add(`${to.table}:${to.chair}`); queue.push(to); }
          }
        }
        expect(seen.size).toBe(chairs.length);
        chairs.forEach((a, i) => chairs.slice(i + 1).forEach(b => expect(Math.hypot(a.x - b.x, a.y - b.y)).toBeGreaterThan(36)));
      }
    }
  });
});
