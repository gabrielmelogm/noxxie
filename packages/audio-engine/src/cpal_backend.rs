//! Microphone and speakers through CPAL: its WASAPI host on Windows and its
//! Core Audio host on macOS.

use crate::backend::{Backend, BackendDevice, Direction, ErrorSink, InputSink, OutputSource};
#[cfg(target_os = "macos")]
use cpal::platform::{CoreAudioDevice as Device, CoreAudioHost as Host, CoreAudioStream as Stream};
#[cfg(windows)]
use cpal::platform::{WasapiDevice as Device, WasapiHost as Host, WasapiStream as Stream};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, Sample, SampleFormat, SizedSample, StreamConfig,
};

const UNNAMED: &str = "Dispositivo de áudio";

/// Native backend over CPAL's host for this platform.
pub struct CpalBackend {
    host: Host,
}

impl CpalBackend {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            host: Host::new().map_err(|error| error.to_string())?,
        })
    }
}

/// A CPAL device and what identifies it across enumerations.
pub struct CpalDevice {
    device: Device,
    /// Core Audio: the name and how many devices before it share that name.
    /// CPAL keeps the `AudioDeviceID` private and makes it compare unequal
    /// to the same device obtained as the default, so names are the stable
    /// identity there (what the system settings show, too).
    #[cfg(target_os = "macos")]
    key: (String, usize),
}

// WASAPI equality compares endpoint IDs, not names or list indexes.
#[cfg(windows)]
impl PartialEq for CpalDevice {
    fn eq(&self, other: &Self) -> bool {
        self.device == other.device
    }
}

#[cfg(target_os = "macos")]
impl PartialEq for CpalDevice {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
    }
}

fn name(device: &Device) -> String {
    device.name().unwrap_or_else(|_| UNNAMED.into())
}

#[cfg(windows)]
fn describe(devices: Vec<Device>, default: Option<Device>) -> Vec<BackendDevice<CpalDevice>> {
    devices
        .into_iter()
        .map(|device| BackendDevice {
            name: name(&device),
            is_default: default.as_ref() == Some(&device),
            device: CpalDevice { device },
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn describe(devices: Vec<Device>, default: Option<Device>) -> Vec<BackendDevice<CpalDevice>> {
    let names: Vec<String> = devices.iter().map(name).collect();
    let keys = name_keys(&names);
    // Only the first of several same-named devices counts as the default.
    let default_key = default.as_ref().map(|device| (name(device), 0));
    devices
        .into_iter()
        .zip(names)
        .zip(keys)
        .map(|((device, name), key)| BackendDevice {
            name,
            is_default: default_key.as_ref() == Some(&key),
            device: CpalDevice { device, key },
        })
        .collect()
}

impl Backend for CpalBackend {
    type Device = CpalDevice;
    type Stream = Stream;

    fn devices(&mut self, direction: Direction) -> Result<Vec<BackendDevice<CpalDevice>>, String> {
        let (devices, default): (Vec<Device>, _) = match direction {
            Direction::Input => (
                self.host
                    .input_devices()
                    .map_err(|error| error.to_string())?
                    .collect(),
                self.host.default_input_device(),
            ),
            Direction::Output => (
                self.host
                    .output_devices()
                    .map_err(|error| error.to_string())?
                    .collect(),
                self.host.default_output_device(),
            ),
        };
        Ok(describe(devices, default))
    }

    fn open_input(
        &mut self,
        device: &CpalDevice,
        sink: impl FnOnce(u32) -> InputSink,
        errors: ErrorSink,
    ) -> Result<Stream, String> {
        let device = &device.device;
        let supported = device
            .default_input_config()
            .map_err(|error| error.to_string())?;
        let config = supported.config();
        let sink = sink(config.sample_rate.0);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => input_stream::<f32>(device, &config, sink, errors),
            SampleFormat::I16 => input_stream::<i16>(device, &config, sink, errors),
            SampleFormat::U8 => input_stream::<u8>(device, &config, sink, errors),
            SampleFormat::I32 => input_stream::<i32>(device, &config, sink, errors),
            SampleFormat::I64 => input_stream::<i64>(device, &config, sink, errors),
            format => Err(format!("Formato de entrada não suportado: {format:?}")),
        }?;
        stream.play().map_err(|error| error.to_string())?;
        Ok(stream)
    }

    fn open_output(
        &mut self,
        device: &CpalDevice,
        source: impl FnOnce(u32) -> Result<OutputSource, String>,
        errors: ErrorSink,
    ) -> Result<Stream, String> {
        let device = &device.device;
        let supported = device
            .default_output_config()
            .map_err(|error| error.to_string())?;
        let config = supported.config();
        let source = source(config.sample_rate.0)?;
        let stream = match supported.sample_format() {
            SampleFormat::F32 => output_stream::<f32>(device, &config, source, errors),
            SampleFormat::I16 => output_stream::<i16>(device, &config, source, errors),
            SampleFormat::U8 => output_stream::<u8>(device, &config, source, errors),
            SampleFormat::I32 => output_stream::<i32>(device, &config, source, errors),
            SampleFormat::I64 => output_stream::<i64>(device, &config, source, errors),
            format => Err(format!("Formato de saída não suportado: {format:?}")),
        }?;
        stream.play().map_err(|error| error.to_string())?;
        Ok(stream)
    }
}

fn input_stream<T>(
    device: &Device,
    config: &StreamConfig,
    sink: InputSink,
    errors: ErrorSink,
) -> Result<Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    device
        .build_input_stream(
            config,
            move |samples: &[T], _| {
                sink.capture(
                    samples
                        .chunks_exact(channels)
                        .map(|frame| frame.iter().map(|&sample| f32::from_sample(sample))),
                );
            },
            move |error| errors.report(error),
            None,
        )
        .map_err(|error| error.to_string())
}

fn output_stream<T>(
    device: &Device,
    config: &StreamConfig,
    mut source: OutputSource,
    errors: ErrorSink,
) -> Result<Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels as usize;
    device
        .build_output_stream(
            config,
            move |samples: &mut [T], _| {
                for frame in samples.chunks_mut(channels) {
                    frame.fill(T::from_sample(source.next_frame()));
                }
                source.end_buffer();
            },
            move |error| errors.report(error),
            None,
        )
        .map_err(|error| error.to_string())
}

/// Each name paired with how many earlier entries share it, so devices with
/// the same name stay distinct.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn name_keys(names: &[String]) -> Vec<(String, usize)> {
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let earlier = names[..index].iter().filter(|other| *other == name).count();
            (name.clone(), earlier)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_named_devices_get_distinct_keys() {
        let names = ["Mic", "USB", "Mic"].map(String::from);
        assert_eq!(
            name_keys(&names),
            [("Mic".into(), 0), ("USB".into(), 0), ("Mic".into(), 1)]
        );
    }
}
