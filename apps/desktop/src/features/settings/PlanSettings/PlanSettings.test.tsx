import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type { User } from "@noxxie/shared";
import { api } from "@/lib/api";
import { PlanSettings } from "./PlanSettings";

const free = { screenMaxHeight: 720, screenMaxFps: 30, storageBytes: 524288000, roomCapacity: 10, roomScreens: 2 } as const;
const pro = { screenMaxHeight: 1080, screenMaxFps: 60, storageBytes: 5368709120, roomCapacity: 20, roomScreens: 5 } as const;
const ana: User = { id: "ana", email: "ana@example.com", name: "Ana", plan: "free", showProBadge: true, proUntil: null, limits: free };

describe("plan on the profile page", () => {
  it("shows the Free plan and its limits", () => {
    render(<PlanSettings user={ana} onUserChange={() => {}} />);
    expect(screen.getByText("Grátis")).toBeInTheDocument();
    expect(screen.getByText("até 720p a 30 fps")).toBeInTheDocument();
    expect(screen.getByText("500 MB")).toBeInTheDocument();
    expect(screen.queryByRole("switch")).not.toBeInTheDocument();
  });

  it("lets a Pro member hide the badge", async () => {
    const saved: User = { ...ana, plan: "pro", showProBadge: false, limits: pro };
    const update = vi.spyOn(api, "updateProfile").mockResolvedValue(saved);
    const onUserChange = vi.fn();
    render(<PlanSettings user={{ ...ana, plan: "pro", pro: true, limits: pro }} onUserChange={onUserChange} />);
    expect(screen.getByText("5 GB")).toBeInTheDocument();
    expect(screen.getByText(/Sem data para acabar/)).toBeInTheDocument();
    const badge = screen.getByRole("switch", { name: /Mostrar selo Pro no perfil/ });
    expect(badge).toBeChecked();
    await userEvent.click(badge);
    expect(update).toHaveBeenCalledWith({ showProBadge: false });
    await waitFor(() => expect(onUserChange).toHaveBeenCalledWith(saved));
  });

  it("shows nothing for older servers", () => {
    const { container } = render(<PlanSettings user={{ id: "ana", name: "Ana" }} onUserChange={() => {}} />);
    expect(container).toBeEmptyDOMElement();
  });
});
