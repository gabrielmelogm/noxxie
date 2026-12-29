/**
 * Table mode ("modo mesa"): who hears whom, and how loud. The iPhone and
 * Android apps repeat these rules (`Tables.swift`, `Tables.kt`), with the same
 * numbers in their tests, so two people always agree on how far they are.
 */
import type { TableSeat, VoiceParticipant } from "@noxxie/shared";

export const MAX_TABLES = 6;
export const CHAIRS = 6;
/** The other tables are never lower than this. */
export const MIN_TABLE_VOLUME = 0.15;

/** Where each table is in the hall (0 to 1), by how many there are. */
const HALLS: [number, number][][] = [
  [[0.5, 0.45]],
  [[0.27, 0.45], [0.73, 0.45]],
  [[0.25, 0.3], [0.72, 0.3], [0.5, 0.74]],
  [[0.27, 0.28], [0.73, 0.28], [0.27, 0.74], [0.73, 0.74]],
  [[0.18, 0.28], [0.5, 0.28], [0.82, 0.28], [0.18, 0.74], [0.5, 0.74], [0.82, 0.74]],
];
/** The hall's height over its width when measuring distances, whatever the window. */
const HALL_RATIO = 0.6;

export function hall(count: number) {
  return HALLS[Math.min(Math.max(count, 1), HALLS.length) - 1];
}

type Seated = Pick<VoiceParticipant, "peerId" | "seat" | "tables">;

/** The room's tables: the first one and those with someone, by number. */
export function tablesOf(seats: Iterable<TableSeat | undefined>) {
  const tables = new Set([1]);
  for (const seat of seats) if (seat) tables.add(seat.table);
  return [...tables].sort((a, b) => a - b);
}

/** The number a new table gets (the server decides the same), or null at the limit. */
export function newTableNumber(others: Iterable<TableSeat | undefined>) {
  const tables = tablesOf(others);
  for (let table = 1; table <= MAX_TABLES; table++) if (!tables.includes(table)) return table;
  return null;
}

/** How loud a table sounds from another, among the tables of the room. */
export function tableVolume(tables: number[], from: number, to: number) {
  if (from === to) return 1;
  const places = hall(tables.length);
  const a = places[tables.indexOf(from)];
  const b = places[tables.indexOf(to)];
  if (!a || !b) return 1;
  const distance = Math.hypot(b[0] - a[0], (b[1] - a[1]) * HALL_RATIO);
  const t = Math.min(1, Math.max(0, (distance - 0.2) / 0.6));
  return Math.max(MIN_TABLE_VOLUME, 0.45 - 0.3 * t * t * (3 - 2 * t));
}

/**
 * How loud each person of the room sounds to `selfPeer`, with `seat` instead
 * of the current one if given. An older app doesn't know the mode: it hears
 * everyone at the normal volume and is heard so.
 */
export function roomVolumes(people: Seated[], selfPeer: string, seat?: TableSeat): Record<string, number> {
  const mine = seat ?? people.find(p => p.peerId === selfPeer)?.seat;
  const tables = tablesOf([mine, ...people.filter(p => p.peerId !== selfPeer).map(p => p.seat)]);
  return Object.fromEntries(people.map(p => [p.peerId,
    p.peerId === selfPeer || !mine || !p.seat || p.tables === false ? 1 : tableVolume(tables, mine.table, p.seat.table)]));
}

export const sameSeat = (a?: TableSeat | null, b?: TableSeat | null) => !!a && !!b && a.table === b.table && a.chair === b.chair;

export interface Point { x: number; y: number }
/** `above`: over its table, so the name goes on the far side. */
export interface PlacedSeat extends Point { seat: TableSeat; above: boolean }
export interface PlacedTable extends Point { table: number; width: number; height: number; chairs: PlacedSeat[] }
export interface HallLayout { tables: PlacedTable[]; height: number }

/** The hall as the desktop shows it, in pixels: tables side by side. */
export function gridLayout(tables: number[], width: number, height: number): HallLayout {
  // Three in a row leave less room between them for the chairs at the ends.
  const w = tables.length <= 4 ? width * (tables.length <= 2 ? 0.24 : 0.22) : Math.min(width * 0.19, width * 0.32 - 112);
  // Between two rows of tables fit the avatars and names of both.
  const h = tables.length <= 2 ? height * 0.2 : Math.min(height * 0.17, height * 0.44 - 160);
  const gapX = Math.max(34, width * 0.04);
  const gapY = 34;
  return {
    height,
    tables: tables.map((table, index) => {
      const x = hall(tables.length)[index][0] * width;
      const y = hall(tables.length)[index][1] * height;
      const chairs: [number, number][] = [
        [-0.24 * w, -h / 2 - gapY], [0.24 * w, -h / 2 - gapY], [w / 2 + gapX, 0],
        [0.24 * w, h / 2 + gapY], [-0.24 * w, h / 2 + gapY], [-w / 2 - gapX, 0],
      ];
      return { table, x, y, width: w, height: h, chairs: chairs.map(([dx, dy], chair) => ({ seat: { table, chair }, x: x + dx, y: y + dy, above: dy < 0 })) };
    }),
  };
}

/** Tables one under the other: narrow windows and beside a shared screen. */
export function stackLayout(tables: number[], width: number, mini: boolean): HallLayout {
  const slot = mini ? 172 : 220;
  const w = width * (mini ? 0.66 : 0.72);
  const h = mini ? 34 : 58;
  const off = h / 2 + (mini ? 25 : 34);
  return {
    height: slot * tables.length,
    tables: tables.map((table, index) => {
      const x = width / 2;
      const y = slot * index + slot / 2;
      return {
        table, x, y, width: w, height: h,
        chairs: Array.from({ length: CHAIRS }, (_, chair) => ({
          // The bottom row goes from right to left, so the chairs go around the table.
          seat: { table, chair }, x: x + (chair < 3 ? chair - 1 : 4 - chair) * w * 0.36, y: y + (chair < 3 ? -off : off), above: chair < 3,
        })),
      };
    }),
  };
}

function free(layout: HallLayout, others: (TableSeat | undefined)[]) {
  return layout.tables.flatMap(t => t.chairs).filter(c => !others.some(o => sameSeat(o, c.seat)));
}

/** The free chair closest to a point (`others`: the seats of everyone else). */
export function nearestChair(layout: HallLayout, others: (TableSeat | undefined)[], at: Point): PlacedSeat | null {
  let best: PlacedSeat | null = null;
  let distance = Infinity;
  for (const chair of free(layout, others)) {
    const d = Math.hypot(chair.x - at.x, chair.y - at.y);
    if (d < distance) { best = chair; distance = d; }
  }
  return best;
}

export type Direction = "left" | "right" | "up" | "down";

/** The closest free chair in that direction from `from`, for the arrow keys. */
export function chairTowards(layout: HallLayout, others: (TableSeat | undefined)[], from: TableSeat, direction: Direction): TableSeat | null {
  const start = layout.tables.flatMap(t => t.chairs).find(c => sameSeat(c.seat, from));
  if (!start) return null;
  let best: TableSeat | null = null;
  let score = Infinity;
  for (const chair of free(layout, others)) {
    const dx = chair.x - start.x;
    const dy = chair.y - start.y;
    const ahead = direction === "right" ? dx : direction === "left" ? -dx : direction === "down" ? dy : -dy;
    if (ahead < 4) continue;
    const aside = Math.abs(direction === "left" || direction === "right" ? dy : dx);
    // Straight ahead counts more, but not so much that the chairs at the ends are skipped.
    const value = ahead + aside * 1.2;
    if (value < score) { best = chair.seat; score = value; }
  }
  return best;
}
