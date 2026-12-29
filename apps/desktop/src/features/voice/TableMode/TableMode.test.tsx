import { act, fireEvent, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { TableSeat, VoiceParticipant } from "@noxxie/shared";
import { api } from "@/lib/api";
import { gridLayout } from "@/lib/tables";
import type { Voice, VoiceState } from "@/lib/voice";
import { CallReactions } from "@/lib/reactions";
import type { Realtime } from "@/lib/realtime";
import { speakingStore } from "@/test/speaking";
import { TableModeSwitch, TableRoom } from "./TableMode";

const person = (peerId: string, name: string, seat: TableSeat, extra: Partial<VoiceParticipant> = {}): VoiceParticipant =>
  ({ peerId, user: { id: peerId, email: "", name }, muted: false, deafened: false, screen: false, tables: true, seat, ...extra });
const self = person("self", "Amigo", { table: 1, chair: 0 });
const carla = person("carla", "Carla Dias", { table: 2, chair: 0 });
const elisa = person("elisa", "Elisa Reis", { table: 2, chair: 1 });

function setup(people: VoiceParticipant[], props: Partial<Parameters<typeof TableRoom>[0]> = {}, volumes: VoiceState["voiceVolumes"] = {}) {
  const voice = { sit: vi.fn(), newTable: vi.fn(), ...speakingStore([]), reactions: new CallReactions({ send: vi.fn() } as unknown as Realtime, () => null) };
  const onSpotlight = vi.fn();
  const all = {
    voice: voice as unknown as Voice, state: { peerId: "self", voiceVolumes: volumes } as unknown as VoiceState, participants: people,
    cameraOn: () => false, feedOf: () => null, video: () => null, actionsFor: () => [], onSpotlight, ...props,
  };
  const view = render(<TableRoom {...all} />);
  return { voice, onSpotlight, again: (next: VoiceParticipant[]) => view.rerender(<TableRoom {...all} participants={next} />) };
}
const me = () => screen.getByRole("button", { name: /^Amigo,/ });
// jsdom measures nothing: the room keeps its first size.
const chairAt = (tables: number[], table: number, chair: number) => gridLayout(tables, 900, 560).tables.find(t => t.table === table)!.chairs[chair];
function drag(to: { x: number; y: number }, drop = true) {
  fireEvent.pointerDown(me(), { button: 0, pointerId: 1, clientX: 10, clientY: 10 });
  fireEvent.pointerMove(me(), { pointerId: 1, clientX: to.x, clientY: to.y });
  if (drop) fireEvent.pointerUp(me(), { pointerId: 1, clientX: to.x, clientY: to.y });
}

describe("the tables", () => {
  beforeEach(() => {
    // Pointer events carry coordinates in jsdom only as mouse events.
    vi.stubGlobal("PointerEvent", class extends MouseEvent {
      pointerId: number;
      constructor(type: string, init: PointerEventInit = {}) { super(type, init); this.pointerId = init.pointerId ?? 0; }
    });
  });

  it("shows how loud each one is, over the volume chosen for them", () => {
    setup([self, carla, elisa, person("bruno", "Bruno", { table: 1, chair: 1 }), person("old", "Davi", { table: 2, chair: 2 }, { tables: false })],
      {}, { carla: { volume: 0.5, muted: false }, elisa: { volume: 1, muted: true } });
    expect(screen.getByRole("button", { name: "Bruno, volume 100%" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Carla Dias, volume 16%" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Elisa Reis, Silenciado" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Davi, volume 100%, App antigo" })).toBeInTheDocument();
  });

  it("sits where the avatar is dropped, saying who is there meanwhile", () => {
    const { voice, onSpotlight } = setup([self, carla, elisa]);
    const chair = chairAt([1, 2], 2, 2);
    drag(chair, false);
    expect(screen.getByText("Sentar na Mesa 2 com Carla e Elisa")).toBeInTheDocument();
    // The numbers already tell how it would be; nothing was sent.
    expect(screen.getByRole("button", { name: "Carla Dias, volume 100%" })).toBeInTheDocument();
    expect(voice.sit).not.toHaveBeenCalled();
    fireEvent.pointerUp(me(), { pointerId: 1, clientX: chair.x, clientY: chair.y });
    expect(voice.sit).toHaveBeenCalledExactlyOnceWith({ table: 2, chair: 2 });
    // The click after a drag doesn't open the spotlight.
    fireEvent.click(me());
    expect(onSpotlight).not.toHaveBeenCalled();
  });

  it("gives up the drag with Esc, and drags only our own avatar", () => {
    const { voice } = setup([self, carla]);
    drag(chairAt([1, 2], 2, 2), false);
    fireEvent.keyDown(document, { key: "Escape" });
    fireEvent.pointerUp(me(), { pointerId: 1, clientX: 600, clientY: 200 });
    const other = screen.getByRole("button", { name: /^Carla/ });
    fireEvent.pointerDown(other, { button: 0, pointerId: 2, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(other, { pointerId: 2, clientX: 300, clientY: 200 });
    fireEvent.pointerUp(other, { pointerId: 2, clientX: 300, clientY: 200 });
    expect(voice.sit).not.toHaveBeenCalled();
  });

  it("creates a table on its zone, with N, and not over the limit", () => {
    const first = setup([self, carla]);
    vi.spyOn(screen.getByRole("button", { name: "Nova mesa" }), "getBoundingClientRect").mockReturnValue({ left: 0, right: 900, top: 600, bottom: 660 } as DOMRect);
    drag({ x: 400, y: 630 }, false);
    expect(screen.getAllByText("Solte para criar a Mesa 3")).not.toHaveLength(0);
    fireEvent.pointerUp(me(), { pointerId: 1, clientX: 400, clientY: 630 });
    expect(first.voice.newTable).toHaveBeenCalledOnce();
    fireEvent.keyDown(me(), { key: "n" });
    expect(first.voice.newTable).toHaveBeenCalledTimes(2);

    first.again([self, ...[2, 3, 4, 5, 6].map(n => person(`p${n}`, `Pessoa ${n}`, { table: n, chair: 0 }))]);
    expect(screen.getByRole("button", { name: "Limite de 6 mesas" })).toBeDisabled();
    fireEvent.keyDown(me(), { key: "n" });
    expect(first.voice.newTable).toHaveBeenCalledTimes(2);
  });

  it("moves with the arrows and tells the new table", () => {
    const { voice, again } = setup([self, carla]);
    fireEvent.keyDown(me(), { key: "ArrowRight" });
    expect(voice.sit).toHaveBeenCalledWith({ table: 1, chair: 1 });
    again([{ ...self, seat: { table: 2, chair: 1 } }, carla]);
    expect(screen.getByText("Você sentou na Mesa 2.")).toBeInTheDocument();
  });

  it("opens the spotlight on a click", async () => {
    const { onSpotlight } = setup([self, carla]);
    await userEvent.click(screen.getByRole("button", { name: /^Carla/ }));
    expect(onSpotlight).toHaveBeenCalledWith("carla");
  });

  it("says it isn't private, until hidden for good", async () => {
    const onTipHidden = vi.fn();
    setup([self], { onTipHidden });
    const tip = screen.getByRole("note");
    expect(within(tip).getByText(/Não é privado/)).toBeInTheDocument();
    await userEvent.click(within(tip).getByRole("button", { name: "Não mostrar novamente" }));
    expect(onTipHidden).toHaveBeenCalledOnce();
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Como funciona o modo mesa" }));
    expect(screen.getByRole("note")).toBeInTheDocument();
  });
});

describe("turning the mode on", () => {
  const channel = { id: "voice-1", serverId: "server-1", name: "conversa", type: "voice" as const, tableMode: false };
  const ana = { id: "ana", email: "", name: "Ana Souza" };

  it("asks first, telling it is for everyone and not private", async () => {
    const set = vi.spyOn(api, "setTableMode").mockResolvedValue({ ...channel, tableMode: true });
    render(<TableModeSwitch channel={channel} room={null} manages />);
    await userEvent.click(screen.getByRole("button", { name: "Modo mesa" }));
    expect(set).not.toHaveBeenCalled();
    const dialog = screen.getByRole("dialog", { hidden: true });
    // Inside the call's header it would inherit "nowrap" and scroll sideways.
    expect(dialog.parentElement).toBe(document.body);
    expect(dialog).toHaveTextContent("Vale para todo mundo na sala");
    expect(dialog).toHaveTextContent("Não é privado");
    await userEvent.click(within(dialog).getByRole("button", { name: "Ligar para a sala", hidden: true }));
    expect(set).toHaveBeenCalledWith("voice-1", true);
  });

  it("turns off without asking and tells everyone when it changes", async () => {
    const set = vi.spyOn(api, "setTableMode").mockResolvedValue(channel);
    const view = render(<TableModeSwitch channel={channel} room={{ by: ana }} manages />);
    await userEvent.click(screen.getByRole("button", { name: "Grade" }));
    expect(set).toHaveBeenCalledWith("voice-1", false);
    act(() => view.rerender(<TableModeSwitch channel={channel} room={null} manages />));
    expect(screen.getByText("Modo mesa desligado. Todo mundo voltou ao volume normal.")).toBeInTheDocument();
  });

  it("only tells who turned it on to whoever can't change it, and hides on older servers", () => {
    const view = render(<TableModeSwitch channel={channel} room={{ by: ana }} manages={false} />);
    expect(screen.getByText("Modo mesa ligado por Ana Souza")).toBeInTheDocument();
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
    view.rerender(<TableModeSwitch channel={channel} room={{ by: null }} manages={false} />);
    expect(screen.getByText("Modo mesa ligado")).toBeInTheDocument();
    view.unmount();
    render(<TableModeSwitch channel={{ ...channel, tableMode: undefined }} room={null} manages />);
    expect(screen.queryByRole("button")).not.toBeInTheDocument();
  });
});
