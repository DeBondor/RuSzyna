// SPDX-License-Identifier: MPL-2.0
//! The microphone, open only for as long as somebody holds the key to speak.

use std::any::Any;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};

use crate::output::OutputError;
use crate::ring::Ring;

/// Seconds of sound kept for the game to take; what it doesn't take in time is lost.
const KEPT: usize = 1;

/// Where a backend puts what the microphone hears.
#[derive(Clone, Debug)]
pub struct MicrophoneLink {
    ring: Arc<Ring>,
    lost: Arc<AtomicBool>,
}

impl MicrophoneLink {
    /// Takes frames of so many interleaved channels, and mixes them down to one. It waits for nobody.
    pub fn push(&self, frames: impl IntoIterator<Item = f32>, channels: usize) {
        let channels = channels.max(1);
        let mut piece = [0.0; 256];
        let (mut held, mut sum, mut channel) = (0, 0.0, 0);
        for sample in frames {
            sum += sample;
            channel += 1;
            if channel == channels {
                piece[held] = sum / channels as f32;
                (held, sum, channel) = (held + 1, 0.0, 0);
                if held == piece.len() {
                    self.ring.push(&piece);
                    held = 0;
                }
            }
        }
        self.ring.push(&piece[..held]);
    }

    /// The device is gone.
    pub fn report_lost(&self) {
        self.lost.store(true, Release);
    }
}

/// A microphone opened by a backend; it listens until dropped.
pub struct OpenMicrophone {
    /// The name of the device.
    pub device: String,
    /// The sampling rate, Hz.
    pub rate: u32,
    /// Whatever has to be kept for it to go on.
    pub keep: Box<dyn Any>,
}

/// The microphones of a system.
pub trait InputBackend {
    /// Their names.
    fn microphones(&mut self) -> Vec<String>;
    /// Opens one, or the default one, and starts to give what it hears to the link.
    fn open_microphone(
        &mut self,
        device: Option<&str>,
        link: MicrophoneLink,
    ) -> Result<OpenMicrophone, OutputError>;
}

/// An open microphone. Nothing listens before [`Microphone::with_backend`] or `Microphone::open`, nor after it is dropped;
/// nothing is written anywhere.
pub struct Microphone {
    open: OpenMicrophone,
    link: MicrophoneLink,
}

impl Microphone {
    /// Opens the microphone of that name, or the default one, by the given backend.
    pub fn with_backend(backend: &mut impl InputBackend, device: Option<&str>) -> Result<Self, OutputError> {
        let link = MicrophoneLink {
            // enough for any rate a device has
            ring: Arc::new(Ring::new(192_000 * KEPT)),
            lost: Arc::default(),
        };
        Ok(Self {
            open: backend.open_microphone(device, link.clone())?,
            link,
        })
    }

    /// The name of the device.
    pub fn device(&self) -> &str {
        &self.open.device
    }

    /// The rate of the samples, Hz.
    pub fn rate(&self) -> u32 {
        self.open.rate
    }

    /// Whether the device is gone, so that it has to be opened anew.
    pub fn is_lost(&self) -> bool {
        self.link.lost.load(Acquire)
    }

    /// Takes what was heard since the last call: mono samples, for [`crate::SpeechEncoder::push`]. To be called every frame.
    pub fn take(&mut self, out: &mut Vec<f32>) {
        out.extend(std::iter::from_fn(|| self.link.ring.pop()).take(192_000 * KEPT));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake(Option<MicrophoneLink>);

    impl InputBackend for Fake {
        fn microphones(&mut self) -> Vec<String> {
            vec!["headset".into()]
        }
        fn open_microphone(
            &mut self,
            device: Option<&str>,
            link: MicrophoneLink,
        ) -> Result<OpenMicrophone, OutputError> {
            if device.is_some_and(|name| name != "headset") {
                return Err(OutputError::NoDevice);
            }
            self.0 = Some(link);
            Ok(OpenMicrophone {
                device: "headset".into(),
                rate: 44_100,
                keep: Box::new(()),
            })
        }
    }

    #[test]
    fn what_is_heard_comes_as_mono() {
        let mut system = Fake::default();
        assert!(Microphone::with_backend(&mut system, Some("other")).is_err());
        let mut microphone = Microphone::with_backend(&mut system, None).unwrap();
        assert_eq!((microphone.device(), microphone.rate()), ("headset", 44_100));
        let link = system.0.unwrap();
        link.push((0..2000).map(|i| if i % 2 == 0 { 0.5 } else { 0.25 }), 2);
        link.push([f32::NAN], 1);
        let mut out = Vec::new();
        microphone.take(&mut out);
        assert_eq!(out.len(), 1001);
        assert!(out[..1000].iter().all(|s| *s == 0.375) && out[1000] == 0.0);
        // nobody takes it for hours
        for _ in 0..100 {
            link.push(std::iter::repeat_n(0.1, 10_000), 1);
        }
        out.clear();
        microphone.take(&mut out);
        assert!(out.len() < 300_000);
        assert!(!microphone.is_lost());
        link.report_lost();
        assert!(microphone.is_lost());
    }
}
