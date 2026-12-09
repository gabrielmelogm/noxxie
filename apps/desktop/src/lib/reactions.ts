import type { CallReaction, RealtimeEvent } from "@noxxie/shared";
import type { Realtime } from "./realtime";

/**
 * Reactions in a call: an emoji over someone's tile for a few seconds, and
 * for some of them an animation over the whole tile.
 *
 * They travel through the realtime server to everyone in the room, the one
 * who reacted included, so every app shows the same. This store follows them
 * apart from the call's own state, so a reaction doesn't re-render the call.
 */

/** What the reaction's animation draws over the tile; `clap` only shakes the emoji. */
export type ReactionEffect = "hearts" | "confetti" | "clap" | "fire";

export interface ReactionKind {
  id: CallReaction;
  emoji: string;
  /** Message key of its name. */
  label: `reaction_${CallReaction}`;
  effect?: ReactionEffect;
}

/** In the order of the picker. */
export const REACTIONS: ReactionKind[] = [
  { id: "thumbsUp", emoji: "👍", label: "reaction_thumbsUp" },
  { id: "heart", emoji: "❤️", label: "reaction_heart", effect: "hearts" },
  { id: "laugh", emoji: "😂", label: "reaction_laugh" },
  { id: "party", emoji: "🎉", label: "reaction_party", effect: "confetti" },
  { id: "clap", emoji: "👏", label: "reaction_clap", effect: "clap" },
  { id: "fire", emoji: "🔥", label: "reaction_fire", effect: "fire" },
  { id: "wow", emoji: "😮", label: "reaction_wow" },
  { id: "sad", emoji: "😢", label: "reaction_sad" },
];

const BY_ID = new Map(REACTIONS.map(kind => [kind.id, kind]));
export const reactionKind = (id: CallReaction) => BY_ID.get(id);

/** How long a reaction stays over the tile, in ms (it fades at the end). */
export const REACTION_MS = 4_000;
/** The API drops a second reaction of the same account within this, in ms. */
export const REACTION_INTERVAL_MS = 1_000;

export interface ShownReaction {
  kind: ReactionKind;
  /** Changes with every reaction, so the same emoji twice plays again. */
  key: number;
}

/** The reaction over each tile now, by peer. */
export type ReactionState = Record<string, ShownReaction>;

const EMPTY: ReactionState = {};

export class CallReactions {
  private state: ReactionState = EMPTY;
  private changes = new Set<() => void>();
  private timers = new Map<string, ReturnType<typeof setTimeout>>();
  private count = 0;
  /** When we last sent one (`Date.now()`), to wait as long as the API does. */
  private sent = 0;

  constructor(private realtime: Pick<Realtime, "send">, private channel: () => string | null, private now = () => Date.now()) {}

  getSnapshot = () => this.state;
  subscribe = (listener: () => void) => {
    this.changes.add(listener);
    return () => { this.changes.delete(listener); };
  };
  private update(next: ReactionState) {
    this.state = next;
    this.changes.forEach(listener => listener());
  }

  /** Whether a reaction sent now would go through. */
  ready() {
    return this.now() - this.sent >= REACTION_INTERVAL_MS;
  }

  /** Reacts in the call we are in; false when it's too soon after the last one, or offline. */
  react(reaction: CallReaction) {
    if (!this.channel() || !this.ready()) return false;
    try { this.realtime.send({ type: "voice.react", reaction }); } catch { return false; }
    this.sent = this.now();
    return true;
  }

  /** The call ended or changed: no reaction stays. */
  reset() {
    this.timers.forEach(clearTimeout);
    this.timers.clear();
    if (this.state !== EMPTY) this.update(EMPTY);
  }

  /** A realtime event, after the call handled it (so `channel()` is up to date). */
  handle(event: RealtimeEvent) {
    if (event.type === "voice.joined" || (event.type === "voice.left" && event.channelId === this.channel())) {
      this.reset();
      return;
    }
    if (event.type === "voice.participants" && event.channelId === this.channel()) {
      // Who left takes their reaction along.
      const present = new Set(event.participants.map(p => p.peerId));
      for (const peer of Object.keys(this.state)) if (!present.has(peer)) this.clear(peer);
      return;
    }
    if (event.type !== "voice.reaction" || event.channelId !== this.channel()) return;
    const kind = reactionKind(event.reaction);
    if (!kind) return;
    clearTimeout(this.timers.get(event.peerId));
    this.timers.set(event.peerId, setTimeout(() => this.clear(event.peerId), REACTION_MS));
    this.update({ ...this.state, [event.peerId]: { kind, key: ++this.count } });
  }

  private clear(peer: string) {
    clearTimeout(this.timers.get(peer));
    this.timers.delete(peer);
    if (!(peer in this.state)) return;
    const { [peer]: _gone, ...rest } = this.state;
    this.update(rest);
  }
}
