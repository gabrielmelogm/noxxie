fn main() {
    // `desktop_app`: the platforms the native app ships for (Windows, Linux and
    // macOS). Other targets only compile a stub `main` (main.rs).
    println!("cargo:rustc-check-cfg=cfg(desktop_app)");
    if matches!(
        std::env::var("CARGO_CFG_TARGET_OS").as_deref(),
        Ok("windows" | "linux" | "macos")
    ) {
        println!("cargo:rustc-cfg=desktop_app");
        tauri_build::build();
    }
}
