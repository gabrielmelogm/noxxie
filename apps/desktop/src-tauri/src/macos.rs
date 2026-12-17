//! macOS helpers shared by the app's modules: AppKit calls that must run on
//! the main thread, the `NSWindow` behind a Tauri window, and the app's setup
//! steps that only exist on macOS (menu, Dock reopen...).
//!
//! The app's own AppKit code goes through `objc2`, `objc2-foundation` and
//! `objc2-app-kit`, in the same versions wry uses.

/// macOS-only steps of the app's setup, run after the managed state exists
/// (app.rs).
///
/// What the app needs from macOS is mostly set elsewhere:
/// - the app menu is Tauri's default one (`enable_macos_default_menu`), whose Edit
///   menu makes ⌘C/⌘V/⌘Z work in the webview and whose Quit (⌘Q) exits for real;
/// - the main window keeps the native frame with the traffic lights over the page
///   (`titleBarStyle: "Overlay"` and `hiddenTitle` in `tauri.macos.conf.json`, merged by
///   Tauri over `tauri.conf.json`); the page leaves room for them (`platform-mac`);
/// - closing the window hides it and the Dock icon brings it back (tray.rs, app.rs).
pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let _ = app;
    Ok(())
}
