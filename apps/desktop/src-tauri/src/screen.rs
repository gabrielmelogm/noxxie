//! Screen sharing commands, backed by the native engine: the ScreenCast
//! portal plus PipeWire on Linux, Windows.Graphics.Capture on Windows and
//! ScreenCaptureKit (with the system picker) on macOS.

/// Whether native screen capture exists on this platform.
#[tauri::command]
pub fn screen_native() -> bool {
    // The module only exists in the desktop app (main.rs), on all three.
    true
}

pub mod native {
    use disc_video::{ScreenEngine, ScreenInfo, ScreenRequest};
    use std::{sync::Arc, time::Duration};
    use tauri::{
        ipc::{Channel, InvokeResponseBody, Response},
        State,
    };

    /// Long enough to avoid busy polling, short enough to notice a stop.
    const FRAME_WAIT: Duration = Duration::from_millis(250);

    async fn blocking<T: Send + 'static>(
        engine: &State<'_, ScreenEngine>,
        work: impl FnOnce(ScreenEngine) -> Result<T, String> + Send + 'static,
    ) -> Result<T, String> {
        let engine = engine.inner().clone();
        tauri::async_runtime::spawn_blocking(move || work(engine))
            .await
            .map_err(|error| error.to_string())?
    }

    /// Opens the system picker; resolves once the user chose (the capture
    /// info) or dismissed it (`null`). `screen_stop` cancels a pending call.
    #[tauri::command]
    pub async fn screen_start(
        engine: State<'_, ScreenEngine>,
        request: ScreenRequest,
    ) -> Result<Option<ScreenInfo>, String> {
        blocking(&engine, move |engine| engine.start(request)).await
    }

    #[tauri::command]
    pub async fn screen_stop(engine: State<'_, ScreenEngine>) -> Result<(), String> {
        blocking(&engine, |engine| {
            engine.stop();
            Ok(())
        })
        .await
    }

    /// The next JPEG frame as raw bytes (an `ArrayBuffer` in JavaScript),
    /// or an empty buffer when none arrived in time (screens only send
    /// frames when their content changes).
    #[tauri::command]
    pub async fn screen_frame(engine: State<'_, ScreenEngine>) -> Result<Response, String> {
        let frame = blocking(&engine, |engine| engine.next_frame(FRAME_WAIT)).await?;
        // The engine hands each frame over once: no copy of the JPEG.
        Ok(Response::new(
            frame
                .map(|frame| Arc::try_unwrap(frame).unwrap_or_else(|shared| shared.to_vec()))
                .unwrap_or_default(),
        ))
    }

    /// The computer's audio being shared with the screen (WebView2 and
    /// WKWebView calls; the Linux call engine captures its own).
    #[derive(Default)]
    pub struct ScreenAudio(pub(super) std::sync::Mutex<Option<disc_audio::SystemAudio>>);

    /// 20 ms per message: two capture chunks.
    const AUDIO_MESSAGE: usize = disc_audio::system::CHUNK_SAMPLES * 2;

    /// Starts capturing the computer's audio, leaving out this app's (so
    /// the call is never sent back). Each message on `on_audio` is 20 ms of
    /// 48 kHz stereo, interleaved little-endian `f32`.
    #[tauri::command]
    pub async fn screen_audio_start(
        audio: State<'_, ScreenAudio>,
        on_audio: Channel<InvokeResponseBody>,
    ) -> Result<(), String> {
        let mut pending: Vec<u8> = Vec::with_capacity(AUDIO_MESSAGE * 4);
        let capture = tauri::async_runtime::spawn_blocking(move || {
            disc_audio::SystemAudio::start(move |chunk| {
                pending.extend(chunk.iter().flat_map(|sample| sample.to_le_bytes()));
                if pending.len() >= AUDIO_MESSAGE * 4 {
                    let _ = on_audio.send(InvokeResponseBody::Raw(std::mem::take(&mut pending)));
                    pending.reserve(AUDIO_MESSAGE * 4);
                }
            })
        })
        .await
        .map_err(|error| error.to_string())??;
        // Replacing an older capture stops it.
        *audio.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(capture);
        Ok(())
    }

    // The capture's Drop joins its thread; a placeholder SystemAudio may have none.
    #[allow(clippy::drop_non_drop)]
    #[tauri::command]
    pub async fn screen_audio_stop(audio: State<'_, ScreenAudio>) -> Result<(), String> {
        let capture = audio.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        // Joins the capture thread off the IPC thread.
        tauri::async_runtime::spawn_blocking(move || drop(capture))
            .await
            .map_err(|error| error.to_string())
    }
}

/// Registers the native engine.
pub fn manage(app: &tauri::App) -> Result<(), String> {
    use tauri::Manager;
    // Linux: the portal's own picker; macOS: SCContentSharingPicker. Neither
    // needs a window to own it.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    app.manage(disc_video::ScreenEngine::new()?);
    #[cfg(windows)]
    {
        // The Windows picker is a dialog owned by the main window.
        let window = app
            .get_webview_window("main")
            .ok_or("A janela principal não foi encontrada.")?;
        let hwnd = window.hwnd().map_err(|error| error.to_string())?;
        app.manage(disc_video::ScreenEngine::new_for_window(hwnd.0 as isize)?);
    }
    app.manage(native::ScreenAudio::default());
    Ok(())
}

/// Ends any sharing (and closes an open picker) when the window closes.
pub fn shutdown(window: &tauri::Window) {
    use tauri::Manager;
    if let Some(engine) = window.try_state::<disc_video::ScreenEngine>() {
        engine.shutdown();
    }
    if let Some(audio) = window.try_state::<native::ScreenAudio>() {
        audio.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}
