import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { createPortal } from "react-dom";
import { fileSize } from "@/features/chat/MessageContent";
import { useT } from "@/i18n";
import { message } from "@/lib/api";
import { avatar } from "@/locales/avatar";
import { common } from "@/locales/common";
import { clampOffset, clampZoom, cropSquare, MAX_ZOOM, MIN_ZOOM, photoSize, renderCrop, zoomOffset, type Size } from "./crop";
import styles from "./AvatarField.module.css";

/** Space around the circle on the stage. */
const INSET = 30;
const STAGE = 360;
const MOVE_STEP = 10;
const ZOOM_STEP = 0.1;

/** Positions a photo behind a circle and hands over the square to save. */
export function AvatarCrop({ file, onSave, onOther, onClose }: {
  file: File;
  /** Sends the cropped photo; the dialog shows the reason when it rejects. */
  onSave: (photo: Blob) => Promise<void>;
  /** Picks another file. */
  onOther: () => void;
  onClose: () => void;
}) {
  const t = useT(avatar);
  const tc = useT(common);
  const ref = useRef<HTMLDialogElement>(null);
  const image = useRef<HTMLImageElement>(null);
  const drag = useRef<{ id: number; x: number; y: number } | null>(null);
  const [url, setUrl] = useState<string>();
  const [photo, setPhoto] = useState<Size | null>(null);
  const [{ zoom, offset }, setView] = useState({ zoom: MIN_ZOOM, offset: { x: 0, y: 0 } });
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  // Small windows get a smaller stage.
  const [stage] = useState(() => Math.max(220, Math.min(STAGE, window.innerWidth - 80)));
  const circle = stage - INSET * 2;

  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  useEffect(() => {
    const next = URL.createObjectURL(file);
    setUrl(next);
    setPhoto(null);
    setView({ zoom: MIN_ZOOM, offset: { x: 0, y: 0 } });
    setError("");
    return () => URL.revokeObjectURL(next);
  }, [file]);

  const size = photo && photoSize(photo, circle, zoom);
  const move = (x: number, y: number) => {
    if (photo && !saving) setView(view => ({ ...view, offset: clampOffset({ x: view.offset.x + x, y: view.offset.y + y }, photo, circle, view.zoom) }));
  };
  const zoomTo = (next: (zoom: number) => number) => {
    if (photo && !saving) setView(view => {
      const to = clampZoom(next(view.zoom));
      return { zoom: to, offset: zoomOffset(view.offset, photo, circle, view.zoom, to) };
    });
  };

  function keys(event: KeyboardEvent) {
    const step = { ArrowLeft: [-MOVE_STEP, 0], ArrowRight: [MOVE_STEP, 0], ArrowUp: [0, -MOVE_STEP], ArrowDown: [0, MOVE_STEP] }[event.key];
    if (step) move(step[0], step[1]);
    else if (event.key === "+" || event.key === "=") zoomTo(value => value + ZOOM_STEP);
    else if (event.key === "-" || event.key === "_") zoomTo(value => value - ZOOM_STEP);
    else return;
    event.preventDefault();
  }

  function dragged(event: PointerEvent) {
    const from = drag.current;
    if (!from || from.id !== event.pointerId) return;
    move(event.clientX - from.x, event.clientY - from.y);
    drag.current = { id: from.id, x: event.clientX, y: event.clientY };
  }

  async function save() {
    if (!photo || !image.current || saving) return;
    setSaving(true);
    setError("");
    try {
      const blob = await renderCrop(image.current, cropSquare(photo, circle, zoom, offset));
      if (!blob) throw new Error(t("unreadable"));
      await onSave(blob);
    } catch (cause) {
      setError(message(cause));
      setSaving(false);
    }
  }

  // Outside the profile form and over the settings, which must not react to its keys.
  return createPortal(<dialog ref={ref} className={`action-dialog ${styles.cropDialog}`} aria-labelledby="crop-title" aria-describedby="crop-help"
    onCancel={event => { event.preventDefault(); if (!saving) onClose(); }}
    onKeyDown={event => {
      event.stopPropagation();
      if (event.key === "Escape") { event.preventDefault(); if (!saving) onClose(); }
    }}>
    <h2 id="crop-title">{t("cropTitle")}</h2>
    <p id="crop-help" className="muted">{t("cropHelp")}</p>
    <div className={styles.stage} style={{ width: stage, height: stage }} role="group" tabIndex={0} aria-label={t("cropArea")} aria-busy={!photo && !error}
      onKeyDown={keys}
      onPointerDown={event => {
        if (event.button !== 0) return;
        drag.current = { id: event.pointerId, x: event.clientX, y: event.clientY };
        event.currentTarget.setPointerCapture?.(event.pointerId);
      }}
      onPointerMove={dragged}
      onPointerUp={() => { drag.current = null; }}
      onPointerCancel={() => { drag.current = null; }}
      onWheel={event => zoomTo(value => value + (event.deltaY < 0 ? ZOOM_STEP : -ZOOM_STEP))}>
      {url && <img ref={image} src={url} alt="" draggable={false}
        style={size ? { width: size.width, height: size.height, left: (stage - size.width) / 2 + offset.x, top: (stage - size.height) / 2 + offset.y } : { visibility: "hidden" }}
        onLoad={event => {
          const { naturalWidth: width, naturalHeight: height } = event.currentTarget;
          if (width && height) setPhoto({ width, height }); else setError(t("unreadable"));
        }}
        onError={() => setError(t("unreadable"))} />}
      <span className={styles.circle} style={{ inset: INSET }} aria-hidden="true" />
    </div>
    <label className={styles.zoom}><span>{t("zoom")}</span>
      <input type="range" min={MIN_ZOOM * 100} max={MAX_ZOOM * 100} step={1} value={Math.round(zoom * 100)} disabled={!photo || saving}
        aria-valuetext={`${Math.round(zoom * 100)}%`} onChange={event => { const next = Number(event.target.value) / 100; zoomTo(() => next); }} />
    </label>
    <p className={`field-help ${styles.fileNote}`}>{t("cropNote", { file: file.name, size: fileSize(file.size) })}</p>
    {error && <p className="inline-error" role="alert">{error}</p>}
    <div className={`dialog-actions ${styles.cropActions}`}>
      <button type="button" className="link-button" disabled={saving} onClick={onOther}>{t("chooseOther")}</button>
      <button type="button" className="button secondary" disabled={saving} onClick={onClose}>{tc("cancel")}</button>
      <button type="button" className="button primary" disabled={!photo || saving} onClick={() => void save()}>{saving ? tc("saving") : t("savePhoto")}</button>
    </div>
  </dialog>, document.body);
}
