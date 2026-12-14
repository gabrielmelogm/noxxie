//! macOS placeholder screen backend until the ScreenCaptureKit one exists:
//! every capture fails with a message the UI can show. Replaced by the Tela
//! agent.

use crate::backend::FrameSink;
use crate::screen::{CancelToken, ScreenBackend, ScreenRequest, ScreenSource};

pub struct UnsupportedScreenBackend;

impl UnsupportedScreenBackend {
    pub fn new() -> Result<Self, String> {
        Ok(Self)
    }
}

impl ScreenBackend for UnsupportedScreenBackend {
    type Stream = ();

    fn open(
        &mut self,
        _request: &ScreenRequest,
        _cancel: &CancelToken,
        _sink: FrameSink,
    ) -> Result<Option<(Self::Stream, ScreenSource)>, String> {
        Err("O compartilhamento de tela ainda não está disponível neste sistema.".into())
    }
}
