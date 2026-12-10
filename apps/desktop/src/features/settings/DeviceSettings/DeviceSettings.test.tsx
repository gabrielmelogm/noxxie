import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { INITIAL_AUDIO_STATUS } from "@noxxie/shared";
import { DeviceSettings } from "./DeviceSettings";
import { nativeAudio } from "@/lib/audio";
import { cameraBackground, reloadCameraBackground } from "@/lib/cameraEffect/settings";

vi.mock("@/lib/audio", async (original) => ({
  ...await original<typeof import("@/lib/audio")>(),
  nativeAudio: { available: vi.fn(), devices: vi.fn(), status: vi.fn(), action: vi.fn() },
}));

beforeEach(() => {
  vi.mocked(nativeAudio.available).mockReturnValue(true);
  vi.mocked(nativeAudio.devices).mockResolvedValue({
    inputs: [{ id: "mic", name: "USB Microphone", isDefault: true }],
    outputs: [
      { id: "speakers", name: "Speakers", isDefault: true },
      { id: "headset", name: "USB Headset", isDefault: false },
    ],
  });
  vi.mocked(nativeAudio.status).mockResolvedValue(INITIAL_AUDIO_STATUS);
  vi.mocked(nativeAudio.action).mockResolvedValue(INITIAL_AUDIO_STATUS);
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => {});
  vi.spyOn(HTMLMediaElement.prototype, "play").mockResolvedValue();
  Object.defineProperty(navigator, "mediaDevices", {
    configurable: true,
    value: Object.assign(new EventTarget(), { enumerateDevices: vi.fn().mockResolvedValue([]), getUserMedia: vi.fn() }),
  });
});

describe("device dashboard", () => {
  it("plays the test on the selected output and keeps empty recordings disabled", async () => {
    const user = userEvent.setup();
    render(<DeviceSettings />);
    await waitFor(() => expect(screen.getByLabelText("Dispositivo de saída")).toBeEnabled());
    expect(screen.getByRole("button", { name: "Ouvir gravação" })).toBeDisabled();
    await user.click(screen.getByRole("combobox", { name: "Dispositivo de saída" }));
    await user.click(screen.getByRole("option", { name: "USB Headset" }));
    expect(screen.getByRole("combobox", { name: "Dispositivo de saída" })).toHaveTextContent("USB Headset");
    await user.click(screen.getByRole("button", { name: "Tocar som" }));
    expect(nativeAudio.action).toHaveBeenCalledWith({
      type: "playTone", deviceId: "headset", volume: 0.35,
    });
  });

  it("locks the input while recording and exposes a stop action", async () => {
    const user = userEvent.setup();
    vi.mocked(nativeAudio.action).mockResolvedValue({
      ...INITIAL_AUDIO_STATUS, sequence: 3, inputActive: true, peak: 0.5, recordedSeconds: 1,
    });
    render(<DeviceSettings />);
    const start = screen.getByRole("button", { name: "Testar microfone" });
    await waitFor(() => expect(start).toBeEnabled());
    await user.click(start);
    expect(nativeAudio.action).toHaveBeenCalledWith({ type: "startMicrophone", deviceId: "mic" });
    expect(screen.getByLabelText("Dispositivo de entrada")).toBeDisabled();
    expect(screen.getByRole("meter", { name: "Nível do microfone" })).toHaveAttribute("aria-valuenow", "50");
    // -6 dBFS against the default -50 dB sensitivity: it would transmit.
    expect(screen.getByRole("meter", { name: "Nível do microfone e sensibilidade" })).toHaveAttribute("aria-valuetext", "-6 dBFS, transmitindo");
    await user.click(screen.getByRole("button", { name: "Finalizar gravação" }));
    expect(nativeAudio.action).toHaveBeenLastCalledWith({ type: "stopMicrophone" });
  });

  it("switches to push-to-talk, records its shortcut and keeps it after a restart", async () => {
    localStorage.clear();
    const user = userEvent.setup();
    const { unmount } = render(<DeviceSettings />);
    expect(screen.getByLabelText("Sensibilidade")).toBeEnabled();
    await user.click(screen.getByLabelText("Pressionar para falar"));
    expect(screen.queryByLabelText("Sensibilidade")).not.toBeInTheDocument();
    const recorder = screen.getByRole("button", { name: "Atalho" });
    expect(recorder).toHaveTextContent("F8");
    await user.click(recorder);
    expect(recorder).toHaveTextContent("Pressione a tecla");
    // A modifier alone is not a shortcut; Esc cancels.
    await user.keyboard("{Control>}");
    expect(recorder).toHaveTextContent("Pressione a tecla");
    await user.keyboard("{Escape}");
    expect(recorder).toHaveTextContent("F8");
    await user.click(recorder);
    await user.keyboard("{Control>}{Shift>}v{/Shift}{/Control}");
    expect(recorder).toHaveTextContent("Ctrl + Shift + V");
    unmount();

    render(<DeviceSettings />);
    expect(screen.getByLabelText("Pressionar para falar")).toBeChecked();
    expect(screen.getByRole("button", { name: "Atalho" })).toHaveTextContent("Ctrl + Shift + V");
  });

  it("saves the sensitivity and both call volumes", async () => {
    localStorage.clear();
    render(<DeviceSettings />);
    const { fireEvent } = await import("@testing-library/react");
    fireEvent.change(screen.getByLabelText("Sensibilidade"), { target: { value: "-30" } });
    fireEvent.change(screen.getByLabelText("Volume do microfone"), { target: { value: "150" } });
    fireEvent.change(screen.getByLabelText("Volume de saída da chamada"), { target: { value: "40" } });
    expect(JSON.parse(localStorage.getItem("noxxie.voice.inputSettings")!)).toMatchObject({ threshold: -30, inputVolume: 1.5, outputVolume: 0.4 });
    fireEvent.change(screen.getByLabelText("Sensibilidade"), { target: { value: "-100" } });
    expect(screen.getByLabelText("Sensibilidade")).toHaveAttribute("aria-valuetext", "Sempre transmitir");
  });

  it("offers the advanced noise suppression under the noise suppression", async () => {
    localStorage.clear();
    const user = userEvent.setup();
    render(<DeviceSettings />);
    const advanced = await screen.findByRole("switch", { name: /Supressão de ruído avançada/ });
    expect(advanced).not.toBeChecked();
    await user.click(advanced);
    expect(JSON.parse(localStorage.getItem("noxxie.voice.processing")!)).toMatchObject({ noiseSuppression: true, advancedNoiseSuppression: true });
    await user.click(screen.getByRole("switch", { name: /^Supressão de ruído(?! avançada)/ }));
    expect(advanced).toBeDisabled();
    expect(advanced).not.toBeChecked();
  });

  it("explains browser preview and disables native audio controls", () => {
    vi.mocked(nativeAudio.available).mockReturnValue(false);
    render(<DeviceSettings />);
    expect(screen.getByText("Abra o app no Windows para testar o áudio.")).toBeVisible();
    expect(screen.getByRole("button", { name: "Testar microfone" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Tocar som" })).toBeDisabled();
  });
});

describe("camera background", () => {
  beforeEach(() => {
    localStorage.clear();
    reloadCameraBackground();
  });

  const saved = () => JSON.parse(localStorage.getItem("noxxie.camera.background")!);

  it("switches between no background, blur and an image, and saves each choice", async () => {
    const user = userEvent.setup();
    render(<DeviceSettings />);
    const type = screen.getByRole("radiogroup", { name: "Tipo de fundo" });
    expect(within(type).getByRole("radio", { name: "Nenhum" })).toHaveAttribute("aria-checked", "true");
    expect(screen.getByText("Sua câmera aparece como está, sem efeito no fundo.")).toBeVisible();

    await user.click(within(type).getByRole("radio", { name: "Desfoque" }));
    const intensity = screen.getByRole("radiogroup", { name: "Intensidade do desfoque" });
    expect(within(intensity).getByRole("radio", { name: "Forte" })).toHaveAttribute("aria-checked", "true");
    await user.click(within(intensity).getByRole("radio", { name: "Leve" }));
    expect(saved()).toMatchObject({ mode: "blur", blur: "light" });
    const lite = screen.getByRole("switch", { name: /Modo leve/ });
    expect(lite).not.toBeChecked();
    await user.click(lite);
    expect(saved()).toMatchObject({ lite: true });

    await user.click(within(type).getByRole("radio", { name: "Imagem" }));
    expect(screen.queryByRole("radiogroup", { name: "Intensidade do desfoque" })).not.toBeInTheDocument();
    const images = screen.getByRole("radiogroup", { name: "Imagem de fundo" });
    expect(within(images).getAllByRole("radio").map(radio => radio.getAttribute("aria-label")))
      .toEqual(["Escritório", "Praia", "Montanhas", "noxxie", "Espaço"]);
    await user.click(within(images).getByRole("radio", { name: "Espaço" }));
    expect(saved()).toMatchObject({ mode: "image", image: "space" });
    expect(within(images).getByRole("radio", { name: "Espaço" })).toHaveAttribute("aria-checked", "true");
  });

  it("refuses uploads that are not JPG or PNG, or larger than 5 MB", async () => {
    const user = userEvent.setup({ applyAccept: false });
    cameraBackground.set({ mode: "image" });
    render(<DeviceSettings />);
    const input = screen.getByLabelText("Enviar", { selector: "input" });
    await user.upload(input, new File(["gif"], "a.gif", { type: "image/gif" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Envie uma imagem JPG ou PNG.");
    const large = new File(["x"], "a.png", { type: "image/png" });
    Object.defineProperty(large, "size", { value: 5 * 1024 * 1024 + 1 });
    await user.upload(input, large);
    expect(screen.getByRole("alert")).toHaveTextContent("A imagem passa de 5 MB.");
    expect(localStorage.getItem("noxxie.camera.backgroundImage")).toBeNull();
  });

  it("can keep the background out of calls", async () => {
    const user = userEvent.setup();
    render(<DeviceSettings />);
    const inCalls = screen.getByRole("switch", { name: "Usar este fundo em todas as chamadas" });
    expect(inCalls).toBeChecked();
    await user.click(inCalls);
    expect(saved()).toMatchObject({ inCalls: false });
  });
});
