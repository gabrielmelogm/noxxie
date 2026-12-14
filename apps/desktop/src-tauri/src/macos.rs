//! macOS helpers shared by the app's modules: AppKit calls that must run on
//! the main thread, the `NSWindow` behind a Tauri window, and the app's setup
//! steps that only exist on macOS (menu, Dock reopen...).
//!
//! The app's own AppKit code goes through `objc2`, `objc2-foundation` and
//! `objc2-app-kit`, in the same versions wry uses.

/// macOS-only steps of the app's setup, run after the managed state exists
/// (app.rs). Nothing yet: the module agents fill it in.
pub fn setup(app: &tauri::App) -> tauri::Result<()> {
    let _ = app;
    Ok(())
}
