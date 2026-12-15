import { describe, expect, it } from "vitest";
import { isActive, mentionsUser, muteEnd, mutedLabel, untilText } from "./mutes";

describe("channel silences", () => {
  const now = new Date(2026, 11, 11, 14, 30).getTime();

  it("end after the chosen time, or never", () => {
    expect(muteEnd("8h", now)?.getHours()).toBe(22);
    expect(muteEnd("1d", now)?.getDate()).toBe(12);
    expect(muteEnd("7d", now)?.getDate()).toBe(18);
    expect(muteEnd("forever", now)).toBeNull();
  });

  it("stop holding once they end, with the app closed or not", () => {
    expect(isActive({ until: null }, now)).toBe(true);
    expect(isActive({ until: new Date(now + 1000).toISOString() }, now)).toBe(true);
    expect(isActive({ until: new Date(now - 1000).toISOString() }, now)).toBe(false);
    expect(isActive(undefined, now)).toBe(false);
  });

  it("say when they end as briefly as stays clear", () => {
    const today = new Date(now);
    expect(untilText(new Date(2026, 11, 11, 22, 30), today)).toBe("22:30");
    expect(untilText(new Date(2026, 11, 12, 14, 30), today)).toBe("amanhã, 14:30");
    expect(untilText(new Date(2026, 11, 18, 14, 30), today)).toMatch(/^18 de dez\.?, 14:30$/);
    expect(mutedLabel({ until: null })).toBe("Silenciado até você reativar");
    expect(mutedLabel({ until: new Date(2026, 11, 12, 9, 0).toISOString() }, today)).toBe("Silenciado até amanhã, 09:00");
  });

  it("let through only messages that name the user", () => {
    expect(mentionsUser("<@ABC> oi", "abc")).toBe(true);
    expect(mentionsUser("<@everyone> oi", "abc")).toBe(false);
    expect(mentionsUser("oi @abc", "abc")).toBe(false);
  });
});
