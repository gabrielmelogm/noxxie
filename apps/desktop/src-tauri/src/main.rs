#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(desktop_app)]
mod app;
#[cfg(desktop_app)]
mod browser;
#[cfg(desktop_app)]
mod call;
#[cfg(desktop_app)]
mod camera;
#[cfg(desktop_app)]
mod discord_rpc;
#[cfg(desktop_app)]
mod game_overlay;
#[cfg(target_os = "linux")]
mod gnome_shell;
#[cfg(target_os = "linux")]
mod kwin;
#[cfg(target_os = "linux")]
mod layer_shell;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(desktop_app)]
mod media_permission;
#[cfg(desktop_app)]
mod migrate;
#[cfg(desktop_app)]
mod notify;
#[cfg(desktop_app)]
mod overlay;
#[cfg(desktop_app)]
mod pip;
#[cfg(desktop_app)]
mod ptt;
#[cfg(target_os = "linux")]
mod pushed_frames;
#[cfg(desktop_app)]
mod room_chat;
#[cfg(desktop_app)]
mod screen;
#[cfg(desktop_app)]
mod sounds;
#[cfg(desktop_app)]
mod tray;
#[cfg(windows)]
mod webview2;
#[cfg(target_os = "linux")]
mod x11_windows;
#[cfg(target_os = "linux")]
mod xwayland_overlay;

#[cfg(desktop_app)]
fn main() {
    #[cfg(target_os = "linux")]
    linux::use_bundled_fonts();
    // The overlay over games in GNOME through XWayland: a helper of the app (xwayland_overlay.rs).
    #[cfg(target_os = "linux")]
    if std::env::args().any(|arg| arg == xwayland_overlay::ARG) {
        xwayland_overlay::run_helper();
        return;
    }
    migrate::legacy_data();
    app::run();
}

#[cfg(not(desktop_app))]
fn main() {
    eprintln!("noxxie está disponível somente para Windows, Linux e macOS.");
    std::process::exit(1);
}
