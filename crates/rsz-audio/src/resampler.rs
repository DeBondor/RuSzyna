// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/audiorenderer.cpp (resampler_index, device_attributes)
//! How samples are read between their places, and the sound mixed at a rate of its own on a device of another.

use std::sync::LazyLock;

use crate::dsp::Biquad;
use crate::layout::MAX_CHANNELS;
use crate::voice::cubic;

/// How a sound is read at another pitch or rate than its own (`sound.resampler` of the original): the better, the more it costs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Resampler {
    /// The sample before the place: rough, and with tones of its own.
    Nearest,
    /// Between the two samples around it.
    Linear,
    /// A curve through four.
    #[default]
    Cubic,
    /// Sixteen, weighed so that nearly all of the high tones stay. What comes while it plays, as streams do, is read by the curve.
    Sinc,
}

impl Resampler {
    /// All of them, the cheapest first.
    pub const ALL: [Self; 4] = [Self::Nearest, Self::Linear, Self::Cubic, Self::Sinc];

    /// The name in the settings.
    pub fn name(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Linear => "linear",
            Self::Cubic => "cubic",
            Self::Sinc => "sinc",
        }
    }

    /// By a name from the settings, also one of those the library of the original has ("Cubic Spline", "4-point Gaussian",
    /// "11th order Sinc (fast)"). None for an unknown or an empty one, with which the original leaves it to the library.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        if has(&["sinc"]) {
            Some(Self::Sinc)
        } else if has(&["cubic", "gauss", "spline"]) {
            Some(Self::Cubic)
        } else if has(&["linear"]) {
            Some(Self::Linear)
        } else {
            has(&["nearest", "point"]).then_some(Self::Nearest)
        }
    }

    /// By its place in [`Resampler::ALL`].
    pub(crate) fn numbered(number: u32) -> Self {
        Self::ALL.get(number as usize).copied().unwrap_or_default()
    }

    /// Between the middle two of four samples.
    pub(crate) fn between(self, y: [f32; 4], t: f32) -> f32 {
        match self {
            Self::Nearest => y[1],
            Self::Linear => y[1] + (y[2] - y[1]) * t,
            Self::Cubic | Self::Sinc => cubic(y, t),
        }
    }
}

/// The samples the sinc reads, half of them before the place.
pub(crate) const TAPS: usize = 16;
/// The places between two samples it is worked out for.
const PHASES: usize = 128;

/// The weights of the samples around a place, for each of the phases and the first of the next sample.
static WEIGHTS: LazyLock<Box<[[f32; TAPS]]>> = LazyLock::new(|| {
    let weight = |phase: usize, tap: usize| {
        let away = tap as f64 - (TAPS / 2 - 1) as f64 - phase as f64 / PHASES as f64;
        let turn = std::f64::consts::PI * away;
        let sinc = if away.abs() < 1e-9 { 1.0 } else { turn.sin() / turn };
        // a Blackman window over the whole of it
        let along = (away / (TAPS / 2) as f64).clamp(-1.0, 1.0) * std::f64::consts::PI;
        sinc * (0.42 + 0.5 * along.cos() + 0.08 * (2.0 * along).cos())
    };
    (0..=PHASES)
        .map(|phase| {
            let all: [f64; TAPS] = std::array::from_fn(|tap| weight(phase, tap));
            let sum: f64 = all.iter().sum();
            all.map(|own| (own / sum) as f32)
        })
        .collect()
});

/// Works the weights out ahead, so that the thread of the output finds them ready.
pub(crate) fn prepare() {
    LazyLock::force(&WEIGHTS);
}

/// The value `t` of the way from the eighth of these samples to the ninth.
pub(crate) fn sinc(samples: &[f32; TAPS], t: f32) -> f32 {
    let at = t.clamp(0.0, 1.0) * PHASES as f32;
    let phase = (at as usize).min(PHASES - 1);
    let share = at - phase as f32;
    let (near, far) = (&WEIGHTS[phase], &WEIGHTS[phase + 1]);
    let weights = near
        .iter()
        .zip(far)
        .map(|(near, far)| near + (far - near) * share);
    samples
        .iter()
        .zip(weights)
        .map(|(sample, weight)| sample * weight)
        .sum()
}

/// A frame of all the channels mixed.
pub(crate) type Moment = [f32; MAX_CHANNELS];

/// Takes the sound from the rate it is mixed at to that of the device.
#[derive(Clone, Debug)]
pub(crate) struct Converter {
    /// Frames mixed for one of the device.
    step: f64,
    at: f64,
    window: [Moment; 4],
    /// Against the tones the device can't hold.
    filters: Option<[[Biquad; 2]; MAX_CHANNELS]>,
}

impl Converter {
    pub fn new(from: f32, to: f32) -> Self {
        let section = |q: f32| Biquad::lowpass(from, 0.42 * to, q);
        Self {
            step: f64::from(from) / f64::from(to),
            // the window is filled first
            at: 4.0,
            window: [[0.0; MAX_CHANNELS]; 4],
            filters: (from > to).then(|| [[section(0.54), section(1.31)]; MAX_CHANNELS]),
        }
    }

    /// The next frame for the device, of those which `mixed` gives.
    pub fn next(&mut self, mut mixed: impl FnMut() -> Moment) -> Moment {
        while self.at >= 1.0 {
            let mut moment = mixed();
            for (sample, filters) in moment.iter_mut().zip(self.filters.iter_mut().flatten()) {
                for filter in filters {
                    *sample = filter.process(*sample);
                    filter.settle();
                }
            }
            self.window.rotate_left(1);
            self.window[3] = moment;
            self.at -= 1.0;
        }
        let t = self.at as f32;
        self.at += self.step;
        // the curve may go a little over the peaks the limiter left
        std::array::from_fn(|channel| cubic(self.window.map(|moment| moment[channel]), t).clamp(-1.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_of_the_settings_and_of_the_library() {
        for own in Resampler::ALL {
            assert_eq!(Resampler::from_name(own.name()), Some(own));
            assert_eq!(Resampler::ALL[own as usize], own);
        }
        assert_eq!(Resampler::from_name("Cubic Spline"), Some(Resampler::Cubic));
        assert_eq!(Resampler::from_name("23rd order Sinc"), Some(Resampler::Sinc));
        assert_eq!(Resampler::from_name(""), None);
    }

    /// The largest error of a tone of a third of the rate read between its samples.
    fn error(read: impl Fn(&dyn Fn(isize) -> f32, f32) -> f32) -> f32 {
        let tone = |at: f32| (std::f32::consts::TAU * at / 3.0).sin();
        let mut most = 0.0_f32;
        for index in 0..300 {
            let (whole, t) = (100 + index / 10, (index % 10) as f32 / 10.0);
            let got = read(&|k| tone((whole + k) as f32), t);
            most = most.max((got - tone(whole as f32 + t)).abs());
        }
        most
    }

    #[test]
    fn each_reads_better_than_the_one_before() {
        let of = |own: Resampler| {
            error(|at, t| match own {
                Resampler::Sinc => sinc(&std::array::from_fn(|tap| at(tap as isize - 7)), t),
                _ => own.between([at(-1), at(0), at(1), at(2)], t),
            })
        };
        let errors = Resampler::ALL.map(of);
        assert!(errors.windows(2).all(|two| two[1] < 0.8 * two[0]), "{errors:?}");
        assert!(errors[3] < 0.02, "{errors:?}");
    }
}
