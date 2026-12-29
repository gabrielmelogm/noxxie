import { useEffect, useLayoutEffect, useRef, useState, type KeyboardEvent, type MouseEvent, type PointerEvent, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { Armchair, Info, LayoutGrid, MicOff, Plus, ShieldOff, Volume2, VolumeOff, VolumeX, X } from "lucide-react";
import type { Channel, TableRoom as Room, TableSeat, VoiceParticipant } from "@noxxie/shared";
import { api, message } from "@/lib/api";
import {
  chairTowards, gridLayout, MAX_TABLES, nearestChair, newTableNumber, roomVolumes, sameSeat, stackLayout, tablesOf,
  type Direction, type HallLayout, type Point,
} from "@/lib/tables";
import { DEFAULT_VOICE_VOLUME, effectiveVolume, type VideoFeed, type Voice, type VoiceState } from "@/lib/voice";
import { useSpeaking } from "@/hooks/useVoice";
import { TileReaction } from "@/features/voice/CallReactions";
import { useUserMenu } from "@/features/profile/ProfileCard";
import type { MenuEntry } from "@/shared/ContextMenu";
import { Avatar } from "@/shared/ui";
import { useT } from "@/i18n";
import { common } from "@/locales/common";
import { voice as messages } from "@/locales/voice";
import styles from "./TableMode.module.css";

/** Narrower than this, the tables go one under the other. */
const GRID_MIN_WIDTH = 620;
const GRID_MIN_HEIGHT = 460;
/** The pointer moves this much before a press on the avatar becomes a drag. */
const DRAG_START = 4;
/** Dragging this close to the top or bottom scrolls the tables. */
const SCROLL_EDGE = 48;

const KEYS: Record<string, Direction> = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "up", ArrowDown: "down" };

/** Where the held avatar would sit. */
type Target = { seat: TableSeat; fresh: boolean };

/** "Carla e Elisa", at most two names and how many more. */
function joinNames(names: string[], t: (key: "tableAnd" | "tableAndMore", vars: Record<string, string | number>) => string) {
  if (names.length < 2) return names[0] ?? "";
  if (names.length === 2) return t("tableAnd", { first: names[0], second: names[1] });
  return t("tableAndMore", { names: `${names[0]}, ${names[1]}`, count: names.length - 2 });
}

function SeatedPerson({ participant, self, at, above, volume, held, room, speakers, camera, feed, setting, actions, onSpotlight, drag, video }: {
  participant: VoiceParticipant; self: boolean;
  /** In the hall; on the screen while held, so it is never cut. */
  at: Point;
  above: boolean;
  /** How loud their table sounds from ours. */
  volume: number;
  held: boolean;
  room: Voice; speakers: Voice;
  camera: boolean; feed: VideoFeed | null | undefined;
  setting: { volume: number; muted: boolean };
  actions: MenuEntry[];
  onSpotlight: () => void;
  drag?: Record<string, unknown>;
  video: (feed: VideoFeed, label: string, mirrored: boolean) => ReactNode;
}) {
  const t = useT(messages);
  const speaking = useSpeaking(speakers, participant.peerId);
  const menu = useUserMenu();
  const name = participant.user.name;
  const old = participant.tables === false;
  const percent = Math.round(effectiveVolume(setting) * volume * 100);
  const silenced = !self && setting.muted;
  const heard = self ? t("you") : participant.serverMuted ? t("mutedByModeration") : silenced ? t("tableSilenced") : t("tableHeardAt", { percent });
  const status = [heard, participant.muted && !participant.serverMuted && t("micOff"), participant.deafened && t("audioOff"), old && t("tableOldApp"), speaking && t("speaking")].filter(Boolean).join(", ");
  return <li className={`${styles.person} ${self ? styles.self : ""} ${held ? styles.held : ""} ${above ? styles.above : ""}`} style={{ left: at.x, top: at.y }}
    onContextMenu={event => menu.open(event, participant.user, { actions })}>
    <button type="button" className={styles.face} aria-label={`${name}, ${status}`} aria-keyshortcuts={self ? "ArrowLeft ArrowRight ArrowUp ArrowDown N" : undefined}
      title={self ? t("tableSelfHint") : name} style={{ opacity: self ? 1 : silenced ? 0.5 : 0.45 + 0.55 * volume }}
      onClick={(event: MouseEvent) => { if (event.detail <= 1) onSpotlight(); }} {...drag}>
      <span className={`${styles.circle} ${speaking ? styles.speaking : ""} ${speaking && silenced ? styles.mutedSpeaking : ""}`}>
        {camera && feed
          ? video(feed, self ? t("yourCamera") : t("cameraOf", { name }), self)
          : <Avatar name={name} src={participant.user.avatar} still={participant.user.avatarStill} size="lg" />}
      </span>
      {(participant.muted || participant.serverMuted || participant.deafened) && <span className={styles.badge} aria-hidden="true">
        {participant.serverMuted ? <ShieldOff size={11} /> : participant.deafened ? <VolumeX size={11} /> : <MicOff size={11} />}
      </span>}
    </button>
    <span className={styles.label} aria-hidden="true">
      <span className={styles.name}>{self ? t("you") : name.split(" ")[0]}</span>
      {!self && (silenced
        ? <span className={styles.chip}><VolumeOff size={10} />{t("tableSilenced")}</span>
        : old ? <span className={styles.chip} title={t("tableOldAppHint")}>{t("tableOldApp")}</span>
        : !participant.serverMuted && <span className={`${styles.chip} ${percent >= 70 ? styles.near : ""}`}>{percent}%</span>)}
    </span>
    <TileReaction reactions={room.reactions} peerId={participant.peerId} name={name} />
    {menu.element}
  </li>;
}

/** The explanation closed in this session, without "Não mostrar novamente". */
let tipClosed = false;

/**
 * A voice room in table mode: people sit around tables, and the other tables
 * sound lower the farther they are. Our own avatar moves by dragging, by a
 * click on a free chair or with the keyboard; the others see it on the drop.
 */
export function TableRoom({ voice, state, participants, mini = false, sharing = false, cameraOn, feedOf, video, actionsFor, onSpotlight, tipHidden = false, onTipHidden }: {
  voice: Voice; state: VoiceState; participants: VoiceParticipant[];
  /** Beside a shared screen. */
  mini?: boolean;
  /** A screen is shared: the explanation says its sound doesn't change. */
  sharing?: boolean;
  cameraOn: (participant: VoiceParticipant) => boolean;
  feedOf: (participant: VoiceParticipant) => VideoFeed | null | undefined;
  video: (feed: VideoFeed, label: string, mirrored: boolean) => ReactNode;
  actionsFor: (participant: VoiceParticipant) => MenuEntry[];
  onSpotlight: (peerId: string) => void;
  /** They chose "Não mostrar novamente", on any device. */
  tipHidden?: boolean;
  onTipHidden?: () => void;
}) {
  const t = useT(messages);
  const tc = useT(common);
  const scroller = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ width: mini ? 340 : 900, height: 560 });
  useLayoutEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const measure = () => { if (element.clientWidth) setSize({ width: element.clientWidth, height: element.clientHeight }); };
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  const self = participants.find(p => p.peerId === state.peerId);
  const others = participants.filter(p => p.peerId !== state.peerId);
  const taken = others.map(p => p.seat);
  const tables = tablesOf([self?.seat, ...taken]);
  const stacked = mini || size.width < GRID_MIN_WIDTH || size.height < GRID_MIN_HEIGHT;
  const layout: HallLayout = stacked ? stackLayout(tables, size.width, mini) : gridLayout(tables, size.width, size.height);
  const places = new Map(layout.tables.flatMap(table => table.chairs).map(chair => [`${chair.seat.table}:${chair.seat.chair}`, chair]));
  const newTable = newTableNumber(taken);

  // The held avatar follows the pointer; nothing is sent until the drop.
  const [held, setHeld] = useState<{ at: Point; target: Target | null } | null>(null);
  const press = useRef<{ id: number; x: number; y: number; moved: boolean } | null>(null);
  const dragged = useRef(false);
  const zone = useRef<HTMLButtonElement>(null);
  const targetAt = (clientX: number, clientY: number) => {
    const element = scroller.current!;
    const box = element.getBoundingClientRect();
    const at = { x: clientX, y: clientY };
    const area = zone.current?.getBoundingClientRect();
    if (area && clientX >= area.left && clientX <= area.right && clientY >= area.top && clientY <= area.bottom) {
      return { at, target: newTable ? { seat: { table: newTable, chair: 0 }, fresh: true } : null };
    }
    const chair = nearestChair(layout, taken, { x: clientX - box.left, y: clientY - box.top + element.scrollTop });
    return { at, target: chair && { seat: chair.seat, fresh: false } };
  };
  const cancel = () => { press.current = null; setHeld(null); };
  // The mode turned off, or we left, while holding.
  const seated = !!self?.seat;
  useEffect(() => { if (!seated) cancel(); }, [seated]);
  const holding = !!held;
  useEffect(() => {
    if (!holding) return;
    const key = (event: globalThis.KeyboardEvent) => { if (event.key === "Escape") { dragged.current = true; cancel(); } };
    document.addEventListener("keydown", key);
    return () => document.removeEventListener("keydown", key);
  }, [holding]);

  const drag = {
    onPointerDown: (event: PointerEvent<HTMLButtonElement>) => {
      dragged.current = false;
      if (event.button !== 0 || !seated) return;
      press.current = { id: event.pointerId, x: event.clientX, y: event.clientY, moved: false };
      event.currentTarget.setPointerCapture?.(event.pointerId);
    },
    onPointerMove: (event: PointerEvent<HTMLButtonElement>) => {
      const start = press.current;
      if (!start || start.id !== event.pointerId) return;
      if (!start.moved && Math.hypot(event.clientX - start.x, event.clientY - start.y) < DRAG_START) return;
      start.moved = true;
      dragged.current = true;
      const element = scroller.current!;
      const box = element.getBoundingClientRect();
      if (event.clientY > box.bottom - SCROLL_EDGE) element.scrollTop += 12;
      else if (event.clientY < box.top + SCROLL_EDGE) element.scrollTop -= 12;
      setHeld(targetAt(event.clientX, event.clientY));
    },
    onPointerUp: (event: PointerEvent<HTMLButtonElement>) => {
      const start = press.current;
      if (!start || start.id !== event.pointerId) return;
      const target = start.moved ? targetAt(event.clientX, event.clientY).target : null;
      cancel();
      if (target?.fresh) voice.newTable();
      else if (target && !sameSeat(target.seat, self?.seat)) voice.sit(target.seat);
    },
    onPointerCancel: cancel,
    onKeyDown: (event: KeyboardEvent<HTMLButtonElement>) => {
      if (event.altKey || event.ctrlKey || event.metaKey || !self?.seat) return;
      const direction = KEYS[event.key];
      if (direction) {
        event.preventDefault();
        const seat = chairTowards(layout, taken, self.seat, direction);
        if (seat) voice.sit(seat);
      } else if (event.key.toLowerCase() === "n" && newTable) {
        event.preventDefault();
        voice.newTable();
      }
    },
  };

  // While holding, the numbers tell how it would be there; the sound changes on the drop.
  const target = held?.target;
  const volumes = roomVolumes(participants, state.peerId, target?.seat);
  const goingTo = target && !target.fresh ? target.seat.table : null;
  const company = goingTo ? others.filter(p => p.seat?.table === goingTo).map(p => p.user.name.split(" ")[0]) : [];
  const bubble = !held || target?.fresh ? null
    : !target ? t("tableLimit", { n: MAX_TABLES })
    : company.length ? t("tableSitWith", { n: target.seat.table, names: joinNames(company, t) }) : t("tableSitAt", { n: target.seat.table });

  // Tells our own changes of table, for whoever doesn't see the avatar move.
  const myTable = self?.seat?.table;
  const alone = !!myTable && !others.some(p => p.seat?.table === myTable);
  const before = useRef(myTable);
  const [notice, setNotice] = useState("");
  useEffect(() => {
    const from = before.current;
    before.current = myTable;
    if (!myTable || !from || from === myTable) return;
    setNotice(t(alone && myTable !== 1 ? "tableCreated" : "tableSeated", { n: myTable }));
    const timer = setTimeout(() => setNotice(""), 4000);
    return () => clearTimeout(timer);
  }, [myTable]); // eslint-disable-line react-hooks/exhaustive-deps

  const [tip, setTip] = useState(!tipHidden && !tipClosed);
  useEffect(() => { if (tipHidden) setTip(false); }, [tipHidden]);
  const closeTip = () => { tipClosed = true; setTip(false); };

  return <section className={`${styles.room} ${mini ? styles.mini : ""}`} aria-label={t("tableMode")}>
    {tip
      ? <div className={styles.tip} role="note">
        <Info size={16} aria-hidden="true" />
        <div>
          <p>{t("tableTip")} {t("tableTipMove")} <strong>{t("tableNotPrivate")}</strong>{sharing ? ` ${t("tableScreenSound")}` : ""}</p>
          {onTipHidden && <button type="button" className={styles.tipHide} onClick={() => { closeTip(); onTipHidden(); }}>{t("tableTipHide")}</button>}
        </div>
        <button type="button" className={styles.tipClose} aria-label={tc("close")} onClick={closeTip}><X size={16} /></button>
      </div>
      : <button type="button" className={styles.tipOpen} aria-label={t("tableHow")} title={t("tableHow")} onClick={() => setTip(true)}><Info size={16} /></button>}

    <div ref={scroller} className={`${styles.scroller} ${stacked ? styles.stacked : ""}`}>
      <div className={styles.hall} style={{ height: stacked ? layout.height : "100%" }}>
        {layout.tables.map(table => <div key={table.table} aria-hidden="true"
          className={`${styles.table} ${table.table === (goingTo ?? (target?.fresh ? 0 : myTable)) ? styles.mine : ""}`}
          style={{ left: table.x, top: table.y, width: table.width, height: table.height }}>{t("tableN", { n: table.table })}</div>)}
        {layout.tables.flatMap(table => table.chairs).filter(chair => !participants.some(p => sameSeat(p.seat, chair.seat))).map(chair =>
          // The keyboard moves with the arrows, on the avatar.
          <button key={`${chair.seat.table}:${chair.seat.chair}`} type="button" tabIndex={-1} aria-hidden="true" title={t("tableSitAt", { n: chair.seat.table })}
            className={`${styles.chair} ${sameSeat(target?.seat, chair.seat) && !target?.fresh ? styles.lit : ""}`}
            style={{ left: chair.x, top: chair.y }} onClick={() => voice.sit(chair.seat)} />)}
        <ul className={styles.people} aria-label={t("participants")}>
          {participants.map(p => {
            const mine = p.peerId === state.peerId;
            const chair = p.seat && places.get(`${p.seat.table}:${p.seat.chair}`);
            const at = mine && held ? held.at : chair;
            if (!at) return null;
            return <SeatedPerson key={p.peerId} participant={p} self={mine} at={at} above={!!chair?.above && !(mine && held)} held={mine && !!held} volume={volumes[p.peerId] ?? 1} room={voice} speakers={voice}
              camera={cameraOn(p)} feed={feedOf(p)} video={video} setting={state.voiceVolumes[p.user.id] ?? DEFAULT_VOICE_VOLUME}
              actions={mine && newTable ? [{ label: t("tableNew"), icon: Plus, onSelect: () => voice.newTable() }, ...actionsFor(p)] : actionsFor(p)}
              onSpotlight={() => { if (!dragged.current) onSpotlight(p.peerId); dragged.current = false; }} drag={mine ? drag : undefined} />;
          })}
        </ul>
        {held && bubble && <p className={styles.bubble} style={{ left: Math.min(Math.max(held.at.x, 120), window.innerWidth - 120), top: held.at.y }} role="status">{bubble}</p>}
      </div>
    </div>
    {self?.seat && <button ref={zone} type="button" disabled={!newTable} onClick={() => voice.newTable()}
      className={`${styles.zone} ${held ? styles.zoneOpen : ""} ${target?.fresh ? styles.zoneOver : ""}`}>
      <Plus size={16} aria-hidden="true" />
      {!newTable ? t("tableLimit", { n: MAX_TABLES }) : target?.fresh ? t("tableDropNew", { n: newTable }) : held ? t("tableDropHere") : t("tableNew")}
    </button>}
    <p className={notice ? `floating-notice success ${styles.toast}` : "sr-only"} role="status">{notice}</p>
  </section>;
}

/**
 * Above the call: whoever manages channels switches the room between the grid
 * and the tables; everyone else sees who turned the tables on.
 */
export function TableModeSwitch({ channel, room, manages }: { channel: Channel; room: Room | null; manages: boolean }) {
  const t = useT(messages);
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  // Everyone in the room hears about it: the volumes change for all.
  const [notice, setNotice] = useState("");
  const was = useRef(!!room);
  useEffect(() => {
    if (was.current === !!room) return;
    was.current = !!room;
    setNotice(t(room ? "tableTurnedOn" : "tableTurnedOff"));
    const timer = setTimeout(() => setNotice(""), 5000);
    return () => clearTimeout(timer);
  }, [!!room]); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!error) return;
    const timer = setTimeout(() => setError(""), 5000);
    return () => clearTimeout(timer);
  }, [error]);

  const turn = async (on: boolean) => {
    setBusy(true);
    setError("");
    try { await api.setTableMode(channel.id, on); setAsking(false); }
    catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  };

  // An older server doesn't tell the mode: there is nothing to turn on.
  const available = channel.tableMode !== undefined;
  return <>
    {manages && available
      ? <div className={styles.switch} role="group" aria-label={t("tableView")}>
        <button type="button" aria-pressed={!room} disabled={busy} onClick={() => { if (room) void turn(false); }}><LayoutGrid size={15} aria-hidden="true" />{t("tableGrid")}</button>
        <button type="button" aria-pressed={!!room} disabled={busy} onClick={() => { if (!room) setAsking(true); }}><Armchair size={15} aria-hidden="true" />{t("tableMode")}</button>
      </div>
      : room && <div className={styles.pill}><Armchair size={15} aria-hidden="true" />{room.by ? t("tableOnBy", { name: room.by.name }) : t("tableOn")}</div>}
    {/* Outside the call's header, whose text never wraps. */}
    {createPortal(<>
      {notice && <p className={`floating-notice success ${styles.toast}`} role="status">{notice}</p>}
      {error && !asking && <p className="floating-notice" role="alert">{error}</p>}
      {asking && <EnableDialog busy={busy} error={error} onCancel={() => { setAsking(false); setError(""); }} onConfirm={() => void turn(true)} />}
    </>, document.body)}
  </>;
}

function EnableDialog({ busy, error, onCancel, onConfirm }: { busy: boolean; error: string; onCancel: () => void; onConfirm: () => void }) {
  const t = useT(messages);
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal?.();
    return () => dialog?.close?.();
  }, []);
  return <dialog ref={ref} className="action-dialog" aria-labelledby="table-mode-title" onCancel={event => { event.preventDefault(); onCancel(); }}>
    <div className="dialog-heading"><h2 id="table-mode-title">{t("tableAskTitle")}</h2></div>
    <p className="lede">{t("tableAskRoom")}</p>
    <ul className={styles.facts}>
      <li><Volume2 size={18} aria-hidden="true" />{t("tableTip")}</li>
      <li><Info size={18} aria-hidden="true" />{t("tableNotPrivate")}</li>
    </ul>
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className="dialog-actions">
      <button type="button" className="button secondary" onClick={onCancel}>{t("tableNotNow")}</button>
      <button type="button" className="button primary" disabled={busy} onClick={onConfirm}><Armchair size={16} />{t("tableTurnOn")}</button>
    </div>
  </dialog>;
}
