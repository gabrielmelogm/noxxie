import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { DEFAULT_POLICY } from "@/lib/annotations";
import { fitScreen, type ScreenOptions } from "@/lib/voice";
import { ScreenShareDialog } from "./ScreenShareDialog";

const initial: ScreenOptions = { quality: "1080p", frameRate: 60, audio: false, draw: DEFAULT_POLICY, overlay: false };
const free = { screenMaxHeight: 720, screenMaxFps: 30 } as const;

beforeEach(() => {
  Object.defineProperty(HTMLDialogElement.prototype, "showModal", {
    configurable: true, value: function (this: HTMLDialogElement) { this.setAttribute("open", ""); },
  });
  Object.defineProperty(HTMLDialogElement.prototype, "close", {
    configurable: true, value: function (this: HTMLDialogElement) { this.removeAttribute("open"); },
  });
});

const option = (name: RegExp) => screen.getByRole("radio", { name });

describe("screen share dialog and the plan", () => {
  it("turns off what the plan does not allow and falls back to the largest allowed", async () => {
    const onShare = vi.fn();
    render(<ScreenShareDialog initial={initial} limits={free} people={[]} overlaySupported={false} onShare={onShare} onClose={() => {}} />);
    expect(option(/^1080p/)).toBeDisabled();
    expect(option(/^60 fps/)).toBeDisabled();
    expect(option(/^720p/)).toBeEnabled();
    expect(option(/^720p/)).toBeChecked();
    expect(option(/^30 fps/)).toBeChecked();
    expect(screen.getAllByTitle("Só no plano Pro")).toHaveLength(2);
    expect(screen.getByText(/a tela vai até 720p a 30 fps/)).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Escolher tela" }));
    expect(onShare).toHaveBeenCalledWith(expect.objectContaining({ quality: "720p", frameRate: 30 }));
  });

  it("offers everything to Pro and to older servers", () => {
    const { unmount } = render(<ScreenShareDialog initial={initial} limits={{ screenMaxHeight: 1080, screenMaxFps: 60 }} people={[]}
      overlaySupported={false} onShare={() => {}} onClose={() => {}} />);
    expect(option(/^1080p/)).toBeChecked();
    expect(option(/^60 fps/)).toBeChecked();
    expect(screen.queryByTitle("Só no plano Pro")).not.toBeInTheDocument();
    unmount();
    render(<ScreenShareDialog initial={initial} people={[]} overlaySupported={false} onShare={() => {}} onClose={() => {}} />);
    expect(option(/^1080p/)).toBeEnabled();
    expect(option(/^60 fps/)).toBeEnabled();
  });

  it("keeps a smaller choice and cuts a saved one above the plan", () => {
    expect(fitScreen("360p", 30, free)).toEqual({ quality: "360p", frameRate: 30 });
    expect(fitScreen("1080p", 60, free)).toEqual({ quality: "720p", frameRate: 30 });
    expect(fitScreen("1080p", 60, { screenMaxHeight: 360, screenMaxFps: 30 })).toEqual({ quality: "360p", frameRate: 30 });
    expect(fitScreen("1080p", 60, null)).toEqual({ quality: "1080p", frameRate: 60 });
  });
});
