import { useRef, useState, type ChangeEvent } from "react";
import { Check, Lock, Plus } from "lucide-react";
import { Switch } from "@/shared/ui";
import { useT, type MessageKey } from "@/i18n";
import { devices as messages } from "@/locales/devices";
import type pt from "@/locales/pt-BR/devices";
import { presetThumbnail } from "@/lib/cameraEffect/backgrounds";
import {
  cameraBackground, MAX_UPLOAD_BYTES, PRESET_IMAGES, UPLOAD_TYPES, useCameraBackground,
  type BackgroundImage, type BackgroundMode, type BlurStrength, type CameraBackground,
} from "@/lib/cameraEffect/settings";
import styles from "./DeviceSettings.module.css";

type Key = MessageKey<typeof pt>;

const MODES: [BackgroundMode, Key][] = [["none", "backgroundNone"], ["blur", "backgroundBlur"], ["image", "backgroundImage"]];
const BLURS: [BlurStrength, Key][] = [["light", "blurLight"], ["strong", "blurStrong"]];
const IMAGE_NAMES: Record<BackgroundImage, Key> = {
  office: "imageOffice", beach: "imageBeach", mountains: "imageMountains", noxxie: "imageNoxxie", space: "imageSpace", custom: "customImage",
};

/** Largest size kept of an uploaded picture: calls send at most 720p. */
const UPLOAD_MAX = { width: 1280, height: 720 };

class UploadError extends Error {
  constructor(readonly key: Key) { super(key); }
}

/** Checks and shrinks an uploaded picture to a JPEG data URL. */
async function shrinkUpload(file: File): Promise<string> {
  if (!UPLOAD_TYPES.includes(file.type)) throw new UploadError("uploadWrongType");
  if (file.size > MAX_UPLOAD_BYTES) throw new UploadError("uploadTooLarge");
  let image: ImageBitmap;
  try { image = await createImageBitmap(file); }
  catch { throw new UploadError("uploadFailed"); }
  try {
    const scale = Math.min(1, UPLOAD_MAX.width / image.width, UPLOAD_MAX.height / image.height);
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(image.width * scale));
    canvas.height = Math.max(1, Math.round(image.height * scale));
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new UploadError("uploadFailed");
    ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
    // Re-encoding keeps only the pixels: no metadata of the original file is stored.
    return canvas.toDataURL("image/jpeg", 0.85);
  } finally {
    image.close();
  }
}

/** Name shown over the preview for the current effect. */
export function useEffectName(settings: CameraBackground): string {
  const t = useT(messages);
  if (settings.mode === "blur") return t(settings.blur === "light" ? "effectBlurLight" : "effectBlurStrong");
  if (settings.mode === "image") return t("effectImage", { name: t(IMAGE_NAMES[settings.image]) });
  return "";
}

function Checkmark() {
  return <span className={styles.bgCheck} aria-hidden="true"><Check size={12} strokeWidth={3} /></span>;
}

/** Settings → Voice and video → Background: what replaces the space behind you on camera. */
export function CameraBackgroundSettings({ status }: { status?: "loading" | "ready" | "failed" }) {
  const t = useT(messages);
  const settings = useCameraBackground();
  const [uploadError, setUploadError] = useState("");
  const input = useRef<HTMLInputElement>(null);
  const custom = cameraBackground.customImage();

  const upload = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    setUploadError("");
    try {
      const dataUrl = await shrinkUpload(file);
      try { cameraBackground.setCustomImage(dataUrl); }
      catch { throw new UploadError("uploadNoSpace"); }
    } catch (error) {
      setUploadError(t(error instanceof UploadError ? error.key : "uploadFailed"));
    }
  };

  const images: { id: BackgroundImage; thumb: string }[] = [
    ...(custom ? [{ id: "custom" as const, thumb: custom }] : []),
    ...PRESET_IMAGES.map(id => ({ id, thumb: presetThumbnail(id) })),
  ];

  return (
    <section aria-labelledby="camera-background-title" className={styles.background}>
      <h3 id="camera-background-title" className={styles.backgroundTitle}>{t("background")}</h3>
      <div role="radiogroup" aria-label={t("backgroundType")} className={styles.segmented}>
        {MODES.map(([mode, key]) => (
          <button key={mode} type="button" role="radio" aria-checked={settings.mode === mode} onClick={() => cameraBackground.set({ mode })}>{t(key)}</button>
        ))}
      </div>

      {settings.mode === "blur" && <div className={styles.backgroundGroup}>
        <span className={styles.groupLabel}>{t("blurIntensity")}</span>
        <div role="radiogroup" aria-label={t("blurIntensityLabel")} className={styles.blurGrid}>
          {BLURS.map(([blur, key]) => {
            const on = settings.blur === blur;
            return (
              <button key={blur} type="button" role="radio" aria-checked={on} className={styles.bgOption} onClick={() => cameraBackground.set({ blur })}>
                <span aria-hidden="true" className={`${styles.blurThumb} ${blur === "light" ? styles.blurLight : styles.blurStrong}`} />
                <span className={styles.bgName}>{t(key)}</span>
                {on && <Checkmark />}
              </button>
            );
          })}
        </div>
        <p className="field-help">{t("blurHint")}</p>
        <div className="switch-list">
          <Switch id="camera-background-lite" label={t("blurLite")} description={t("blurLiteHint")} checked={settings.lite} onChange={lite => cameraBackground.set({ lite })} />
        </div>
      </div>}

      {settings.mode === "image" && <div className={styles.backgroundGroup}>
        <span className={styles.groupLabel}>{t("chooseImage")}</span>
        <div className={styles.imageGrid}>
          <button type="button" className={`${styles.bgOption} ${styles.bgUpload}`} onClick={() => input.current?.click()}>
            <Plus size={18} />{t("uploadImage")}
          </button>
          <input ref={input} type="file" accept={UPLOAD_TYPES.join(",")} hidden aria-label={t("uploadImage")} onChange={event => void upload(event)} />
          <div role="radiogroup" aria-label={t("backgroundImageLabel")} className={styles.imageOptions}>
            {images.map(({ id, thumb }) => {
              const on = settings.image === id;
              return (
                <button key={id} type="button" role="radio" aria-checked={on} aria-label={t(IMAGE_NAMES[id])} className={styles.bgOption} onClick={() => cameraBackground.set({ image: id })}>
                  {thumb && <img src={thumb} alt="" className={styles.bgThumb} draggable={false} />}
                  <span className={styles.bgName}>{t(IMAGE_NAMES[id])}</span>
                  {on && <Checkmark />}
                </button>
              );
            })}
          </div>
        </div>
        {uploadError && <p className="inline-error" role="alert">{uploadError}</p>}
        <p className="field-help">{t("uploadHint")}</p>
      </div>}

      {settings.mode === "none" && <p className={styles.noBackground}>{t("noBackgroundHint")}</p>}

      {settings.mode !== "none" && status === "loading" && <p className="field-help" role="status">{t("effectLoading")}</p>}
      {settings.mode !== "none" && status === "failed" && <p className="inline-error" role="alert">{t("effectFailed")}</p>}

      <div role="note" className={styles.effectNote}><Lock size={16} aria-hidden="true" /><span>{t("effectLocalNote")}</span></div>
      <div className="switch-list">
        <Switch id="camera-background-calls" label={t("backgroundInCalls")} checked={settings.inCalls} onChange={inCalls => cameraBackground.set({ inCalls })} />
      </div>
    </section>
  );
}
