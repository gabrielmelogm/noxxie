//! The pointers and drawings of a call, over the monitor the user shares
//! (issue #36): a transparent window that lets clicks through, on top of
//! everything, drawn by the same app page (`index.html#overlay`) from what
//! the main window sends it (`overlay-state`).
//!
//! On Wayland a normal window can't stay on top, so the window becomes a
//! layer-shell surface in the overlay layer of that monitor (layer_shell.rs).
//! Without it, the window is only kept above others where the desktop allows
//! it (X11).
//!
//! There the overlay is part of the shared picture, so who watches sees it
//! too. On Windows it is kept out of every capture (`WDA_EXCLUDEFROMCAPTURE`),
//! and on macOS too (`NSWindowSharingNone`): who watches draws the same things
//! over the video in the app.

use serde::Deserialize;

pub const LABEL: &str = "overlay";

/// The shared source: where it sits on the desktop, when the system says
/// (the ScreenCast portal on Linux, in logical pixels), and its size (on
/// Windows, in physical pixels: the picker says nothing else).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
pub struct Target {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
}

/// Index of the monitor whose geometry (`x`, `y`, `width`, `height`) is the
/// target's: the same position, else the same size.
pub fn pick_monitor(monitors: &[(i32, i32, i32, i32)], target: Target) -> Option<usize> {
    let at = match (target.x, target.y) {
        (Some(tx), Some(ty)) => monitors.iter().position(|&(x, y, _, _)| x == tx && y == ty),
        _ => None,
    };
    at.or_else(|| {
        monitors.iter().position(|&(_, _, width, height)| {
            width == target.width as i32 && height == target.height as i32
        })
    })
}

/// macOS: the system may describe a display in points (ScreenCaptureKit) or
/// in pixels, and Tauri's monitors are in pixels: a match by position in
/// either, then by size in either. `logical` and `physical` list the same
/// monitors in that order.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn pick_monitor_scaled(
    logical: &[(i32, i32, i32, i32)],
    physical: &[(i32, i32, i32, i32)],
    target: Target,
) -> Option<usize> {
    // A zero size matches no monitor: only the position counts.
    let at = Target {
        width: 0,
        height: 0,
        ..target
    };
    let sized = Target {
        x: None,
        y: None,
        ..target
    };
    // ScreenCaptureKit reports sizes in pixels, so they come first: a scaled
    // display (a 4K one "looking like" 1080p) must not take a 1080p one's match.
    pick_monitor(logical, at)
        .or_else(|| pick_monitor(physical, at))
        .or_else(|| pick_monitor(physical, sized))
        .or_else(|| pick_monitor(logical, sized))
}

#[cfg(target_os = "linux")]
pub mod native {
    use super::{pick_monitor, Target, LABEL};
    use crate::layer_shell::{self, is_wayland, LayerShell};
    use gtk::prelude::*;
    use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

    /// The desktop's monitor showing `target`, if any matches.
    fn gdk_monitor(target: Option<Target>) -> Option<gtk::gdk::Monitor> {
        let monitors = layer_shell::monitors();
        let geometry: Vec<_> = monitors.iter().map(|(_, geometry)| *geometry).collect();
        // Without a target the desktop picks the monitor (the focused one).
        let index = pick_monitor(&geometry, target?)?;
        monitors.into_iter().nth(index).map(|(monitor, _)| monitor)
    }

    /// Covers the monitor with a window kept above the others, where the
    /// desktop lets it (X11, or Wayland without layer-shell).
    fn cover<R: Runtime>(
        window: &WebviewWindow<R>,
        monitor: Option<&gtk::gdk::Monitor>,
    ) -> tauri::Result<()> {
        if let Some(monitor) = monitor {
            let area = monitor.geometry();
            window.set_position(tauri::LogicalPosition::new(area.x(), area.y()))?;
            window.set_size(tauri::LogicalSize::new(area.width(), area.height()))?;
        }
        window.set_always_on_top(true)
    }

    /// Shows the overlay over the shared monitor (`target`); returns whether
    /// it stays on top of other windows there.
    #[tauri::command]
    pub fn overlay_show<R: Runtime>(
        app: AppHandle<R>,
        target: Option<Target>,
    ) -> Result<bool, String> {
        if app.get_webview_window(LABEL).is_some() {
            return Ok(true);
        }
        let window =
            WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html#overlay".into()))
                .title("noxxie")
                .transparent(true)
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .skip_taskbar(true)
                .always_on_top(true)
                .focused(false)
                .focusable(false)
                .visible(false)
                .build()
                .map_err(|error| error.to_string())?;
        let monitor = gdk_monitor(target);
        let gtk_window = window.gtk_window().map_err(|error| error.to_string())?;
        let display = gtk_window.display();
        let layered = is_wayland(&display)
            && LayerShell::get()
                .is_some_and(|shell| shell.attach(gtk_window.upcast_ref(), monitor.as_ref()));
        // Clicks go to whatever is under the drawings. On the widget, not
        // only its GdkWindow (what `set_ignore_cursor_events` does): GTK
        // restores the window's input region from the widget's on every
        // resize, like the one the layer surface gets to cover the monitor.
        gtk_window.input_shape_combine_region(Some(&gtk::cairo::Region::create()));
        let shown = (|| -> tauri::Result<()> {
            if !layered {
                cover(&window, monitor.as_ref())?;
            }
            window.show()?;
            window.set_ignore_cursor_events(true)
        })();
        if let Err(error) = shown {
            let _ = window.destroy();
            return Err(error.to_string());
        }
        Ok(layered || !is_wayland(&display))
    }

    /// Closes the overlay, if open.
    #[tauri::command]
    pub fn overlay_hide<R: Runtime>(app: AppHandle<R>) {
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.destroy();
        }
    }

    /// While the sharer draws on their own screen the overlay takes the
    /// mouse; otherwise clicks go through it.
    #[tauri::command]
    pub fn overlay_interactive<R: Runtime>(
        app: AppHandle<R>,
        interactive: bool,
    ) -> Result<(), String> {
        let Some(window) = app.get_webview_window(LABEL) else {
            return Ok(());
        };
        let gtk_window = window.gtk_window().map_err(|error| error.to_string())?;
        // The widget's input region, which GTK keeps across resizes (see overlay_show).
        if interactive {
            gtk_window.input_shape_combine_region(None);
        } else {
            gtk_window.input_shape_combine_region(Some(&gtk::cairo::Region::create()));
        }
        window
            .set_ignore_cursor_events(!interactive)
            .map_err(|error| error.to_string())
    }
}

/// On Windows the window is simply kept above the others, over the monitor,
/// and out of the capture. The commands are async: building a window in a
/// synchronous command deadlocks there.
#[cfg(windows)]
pub mod native {
    use super::{pick_monitor, Target, LABEL};
    use std::ffi::c_void;
    use tauri::{AppHandle, Manager, Runtime, WebviewUrl, WebviewWindowBuilder};

    /// Leaves a window out of screen captures (Windows 10 2004 and later;
    /// older versions show it black in the capture).
    const WDA_EXCLUDEFROMCAPTURE: u32 = 0x11;

    #[link(name = "user32")]
    extern "system" {
        fn SetWindowDisplayAffinity(hwnd: *mut c_void, affinity: u32) -> i32;
    }

    /// Shows the overlay over the shared monitor; returns false, without
    /// opening it, when the capture isn't a whole monitor. The system picker
    /// doesn't say what was picked: a capture exactly as large as a monitor
    /// is taken as that monitor (the first of that size), anything else as a
    /// window, which moves.
    #[tauri::command]
    pub async fn overlay_show<R: Runtime>(
        app: AppHandle<R>,
        target: Option<Target>,
    ) -> Result<bool, String> {
        if app.get_webview_window(LABEL).is_some() {
            return Ok(true);
        }
        let Some(target) = target else {
            return Ok(false);
        };
        let monitors = app
            .available_monitors()
            .map_err(|error| error.to_string())?;
        let geometry: Vec<_> = monitors
            .iter()
            .map(|monitor| {
                let (position, size) = (monitor.position(), monitor.size());
                (
                    position.x,
                    position.y,
                    size.width as i32,
                    size.height as i32,
                )
            })
            .collect();
        let Some(monitor) = pick_monitor(&geometry, target).and_then(|index| monitors.get(index))
        else {
            return Ok(false);
        };
        let window =
            WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html#overlay".into()))
                .title("noxxie")
                .transparent(true)
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .skip_taskbar(true)
                .always_on_top(true)
                .focused(false)
                .focusable(false)
                .visible(false)
                .build()
                .map_err(|error| error.to_string())?;
        let shown = (|| -> tauri::Result<()> {
            window.set_position(*monitor.position())?;
            window.set_size(*monitor.size())?;
            let hwnd = window.hwnd()?;
            // SAFETY: `hwnd` is a live window of this process. A failure only
            // leaves the drawings in the capture, as on Linux.
            unsafe { SetWindowDisplayAffinity(hwnd.0, WDA_EXCLUDEFROMCAPTURE) };
            window.show()?;
            // Clicks go to whatever is under the drawings.
            window.set_ignore_cursor_events(true)
        })();
        if let Err(error) = shown {
            let _ = window.destroy();
            return Err(error.to_string());
        }
        Ok(true)
    }

    /// Closes the overlay, if open.
    #[tauri::command]
    pub async fn overlay_hide<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
        if let Some(window) = app.get_webview_window(LABEL) {
            window.destroy().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// While the sharer draws on their own screen the overlay takes the
    /// mouse; otherwise clicks go through it.
    #[tauri::command]
    pub async fn overlay_interactive<R: Runtime>(
        app: AppHandle<R>,
        interactive: bool,
    ) -> Result<(), String> {
        let Some(window) = app.get_webview_window(LABEL) else {
            return Ok(());
        };
        window
            .set_ignore_cursor_events(!interactive)
            .map_err(|error| error.to_string())
    }
}

/// The AppKit side of the windows that float over everything on macOS: the
/// overlays (this file and game_overlay.rs) and picture-in-picture (pip.rs).
#[cfg(target_os = "macos")]
pub(crate) mod mac {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{
        NSColor, NSScreenSaverWindowLevel, NSWindow, NSWindowCollectionBehavior,
        NSWindowSharingType,
    };
    use tauri::{Runtime, WebviewWindow};

    /// Runs `f` with the window's `NSWindow` on the main thread, as AppKit
    /// requires, and waits for it (right away when already there).
    pub(crate) fn with_ns_window<R, T, F>(window: &WebviewWindow<R>, f: F) -> Result<T, String>
    where
        R: Runtime,
        T: Send + 'static,
        F: FnOnce(&NSWindow) -> T + Send + 'static,
    {
        let run = {
            let window = window.clone();
            move || -> Result<T, String> {
                let pointer = window.ns_window().map_err(|error| error.to_string())?;
                if pointer.is_null() {
                    return Err("window_unavailable".into());
                }
                // SAFETY: on the main thread (checked by the caller below),
                // the NSWindow Tauri keeps alive while `window` exists.
                let ns_window = unsafe { &*pointer.cast::<NSWindow>() };
                Ok(f(ns_window))
            }
        };
        if MainThreadMarker::new().is_some() {
            return run();
        }
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        window
            .run_on_main_thread(move || {
                let _ = sender.send(run());
            })
            .map_err(|error| error.to_string())?;
        receiver
            .recv()
            .map_err(|_| "window_unavailable".to_string())?
    }

    /// Keeps an overlay above everything, fullscreen apps in their own Space
    /// included, on every Space, out of Mission Control and the window cycle,
    /// out of screen captures (like `WDA_EXCLUDEFROMCAPTURE` on Windows), and
    /// clear, without a shadow. Called again whenever the overlay moves, as
    /// Tauri's own "always on top" would set a lower level.
    pub(crate) fn float_overlay<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), String> {
        with_ns_window(window, |ns_window| {
            // The screen saver's level: above the menu bar, the Dock and
            // fullscreen windows. With `FullScreenAuxiliary` it may share a
            // fullscreen app's Space.
            ns_window.setLevel(NSScreenSaverWindowLevel);
            ns_window.setCollectionBehavior(
                NSWindowCollectionBehavior::CanJoinAllSpaces
                    | NSWindowCollectionBehavior::FullScreenAuxiliary
                    | NSWindowCollectionBehavior::Stationary
                    | NSWindowCollectionBehavior::IgnoresCycle,
            );
            ns_window.setSharingType(NSWindowSharingType::None);
            ns_window.setOpaque(false);
            ns_window.setBackgroundColor(Some(&NSColor::clearColor()));
            ns_window.setHasShadow(false);
        })
    }

    /// Lets a window follow the user to every Space, fullscreen apps'
    /// included (picture-in-picture); returns the behavior it had, for
    /// `restore_spaces`.
    pub(crate) fn join_all_spaces<R: Runtime>(window: &WebviewWindow<R>) -> Result<usize, String> {
        with_ns_window(window, |ns_window| {
            let previous = ns_window.collectionBehavior();
            // AppKit throws on flags that exclude these: a window is either a
            // fullscreen app's primary or auxiliary, and either joins all
            // Spaces or moves to the active one.
            let behavior = (previous
                - NSWindowCollectionBehavior::FullScreenPrimary
                - NSWindowCollectionBehavior::FullScreenNone
                - NSWindowCollectionBehavior::MoveToActiveSpace)
                | NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary;
            ns_window.setCollectionBehavior(behavior);
            previous.bits()
        })
    }

    /// Gives a window back the behavior `join_all_spaces` returned.
    pub(crate) fn restore_spaces<R: Runtime>(
        window: &WebviewWindow<R>,
        previous: usize,
    ) -> Result<(), String> {
        with_ns_window(window, move |ns_window| {
            ns_window.setCollectionBehavior(NSWindowCollectionBehavior::from_bits_retain(previous));
        })
    }
}

/// macOS: as on Windows, the window is kept above the others, over the
/// monitor, and out of the capture (`mac::float_overlay`). ScreenCaptureKit
/// shares a display, so the target is always a whole monitor; a window
/// (which moves) gets no overlay, as on Windows.
#[cfg(target_os = "macos")]
pub mod native {
    use super::{mac, pick_monitor_scaled, Target, LABEL};
    use tauri::{
        AppHandle, LogicalPosition, LogicalSize, Manager, Runtime, WebviewUrl, WebviewWindowBuilder,
    };

    /// Shows the overlay over the shared monitor; returns false, without
    /// opening it, when the capture matches no monitor.
    #[tauri::command]
    pub async fn overlay_show<R: Runtime>(
        app: AppHandle<R>,
        target: Option<Target>,
    ) -> Result<bool, String> {
        if app.get_webview_window(LABEL).is_some() {
            return Ok(true);
        }
        let Some(target) = target else {
            return Ok(false);
        };
        let monitors = app
            .available_monitors()
            .map_err(|error| error.to_string())?;
        // In points, where AppKit places windows: Tauri's monitors are in
        // pixels (their position scaled by their own factor).
        let logical: Vec<_> = monitors
            .iter()
            .map(|monitor| {
                let scale = monitor.scale_factor();
                let position = monitor.position().to_logical::<f64>(scale);
                let size = monitor.size().to_logical::<f64>(scale);
                (
                    position.x.round() as i32,
                    position.y.round() as i32,
                    size.width.round() as i32,
                    size.height.round() as i32,
                )
            })
            .collect();
        let physical: Vec<_> = monitors
            .iter()
            .map(|monitor| {
                let (position, size) = (monitor.position(), monitor.size());
                (
                    position.x,
                    position.y,
                    size.width as i32,
                    size.height as i32,
                )
            })
            .collect();
        let Some(&(x, y, width, height)) =
            pick_monitor_scaled(&logical, &physical, target).and_then(|index| logical.get(index))
        else {
            return Ok(false);
        };
        let window =
            WebviewWindowBuilder::new(&app, LABEL, WebviewUrl::App("index.html#overlay".into()))
                .title("noxxie")
                .transparent(true)
                .decorations(false)
                .shadow(false)
                .resizable(false)
                .skip_taskbar(true)
                .always_on_top(true)
                .focused(false)
                .focusable(false)
                .visible(false)
                .build()
                .map_err(|error| error.to_string())?;
        let shown = (|| -> Result<(), String> {
            let fail = |error: tauri::Error| error.to_string();
            window
                .set_position(LogicalPosition::new(x, y))
                .map_err(fail)?;
            window
                .set_size(LogicalSize::new(width, height))
                .map_err(fail)?;
            mac::float_overlay(&window)?;
            window.show().map_err(fail)?;
            // Clicks go to whatever is under the drawings.
            window.set_ignore_cursor_events(true).map_err(fail)
        })();
        if let Err(error) = shown {
            let _ = window.destroy();
            return Err(error);
        }
        Ok(true)
    }

    /// Closes the overlay, if open.
    #[tauri::command]
    pub async fn overlay_hide<R: Runtime>(app: AppHandle<R>) -> Result<(), String> {
        if let Some(window) = app.get_webview_window(LABEL) {
            window.destroy().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// While the sharer draws on their own screen the overlay takes the
    /// mouse; otherwise clicks go through it.
    #[tauri::command]
    pub async fn overlay_interactive<R: Runtime>(
        app: AppHandle<R>,
        interactive: bool,
    ) -> Result<(), String> {
        let Some(window) = app.get_webview_window(LABEL) else {
            return Ok(());
        };
        window
            .set_ignore_cursor_events(!interactive)
            .map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONITORS: [(i32, i32, i32, i32); 2] = [(0, 0, 2560, 1440), (2560, 0, 1920, 1080)];

    #[test]
    fn picks_the_monitor_at_the_shared_position() {
        let target = Target {
            x: Some(2560),
            y: Some(0),
            width: 1920,
            height: 1080,
        };
        assert_eq!(pick_monitor(&MONITORS, target), Some(1));
    }

    #[test]
    fn falls_back_to_the_size_and_then_to_nothing() {
        let by_size = Target {
            x: Some(99),
            y: Some(99),
            width: 2560,
            height: 1440,
        };
        assert_eq!(pick_monitor(&MONITORS, by_size), Some(0));
        // Windows: no position, only the size of what was picked.
        let windows = Target {
            x: None,
            y: None,
            width: 1920,
            height: 1080,
        };
        assert_eq!(pick_monitor(&MONITORS, windows), Some(1));
        // A window: as large as no monitor.
        let window = Target {
            x: None,
            y: None,
            width: 800,
            height: 600,
        };
        assert_eq!(pick_monitor(&MONITORS, window), None);
    }

    #[test]
    fn matches_a_display_in_points_or_in_pixels() {
        // A Retina built-in display (2x) and an external one at its right.
        let logical = [(0, 0, 1512, 982), (1512, 0, 1920, 1080)];
        let physical = [(0, 0, 3024, 1964), (1512, 0, 1920, 1080)];
        let points = Target {
            x: Some(0),
            y: Some(0),
            width: 1512,
            height: 982,
        };
        assert_eq!(pick_monitor_scaled(&logical, &physical, points), Some(0));
        let pixels = Target {
            x: None,
            y: None,
            width: 3024,
            height: 1964,
        };
        assert_eq!(pick_monitor_scaled(&logical, &physical, pixels), Some(0));
        // The position wins over a size another display shares.
        let external = Target {
            x: Some(1512),
            y: Some(0),
            width: 1512,
            height: 982,
        };
        assert_eq!(pick_monitor_scaled(&logical, &physical, external), Some(1));
        let window = Target {
            x: None,
            y: None,
            width: 800,
            height: 600,
        };
        assert_eq!(pick_monitor_scaled(&logical, &physical, window), None);
    }

    #[test]
    fn pixel_sizes_win_over_a_scaled_display() {
        // A 4K display "looking like" 1080p, and a 1080p one at 1x.
        let logical = [(0, 0, 1920, 1080), (1920, 0, 1920, 1080)];
        let physical = [(0, 0, 3840, 2160), (1920, 0, 1920, 1080)];
        let shared = Target {
            x: None,
            y: None,
            width: 1920,
            height: 1080,
        };
        assert_eq!(pick_monitor_scaled(&logical, &physical, shared), Some(1));
    }
}
