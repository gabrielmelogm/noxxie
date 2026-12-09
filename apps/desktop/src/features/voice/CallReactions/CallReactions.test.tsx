import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { RealtimeCommand } from "@noxxie/shared";
import { CallReactions, REACTION_MS } from "@/lib/reactions";
import { ReactButton, TileReaction } from "./CallReactions";

function setup() {
  const sent: RealtimeCommand[] = [];
  const reactions = new CallReactions({ send: command => { sent.push(command); } }, () => "room");
  return { sent, reactions };
}

describe("call reactions", () => {
  it("opens the picker from Reagir, sends the chosen reaction and closes", async () => {
    const user = userEvent.setup();
    const { sent, reactions } = setup();
    render(<ReactButton reactions={reactions} />);
    const button = screen.getByRole("button", { name: "Reagir" });
    expect(button).toHaveAttribute("aria-expanded", "false");

    await user.click(button);
    expect(button).toHaveAttribute("aria-expanded", "true");
    const picker = screen.getByRole("dialog", { name: "Escolher reação" });
    expect(within(picker).getAllByRole("button")).toHaveLength(8);
    // The animated ones say so.
    expect(within(picker).getByRole("button", { name: "Fogo (com animação)" })).toBeInTheDocument();
    expect(within(picker).getByRole("button", { name: "Joinha" })).toBeInTheDocument();

    await user.click(within(picker).getByRole("button", { name: "Festa (com animação)" }));
    expect(sent).toEqual([{ type: "voice.react", reaction: "party" }]);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("closes the picker with Escape", async () => {
    const user = userEvent.setup();
    render(<ReactButton reactions={setup().reactions} />);
    await user.click(screen.getByRole("button", { name: "Reagir" }));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("shows the person's reaction over the tile, with its animation, until it fades", () => {
    vi.useFakeTimers();
    try {
      const { reactions } = setup();
      const { container } = render(<TileReaction reactions={reactions} peerId="ana-peer" name="Ana Souza" />);
      expect(screen.queryByRole("status")).not.toBeInTheDocument();

      act(() => reactions.handle({ type: "voice.reaction", channelId: "room", peerId: "ana-peer", userId: "ana", reaction: "heart" }));
      expect(screen.getByRole("status", { name: "Ana Souza reagiu com Amei" })).toHaveTextContent("❤️");
      // The hearts rise over the tile, hidden from screen readers.
      expect(container.querySelectorAll("[aria-hidden='true'] span").length).toBeGreaterThan(1);

      // Someone else's reaction stays on their own tile.
      act(() => reactions.handle({ type: "voice.reaction", channelId: "room", peerId: "bia-peer", userId: "bia", reaction: "sad" }));
      expect(screen.getAllByRole("status")).toHaveLength(1);

      act(() => { vi.advanceTimersByTime(REACTION_MS); });
      expect(screen.queryByRole("status")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });
});
