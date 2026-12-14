pub mod backend;
mod engine;
pub mod signal;
pub mod system;

#[cfg(any(windows, target_os = "macos"))]
mod cpal_backend;
#[cfg(target_os = "linux")]
mod pulse;
#[cfg(target_os = "linux")]
mod system_pulse;
#[cfg(target_os = "macos")]
mod system_sck;
#[cfg(windows)]
mod system_windows;

#[cfg(any(windows, target_os = "macos"))]
pub use cpal_backend::{CpalBackend, CpalDevice};
pub use engine::*;
#[cfg(target_os = "linux")]
pub use pulse::{PulseBackend, PulseDevice};
pub use system::SystemAudio;
/// The Windows backend under its former name.
#[cfg(windows)]
pub type WasapiBackend = CpalBackend;
