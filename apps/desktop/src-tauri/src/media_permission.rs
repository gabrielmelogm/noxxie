//! The system's permission for the microphone and the camera. On macOS the
//! WKWebView's getUserMedia only works once the app holds the TCC permission,
//! so the page asks for it here first (AVCaptureDevice) and, when it was
//! denied, shows the way to System Settings. Windows and Linux ask nothing
//! here: the webview or the native engines handle it.
//!
//! Errors reach the page as the stable codes of `src/lib/nativeError.ts`.

/// The longest `kind` accepted ("microphone").
const MAX_KIND: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Microphone,
    Camera,
    /// Only for `open_privacy_settings`: Screen & System Audio Recording.
    Screen,
}

fn parse(kind: &str, screen: bool) -> Result<Kind, String> {
    if kind.len() > MAX_KIND {
        return Err("media_kind_invalid".into());
    }
    match kind {
        "microphone" => Ok(Kind::Microphone),
        "camera" => Ok(Kind::Camera),
        "screen" if screen => Ok(Kind::Screen),
        _ => Err("media_kind_invalid".into()),
    }
}

/// Whether the app may use the microphone or the camera (`kind`), asking the
/// user when they never answered: `"granted"`, `"denied"` (the user refused;
/// only System Settings changes it) or `"restricted"` (a device policy).
#[tauri::command]
pub async fn media_permission(kind: String) -> Result<String, String> {
    let kind = parse(&kind, false)?;
    #[cfg(target_os = "macos")]
    {
        // The answer can take as long as the user leaves the dialog open: off the IPC thread.
        let status = tauri::async_runtime::spawn_blocking(move || macos::request(kind))
            .await
            .map_err(|error| {
                eprintln!("Não foi possível pedir a permissão de mídia: {error}");
                "media_permission_failed".to_string()
            })?;
        Ok(status.into())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = kind;
        Ok("granted".into())
    }
}

/// Opens the system's privacy page for `kind` (microphone, camera or screen).
#[tauri::command]
pub async fn open_privacy_settings(kind: String) -> Result<(), String> {
    let kind = parse(&kind, true)?;
    #[cfg(target_os = "macos")]
    {
        let url = macos::settings_url(kind);
        let status = tauri::async_runtime::spawn_blocking(move || {
            std::process::Command::new("/usr/bin/open")
                .arg(url)
                .status()
        })
        .await
        .map_err(|error| error.to_string())
        .and_then(|status| status.map_err(|error| error.to_string()));
        match status {
            Ok(status) if status.success() => Ok(()),
            Ok(status) => {
                eprintln!("Não foi possível abrir os Ajustes do Sistema: {status}");
                Err("privacy_settings_failed".into())
            }
            Err(error) => {
                eprintln!("Não foi possível abrir os Ajustes do Sistema: {error}");
                Err("privacy_settings_failed".into())
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = kind;
        Err("privacy_settings_unsupported".into())
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::Kind;
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_av_foundation::{
        AVAuthorizationStatus, AVCaptureDevice, AVMediaType, AVMediaTypeAudio, AVMediaTypeVideo,
    };
    use std::{sync::mpsc, time::Duration};

    /// How long the dialog may stay open before the page stops waiting.
    const ANSWER_WAIT: Duration = Duration::from_secs(120);

    /// Fixed pages of System Settings › Privacy & Security.
    pub fn settings_url(kind: Kind) -> &'static str {
        match kind {
            Kind::Microphone => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone"
            }
            Kind::Camera => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_Camera"
            }
            Kind::Screen => {
                "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"
            }
        }
    }

    fn media_type(kind: Kind) -> Option<&'static AVMediaType> {
        // SAFETY: AVFoundation's constant strings, set once the framework loads.
        unsafe {
            match kind {
                Kind::Microphone => AVMediaTypeAudio,
                Kind::Camera => AVMediaTypeVideo,
                Kind::Screen => None,
            }
        }
    }

    fn status(media: &AVMediaType) -> AVAuthorizationStatus {
        // SAFETY: `media` is AVMediaTypeAudio or AVMediaTypeVideo, the only types it accepts.
        unsafe { AVCaptureDevice::authorizationStatusForMediaType(media) }
    }

    fn answer(status: AVAuthorizationStatus) -> Option<&'static str> {
        match status {
            AVAuthorizationStatus::Authorized => Some("granted"),
            AVAuthorizationStatus::Denied => Some("denied"),
            AVAuthorizationStatus::Restricted => Some("restricted"),
            _ => None,
        }
    }

    /// Blocks until the user answers the system dialog (only shown when they
    /// never answered before).
    pub fn request(kind: Kind) -> &'static str {
        let Some(media) = media_type(kind) else {
            return "denied";
        };
        if let Some(known) = answer(status(media)) {
            return known;
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        // Called once, on an arbitrary queue.
        let done = RcBlock::new(move |granted: Bool| {
            let _ = sender.try_send(granted.as_bool());
        });
        // SAFETY: a valid media type and a block that outlives the call (AVFoundation copies it).
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(media, &done) };
        match receiver.recv_timeout(ANSWER_WAIT) {
            Ok(true) => "granted",
            Ok(false) => "denied",
            // No answer yet: whatever the system says now, still undecided counts as no.
            Err(_) => answer(status(media)).unwrap_or("denied"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_known_kinds() {
        assert_eq!(parse("microphone", false), Ok(Kind::Microphone));
        assert_eq!(parse("camera", false), Ok(Kind::Camera));
        assert!(parse("screen", false).is_err());
        assert_eq!(parse("screen", true), Ok(Kind::Screen));
        assert!(parse("Microphone", true).is_err());
        assert!(parse("", true).is_err());
        assert!(parse(&"microphone".repeat(100), true).is_err());
    }
}
