// SPDX-License-Identifier: MPL-2.0
//! The output devices of the system, through cpal.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{DeviceType, ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::layout::ChannelOrder;
use crate::microphone::{InputBackend, Microphone, MicrophoneLink, OpenMicrophone};
use crate::mixer::MixerHandle;
use crate::output::{OpenStream, Output, OutputBackend, OutputError, StreamLink};

/// Samples converted at once.
const PIECE: usize = 1024;

/// The devices of the default sound interface of the system: WASAPI, `CoreAudio`, ALSA or `PipeWire`.
pub struct SystemBackend(cpal::Host);

impl SystemBackend {
    /// Connects to the system; opens nothing yet.
    pub fn new() -> Self {
        Self(cpal::default_host())
    }
}

impl Default for SystemBackend {
    fn default() -> Self {
        Self::new()
    }
}

fn name_of(device: &cpal::Device) -> String {
    device
        .description()
        .map_or_else(|_| "?".to_owned(), |d| d.name().to_owned())
}

fn refused(error: cpal::Error) -> OutputError {
    match error.kind() {
        ErrorKind::DeviceNotAvailable | ErrorKind::HostUnavailable => OutputError::NoDevice,
        _ => OutputError::Device(error.to_string()),
    }
}

/// Fills a buffer of the device with the sound, in the numbers it takes.
fn fill<T: FromSample<f32> + SizedSample>(link: &StreamLink, out: &mut [T], channels: usize) {
    let mut frames = [0.0; PIECE];
    // whole frames at once, also with more channels than anybody has
    for piece in out.chunks_mut((PIECE / channels).max(1) * channels) {
        let Some(frames) = frames.get_mut(..piece.len()) else {
            piece.fill(T::from_sample_(0.0));
            continue;
        };
        link.fill(frames);
        for (out, sample) in piece.iter_mut().zip(frames) {
            *out = T::from_sample_(*sample);
        }
    }
}

fn is_worn(device: &cpal::Device) -> bool {
    device
        .description()
        .is_ok_and(|d| matches!(d.device_type(), DeviceType::Headphones | DeviceType::Headset))
}

fn build<T: FromSample<f32> + SizedSample + Send + 'static>(
    device: &cpal::Device,
    config: StreamConfig,
    link: &StreamLink,
) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels.max(1));
    let (source, errors) = (link.clone(), link.clone());
    device.build_output_stream(
        config,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| fill(&source, out, channels),
        move |error: cpal::Error| match error.kind() {
            // the stream goes on after these
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
            _ => errors.report_lost(),
        },
        None,
    )
}

impl OutputBackend for SystemBackend {
    fn devices(&mut self) -> Vec<String> {
        self.0
            .output_devices()
            .map(|devices| devices.map(|d| name_of(&d)).collect())
            .unwrap_or_default()
    }

    fn open(&mut self, device: Option<&str>, link: StreamLink) -> Result<OpenStream, OutputError> {
        let device = match device {
            Some(name) => self
                .0
                .output_devices()
                .map_err(refused)?
                .find(|d| name_of(d) == name),
            None => self.0.default_output_device(),
        }
        .ok_or(OutputError::NoDevice)?;
        let supported = device.default_output_config().map_err(refused)?;
        let config = supported.config();
        let channels = usize::from(config.channels.max(1));
        let order = if self.0.id().name().eq_ignore_ascii_case("alsa") {
            ChannelOrder::Alsa
        } else {
            ChannelOrder::Wave
        };
        link.set_format(config.sample_rate, channels, order);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build::<f32>(&device, config, &link),
            SampleFormat::F64 => build::<f64>(&device, config, &link),
            SampleFormat::I16 => build::<i16>(&device, config, &link),
            SampleFormat::I32 => build::<i32>(&device, config, &link),
            SampleFormat::I24 => build::<cpal::I24>(&device, config, &link),
            SampleFormat::U16 => build::<u16>(&device, config, &link),
            SampleFormat::U8 => build::<u8>(&device, config, &link),
            other => {
                return Err(OutputError::Device(format!(
                    "expected a known sample format, the device has {other}"
                )));
            }
        }
        .map_err(refused)?;
        stream.play().map_err(refused)?;
        Ok(OpenStream {
            device: name_of(&device),
            channels,
            headphones: is_worn(&device),
            keep: Box::new(stream),
        })
    }
}

fn build_input<T: SizedSample + Send + 'static>(
    device: &cpal::Device,
    config: StreamConfig,
    link: MicrophoneLink,
) -> Result<cpal::Stream, cpal::Error>
where
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels.max(1));
    let errors = link.clone();
    device.build_input_stream(
        config,
        move |frames: &[T], _: &cpal::InputCallbackInfo| {
            link.push(frames.iter().map(|s| f32::from_sample_(*s)), channels);
        },
        move |error: cpal::Error| match error.kind() {
            ErrorKind::Xrun | ErrorKind::RealtimeDenied | ErrorKind::DeviceChanged => {}
            _ => errors.report_lost(),
        },
        None,
    )
}

impl InputBackend for SystemBackend {
    fn microphones(&mut self) -> Vec<String> {
        self.0
            .input_devices()
            .map(|devices| devices.map(|d| name_of(&d)).collect())
            .unwrap_or_default()
    }

    fn open_microphone(
        &mut self,
        device: Option<&str>,
        link: MicrophoneLink,
    ) -> Result<OpenMicrophone, OutputError> {
        let device = match device {
            Some(name) => self
                .0
                .input_devices()
                .map_err(refused)?
                .find(|d| name_of(d) == name),
            None => self.0.default_input_device(),
        }
        .ok_or(OutputError::NoDevice)?;
        let supported = device.default_input_config().map_err(refused)?;
        let config = supported.config();
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_input::<f32>(&device, config, link),
            SampleFormat::F64 => build_input::<f64>(&device, config, link),
            SampleFormat::I16 => build_input::<i16>(&device, config, link),
            SampleFormat::I32 => build_input::<i32>(&device, config, link),
            SampleFormat::I24 => build_input::<cpal::I24>(&device, config, link),
            SampleFormat::U16 => build_input::<u16>(&device, config, link),
            SampleFormat::U8 => build_input::<u8>(&device, config, link),
            other => {
                return Err(OutputError::Device(format!(
                    "expected a known sample format, the microphone has {other}"
                )));
            }
        }
        .map_err(refused)?;
        stream.play().map_err(refused)?;
        Ok(OpenMicrophone {
            device: name_of(&device),
            rate: supported.sample_rate(),
            keep: Box::new(stream),
        })
    }
}

impl Microphone {
    /// Opens a microphone of the system, or the default one, and listens to it until dropped.
    pub fn open(device: Option<&str>) -> Result<Self, OutputError> {
        Self::with_backend(&mut SystemBackend::new(), device)
    }
}

impl Output {
    /// Plays the mixer on the given device of the system, or on the default one. This and [`Microphone::open`] are
    /// all in the crate that opens a device.
    pub fn open(mixer: MixerHandle, device: Option<String>) -> Self {
        Self::with_backend(SystemBackend::new(), mixer, device)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::tests::link;

    #[test]
    fn the_channels_of_the_device_are_filled() {
        // left 0.5, right 0.25, as the interface plays it: in front
        let link = link(0.5);
        let end = |channels: usize| {
            link.set_format(48_000, channels, ChannelOrder::Wave);
            let mut out = vec![9.0_f32; channels * 6000];
            fill(&link, &mut out, channels);
            assert!(out.iter().all(|s| s.abs() < 1.0));
            out[out.len() - channels..].to_vec()
        };
        let same = |found: &[f32], expected: &[f32]| {
            assert_eq!(found.len(), expected.len());
            assert!(
                found.iter().zip(expected).all(|(a, b)| (a - b).abs() < 0.01),
                "{found:?} {expected:?}"
            );
        };
        same(&end(2), &[0.5, 0.25]);
        same(&end(3), &[0.5, 0.25, 0.0]);
        let front = 0.5_f32.hypot(0.25) * std::f32::consts::FRAC_1_SQRT_2;
        same(&end(6), &[front, front, 0.0, 0.0, 0.0, 0.0]);
        same(&end(1), &[0.375]);
        assert_eq!(end(2000).len(), 2000);
        link.set_format(48_000, 1, ChannelOrder::Wave);
        let mut mono = vec![0_i16; 4000];
        fill(&link, &mut mono, 1);
        assert!((f32::from(mono[3999]) / 32768.0 - 0.375).abs() < 0.02);
        link.set_format(48_000, 2, ChannelOrder::Wave);
        let mut unsigned = vec![0_u8; 4000];
        fill(&link, &mut unsigned, 2);
        assert!(unsigned.iter().all(|s| *s >= 128));
    }
}
