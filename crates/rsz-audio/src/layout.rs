// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/audiorenderer.cpp (output_modes)
//! What the sound is mixed for: speakers and where they stand, or headphones.

use crate::voice::Bus;

/// What the sound is mixed for (`sound.outputmode` of the original).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum OutputMode {
    /// What suits the number of the channels of the device: stereo for two, the speakers around for more. Headphones are
    /// not guessed: see [`crate::OutputStatus::headphones`].
    #[default]
    Auto,
    /// Everything from all sides alike.
    Mono,
    /// Two speakers, by volume alone.
    Stereo,
    /// Headphones: the sound reaches the two ears as around a head, see the crate's README.
    Headphones,
    /// Two channels which hold all the sides, for a decoder of UHJ. Not in [`OutputMode::ALL`]: only by its name.
    Uhj,
    /// Four speakers in the corners.
    Quad,
    /// Three in front, two beside and a little behind.
    Surround51,
    /// Three in front, two beside, one behind.
    Surround61,
    /// Three in front, two beside, two behind.
    Surround71,
}

/// The channels mixed at most.
pub(crate) const MAX_CHANNELS: usize = 8;

/// A speaker: its channel and its angle in degrees, 0 ahead and 90 to the right.
type Speaker = (usize, f32);

// in the order of the angles
const QUAD: &[Speaker] = &[(2, -135.0), (0, -45.0), (1, 45.0), (3, 135.0)];
const SURROUND_51: &[Speaker] = &[(4, -110.0), (0, -30.0), (2, 0.0), (1, 30.0), (5, 110.0)];
const SURROUND_61: &[Speaker] = &[(5, -90.0), (0, -30.0), (2, 0.0), (1, 30.0), (6, 90.0), (4, 180.0)];
const SURROUND_71: &[Speaker] = &[
    (4, -150.0),
    (6, -90.0),
    (0, -30.0),
    (2, 0.0),
    (1, 30.0),
    (7, 90.0),
    (5, 150.0),
];

impl OutputMode {
    /// All the modes there are; the mixer knows them by their places here.
    pub(crate) const KNOWN: [Self; 9] = [
        Self::Auto,
        Self::Mono,
        Self::Stereo,
        Self::Headphones,
        Self::Uhj,
        Self::Quad,
        Self::Surround51,
        Self::Surround61,
        Self::Surround71,
    ];

    /// The modes in the order for a list in the settings.
    pub const ALL: [Self; 8] = [
        Self::Auto,
        Self::Mono,
        Self::Stereo,
        Self::Headphones,
        Self::Quad,
        Self::Surround51,
        Self::Surround61,
        Self::Surround71,
    ];

    /// The name in the settings, the same as in the original.
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Mono => "mono",
            Self::Stereo => "stereo",
            Self::Headphones => "headphones",
            Self::Uhj => "uhj",
            Self::Quad => "quad",
            Self::Surround51 => "5.1",
            Self::Surround61 => "6.1",
            Self::Surround71 => "7.1",
        }
    }

    /// The mode of a name in the settings, any the original knows. Its `stereo-basic`, by volume alone, is the stereo here.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = if name == "stereo-basic" { "stereo" } else { name };
        Self::KNOWN.into_iter().find(|mode| mode.name() == name)
    }

    /// How many channels it is mixed into. The fourth of the modes from 5.1 on is that for low tones; it stays silent,
    /// since a receiver takes these out of the others by itself.
    pub(crate) fn channels(self) -> usize {
        match self {
            Self::Auto | Self::Mono | Self::Stereo | Self::Headphones | Self::Uhj => 2,
            Self::Quad => 4,
            Self::Surround51 => 6,
            Self::Surround61 => 7,
            Self::Surround71 => 8,
        }
    }

    /// What this mode comes to on a device of so many channels; never [`OutputMode::Auto`].
    pub(crate) fn on_device(self, channels: usize) -> Self {
        let largest = match channels {
            0 | 1 => Self::Mono,
            2 | 3 | 5 => Self::Stereo,
            4 => Self::Quad,
            6 => Self::Surround51,
            7 => Self::Surround61,
            _ => Self::Surround71,
        };
        match self {
            _ if largest == Self::Mono => Self::Mono,
            Self::Auto => largest,
            // of eight speakers there is none straight behind
            Self::Surround61 if channels >= 8 => Self::Surround71,
            Self::Quad | Self::Surround51 | Self::Surround61 | Self::Surround71
                if self.channels() > largest.channels() =>
            {
                largest
            }
            mode => mode,
        }
    }

    fn speakers(self) -> &'static [Speaker] {
        match self {
            Self::Quad => QUAD,
            Self::Surround51 => SURROUND_51,
            Self::Surround61 => SURROUND_61,
            Self::Surround71 => SURROUND_71,
            Self::Auto | Self::Mono | Self::Stereo | Self::Headphones | Self::Uhj => &[],
        }
    }

    /// The left and right channels the echo is spread over.
    pub(crate) fn pairs(self) -> &'static [[usize; 2]] {
        match self {
            Self::Quad => &[[0, 1], [2, 3]],
            Self::Surround51 => &[[0, 1], [4, 5]],
            Self::Surround61 => &[[0, 1], [5, 6]],
            Self::Surround71 => &[[0, 1], [4, 5], [6, 7]],
            Self::Auto | Self::Mono | Self::Stereo | Self::Headphones | Self::Uhj => &[[0, 1]],
        }
    }

    /// The volumes of the speakers for a sound from `way`: to the right, up and ahead, its length telling how much it has
    /// a side at all. The power is the same everywhere. What has no side comes from all the speakers, but for the
    /// interface, which stays in front.
    pub(crate) fn pan(self, way: [f32; 3], bus: Bus, gains: &mut [f32]) {
        let speakers = self.speakers();
        gains.fill(0.0);
        if bus == Bus::Interface {
            for gain in gains.iter_mut().take(2) {
                *gain = std::f32::consts::FRAC_1_SQRT_2;
            }
            return;
        }
        // a sound from above or below is on no side either
        let level = way[0].hypot(way[2]).min(1.0);
        if level > 1e-4 {
            let angle = way[0].atan2(way[2]).to_degrees();
            // between which two it is; the last pair closes the circle
            let next = speakers
                .iter()
                .position(|(_, speaker)| *speaker > angle)
                .unwrap_or(speakers.len());
            let ring = |index: usize| {
                let count = speakers.len();
                let (channel, at) = speakers[index % count];
                (channel, at + if index >= count { 360.0 } else { 0.0 })
            };
            let ((left, from), (right, to), angle) = if next == 0 {
                (ring(speakers.len() - 1), ring(speakers.len()), angle + 360.0)
            } else {
                (ring(next - 1), ring(next), angle)
            };
            let share = ((angle - from) / (to - from)).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
            gains[left] = share.cos() * level;
            gains[right] = share.sin() * level;
        }
        let around = (1.0 - level) / (speakers.len().max(1) as f32).sqrt();
        for (channel, _) in speakers {
            gains[*channel] += around;
        }
        let power = gains.iter().map(|gain| gain * gain).sum::<f32>().sqrt();
        if power > 0.0 {
            gains.iter_mut().for_each(|gain| *gain /= power);
        }
    }
}

/// In which order a device has the channels of its speakers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChannelOrder {
    /// Front, centre, low tones, back, sides: as in wav files, and on most systems.
    #[default]
    Wave,
    /// Front, back, centre, low tones, sides: ALSA of Linux.
    Alsa,
}

impl ChannelOrder {
    /// For each channel of the mix, the channel of the device it goes to.
    pub(crate) fn seats(self, mode: OutputMode, channels: usize) -> [usize; MAX_CHANNELS] {
        // the places in the order of wav files first
        let mut seats = [0, 1, 2, 3, 4, 5, 6, 7];
        match (mode, channels) {
            // the two behind stand after the centre and the low tones
            (OutputMode::Quad, 6 | 8..) => (seats[2], seats[3]) = (4, 5),
            (OutputMode::Quad, 7) => (seats[2], seats[3]) = (5, 6),
            // the two beside, where there are others behind
            (OutputMode::Surround51, 7) => (seats[4], seats[5]) = (5, 6),
            (OutputMode::Surround51, 8..) => (seats[4], seats[5]) = (6, 7),
            _ => {}
        }
        if self == Self::Alsa && channels >= 6 {
            // with six channels and with eight; seven are rare enough
            for seat in &mut seats {
                *seat = [0, 1, 4, 5, 2, 3, 6, 7][*seat];
            }
        }
        seats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AROUND: [OutputMode; 4] = [
        OutputMode::Quad,
        OutputMode::Surround51,
        OutputMode::Surround61,
        OutputMode::Surround71,
    ];

    fn way(degrees: f32) -> [f32; 3] {
        let (x, z) = degrees.to_radians().sin_cos();
        [x, 0.0, z]
    }

    fn gains(mode: OutputMode, way: [f32; 3]) -> [f32; 8] {
        let mut gains = [9.0; 8];
        mode.pan(way, Bus::Vehicle, &mut gains);
        gains
    }

    #[test]
    fn names() {
        for mode in OutputMode::KNOWN {
            assert_eq!(OutputMode::from_name(mode.name()), Some(mode));
        }
        assert!(
            OutputMode::ALL
                .iter()
                .all(|mode| OutputMode::KNOWN.contains(mode))
        );
        assert_eq!(OutputMode::from_name("uhj"), Some(OutputMode::Uhj));
        assert_eq!(OutputMode::from_name("stereo-basic"), Some(OutputMode::Stereo));
        assert_eq!(OutputMode::from_name("ambisonics"), None);
    }

    #[test]
    fn a_sound_at_a_speaker_comes_from_it_alone() {
        for mode in AROUND {
            for (channel, angle) in mode.speakers() {
                for (index, gain) in gains(mode, way(*angle)).iter().enumerate() {
                    let expected = if index == *channel { 1.0 } else { 0.0 };
                    assert!((gain - expected).abs() < 1e-3, "{mode:?} {angle} {index}: {gain}");
                }
            }
        }
    }

    #[test]
    fn the_power_stays_and_nothing_jumps_all_around() {
        for mode in AROUND {
            let mut before = gains(mode, way(-180.0));
            for step in -1800..=1800 {
                let now = gains(mode, way(step as f32 * 0.1));
                let power: f32 = now.iter().map(|g| g * g).sum();
                assert!((power - 1.0).abs() < 1e-4);
                assert_eq!(
                    now[3] > 0.0,
                    mode == OutputMode::Quad && now[3] > 0.0,
                    "low tones"
                );
                let jump = now
                    .iter()
                    .zip(before)
                    .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
                assert!(jump < 0.02, "{mode:?} {step}: {jump}");
                before = now;
            }
            // over the head and through it
            let mut before = gains(mode, [0.0, 0.0, 1.0]);
            for step in 0..=400 {
                let z = 1.0 - step as f32 / 200.0;
                let now = gains(mode, [0.001, (1.0 - z * z).max(0.0).sqrt(), z]);
                let jump = now
                    .iter()
                    .zip(before)
                    .fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
                assert!(jump < 0.15, "{mode:?} {z}: {jump}");
                before = now;
            }
            let nowhere = gains(mode, [0.0; 3]);
            let level = 1.0 / (mode.speakers().len() as f32).sqrt();
            assert!(
                mode.speakers()
                    .iter()
                    .all(|(c, _)| (nowhere[*c] - level).abs() < 1e-6)
            );
        }
    }

    #[test]
    fn the_device_decides_what_is_possible() {
        use OutputMode::*;
        for (channels, auto, best) in [
            (1, Mono, Mono),
            (2, Stereo, Stereo),
            (4, Quad, Quad),
            (6, Surround51, Surround51),
            (7, Surround61, Surround61),
            (8, Surround71, Surround71),
            (16, Surround71, Surround71),
        ] {
            assert_eq!(Auto.on_device(channels), auto);
            assert_eq!(Surround71.on_device(channels), best);
        }
        assert_eq!(Headphones.on_device(8), Headphones);
        assert_eq!(Stereo.on_device(8), Stereo);
        assert_eq!(Quad.on_device(8), Quad);
        assert_eq!(Surround61.on_device(8), Surround71);
        assert_eq!(Headphones.on_device(1), Mono);
    }

    #[test]
    fn channels_find_their_speakers() {
        let seats = |order: ChannelOrder, mode: OutputMode, channels| {
            order.seats(mode, channels)[..mode.channels()].to_vec()
        };
        use ChannelOrder::*;
        assert_eq!(seats(Wave, OutputMode::Quad, 4), [0, 1, 2, 3]);
        assert_eq!(seats(Wave, OutputMode::Quad, 6), [0, 1, 4, 5]);
        assert_eq!(seats(Wave, OutputMode::Surround51, 8), [0, 1, 2, 3, 6, 7]);
        assert_eq!(seats(Alsa, OutputMode::Quad, 4), [0, 1, 2, 3]);
        assert_eq!(seats(Alsa, OutputMode::Quad, 6), [0, 1, 2, 3]);
        assert_eq!(seats(Alsa, OutputMode::Surround71, 8), [0, 1, 4, 5, 2, 3, 6, 7]);
        for order in [Wave, Alsa] {
            for channels in 2..12 {
                for mode in OutputMode::ALL {
                    let mode = mode.on_device(channels);
                    let mut seats = seats(order, mode, channels);
                    assert!(seats.iter().all(|seat| *seat < channels), "{mode:?} {channels}");
                    seats.sort_unstable();
                    seats.dedup();
                    assert_eq!(seats.len(), mode.channels());
                }
            }
        }
    }
}
