import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import type { Activity, Channel, User } from "@noxxie/shared";
import { ProfileButton, ProfileCardProvider, type RoomPresence } from "./ProfileCard";

const ana: User = { id: "ana", email: "ana@example.com", name: "Ana Lima" };
const room: Channel = { id: "room", serverId: "server", name: "Na fila", type: "voice" };
const game: Activity = { kind: "playing", name: "Minecraft", details: null, state: null, startedAt: null, source: "discord" };

async function openCard({ activities = {}, rooms = {} }: { activities?: Record<string, Activity>; rooms?: RoomPresence }) {
  render(<ProfileCardProvider profiles={{}} activities={activities} rooms={rooms}><ProfileButton user={ana} /></ProfileCardProvider>);
  await userEvent.click(screen.getByRole("button", { name: "Ana Lima" }));
  return screen.getByRole("dialog", { name: "Perfil de Ana Lima" });
}

/** The "Agora" section of the card, if shown. */
const now = (card: HTMLElement) => within(card).queryByRole("heading", { name: "Agora" })?.parentElement ?? null;

describe("profile card, now", () => {
  it("shows the activity and the voice room together", async () => {
    const section = now(await openCard({ activities: { ana: game }, rooms: { ana: { channel: room, screen: false } } }))!;
    expect(section).toHaveTextContent("Jogando Minecraft");
    expect(section).toHaveTextContent("Na filaNa sala de voz");
  });

  it("tells when the person shares the screen in the room", async () => {
    const section = now(await openCard({ rooms: { ana: { channel: room, screen: true } } }))!;
    expect(section).toHaveTextContent("Na filaCompartilhando a tela");
    expect(section).not.toHaveTextContent("Jogando");
  });

  it("shows the activity alone when the person is in no room", async () => {
    const section = now(await openCard({ activities: { ana: game } }))!;
    expect(section).toHaveTextContent("Jogando Minecraft");
    expect(section).not.toHaveTextContent("sala de voz");
  });

  it("hides the section with neither, and names no room we cannot see", async () => {
    // Rooms come only from the channels the user can see: someone in a private room is in none of them.
    expect(now(await openCard({ rooms: { bia: { channel: room, screen: false } } }))).toBeNull();
  });
});

describe("profile card, Pro badge", () => {
  const show = async (user: User) => {
    render(<ProfileCardProvider profiles={{}} activities={{}} rooms={{}}><ProfileButton user={user} /></ProfileCardProvider>);
    await userEvent.click(screen.getByRole("button", { name: user.name }));
    return screen.getByRole("dialog", { name: `Perfil de ${user.name}` });
  };

  it("shows the badge when the person is Pro and shows it", async () => {
    const card = await show({ ...ana, pro: true });
    expect(within(card).getByTitle("Plano Pro")).toHaveTextContent("Pro");
  });

  it("shows none when the person chose other places", async () => {
    const card = await show({ ...ana, pro: true, proBadgeIn: ["messages"] });
    expect(within(card).queryByTitle("Plano Pro")).not.toBeInTheDocument();
  });

  it("shows none otherwise", async () => {
    const card = await show(ana);
    expect(within(card).queryByTitle("Plano Pro")).not.toBeInTheDocument();
  });
});
