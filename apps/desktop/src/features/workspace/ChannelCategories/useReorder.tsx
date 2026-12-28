import { Fragment, useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent as ReactPointerEvent, type ReactNode } from "react";
import { GripVertical } from "lucide-react";
import type { ChannelMove } from "@noxxie/shared";
import { applyMove, dropMove, groupChannels, stepMove, type ChannelGroup, type Side } from "@/lib/channelOrder";
import { useT } from "@/i18n";
import { categories as texts } from "@/locales/categories";
import styles from "./ChannelCategories.module.css";

/** How close to the list's edge the pointer scrolls it while dragging. */
const SCROLL_EDGE = 48;

interface Drag { id: string; over: string | null; side: Side }

/**
 * Moving rows of the channel list: dragged by their handle, or with the arrow
 * keys on it. `row` wraps each one; `status` tells where it will drop, and
 * where it went to who can't see it.
 */
export function useReorder({ groups, rows, onMove }: {
  groups: ChannelGroup[];
  /** The ids on screen, top to bottom, among which something moves (`kind` splits text and voice lists). */
  rows: { id: string; kind?: string }[];
  /** Absent for who doesn't manage channels: no handles. */
  onMove?: (move: ChannelMove) => void;
}) {
  const t = useT(texts);
  const [drag, setDrag] = useState<Drag | null>(null);
  const [said, setSaid] = useState("");
  const refocus = useRef<string | null>(null);
  const root = useRef<HTMLElement | null>(null);
  const latest = useRef({ groups, rows, onMove, drag });
  latest.current = { groups, rows, onMove, drag };

  const kindOf = (id: string) => latest.current.rows.find(r => r.id === id)?.kind;
  const nameOf = (id: string) => latest.current.groups.map(g => g.category?.id === id ? g.category.name : g.channels.find(c => c.id === id)?.name).find(Boolean) ?? "";

  function perform(move: ChannelMove) {
    const { groups: before, onMove: send } = latest.current;
    const all = before.flatMap(g => g.category ? [g.category] : []);
    const next = applyMove(before.flatMap(g => g.channels), all, move);
    const name = nameOf(move.id);
    if (move.type === "category") setSaid(t("movedCategory", { name, position: next.categories.findIndex(c => c.id === move.id) + 1 }));
    else {
      const group = groupChannels(next.channels, next.categories).find(g => g.channels.some(c => c.id === move.id));
      const position = (group?.channels.findIndex(c => c.id === move.id) ?? 0) + 1;
      setSaid(group?.category ? t("movedInto", { name, category: group.category.name, position }) : t("movedOut", { name, position }));
    }
    send?.(move);
  }

  function step(id: string, direction: -1 | 1) {
    const kind = kindOf(id);
    const move = stepMove(latest.current.groups, latest.current.rows.filter(r => r.kind === kind).map(r => r.id), id, direction);
    if (move) perform(move);
  }

  const dragging = drag?.id;
  useEffect(() => {
    if (!dragging) return;
    const move = (event: PointerEvent) => {
      const list = root.current?.closest(".sidebar");
      if (list) {
        const box = list.getBoundingClientRect();
        if (event.clientY < box.top + SCROLL_EDGE) list.scrollTop -= 12;
        else if (event.clientY > box.bottom - SCROLL_EDGE) list.scrollTop += 12;
      }
      const row = document.elementFromPoint(event.clientX, event.clientY)?.closest<HTMLElement>("[data-row]");
      // Between rows, the last one stays.
      if (!row || !root.current?.contains(row)) return;
      const over = row.dataset.row!;
      const box = row.getBoundingClientRect();
      const side: Side = event.clientY < box.top + box.height / 2 ? "before" : "after";
      const allowed = over !== dragging && kindOf(over) === kindOf(dragging);
      setDrag(current => !current ? null : !allowed ? { ...current, over: null } : current.over === over && current.side === side ? current : { ...current, over, side });
    };
    const drop = () => {
      const { drag: current, groups: list } = latest.current;
      setDrag(null);
      const place = current?.over && dropMove(list, current.id, current.over, current.side);
      if (place) perform(place);
    };
    const cancel = () => setDrag(null);
    const keys = (event: globalThis.KeyboardEvent) => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); cancel(); } };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", drop);
    window.addEventListener("pointercancel", cancel);
    window.addEventListener("keydown", keys, true);
    return () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", drop);
      window.removeEventListener("pointercancel", cancel);
      window.removeEventListener("keydown", keys, true);
    };
    // Everything else is read from `latest`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [dragging]);

  // The moved row is drawn elsewhere: its handle keeps the focus, for the next step.
  useLayoutEffect(() => {
    if (!refocus.current) return;
    const handle = root.current?.querySelector<HTMLElement>(`[data-grip="${CSS.escape(refocus.current)}"]`);
    refocus.current = null;
    if (handle && handle !== document.activeElement) handle.focus();
  });

  const target = drag?.over ? dropMove(groups, drag.id, drag.over, drag.side) : null;
  let hint = "";
  if (drag) {
    const name = nameOf(drag.id);
    const into = target?.type === "channel" ? groups.find(g => g.category?.id === target.categoryId)?.category : null;
    const from = groups.find(g => g.channels.some(c => c.id === drag.id))?.category?.id ?? null;
    hint = !target ? t("dragHint", { name }) : target.type === "category" ? t("dropCategory", { name })
      : (into?.id ?? null) === from ? t("dropHere", { name })
      : !into ? t("dropOut", { name }) : t(into.private ? "dropIntoPrivate" : "dropInto", { name, category: into.name });
  }

  /** A row with its handle, when channels can be moved. */
  const row = (id: string, name: string, children: ReactNode, className = "") => {
    const category = groups.some(g => g.category?.id === id);
    if (!onMove && !category) return <Fragment key={id}>{children}</Fragment>;
    const mark = drag?.id === id ? styles.dragged : target && drag?.over === id ? styles[drag.side] : "";
    return <div key={id} data-row={id} className={`${styles.row} ${onMove ? styles.movable : ""} ${className} ${mark}`}>
      {onMove && <button type="button" className={styles.grip} data-grip={id} aria-label={t(category ? "moveCategoryHandle" : "moveChannelHandle", { name })}
        onPointerDown={(event: ReactPointerEvent) => { if (event.button) return; event.preventDefault(); setDrag({ id, over: null, side: "before" }); }}
        onKeyDown={(event: KeyboardEvent) => {
          if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
          event.preventDefault();
          refocus.current = id;
          step(id, event.key === "ArrowUp" ? -1 : 1);
        }}><GripVertical size={16} aria-hidden="true" /></button>}
      {children}
    </div>;
  };

  const status = onMove && <>
    <p className="sr-only" aria-live="polite">{said}</p>
    {hint && <p className={styles.hint} role="status">{hint}</p>}
  </>;

  return { root, row, status, step, canStep: (id: string, direction: -1 | 1) => !!stepMove(groups, rows.map(r => r.id), id, direction) };
}
