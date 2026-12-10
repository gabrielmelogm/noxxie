import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { RealtimeCommand, User, VoiceParticipant } from "@noxxie/shared";
import { CallReactions, REACTION_INTERVAL_MS, REACTION_MS, REACTIONS } from "./reactions";

const participant = (peerId: string): VoiceParticipant =>
  ({ peerId, user: { id: peerId, name: peerId } as User, muted: false, deafened: false, screen: false });

describe("call reactions", () => {
  let sent: RealtimeCommand[];
  let channel: string | null;
  let now: number;
  let store: CallReactions;
  beforeEach(() => {
    vi.useFakeTimers();
    sent = [];
    channel = "room";
    now = 10_000;
    store = new CallReactions({ send: command => { sent.push(command); } }, () => channel, () => now);
  });
  afterEach(() => vi.useRealTimers());

  it("offers the eight reactions of the design, four of them animated", () => {
    expect(REACTIONS.map(r => r.emoji).join("")).toBe("👍❤️😂🎉👏🔥😮😢");
    expect(REACTIONS.filter(r => r.effect).map(r => r.effect)).toEqual(["hearts", "confetti", "clap", "fire"]);
  });

  it("sends a reaction only in a call, and waits as long as the API before the next", () => {
    expect(store.react("heart")).toBe(true);
    expect(sent).toEqual([{ type: "voice.react", reaction: "heart" }]);
    expect(store.react("fire")).toBe(false);
    now += REACTION_INTERVAL_MS;
    expect(store.react("fire")).toBe(true);
    now += REACTION_INTERVAL_MS;
    channel = null;
    expect(store.react("sad")).toBe(false);
    expect(sent).toHaveLength(2);
  });

  it("shows each person's reaction for a while, the newest one replacing theirs", () => {
    const listener = vi.fn();
    store.subscribe(listener);
    store.handle({ type: "voice.reaction", channelId: "room", peerId: "ana", userId: "ana", reaction: "party" });
    expect(store.getSnapshot().ana.kind.effect).toBe("confetti");
    const first = store.getSnapshot().ana.key;
    // Another room's reactions never land here.
    store.handle({ type: "voice.reaction", channelId: "other", peerId: "bia", userId: "bia", reaction: "fire" });
    expect(store.getSnapshot().bia).toBeUndefined();

    vi.advanceTimersByTime(REACTION_MS - 500);
    // The same reaction again plays again, and lasts from then.
    store.handle({ type: "voice.reaction", channelId: "room", peerId: "ana", userId: "ana", reaction: "party" });
    expect(store.getSnapshot().ana.key).not.toBe(first);
    vi.advanceTimersByTime(REACTION_MS - 1);
    expect(store.getSnapshot().ana).toBeDefined();
    vi.advanceTimersByTime(1);
    expect(store.getSnapshot()).toEqual({});
    expect(listener).toHaveBeenCalledTimes(3);
  });

  it("drops the reactions of who left, and all of them with the call", () => {
    store.handle({ type: "voice.reaction", channelId: "room", peerId: "ana", userId: "ana", reaction: "clap" });
    store.handle({ type: "voice.reaction", channelId: "room", peerId: "bia", userId: "bia", reaction: "wow" });
    store.handle({ type: "voice.participants", serverId: "s", channelId: "room", participants: [participant("bia")] });
    expect(Object.keys(store.getSnapshot())).toEqual(["bia"]);
    store.handle({ type: "voice.left", channelId: "room", reason: "left" });
    expect(store.getSnapshot()).toEqual({});
    // No timer is left behind to fire later.
    expect(vi.getTimerCount()).toBe(0);
  });
});
