import { useState } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { User } from "@noxxie/shared";
import { api } from "@/lib/api";
import { AvatarField, MAX_PHOTO_BYTES } from "./AvatarField";

const plain = { id: "ana", name: "Ana", avatar: null, avatarSource: null, avatarBytes: null, limits: { storageBytes: 500 * 1024 * 1024 } } as User;
const sent: User = { ...plain, avatar: "/api/files/1/avatar.webp", avatarSource: "upload", avatarBytes: 38 * 1024 };
const status = { enabled: true, presence: true, account: null };

function show(start: User = plain) {
  const changed = vi.fn();
  function Field() {
    const [user, setUser] = useState(start);
    return <AvatarField user={user} onUserChange={next => { changed(next); setUser(next); }} />;
  }
  const view = render(<Field />);
  const input = view.container.querySelector<HTMLInputElement>("input[type=file]")!;
  return { changed, input, user: userEvent.setup({ applyAccept: false }) };
}

const photo = (size = 1024, type = "image/jpeg") => {
  const file = new File(["x"], "ferias.jpg", { type });
  Object.defineProperty(file, "size", { value: size });
  return file;
};
const open = (user: ReturnType<typeof userEvent.setup>) => user.click(screen.getByRole("button", { name: /^Avatar: / }));

/** The photo finishes loading in the crop dialog, 1200 × 600. */
function load() {
  const image = screen.getByRole("dialog", { name: "Recortar foto" }).querySelector("img")!;
  Object.defineProperty(image, "naturalWidth", { configurable: true, value: 1200 });
  Object.defineProperty(image, "naturalHeight", { configurable: true, value: 600 });
  fireEvent.load(image);
  return image;
}

const drawImage = vi.fn();
beforeEach(() => {
  vi.restoreAllMocks();
  drawImage.mockClear();
  vi.spyOn(api, "discord").mockResolvedValue(status);
  URL.createObjectURL = vi.fn(() => "blob:photo");
  URL.revokeObjectURL = vi.fn();
  HTMLDialogElement.prototype.showModal = function () { this.setAttribute("open", ""); };
  HTMLDialogElement.prototype.close = function () { this.removeAttribute("open"); };
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({ drawImage } as never);
  vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(done => done(new Blob(["png"], { type: "image/png" })));
});

describe("avatar field", () => {
  it("says what the avatar is now and the space it takes", () => {
    show(sent);
    expect(screen.getByRole("button", { name: "Avatar: Sua foto. Trocar" })).toHaveAccessibleDescription("Guardada na nuvem: ocupa 38 KB dos seus 500 MB.");
    // The API's relative path becomes a whole address.
    expect(document.querySelector(".avatar-photo")).toHaveAttribute("src", expect.stringMatching(/^http.*\/api\/files\/1\/avatar\.webp$/));
  });

  it("crops with the keyboard and saves the photo right away", async () => {
    const upload = vi.spyOn(api, "uploadAvatar").mockResolvedValue(sent);
    const { changed, input, user } = show();
    await user.upload(input, photo(2 * 1024 * 1024));
    const image = load();
    const stage = screen.getByRole("group", { name: /^Área de recorte/ });
    stage.focus();
    await user.keyboard("{ArrowRight}");
    expect(image.style.left).toBe("-110px");
    await user.keyboard("+");
    expect(screen.getByRole("slider", { name: "Zoom" })).toHaveValue("110");
    await user.keyboard("-");
    await user.click(screen.getByRole("button", { name: "Salvar foto" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Foto salva. De 2 MB para 38 KB (256 × 256, WebP).");
    expect(drawImage).toHaveBeenCalledWith(image, expect.closeTo(280), 0, 600, 600, 0, 0, 512, 512);
    // This webview has no WebP encoder: the PNG goes as it is.
    expect(upload.mock.calls[0][0].type).toBe("image/png");
    expect(changed).toHaveBeenCalledWith(sent);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("drags the photo up to its edge", async () => {
    const { input, user } = show();
    await user.upload(input, photo());
    const image = load();
    const stage = screen.getByRole("group", { name: /^Área de recorte/ });
    fireEvent.pointerDown(stage, { pointerId: 1, button: 0, clientX: 0, clientY: 0 });
    fireEvent.pointerMove(stage, { pointerId: 1, clientX: 900, clientY: 0 });
    fireEvent.pointerUp(stage, { pointerId: 1 });
    expect(image.style.left).toBe("30px");
  });

  it("keeps the crop open with the reason when the photo is refused", async () => {
    vi.spyOn(api, "uploadAvatar").mockRejectedValue(new Error("Seu espaço de 500 MB na nuvem está cheio."));
    const { changed, input, user } = show();
    await user.upload(input, photo());
    load();
    await user.click(screen.getByRole("button", { name: "Salvar foto" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("está cheio");
    expect(screen.getByRole("button", { name: "Salvar foto" })).toBeEnabled();
    expect(changed).not.toHaveBeenCalled();
  });

  it("refuses files over 8 MB, other types and broken images", async () => {
    const { input, user } = show();
    await user.upload(input, photo(MAX_PHOTO_BYTES + 1));
    expect(screen.getByRole("alert")).toHaveTextContent("Essa imagem passa de 8 MB. Escolha uma menor.");
    await user.upload(input, photo(10, "image/gif"));
    expect(screen.getByRole("alert")).toHaveTextContent("Escolha uma imagem PNG, JPEG ou WebP.");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await user.upload(input, photo());
    fireEvent.error(screen.getByRole("dialog").querySelector("img")!);
    expect(screen.getByText("Não foi possível abrir essa imagem. Escolha outra.")).toBeVisible();
    expect(screen.getByRole("button", { name: "Salvar foto" })).toBeDisabled();
  });

  it("explains why the Discord photo is off without a connection", async () => {
    const update = vi.spyOn(api, "updateDiscord").mockResolvedValue(undefined as never);
    const { user } = show();
    await open(user);
    const option = screen.getByRole("menuitem", { name: /^Usar foto do Discord/ });
    expect(option).toHaveAttribute("aria-disabled", "true");
    expect(option).toHaveTextContent("Conecte o Discord em Conexões para usar.");
    await user.click(option);
    expect(update).not.toHaveBeenCalled();
    // Without a photo there is nothing to remove.
    expect(screen.getByRole("menuitem", { name: /^Remover foto/ })).toHaveAttribute("aria-disabled", "true");
  });

  it("switches to the Discord photo", async () => {
    vi.spyOn(api, "discord").mockResolvedValue({ ...status, account: { username: "ana.dc" } } as never);
    const update = vi.spyOn(api, "updateDiscord").mockResolvedValue(undefined as never);
    vi.spyOn(api, "me").mockResolvedValue({ ...plain, avatar: "https://cdn.discordapp.com/a.png", avatarSource: "discord" });
    const { user } = show(sent);
    await open(user);
    await screen.findByText("Conectado como ana.dc. Acompanha a foto de lá.");
    await user.click(screen.getByRole("menuitem", { name: /^Usar foto do Discord/ }));
    expect(await screen.findByRole("status")).toHaveTextContent("Agora seu avatar acompanha a foto do Discord.");
    expect(update).toHaveBeenCalledWith({ useAvatar: true });
    expect(screen.getByRole("button", { name: "Avatar: Foto do Discord. Trocar" })).toHaveFocus();
  });

  it("asks before removing the photo", async () => {
    const remove = vi.spyOn(api, "removeAvatar").mockResolvedValue(plain);
    const { user } = show(sent);
    await open(user);
    await user.click(screen.getByRole("menuitem", { name: /^Remover foto/ }));
    expect(screen.getByText("Remover a foto? Fica o avatar padrão com a sua inicial.")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Cancelar" }));
    expect(remove).not.toHaveBeenCalled();
    await open(user);
    await user.click(screen.getByRole("menuitem", { name: /^Remover foto/ }));
    await user.click(screen.getByRole("button", { name: "Remover" }));
    expect(await screen.findByRole("status")).toHaveTextContent("Foto removida. Seu avatar agora mostra a sua inicial.");
    expect(screen.getByRole("button", { name: "Avatar: Avatar padrão. Trocar" })).toBeVisible();
  });

  it("goes through the menu with the keyboard, and Escape closes only it", async () => {
    const outside = vi.fn();
    const { user } = show(sent);
    document.body.addEventListener("keydown", outside);
    screen.getByRole("button", { name: /^Avatar: / }).focus();
    await user.keyboard("{ArrowDown}");
    expect(screen.getByRole("menuitem", { name: /^Carregar foto/ })).toHaveFocus();
    await user.keyboard("{ArrowUp}");
    expect(screen.getByRole("menuitem", { name: /^Remover foto/ })).toHaveFocus();
    await user.keyboard("{Escape}");
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: /^Avatar: / })).toHaveFocus();
    document.body.removeEventListener("keydown", outside);
  });
});
