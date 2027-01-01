// SPDX-License-Identifier: MPL-2.0
//! Opus: the sound files in it, and the voices of the players on their way over the network.

use ropus::{Application, Bitrate, Channels, DecodeMode, Decoder, Encoder, OpusMSDecoder};

use crate::decode::{SoundError, guarded};
use crate::dsp::Biquad;
use crate::voice::cubic;

/// The rate Opus is decoded at, Hz.
const RATE: u32 = 48_000;
/// The longest packet there is, 120 ms.
const LONGEST: usize = RATE as usize * 6 / 50;

fn failed(error: impl std::fmt::Display) -> SoundError {
    SoundError::Decoder(error.to_string())
}

/// The decoder of a file, by how its channels are packed.
enum FileDecoder {
    /// One stream of one or two channels.
    Single(Box<Decoder>),
    /// More channels, in streams beside each other.
    Many(Box<OpusMSDecoder>),
}

/// How the channels of a file are packed, by its head.
#[derive(Clone)]
enum Packing {
    Single(Channels),
    /// The channels, the streams, how many of these have two channels, and the place of each channel among them.
    Many {
        channels: u8,
        streams: u8,
        coupled: u8,
        places: Vec<u8>,
    },
}

impl Packing {
    fn read(head: &[u8]) -> Result<Self, SoundError> {
        let byte = |at: usize| head.get(at).copied().unwrap_or(0);
        let channels = byte(9);
        // the family 0 is for one stream only, and tells nothing more
        match (byte(18), channels) {
            (0, 1) => return Ok(Self::Single(Channels::Mono)),
            (0, 2) => return Ok(Self::Single(Channels::Stereo)),
            (0, _) | (_, 0) => {
                return Err(SoundError::Format(format!(
                    "expected one or two channels of opus, or a table of more, found {channels}"
                )));
            }
            _ => {}
        }
        let places = head.get(21..21 + usize::from(channels)).ok_or_else(|| {
            SoundError::Format("the table of the channels of the opus track is cut short".into())
        })?;
        Ok(Self::Many {
            channels,
            streams: byte(19),
            coupled: byte(20),
            places: places.to_vec(),
        })
    }

    fn count(&self) -> usize {
        match self {
            Self::Single(channels) => channels.count(),
            Self::Many { channels, .. } => usize::from(*channels),
        }
    }

    fn decoder(&self) -> Result<FileDecoder, SoundError> {
        Ok(match self {
            Self::Single(channels) => {
                FileDecoder::Single(Box::new(Decoder::new(RATE, *channels).map_err(failed)?))
            }
            Self::Many {
                channels,
                streams,
                coupled,
                places,
            } => {
                let [channels, streams, coupled] = [channels, streams, coupled].map(|n| i32::from(*n));
                let decoder = OpusMSDecoder::new(RATE as i32, channels, streams, coupled, places);
                FileDecoder::Many(Box::new(decoder.map_err(failed)?))
            }
        })
    }
}

/// The packets of a file, decoded to mono.
pub(crate) struct OpusTrack {
    decoder: FileDecoder,
    packing: Packing,
    /// The samples of more than two channels as their decoder gives them.
    whole: Vec<i16>,
    /// Samples of the start still to be left out: the encoder needs them to get going.
    skip: usize,
    /// The volume the file asks for.
    gain: f32,
    samples: Vec<f32>,
}

impl OpusTrack {
    /// `head`: the first packet of the file, `OpusHead`.
    pub fn new(head: &[u8]) -> Result<Self, SoundError> {
        let word = |at: usize| match head.get(at..at + 2) {
            Some(&[low, high]) => Ok(u16::from_le_bytes([low, high])),
            _ => Err(SoundError::Format(
                "the head of the opus track is cut short".into(),
            )),
        };
        let (skip, gain) = (word(10)?, word(16)? as i16);
        let packing = Packing::read(head)?;
        let count = packing.count();
        let whole = if matches!(packing, Packing::Many { .. }) {
            vec![0; LONGEST * count]
        } else {
            Vec::new()
        };
        Ok(Self {
            decoder: packing.decoder()?,
            packing,
            whole,
            skip: skip.into(),
            gain: crate::dsp::db(f32::from(gain) / 256.0),
            samples: vec![0.0; LONGEST * count],
        })
    }

    pub fn rate(&self) -> u32 {
        RATE
    }

    /// Begins anew somewhere else in the file.
    pub fn reset(&mut self, from_start: bool) -> Result<(), SoundError> {
        self.decoder = self.packing.decoder()?;
        if !from_start {
            self.skip = 0;
        }
        Ok(())
    }

    /// Appends the samples of a packet.
    pub fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> Result<(), SoundError> {
        if packet.is_empty() {
            return Ok(());
        }
        let count = match &mut self.decoder {
            FileDecoder::Single(decoder) => decoder
                .decode_float(packet, &mut self.samples, DecodeMode::Normal)
                .map_err(failed)?,
            FileDecoder::Many(decoder) => {
                let length = i32::try_from(packet.len()).map_err(failed)?;
                let count = decoder
                    .decode(Some(packet), length, &mut self.whole, LONGEST as i32, false)
                    .map_err(failed)?;
                for (sample, whole) in self.samples.iter_mut().zip(&self.whole) {
                    *sample = f32::from(*whole) / 32768.0;
                }
                usize::try_from(count).unwrap_or(0)
            }
        };
        let channels = self.packing.count();
        let skipped = self.skip.min(count);
        self.skip -= skipped;
        let gain = self.gain / channels as f32;
        let frames = self.samples.chunks_exact(channels).take(count).skip(skipped);
        out.extend(frames.map(|frame| {
            let value = frame.iter().sum::<f32>() * gain;
            if value.is_finite() { value } else { 0.0 }
        }));
        Ok(())
    }
}

/// How a voice is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpeechSetup {
    /// Bits a second, 6000 to 96000. 24000 is a voice as clear as over a good telephone.
    pub bitrate: u32,
    /// The most bytes a frame may take, for the packets of the network.
    pub longest: usize,
}

impl Default for SpeechSetup {
    fn default() -> Self {
        Self {
            bitrate: 24_000,
            longest: 320,
        }
    }
}

/// Makes the frames to be sent of a voice, 20 ms each.
pub struct SpeechEncoder {
    encoder: Encoder,
    setup: SpeechSetup,
    /// Against the tones the lower rate can't hold, made for the rate of the microphone.
    filters: Option<[Biquad; 2]>,
    from: u32,
    /// The last samples of the microphone, and the place between the middle two.
    window: [f32; 4],
    at: f64,
    waiting: Vec<f32>,
}

impl SpeechEncoder {
    /// The samples of a frame, at 48 kHz.
    pub const FRAME: usize = RATE as usize / 50;

    /// A new voice.
    pub fn new(setup: SpeechSetup) -> Result<Self, SoundError> {
        let setup = SpeechSetup {
            bitrate: setup.bitrate.clamp(6000, 96_000),
            longest: setup.longest.clamp(20, 1275),
        };
        let encoder = guarded(|| {
            Encoder::builder(RATE, Channels::Mono, Application::Voip)
                .bitrate(Bitrate::try_bits(setup.bitrate).map_err(failed)?)
                .build()
                .map_err(failed)
        })?;
        Ok(Self {
            encoder,
            setup,
            filters: None,
            from: 0,
            window: [0.0; 4],
            at: 0.0,
            waiting: Vec::new(),
        })
    }

    /// Takes mono samples of the microphone at its rate, Hz, and gives `send` each frame which is whole.
    pub fn push(
        &mut self,
        samples: &[f32],
        rate: u32,
        mut send: impl FnMut(&[u8]),
    ) -> Result<(), SoundError> {
        let rate = rate.clamp(4000, 384_000);
        if rate != self.from {
            self.from = rate;
            self.at = 0.0;
            self.filters = (rate > RATE)
                .then(|| [0.54, 1.31].map(|q| Biquad::lowpass(rate as f32, 0.42 * RATE as f32, q)));
        }
        let step = f64::from(rate) / f64::from(RATE);
        for sample in samples {
            let mut sample = if sample.is_finite() {
                sample.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            for filter in self.filters.iter_mut().flatten() {
                sample = filter.process(sample);
            }
            self.window.rotate_left(1);
            self.window[3] = sample;
            while self.at < 1.0 {
                self.waiting.push(cubic(self.window, self.at as f32));
                self.at += step;
            }
            self.at -= 1.0;
        }
        self.filters.iter_mut().flatten().for_each(Biquad::settle);
        while self.waiting.len() >= Self::FRAME {
            self.send(&mut send)?;
        }
        Ok(())
    }

    /// The key was let go of: sends what is left, filled up with silence, and gets ready for the next talk.
    pub fn finish(&mut self, mut send: impl FnMut(&[u8])) -> Result<(), SoundError> {
        if !self.waiting.is_empty() {
            self.waiting.resize(Self::FRAME, 0.0);
            self.send(&mut send)?;
        }
        *self = Self::new(self.setup)?;
        Ok(())
    }

    fn send(&mut self, send: &mut impl FnMut(&[u8])) -> Result<(), SoundError> {
        let mut packet = [0; 1275];
        let packet = &mut packet[..self.setup.longest];
        let (encoder, frame) = (&mut self.encoder, &self.waiting[..Self::FRAME]);
        let length = guarded(|| encoder.encode_float(frame, packet).map_err(failed))?;
        self.waiting.drain(..Self::FRAME);
        send(&packet[..length]);
        Ok(())
    }
}

/// Makes a voice of the frames which came, one for each who speaks. What it gives goes to a [`crate::LiveFeed`] of 48 kHz.
pub struct SpeechDecoder {
    decoder: Decoder,
    samples: Vec<f32>,
}

impl SpeechDecoder {
    /// The rate of the samples, Hz.
    pub const RATE: u32 = RATE;

    /// For a new voice.
    pub fn new() -> Result<Self, SoundError> {
        Ok(Self {
            decoder: guarded(|| Decoder::new(RATE, Channels::Mono).map_err(failed))?,
            samples: vec![0.0; LONGEST],
        })
    }

    /// The samples of a frame. For one which was lost, `None`, the voice is carried on and fades. The frames come from other
    /// people: a broken one is an error, after which the voice goes on.
    pub fn decode(&mut self, frame: Option<&[u8]>) -> Result<&[f32], SoundError> {
        if frame.is_some_and(<[u8]>::is_empty) {
            return Ok(&[]);
        }
        let (decoder, samples) = (&mut self.decoder, &mut self.samples);
        let decoded = guarded(|| {
            decoder
                .decode_float(frame.unwrap_or_default(), samples, DecodeMode::Normal)
                .map_err(failed)
        });
        match decoded {
            Ok(count) => Ok(self.samples.get(..count).unwrap_or_default()),
            Err(error) => {
                // whatever state it's in now
                *self = Self::new()?;
                Err(error)
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::decode::{Sample, decode};
    use proptest::prelude::*;
    use std::f32::consts::TAU;

    fn tone(rate: u32, count: usize) -> Vec<f32> {
        (0..count)
            .map(|i| (TAU * 440.0 * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    /// The amplitude of 440 Hz.
    fn level(samples: &[f32]) -> f32 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in samples.iter().enumerate() {
            let (sin, cos) = (std::f64::consts::TAU * 440.0 * i as f64 / 48_000.0).sin_cos();
            re += f64::from(*s) * cos;
            im += f64::from(*s) * sin;
        }
        (re.hypot(im) * 2.0 / samples.len() as f64) as f32
    }

    /// An ogg page with whole packets, each shorter than 255 bytes times 255.
    fn page(kind: u8, granule: u64, number: u32, packets: &[Vec<u8>]) -> Vec<u8> {
        let mut lacing = Vec::new();
        for packet in packets {
            lacing.extend(vec![255; packet.len() / 255]);
            lacing.push((packet.len() % 255) as u8);
        }
        let mut page = b"OggS\0".to_vec();
        page.push(kind);
        page.extend(granule.to_le_bytes());
        page.extend(7_u32.to_le_bytes());
        page.extend(number.to_le_bytes());
        page.extend([0; 4]);
        page.push(lacing.len() as u8);
        page.extend(lacing);
        page.extend(packets.concat());
        let mut sum = 0_u32;
        for byte in &page {
            sum ^= u32::from(*byte) << 24;
            for _ in 0..8 {
                sum = sum << 1 ^ if sum >> 31 == 1 { 0x04c1_1db7 } else { 0 };
            }
        }
        page[22..26].copy_from_slice(&sum.to_le_bytes());
        page
    }

    /// A tone of 440 Hz as an `.opus` file.
    pub(crate) fn opus_file(frames: usize) -> Vec<u8> {
        let mut head = b"OpusHead\x01\x01".to_vec();
        head.extend(312_u16.to_le_bytes());
        head.extend(48_000_u32.to_le_bytes());
        head.extend([0, 0, 0]);
        file_of(head, tone_packets(frames))
    }

    fn tone_packets(frames: usize) -> Vec<Vec<u8>> {
        let mut packets = Vec::new();
        let mut encoder = SpeechEncoder::new(SpeechSetup {
            bitrate: 64_000,
            longest: 1275,
        })
        .unwrap();
        let samples = tone(RATE, frames * SpeechEncoder::FRAME);
        encoder
            .push(&samples, RATE, |packet| packets.push(packet.to_vec()))
            .unwrap();
        packets
    }

    fn file_of(head: Vec<u8>, packets: Vec<Vec<u8>>) -> Vec<u8> {
        let frames = packets.len();
        let mut tags = b"OpusTags".to_vec();
        tags.extend([0; 8]);
        let mut file = page(2, 0, 0, &[head]);
        file.extend(page(0, 0, 1, &[tags]));
        for (index, packets) in packets.chunks(10).enumerate() {
            let granule = ((index * 10 + packets.len()) * SpeechEncoder::FRAME) as u64;
            let last = (index + 1) * 10 >= frames;
            file.extend(page(if last { 4 } else { 0 }, granule, index as u32 + 2, packets));
        }
        file
    }

    #[test]
    fn an_opus_file_is_decoded() {
        let Sample::Pcm(pcm) = decode(opus_file(100), "opus", 30.0).unwrap() else {
            panic!("expected a short sound")
        };
        assert_eq!((pcm.rate, pcm.samples.len()), (48_000, 100 * 960 - 312));
        let samples: Vec<f32> = pcm.samples.iter().map(|s| f32::from(*s) / 32768.0).collect();
        assert!((level(&samples[4800..52_800]) - 0.5).abs() < 0.02);
        assert!(matches!(
            decode(opus_file(100), "opus", 1.0).unwrap(),
            Sample::Long(_)
        ));
    }

    #[test]
    fn an_opus_file_of_six_channels_is_mixed_down() {
        // six streams of one channel each, all but the last of them delimited by themselves: a packet whose frame is as long as
        // the byte after its first one, or two, tell
        let packets = tone_packets(50).into_iter().map(|packet| {
            let length = packet.len() - 1;
            assert_eq!(packet[0] & 3, 0, "one frame in a packet");
            let mut own = vec![packet[0]];
            if length < 252 {
                own.push(length as u8);
            } else {
                let first = 252 + (length & 3);
                own.extend([first as u8, ((length - first) / 4) as u8]);
            }
            own.extend(&packet[1..]);
            let mut whole = own.repeat(5);
            whole.extend(packet);
            whole
        });
        let mut head = b"OpusHead\x01\x06".to_vec();
        head.extend(312_u16.to_le_bytes());
        head.extend(48_000_u32.to_le_bytes());
        head.extend([0, 0, 1, 6, 0, 0, 1, 2, 3, 4, 5]);
        let file = file_of(head.clone(), packets.collect());
        let Sample::Pcm(pcm) = decode(file, "opus", 30.0).unwrap() else {
            panic!("expected a short sound")
        };
        assert_eq!(pcm.samples.len(), 50 * 960 - 312);
        let samples: Vec<f32> = pcm.samples.iter().map(|s| f32::from(*s) / 32768.0).collect();
        assert!((level(&samples[4800..43_200]) - 0.5).abs() < 0.02);
        // a table which doesn't hold together is refused
        for (at, value) in [(9, 0), (19, 0), (20, 9), (21, 200)] {
            let mut broken = head.clone();
            broken[at] = value;
            assert!(OpusTrack::new(&broken).is_err(), "{at}");
        }
        assert!(OpusTrack::new(&head[..24]).is_err());
    }

    #[test]
    fn a_voice_goes_over_and_a_lost_frame_is_bridged() {
        for rate in [16_000, 44_100, 48_000, 96_000] {
            let mut encoder = SpeechEncoder::new(SpeechSetup::default()).unwrap();
            let mut decoder = SpeechDecoder::new().unwrap();
            let mut frames = Vec::new();
            for piece in tone(rate, rate as usize).chunks(777) {
                encoder
                    .push(piece, rate, |frame| frames.push(frame.to_vec()))
                    .unwrap();
            }
            encoder.finish(|frame| frames.push(frame.to_vec())).unwrap();
            assert!((50..=51).contains(&frames.len()), "{rate}: {}", frames.len());
            let bytes: usize = frames.iter().map(Vec::len).sum();
            assert!(
                frames.iter().all(|frame| frame.len() <= 320) && (1500..5000).contains(&bytes),
                "{bytes}"
            );
            let mut heard = Vec::new();
            for (index, frame) in frames.iter().enumerate() {
                let frame = (index != 25).then_some(frame.as_slice());
                heard.extend_from_slice(decoder.decode(frame).unwrap());
            }
            assert_eq!(heard.len(), frames.len() * 960);
            let whole = level(&heard[9600..24_000]);
            assert!((whole - 0.5).abs() < 0.06, "{rate}: {whole}");
            // the decoder carries the voice on, more quietly
            let bridged = level(&heard[24_000..24_960]);
            assert!(bridged > 0.05, "{rate}: {bridged}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(400))]

        #[test]
        fn hostile_frames_never_panic(frames in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..400), 1..6)) {
            let mut decoder = SpeechDecoder::new().unwrap();
            for frame in &frames {
                if let Ok(samples) = decoder.decode(Some(frame)) {
                    prop_assert!(samples.len() <= LONGEST);
                }
            }
            prop_assert!(decoder.decode(None).is_ok());
        }

        #[test]
        fn damaged_opus_files_never_panic(changes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..5)) {
            let mut file = opus_file(6);
            for (at, value) in changes {
                let at = at.index(file.len());
                file[at] = value;
            }
            let _ = decode(file, "opus", 30.0);
        }
    }
}
