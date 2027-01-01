// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/audio.cpp (decode_sound)
//! Decoding of sound files into 16 bit mono, whole or piece by piece.

use std::io::Cursor;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase};

use crate::opus::OpusTrack;

/// Why a sound can't be played.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SoundError {
    /// The file can't be read.
    #[error("the file can't be read: {0}")]
    Read(String),
    /// Not a sound file known here.
    #[error("not a sound the decoder knows (wav, ogg vorbis, opus, flac, mp3): {0}")]
    Format(String),
    /// The file holds no track of sound.
    #[error("expected a sound track in the file, there is none")]
    NoTrack,
    /// The sampling rate is out of the range accepted, Hz.
    #[error("expected a sampling rate of 1000 to 768000 Hz, found {0}")]
    Rate(u32),
    /// The sampling rate changes within the file.
    #[error("the sampling rate changes within the file")]
    RateChange,
    /// Nothing in the file could be decoded.
    #[error("the file holds no samples")]
    Empty,
    /// The decoder gave up.
    #[error("the decoder failed: {0}")]
    Decoder(String),
}

/// Most channels taken from a file.
const MAX_CHANNELS: usize = 32;
/// Damaged packets in a row after which a file is given up.
const MAX_DAMAGED: u32 = 1000;

/// A sound decoded into memory, 16 bit mono as the game mixes it.
#[derive(Debug, PartialEq)]
pub struct Pcm {
    /// The samples, those of the channels in turn.
    pub samples: Box<[i16]>,
    /// Hz
    pub rate: u32,
    /// The root mean square of the loudest tenth of a second, 0-1: what the voices are ranked by.
    pub loudness: f32,
}

impl Pcm {
    /// Wraps samples made by code.
    pub fn new(samples: Vec<i16>, rate: u32) -> Self {
        let loudness = loudness(&samples, rate);
        Self {
            samples: samples.into(),
            rate,
            loudness,
        }
    }

    /// Seconds.
    pub fn duration(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.rate.max(1))
    }

    /// The memory taken by the samples.
    pub fn bytes(&self) -> usize {
        self.samples.len() * 2
    }
}

fn loudness(samples: &[i16], rate: u32) -> f32 {
    let window = (rate as usize / 10).max(1);
    samples
        .chunks(window)
        .map(|piece| {
            let power: f64 = piece.iter().map(|s| (f64::from(*s) / 32768.0).powi(2)).sum();
            (power / piece.len() as f64).sqrt() as f32
        })
        .fold(0.0, f32::max)
}

/// The sample a sound set to start at `start` (0-1 of its length) begins from; always one the sound has.
pub fn start_sample(start: f32, length: usize) -> usize {
    if length == 0 || start.is_nan() || start <= 0.0 {
        return 0;
    }
    ((f64::from(start.min(1.0)) * length as f64) as usize).min(length - 1)
}

enum Codec {
    Symphonia(Box<dyn AudioDecoder>),
    Opus(Box<OpusTrack>),
}

/// A sound file being decoded, piece by piece, mixed down to mono.
pub(crate) struct Decoder {
    format: Box<dyn FormatReader>,
    codec: Codec,
    track: u32,
    time_base: Option<TimeBase>,
    /// The length by the header, in units of the time base.
    length: Option<u64>,
    rate: u32,
    damaged: u32,
    interleaved: Vec<f32>,
}

impl Decoder {
    pub fn new(bytes: Arc<[u8]>, extension: &str) -> Result<Self, SoundError> {
        Self::of_source(Box::new(Cursor::new(bytes)), extension)
    }

    /// Of anything which can be read, such as a stream which never ends.
    pub fn of_source(source: Box<dyn MediaSource>, extension: &str) -> Result<Self, SoundError> {
        guarded(|| Self::open(source, extension))
    }

    fn open(source: Box<dyn MediaSource>, extension: &str) -> Result<Self, SoundError> {
        let stream = MediaSourceStream::new(source, Default::default());
        let mut hint = Hint::new();
        hint.with_extension(extension);
        let format = symphonia::default::get_probe()
            .probe(
                &hint,
                stream,
                FormatOptions::default(),
                MetadataOptions::default(),
            )
            .map_err(|e| SoundError::Format(e.to_string()))?;
        let track = format
            .default_track(TrackType::Audio)
            .ok_or(SoundError::NoTrack)?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|p| p.audio())
            .ok_or(SoundError::NoTrack)?;
        let codec = if params.codec == CODEC_ID_OPUS {
            let head = params.extra_data.as_deref().unwrap_or_default();
            Codec::Opus(Box::new(OpusTrack::new(head)?))
        } else {
            let decoder = symphonia::default::get_codecs()
                .make_audio_decoder(params, &AudioDecoderOptions::default())
                .map_err(|e| SoundError::Format(e.to_string()))?;
            Codec::Symphonia(decoder)
        };
        Ok(Self {
            track: track.id,
            time_base: track.time_base,
            length: track.num_frames.or(track.duration.map(|d| d.get())),
            codec,
            format,
            rate: 0,
            damaged: 0,
            interleaved: Vec::new(),
        })
    }

    /// Hz; known once the first piece is decoded.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Seconds, as far as the file tells.
    pub fn duration(&self) -> Option<f64> {
        let base = self.time_base?;
        Some(self.length? as f64 * f64::from(base.numer.get()) / f64::from(base.denom.get()))
    }

    /// Moves on to `seconds` from the start. Returns how many seconds before that place the next piece begins; None if the
    /// file can't be moved in, and is to be read from where it was.
    pub fn seek(&mut self, seconds: f64) -> Option<f64> {
        guarded(|| {
            let time = Time::try_from_secs_f64(seconds).ok_or(SoundError::Empty)?;
            let to = SeekTo::Time {
                time,
                track_id: Some(self.track),
            };
            let reached = self
                .format
                .seek(SeekMode::Accurate, to)
                .map_err(|e| SoundError::Decoder(e.to_string()))?;
            match &mut self.codec {
                Codec::Symphonia(decoder) => decoder.reset(),
                Codec::Opus(track) => track.reset(false)?,
            }
            let base = self.time_base.ok_or(SoundError::Empty)?;
            let at = |ts| base.calc_time_saturating(ts).as_secs_f64();
            Ok((at(reached.required_ts) - at(reached.actual_ts)).max(0.0))
        })
        .ok()
    }

    /// Seconds, by what the packets left tell of themselves: for a file whose head doesn't tell its length. Reads the file to its
    /// end without decoding it.
    pub fn measure(&mut self) -> Option<f64> {
        guarded(|| {
            let base = self.time_base.ok_or(SoundError::Empty)?;
            let mut end = 0.0_f64;
            // a file cut short lasts as far as it goes
            while let Ok(Some(packet)) = self.format.next_packet() {
                if packet.track_id == self.track {
                    let last = packet.pts.saturating_add(packet.dur);
                    end = end.max(base.calc_time_saturating(last).as_secs_f64());
                }
            }
            Ok(end)
        })
        .ok()
        .filter(|end| *end > 0.0)
    }

    /// Decodes the next piece onto the end of `out`. False at the end of the file.
    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<bool, SoundError> {
        guarded(|| self.decode(out))
    }

    fn decode(&mut self, out: &mut Vec<f32>) -> Result<bool, SoundError> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                Ok(None) => return Ok(false),
                // a file cut short plays as far as it goes
                Err(SymphoniaError::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof && self.rate > 0 =>
                {
                    return Ok(false);
                }
                Err(e) => return Err(SoundError::Decoder(e.to_string())),
            };
            if packet.track_id != self.track {
                continue;
            }
            let decoder = match &mut self.codec {
                Codec::Symphonia(decoder) => decoder,
                Codec::Opus(track) => {
                    match track.decode(&packet.data, out) {
                        Ok(()) => self.damaged = 0,
                        Err(_) if self.damaged < MAX_DAMAGED => {
                            self.damaged += 1;
                            continue;
                        }
                        Err(e) => return Err(e),
                    }
                    self.rate = track.rate();
                    return Ok(true);
                }
            };
            let buffer = match decoder.decode(&packet) {
                Ok(buffer) => buffer,
                Err(SymphoniaError::DecodeError(_)) if self.damaged < MAX_DAMAGED => {
                    self.damaged += 1;
                    continue;
                }
                Err(e) => return Err(SoundError::Decoder(e.to_string())),
            };
            self.damaged = 0;
            let rate = buffer.spec().rate();
            if !(1000..=768_000).contains(&rate) {
                return Err(SoundError::Rate(rate));
            }
            if self.rate != 0 && self.rate != rate {
                return Err(SoundError::RateChange);
            }
            self.rate = rate;
            let channels = buffer.num_planes();
            if channels == 0 || channels > MAX_CHANNELS {
                return Err(SoundError::Format(format!("{channels} channels")));
            }
            if buffer.frames() == 0 {
                continue;
            }
            self.interleaved.resize(buffer.samples_interleaved(), 0.0);
            buffer.copy_to_slice_interleaved(&mut self.interleaved[..]);
            let share = 1.0 / channels as f32;
            out.extend(self.interleaved.chunks_exact(channels).map(|frame| {
                let value = frame.iter().sum::<f32>() * share;
                if value.is_finite() { value } else { 0.0 }
            }));
            return Ok(true);
        }
    }
}

/// A decoder which panics on a damaged file must not take the game with it.
pub(crate) fn guarded<T>(work: impl FnOnce() -> Result<T, SoundError>) -> Result<T, SoundError> {
    catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err(SoundError::Decoder("it panicked".into())))
}

/// A long sound, kept as the file and decoded anew each time it plays.
#[derive(Debug)]
pub struct LongSound {
    pub(crate) bytes: Arc<[u8]>,
    pub(crate) extension: String,
    /// Hz
    pub rate: u32,
    /// As [`Pcm::loudness`], of the part decoded to find out how long the sound is.
    pub loudness: f32,
    /// Seconds; None if neither the head nor the packets of the file tell.
    pub(crate) duration: Option<f64>,
}

/// A sound ready to be played.
#[derive(Clone, Debug)]
pub enum Sample {
    /// Decoded as a whole.
    Pcm(Arc<Pcm>),
    /// Decoded as it plays.
    Long(Arc<LongSound>),
}

impl Sample {
    /// Hz
    pub fn rate(&self) -> u32 {
        match self {
            Sample::Pcm(pcm) => pcm.rate,
            Sample::Long(long) => long.rate,
        }
    }

    /// The memory taken.
    pub fn bytes(&self) -> usize {
        match self {
            Sample::Pcm(pcm) => pcm.bytes(),
            Sample::Long(long) => long.bytes.len(),
        }
    }

    pub(crate) fn unused(&self) -> bool {
        match self {
            Sample::Pcm(pcm) => Arc::strong_count(pcm) == 1,
            Sample::Long(long) => Arc::strong_count(long) == 1,
        }
    }
}

/// Decodes a file; one longer than `long` seconds comes back as [`Sample::Long`], decoded no further than that.
pub fn decode(bytes: Vec<u8>, extension: &str, long: f64) -> Result<Sample, SoundError> {
    let bytes: Arc<[u8]> = bytes.into();
    let mut decoder = Decoder::new(bytes.clone(), extension)?;
    let mut samples: Vec<i16> = Vec::new();
    let mut piece = Vec::new();
    while decoder.next(&mut piece)? {
        samples.extend(
            piece
                .drain(..)
                .map(|v| (v * 32767.0).round().clamp(-32767.0, 32767.0) as i16),
        );
        if samples.len() as f64 > long.max(0.0) * f64::from(decoder.rate()) {
            let rate = decoder.rate();
            // where such a sound starts is a share of the whole of it, which the original always knows
            let duration = decoder.duration().or_else(|| decoder.measure());
            return Ok(Sample::Long(Arc::new(LongSound {
                bytes,
                extension: extension.to_owned(),
                rate,
                loudness: loudness(&samples, rate),
                duration,
            })));
        }
    }
    if samples.is_empty() {
        return Err(SoundError::Empty);
    }
    Ok(Sample::Pcm(Arc::new(Pcm::new(samples, decoder.rate()))))
}

/// Writes 16 bit PCM samples as a wav file; for tests, tools and recordings.
pub fn encode_wav(samples: &[i16], channels: u16, rate: u32) -> Vec<u8> {
    let length = (samples.len() * 2) as u32;
    let frame = channels.max(1) * 2;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend(b"RIFF");
    out.extend((36 + length).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(channels.max(1).to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * u32::from(frame)).to_le_bytes());
    out.extend(frame.to_le_bytes());
    out.extend(16_u16.to_le_bytes());
    out.extend(b"data");
    out.extend(length.to_le_bytes());
    out.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn start_samples() {
        assert_eq!(start_sample(0.5, 500), 250);
        assert_eq!(start_sample(0.25, 44100), 11025);
        assert_eq!(start_sample(0.999, 500), 499);
        assert_eq!(start_sample(0.0, 500), 0);
        assert_eq!(start_sample(-0.5, 500), 0);
        assert_eq!(start_sample(f32::NAN, 500), 0);
        assert_eq!(start_sample(1.0, 500), 499);
        assert_eq!(start_sample(1.5, 500), 499);
        assert_eq!(start_sample(1.0, 1), 0);
        assert_eq!(start_sample(0.5, 0), 0);
    }

    #[test]
    fn a_stereo_file_is_mixed_to_mono() {
        let samples: Vec<i16> = (0..2000).flat_map(|i| [i * 3, i]).collect();
        let wav = encode_wav(&samples, 2, 22_050);
        let Sample::Pcm(pcm) = decode(wav.clone(), "wav", 10.0).unwrap() else {
            panic!("expected a short sound")
        };
        assert_eq!((pcm.rate, pcm.samples.len()), (22_050, 2000));
        for (i, s) in pcm.samples.iter().enumerate() {
            assert!((i32::from(*s) - 2 * i as i32).abs() <= 1, "{i}: {s}");
        }
        // the extension lies often enough in the wild
        assert!(decode(wav.clone(), "ogg", 10.0).is_ok());
        let long = decode(wav, "wav", 0.01).unwrap();
        assert!(matches!(long, Sample::Long(ref l) if l.rate == 22_050));
    }

    /// A flac file of silence, whose head doesn't say how long it is, as one written by a pipe.
    fn endless_flac(blocks: u8) -> Vec<u8> {
        let mut file = b"fLaC\x80\0\0\x22".to_vec();
        // blocks of 4096, 8000 Hz, one channel, 16 bits, no count of the samples, no checksum
        file.extend([0x10, 0, 0x10, 0, 0, 0, 0, 0, 0, 0]);
        file.extend([0x01, 0xf4, 0x00, 0xf0, 0, 0, 0, 0]);
        file.extend([0; 16]);
        let sum = |bytes: &[u8], width: u32, polynomial: u32| {
            let top = 1 << (width - 1);
            bytes.iter().fold(0_u32, |mut sum, byte| {
                sum ^= u32::from(*byte) << (width - 8);
                for _ in 0..8 {
                    let carry = sum & top != 0;
                    sum = (sum << 1) & (top * 2 - 1);
                    if carry {
                        sum ^= polynomial;
                    }
                }
                sum
            })
        };
        for number in 0..blocks {
            let mut frame = vec![0xff, 0xf8, 0xc4, 0x08, number];
            frame.push(sum(&frame, 8, 0x07) as u8);
            // a constant 0
            frame.extend([0, 0, 0]);
            let check = sum(&frame, 16, 0x8005) as u16;
            frame.extend(check.to_be_bytes());
            file.extend(frame);
        }
        file
    }

    #[test]
    fn a_long_file_which_does_not_tell_its_length_is_measured() {
        let file = endless_flac(100);
        let decoder = Decoder::new(file.clone().into(), "flac").unwrap();
        assert_eq!(decoder.duration(), None, "its head tells nothing");
        let Sample::Long(long) = decode(file, "flac", 5.0).unwrap() else {
            panic!("expected a long sound")
        };
        assert_eq!(long.duration, Some(100.0 * 4096.0 / 8000.0));
    }

    #[test]
    fn refusals() {
        assert!(matches!(decode(vec![], "wav", 1.0), Err(SoundError::Format(_))));
        assert!(matches!(
            decode(b"certainly not a sound, whatever it says".to_vec(), "ogg", 1.0),
            Err(SoundError::Format(_))
        ));
        assert!(decode(encode_wav(&[], 1, 44_100), "wav", 1.0).is_err());
        assert!(decode(encode_wav(&[1, 2], 1, 3), "wav", 1.0).is_err());
    }

    #[test]
    fn loudness_is_that_of_the_loudest_moment() {
        let mut samples = vec![0; 44_100];
        samples[..4410].fill(16_384);
        assert!((Pcm::new(samples, 44_100).loudness - 0.5).abs() < 1e-3);
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(300))]
        #[test]
        fn damaged_files_never_panic(at in 0_usize..200, value: u8, cut in 0_usize..300, kind in 0_usize..4) {
            let samples: Vec<i16> = (0..100).collect();
            let mut wav = encode_wav(&samples, 1, 8000);
            if let Some(byte) = wav.get_mut(at) { *byte = value; }
            wav.truncate(cut);
            let _ = decode(wav, ["wav", "ogg", "flac", "mp3"][kind], 1.0);
        }

        #[test]
        fn garbage_never_panics(tail in proptest::collection::vec(any::<u8>(), 0..400), kind in 0_usize..4) {
            let head: [&[u8]; 4] = [b"RIFF\x40\0\0\0WAVEfmt ", b"OggS\0\x02", b"fLaC\0\0\0\x22", b"\xff\xfb\x90\x64"];
            let bytes = [head[kind], &tail].concat();
            let _ = decode(bytes, ["wav", "ogg", "flac", "mp3"][kind], 1.0);
        }
    }
}
