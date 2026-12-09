import { useEffect, useRef, useState, useSyncExternalStore, type CSSProperties } from "react";
import { Smile } from "lucide-react";
import { REACTIONS, REACTION_INTERVAL_MS, type CallReactions, type ReactionEffect } from "@/lib/reactions";
import { WarmTooltip } from "@/shared/WarmTooltip";
import { useT } from "@/i18n";
import { voice as messages } from "@/locales/voice";
import styles from "./CallReactions.module.css";

/**
 * "Reagir", in the call controls: opens the eight reactions; picking one
 * shows it over our tile to everyone in the call, and closes the picker.
 */
export function ReactButton({ reactions }: { reactions: CallReactions }) {
  const t = useT(messages);
  const [open, setOpen] = useState(false);
  // Right after a reaction the API drops the next one for a moment: the picker waits as long.
  const [waiting, setWaiting] = useState(false);
  const anchor = useRef<HTMLSpanElement>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  useEffect(() => {
    if (!open) return;
    const close = (event: PointerEvent | KeyboardEvent) => {
      if (event instanceof KeyboardEvent ? event.key === "Escape" : !anchor.current?.contains(event.target as Node)) setOpen(false);
    };
    document.addEventListener("pointerdown", close);
    document.addEventListener("keydown", close);
    return () => { document.removeEventListener("pointerdown", close); document.removeEventListener("keydown", close); };
  }, [open]);
  const pick = (id: (typeof REACTIONS)[number]["id"]) => {
    if (!reactions.react(id)) return;
    setOpen(false);
    setWaiting(true);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setWaiting(false), REACTION_INTERVAL_MS);
  };
  return <span ref={anchor} className={styles.anchor}>
    <WarmTooltip content={t("react")} disabled={open}>
      <button type="button" className={`bar-button ${open ? "current" : ""}`} aria-label={t("react")} aria-haspopup="dialog" aria-expanded={open}
        aria-controls={open ? "call-reaction-picker" : undefined} onClick={() => setOpen(!open)}><Smile size={20} /></button>
    </WarmTooltip>
    {open && <div id="call-reaction-picker" className={styles.picker} role="dialog" aria-label={t("chooseReaction")}>
      {REACTIONS.map(kind => {
        const label = kind.effect ? t("reactionAnimated", { name: t(kind.label) }) : t(kind.label);
        return <button key={kind.id} type="button" className={styles.emoji} aria-label={label} title={label} disabled={waiting}
          onClick={() => pick(kind.id)}>
          {kind.emoji}
          {kind.effect && <span className={styles.fxDot} aria-hidden="true" />}
        </button>;
      })}
    </div>}
  </span>;
}

const CONFETTI_COLORS = ["#d4f542", "#3ba0ff", "#ff4d6d", "#ffd23f", "#5dd38e", "#b48cff"];
const confetti: CSSProperties[] = Array.from({ length: 16 }, (_, i) => ({
  left: `${(i * 37) % 100}%`, background: CONFETTI_COLORS[i % CONFETTI_COLORS.length], animationDelay: `${(i % 6) * 0.12}s`,
}));
const hearts: CSSProperties[] = Array.from({ length: 6 }, (_, i) => ({ left: `${15 + i * 13}%`, animationDelay: `${i * 0.3}s` }));
const flames: CSSProperties[] = Array.from({ length: 5 }, (_, i) => ({ left: `${12 + i * 18}%`, animationDelay: `${i * 0.22}s` }));

function Effect({ effect }: { effect: Exclude<ReactionEffect, "clap"> }) {
  return <div className={styles.fx} aria-hidden="true">
    {effect === "confetti" && confetti.map((style, i) => <span key={i} className={styles.confetti} style={style} />)}
    {effect === "hearts" && hearts.map((style, i) => <span key={i} className={styles.heart} style={style}>❤️</span>)}
    {effect === "fire" && <>
      <span className={styles.glow} />
      {flames.map((style, i) => <span key={i} className={styles.flame} style={style}>🔥</span>)}
    </>}
  </div>;
}

/**
 * The reaction of the person on a tile, while it lasts: the emoji in the
 * tile's corner and, for some, an animation across the tile. Placed last in
 * the tile, after its badges.
 */
export function TileReaction({ reactions, peerId, name }: { reactions: CallReactions; peerId: string; name: string }) {
  const t = useT(messages);
  const shown = useSyncExternalStore(reactions.subscribe, reactions.getSnapshot)[peerId];
  if (!shown) return null;
  const { kind, key } = shown;
  // The key restarts the animations when the same person reacts again.
  return <>
    {kind.effect && kind.effect !== "clap" && <Effect key={`fx${key}`} effect={kind.effect} />}
    <span key={key} className={`call-reaction ${styles.bubble} ${kind.effect === "clap" ? styles.clap : ""}`} role="status"
      aria-label={t("reacted", { name, reaction: t(kind.label) })}><span aria-hidden="true">{kind.emoji}</span></span>
  </>;
}
