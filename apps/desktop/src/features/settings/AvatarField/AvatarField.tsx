import { useCallback, useEffect, useRef, useState, type ComponentType, type KeyboardEvent } from "react";
import { ChevronDown, Clapperboard, Link2, Trash2, Upload } from "lucide-react";
import type { DiscordStatus, GifChoice, User } from "@noxxie/shared";
import { GifPicker } from "@/features/chat/GifPicker";
import { fileSize } from "@/features/chat/MessageContent";
import { useT } from "@/i18n";
import { api, message } from "@/lib/api";
import { avatar } from "@/locales/avatar";
import { common } from "@/locales/common";
import { Avatar } from "@/shared/ui";
import { AvatarCrop } from "./AvatarCrop";
import styles from "./AvatarField.module.css";

/** Largest photo picked; what is sent is the small square cropped from it. */
export const MAX_PHOTO_BYTES = 8 * 1024 * 1024;
const PHOTO_TYPES = ["image/png", "image/jpeg", "image/webp"];

type Open = "menu" | "gif" | "remove" | null;

interface Option {
  id: "photo" | "gif" | "discord" | "remove";
  icon: ComponentType<{ size?: number; "aria-hidden"?: boolean }>;
  title: string;
  help: string;
  disabled?: boolean;
  onSelect: () => void;
}

/**
 * The profile photo: what it is now and a menu to change it. Each choice is
 * saved right away, apart from the rest of the profile form, which keeps
 * what was typed and not saved.
 */
export function AvatarField({ user, onUserChange }: { user: User; onUserChange: (user: User) => void }) {
  const t = useT(avatar);
  const tc = useT(common);
  const [open, setOpen] = useState<Open>(null);
  const [discord, setDiscord] = useState<DiscordStatus | null>(null);
  const [file, setFile] = useState<File | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [done, setDone] = useState("");
  const root = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const menu = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  const closePicker = useCallback(() => setOpen(current => current === "gif" ? null : current), []);

  // Again each time the menu opens: the account may have been connected meanwhile.
  const opened = open === "menu";
  useEffect(() => {
    if (!opened) return;
    let current = true;
    api.discord().then(status => { if (current) setDiscord(status); }).catch(() => { /* The option stays off. */ });
    return () => { current = false; };
  }, [opened]);
  useEffect(() => {
    if (!opened) return;
    menu.current?.querySelector<HTMLElement>("[role='menuitem']")?.focus();
    const outside = (event: Event) => { if (!root.current?.contains(event.target as Node)) setOpen(null); };
    document.addEventListener("pointerdown", outside);
    return () => document.removeEventListener("pointerdown", outside);
  }, [opened]);
  useEffect(() => { if (open === "remove") keep.current?.focus(); }, [open]);

  const source = user.avatar ? user.avatarSource ?? "google" : null;
  const state = source === "upload" ? t("stateUpload") : source === "gif" ? t("stateGif") : source === "discord" ? t("stateDiscord")
    : source === "google" ? t("stateGoogle") : t("stateDefault");
  const note = source === "upload"
    ? user.avatarBytes == null ? t("noteUploadPlain")
      : user.limits ? t("noteUpload", { size: fileSize(user.avatarBytes), quota: fileSize(user.limits.storageBytes) })
      : t("noteUploadSize", { size: fileSize(user.avatarBytes) })
    : source === "gif" ? t("noteGif") : source === "discord" ? t("noteDiscord") : source === "google" ? t("noteGoogle") : t("noteDefault");

  function dismiss() {
    setOpen(null);
    trigger.current?.focus();
  }

  /** Runs a change and shows how it went; the menu's button has the focus meanwhile, so it is never disabled. */
  async function change(action: () => Promise<User>, success: string) {
    dismiss();
    setBusy(true); setError(""); setDone("");
    try {
      onUserChange(await action());
      setDone(success);
    } catch (cause) { setError(message(cause)); }
    finally { setBusy(false); }
  }

  function pickFile() {
    setError(""); setDone("");
    input.current?.click();
  }

  function picked(next: File | undefined) {
    if (!next) return;
    const problem = !PHOTO_TYPES.includes(next.type) ? t("wrongType") : next.size > MAX_PHOTO_BYTES ? t("tooLarge") : "";
    if (problem) { setFile(null); setError(problem); return; }
    setFile(next);
  }

  async function savePhoto(photo: Blob) {
    const before = file!.size;
    const next = await api.uploadAvatar(photo);
    onUserChange(next);
    setFile(null);
    trigger.current?.focus();
    setDone(next.avatarBytes == null ? t("savedPhotoPlain") : t("savedPhoto", { before: fileSize(before), after: fileSize(next.avatarBytes) }));
  }

  const pickGif = (gif: GifChoice) => void change(() => api.updateProfile({ avatarGif: gif }), t("savedGif"));
  const account = discord?.account;
  const options: Option[] = [
    { id: "photo", icon: Upload, title: t("uploadPhoto"), help: t("uploadPhotoHelp"), onSelect: () => { dismiss(); pickFile(); } },
    { id: "gif", icon: Clapperboard, title: t("useGif"), help: t("useGifHelp"), onSelect: () => { setError(""); setDone(""); setOpen("gif"); } },
    {
      id: "discord", icon: Link2, title: t("useDiscord"), disabled: !account,
      help: account ? t("useDiscordHelp", { username: account.username }) : discord && !discord.enabled ? t("discordUnavailable") : t("discordDisconnected"),
      onSelect: () => void change(async () => { await api.updateDiscord({ useAvatar: true }); return api.me(); }, t("savedDiscord")),
    },
    { id: "remove", icon: Trash2, title: t("removePhoto"), help: t("removePhotoHelp"), disabled: !source, onSelect: () => { setError(""); setDone(""); setOpen("remove"); } },
  ];

  function keys(event: KeyboardEvent) {
    const items = Array.from(menu.current!.querySelectorAll<HTMLElement>("[role='menuitem']"));
    const index = items.indexOf(document.activeElement as HTMLElement);
    const go = (next: number) => { event.preventDefault(); items[(next + items.length) % items.length]?.focus(); };
    if (event.key === "ArrowDown") go(index + 1);
    else if (event.key === "ArrowUp") go(index < 0 ? -1 : index - 1);
    else if (event.key === "Home") go(0);
    else if (event.key === "End") go(-1);
    else if (event.key === "Tab") setOpen(null);
    // Only the menu closes, not the settings around it.
    else if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); dismiss(); }
  }

  return <div ref={root} className={`field ${styles.avatarField}`} role="group" aria-labelledby="avatar-label">
    <span className="field-label" id="avatar-label">{t("avatar")}</span>
    <div className={styles.row}>
      <Avatar name={user.name} src={user.avatar} still={user.avatarStill} size="lg" className={styles.thumbnail} />
      <div className={styles.picker}>
        <button ref={trigger} type="button" className={styles.trigger} aria-haspopup="menu" aria-expanded={opened} aria-describedby="avatar-note" aria-disabled={busy || undefined}
          aria-label={t("changeAvatar", { state })} onClick={() => { if (!busy) setOpen(opened ? null : "menu"); }}
          onKeyDown={event => { if (event.key === "ArrowDown" && !opened && !busy) { event.preventDefault(); setOpen("menu"); } }}>
          <span>{busy ? tc("saving") : state}</span><ChevronDown size={18} aria-hidden={true} />
        </button>
        {opened && <div ref={menu} className={styles.menu} role="menu" aria-label={t("avatar")} onKeyDown={keys}>
          {options.map(option => <div key={option.id} role="none">
            {option.id === "remove" && <div role="separator" className={styles.separator} />}
            {/* Options that are off keep the focus, so the reason can be read. */}
            <button type="button" role="menuitem" tabIndex={-1} className={`${styles.option} ${option.id === "remove" ? styles.danger : ""}`}
              aria-disabled={option.disabled || undefined} onClick={() => { if (!option.disabled) option.onSelect(); }}>
              <option.icon size={18} aria-hidden={true} />
              <span><strong>{option.title}</strong><small>{option.help}</small></span>
            </button>
          </div>)}
        </div>}
      </div>
    </div>
    <small id="avatar-note">{note}</small>
    {open === "gif" && <GifPicker label={t("chooseGif")} confirmLabel={t("useAsAvatar")} onClose={closePicker} onPick={pickGif} />}
    {open === "remove" && <div className={styles.confirm} role="alertdialog" aria-labelledby="avatar-remove"
      onKeyDown={event => { if (event.key === "Escape") { event.preventDefault(); event.stopPropagation(); dismiss(); } }}>
      <p id="avatar-remove">{t("removeConfirm")}</p>
      <div className="button-row">
        <button type="button" className="button danger small" onClick={() => void change(api.removeAvatar, t("removed"))}>{t("remove")}</button>
        <button ref={keep} type="button" className="button secondary small" onClick={dismiss}>{tc("cancel")}</button>
      </div>
    </div>}
    <input ref={input} type="file" className="sr-only" tabIndex={-1} aria-label={t("uploadPhoto")} accept={PHOTO_TYPES.join(",")}
      onChange={event => { picked(event.target.files?.[0]); event.target.value = ""; }} />
    {error && <p className="inline-error" role="alert">{error}</p>}
    {done && <p className="field-success" role="status">{done}</p>}
    {file && <AvatarCrop file={file} onSave={savePhoto} onOther={pickFile} onClose={() => { setFile(null); trigger.current?.focus(); }} />}
  </div>;
}
