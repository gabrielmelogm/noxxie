import { useEffect, useState } from "react";
import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { useT } from "@/i18n";
import { common } from "@/locales/common";
import { ui } from "@/locales/ui";
import { isMac } from "@/lib/shortcuts";
import { NoxxieMark, Wordmark } from "@/shared/ui/ui";
import "./TitleBar.css";

/**
 * Window title bar drawn by the app where the native one is turned off
 * (Windows), so the frame follows the app theme instead of the system's.
 *
 * On macOS the main window keeps its native frame, but the traffic lights sit over
 * the page (`titleBarStyle: "Overlay"`, tauri.macos.conf.json): there this is only an
 * empty strip that leaves room for them and moves the window, hidden in full screen,
 * where macOS hides the buttons. The `platform-mac` class on `<html>` lets other
 * styles follow the Mac.
 */
export function TitleBar() {
  const t = useT(ui);
  const tc = useT(common);
  const [custom, setCustom] = useState(false);
  const [maximized, setMaximized] = useState(false);
  const [macStrip, setMacStrip] = useState(false);

  useEffect(() => {
    if (!isTauri()) return;
    const window = getCurrentWindow();
    let active = true;
    let unlisten: (() => void) | undefined;
    if (isMac()) {
      document.documentElement.classList.add("platform-mac");
      // Only the main window has the overlaid title bar; the others are plain.
      if (window.label !== "main") return () => { active = false; };
      const syncFullscreen = () => window.isFullscreen().then(value => { if (active) setMacStrip(!value); }).catch(() => {});
      void syncFullscreen();
      void window.onResized(() => void syncFullscreen()).then(stop => {
        if (active) unlisten = stop; else stop();
      });
      return () => { active = false; unlisten?.(); };
    }
    const sync = () => window.isMaximized().then(value => { if (active) setMaximized(value); }).catch(() => {});
    void window.isDecorated().then(decorated => {
      if (!active || decorated) return;
      setCustom(true);
      void sync();
      void window.onResized(() => void sync()).then(stop => {
        if (active) unlisten = stop; else stop();
      });
    }).catch(() => {});
    return () => { active = false; unlisten?.(); };
  }, []);

  if (macStrip) return <header className="window-titlebar mac" data-tauri-drag-region />;
  if (!custom) return null;
  const window = getCurrentWindow();
  return <header className="window-titlebar" data-tauri-drag-region>
    <span className="window-title" data-tauri-drag-region>
      <NoxxieMark size={14} />
      <Wordmark />
    </span>
    <div className="window-controls">
      <button className="window-control" aria-label={t("minimize")} title={t("minimize")} onClick={() => void window.minimize()}><Minus size={16} /></button>
      <button className="window-control" aria-label={maximized ? t("restore") : t("maximize")} title={maximized ? t("restore") : t("maximize")}
        onClick={() => void window.toggleMaximize()}>{maximized ? <Copy size={13} /> : <Square size={13} />}</button>
      <button className="window-control close" aria-label={tc("close")} title={tc("close")} onClick={() => void window.close()}><X size={17} /></button>
    </div>
  </header>;
}
