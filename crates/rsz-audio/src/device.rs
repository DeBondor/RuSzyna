// SPDX-License-Identifier: MPL-2.0
//! The output devices of the system, through cpal.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};

use crate::mixer::MixerHandle;
use crate::output::{OpenStream, Output, OutputBackend, OutputError, StreamLink};

/// Frames converted at once.
const PIECE: usize = 256;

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

/// Spreads stereo over the channels of the device: the first two, or the one there is.
fn spread<T: FromSample<f32> + SizedSample>(link: &StreamLink, out: &mut [T], channels: usize) {
    let mut stereo = [0.0; PIECE * 2];
    for piece in out.chunks_mut(PIECE * channels) {
        let stereo = &mut stereo[..piece.len() / channels * 2];
        link.fill(stereo);
        for (frame, sides) in piece.chunks_mut(channels).zip(stereo.as_chunks::<2>().0) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample = T::from_sample_(match (channels, channel) {
                    (1, _) => (sides[0] + sides[1]) * 0.5,
                    (_, 0 | 1) => sides[channel],
                    _ => 0.0,
                });
            }
        }
    }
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
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| spread(&source, out, channels),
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
        link.set_rate(config.sample_rate);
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
            keep: Box::new(stream),
        })
    }
}

impl Output {
    /// Plays the mixer on the given device of the system, or on the default one. This is what opens a device; nothing
    /// else in the crate does.
    pub fn open(mixer: MixerHandle, device: Option<String>) -> Self {
        Self::with_backend(SystemBackend::new(), mixer, device)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::tests::link;

    #[test]
    fn stereo_is_spread_over_the_channels() {
        let link = link(0.5);
        let mut six = vec![9.0_f32; 6 * 1000];
        spread(&link, &mut six, 6);
        let last = six.last_chunk::<6>().unwrap();
        assert!(
            (last[0] - 0.5).abs() < 0.02 && (last[1] - 0.25).abs() < 0.02,
            "{last:?}"
        );
        assert_eq!(last[2..], [0.0; 4]);
        assert!(six.iter().all(|s| s.abs() < 1.0));
        let mut mono = vec![0_i16; 1000];
        spread(&link, &mut mono, 1);
        assert!((f32::from(mono[999]) / 32768.0 - 0.375).abs() < 0.02);
        let mut unsigned = vec![0_u8; 1000];
        spread(&link, &mut unsigned, 2);
        assert!(unsigned.iter().all(|s| *s > 128));
    }
}
