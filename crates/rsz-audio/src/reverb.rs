// SPDX-License-Identifier: MPL-2.0
//! The echo of a tunnel or of a hall: eight delay lines fed back into one another.

use crate::dsp::{BLOCK, settle};

/// What stands around the listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Space {
    /// Open air, no echo.
    #[default]
    Open,
    /// A tunnel: a long, dark echo.
    Tunnel,
    /// The hall of a station or of an engine shed.
    Hall,
    /// Under a bridge or between high walls: a short one.
    Passage,
}

impl Space {
    /// The echo of the space.
    pub fn echo(self) -> Echo {
        let (level, decay, damping) = match self {
            Space::Open => (0.0, 1.0, 0.4),
            Space::Tunnel => (0.5, 2.4, 0.45),
            Space::Hall => (0.35, 3.2, 0.3),
            Space::Passage => (0.3, 0.7, 0.35),
        };
        Echo {
            level,
            decay,
            damping,
        }
    }
}

/// The echo of a space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Echo {
    /// Its volume against that of the sounds, 0 for none.
    pub level: f32,
    /// Seconds until it's 60 dB down.
    pub decay: f32,
    /// How much of the high tones it loses on every pass, 0-1.
    pub damping: f32,
}

const LINES: usize = 8;
/// Lengths of the lines at 48 kHz, primes so that their echoes don't fall together.
const LENGTHS: [usize; LINES] = [1433, 1601, 1867, 2053, 2251, 2399, 2617, 2797];

/// How the lines are put together for each pair of channels: of the even lines for the left and of the odd ones for the
/// right. The rows have nothing in common, and so have the echoes made by them.
const SIGNS: [[f32; LINES - 1]; 3] = [
    [1.0, 0.0, -1.0, 0.0, 1.0, 0.0, -1.0],
    [1.0, 0.0, 1.0, 0.0, -1.0, 0.0, -1.0],
    [1.0, 0.0, -1.0, 0.0, -1.0, 0.0, 1.0],
];

struct Line {
    samples: Vec<f32>,
    at: usize,
    /// Memory of the low-pass in the loop.
    low: f32,
}

pub(crate) struct Reverb {
    lines: [Line; LINES],
    rate: f32,
    level: f32,
    /// Frames for which the lines still hold something worth hearing.
    ringing: usize,
}

impl Reverb {
    pub fn new(rate: f32) -> Self {
        Self {
            lines: LENGTHS.map(|length| Line {
                samples: vec![0.0; ((length as f32 * rate / 48_000.0) as usize).max(1)],
                at: 0,
                low: 0.0,
            }),
            rate,
            level: 0.0,
            ringing: 0,
        }
    }

    /// Adds the echo of `input` to the channels, of which `pairs` names the left and the right ones, up to three of each.
    /// Each has an echo of its own, so that it comes from all around.
    pub fn process(
        &mut self,
        input: &[f32; BLOCK],
        out: &mut [[f32; BLOCK]],
        pairs: &[[usize; 2]],
        echo: Echo,
    ) {
        // moves to another space in about a third of a second
        let speed = 1.0 - (-(BLOCK as f32) / (0.1 * self.rate)).exp();
        let mut end = self.level + (echo.level.clamp(0.0, 1.0) - self.level) * speed;
        settle(&mut end);
        if end < 1e-4 && echo.level <= 0.0 {
            end = 0.0;
        }
        let decay = echo.decay.clamp(0.1, 20.0);
        if self.level > 0.0 || end > 0.0 {
            if input.iter().any(|s| s.abs() > 1e-6) {
                self.ringing = (decay * 1.7 * self.rate) as usize;
            }
        } else if self.ringing > 0 {
            // nobody hears it any more; the next space starts silent
            for line in &mut self.lines {
                line.samples.fill(0.0);
                line.low = 0.0;
            }
            self.ringing = 0;
        }
        if self.ringing == 0 {
            self.level = end;
            return;
        }
        self.ringing = self.ringing.saturating_sub(BLOCK);
        let gains: [f32; LINES] =
            std::array::from_fn(|i| 0.001_f32.powf(self.lines[i].samples.len() as f32 / (decay * self.rate)));
        let damping = echo.damping.clamp(0.0, 0.95);
        let step = (end - self.level) / BLOCK as f32;
        // the power is shared among the pairs
        let volume = 0.35 / (pairs.len().max(1) as f32).sqrt();
        for (index, input) in input.iter().enumerate() {
            let mut heads = [0.0; LINES];
            for (head, line) in heads.iter_mut().zip(&mut self.lines) {
                let sample = line.samples[line.at];
                line.low = sample + (line.low - sample) * damping;
                *head = line.low;
            }
            // Householder: every line gets its own less a quarter of the sum of all, which keeps the energy
            let shared = heads.iter().sum::<f32>() * (2.0 / LINES as f32);
            for ((head, line), gain) in heads.iter().zip(&mut self.lines).zip(gains) {
                line.samples[line.at] = (head - shared) * gain + input;
                line.at += 1;
                if line.at == line.samples.len() {
                    line.at = 0;
                }
            }
            let level = (self.level + step * (index + 1) as f32) * volume;
            for (pair, signs) in pairs.iter().zip(&SIGNS) {
                for (side, channel) in pair.iter().enumerate() {
                    let sum: f32 = signs
                        .iter()
                        .zip(&heads[side..])
                        .map(|(sign, head)| sign * head)
                        .sum();
                    if let Some(out) = out.get_mut(*channel) {
                        out[index] += sum * level;
                    }
                }
            }
        }
        for line in &mut self.lines {
            settle(&mut line.low);
        }
        self.level = end;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn power(out: &[[f32; 2]]) -> f32 {
        out.iter().map(|f| f[0] * f[0] + f[1] * f[1]).sum()
    }

    fn click(echo: Echo, seconds: f32) -> Vec<[f32; 2]> {
        let mut reverb = Reverb::new(48_000.0);
        let mut all = Vec::new();
        for block in 0..(seconds * 750.0) as usize {
            let mut input = [0.0; BLOCK];
            // after the level has settled
            if block == 750 {
                input[0] = 1.0;
            } else {
                input[1] = 1e-7;
            }
            let mut out = [[0.0; BLOCK]; 2];
            reverb.process(&input, &mut out, &[[0, 1]], echo);
            all.extend((0..BLOCK).map(|i| [out[0][i], out[1][i]]));
        }
        all.split_off(48_000)
    }

    #[test]
    fn decays_as_long_as_told() {
        let echo = Echo {
            level: 1.0,
            decay: 1.0,
            damping: 0.0,
        };
        let out = click(echo, 3.0);
        let early = power(&out[4800..9600]);
        let later = power(&out[4800 + 24_000..9600 + 24_000]);
        // half a second is 30 dB
        let drop = 10.0 * (early / later).log10();
        assert!((25.0..35.0).contains(&drop), "{drop}");
        assert!(out.iter().flatten().all(|s| s.is_finite() && s.abs() < 1.0));
    }

    #[test]
    fn the_open_has_no_echo_and_a_tunnel_has() {
        assert_eq!(power(&click(Space::Open.echo(), 2.0)), 0.0);
        assert!(power(&click(Space::Tunnel.echo(), 2.0)) > power(&click(Space::Passage.echo(), 2.0)));
    }

    #[test]
    fn stays_bounded_under_noise() {
        let mut reverb = Reverb::new(44_100.0);
        let mut state = 1_u32;
        let mut peak = 0.0_f32;
        for _ in 0..5000 {
            let input = std::array::from_fn(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                state as f32 / u32::MAX as f32 - 0.5
            });
            let mut out = [[0.0; BLOCK]; 2];
            reverb.process(&input, &mut out, &[[0, 1]], Space::Hall.echo());
            peak = out.iter().flatten().fold(peak, |m, s| m.max(s.abs()));
        }
        assert!(peak > 0.05 && peak < 4.0, "{peak}");
    }

    #[test]
    fn around_the_listener_every_pair_has_an_echo_of_its_own() {
        let pairs = [[0, 1], [4, 5], [6, 7]];
        let mut reverb = Reverb::new(48_000.0);
        let mut sums = [[0.0_f64; 8]; 8];
        let mut random = rsz_core::Rng::named(1, "echo");
        for _ in 0..4000 {
            let input = std::array::from_fn(|_| random.range(-0.5, 0.5) as f32);
            let mut out = [[0.0; BLOCK]; 8];
            reverb.process(&input, &mut out, &pairs, Space::Tunnel.echo());
            for (a, row) in sums.iter_mut().enumerate() {
                for (b, sum) in row.iter_mut().enumerate() {
                    *sum += out[a]
                        .iter()
                        .zip(&out[b])
                        .map(|(x, y)| f64::from(x * y))
                        .sum::<f64>();
                }
            }
        }
        assert_eq!(
            (sums[2][2], sums[3][3]),
            (0.0, 0.0),
            "the centre and the low tones"
        );
        let channels = pairs.as_flattened();
        for a in channels {
            for b in channels.iter().filter(|b| *b != a) {
                let alike = sums[*a][*b] / (sums[*a][*a] * sums[*b][*b]).sqrt();
                assert!(alike.abs() < 0.35, "{a} {b}: {alike}");
            }
        }
    }
}
