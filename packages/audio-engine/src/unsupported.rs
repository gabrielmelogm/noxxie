//! macOS placeholder backend until the Core Audio one exists: it lists no
//! devices and opens no streams, so the app starts and the UI shows that
//! there is nothing to pick. Replaced by the Áudio agent.

use crate::backend::{Backend, BackendDevice, Direction, ErrorSink, InputSink, OutputSource};

const UNSUPPORTED: &str = "O áudio nativo ainda não está disponível neste sistema.";

pub struct UnsupportedBackend;

impl UnsupportedBackend {
    pub fn new() -> Result<Self, String> {
        Ok(Self)
    }
}

impl Backend for UnsupportedBackend {
    type Device = ();
    type Stream = ();

    fn devices(
        &mut self,
        _direction: Direction,
    ) -> Result<Vec<BackendDevice<Self::Device>>, String> {
        Ok(Vec::new())
    }

    fn open_input(
        &mut self,
        _device: &Self::Device,
        _sink: impl FnOnce(u32) -> InputSink,
        _errors: ErrorSink,
    ) -> Result<Self::Stream, String> {
        Err(UNSUPPORTED.into())
    }

    fn open_output(
        &mut self,
        _device: &Self::Device,
        _source: impl FnOnce(u32) -> Result<OutputSource, String>,
        _errors: ErrorSink,
    ) -> Result<Self::Stream, String> {
        Err(UNSUPPORTED.into())
    }
}
