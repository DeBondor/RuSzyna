// SPDX-License-Identifier: MPL-2.0
//! Where the voices are put: two channels, the speakers around, or the two ears of a head.
//!
//! For headphones the loudest voices have a [`Unit`] of the model of the head each, at the very place they come from. All
//! the others are shared out among a fixed set of directions around the head, the bed, which costs the same for ten of them
//! as for thousands. A voice goes over from the one to the other within some milliseconds.

use crate::dsp::{BLOCK, settle};
use crate::head::{HEAD_RADIUS, Head, Unit, length};
use crate::layout::{MAX_CHANNELS, OutputMode};
use crate::uhj;
use crate::voice::{Bus, FADE, MIXER_TAIL, Sound, Voice};

/// A block of all the channels.
pub(crate) type Channels = [[f32; BLOCK]; MAX_CHANNELS];

/// The voices with a place of their own at the head.
pub(crate) const OWN: usize = 24;
/// The units for them: some more, since one just left has to ring out.
const UNITS: usize = 32;

/// The directions of the bed: eight around, four above them, straight up, straight down, and nowhere.
const RING: usize = 8;
const UPPER: usize = 4;
const ZENITH: usize = RING + UPPER;
const NADIR: usize = ZENITH + 1;
const NOWHERE: usize = NADIR + 1;
const BED: usize = NOWHERE + 1;
/// How high the upper four are, degrees.
const UPPER_HEIGHT: f32 = 45.0;

/// The most of either the channels or the directions.
const PLANES: usize = BED;

/// Seconds in which the direction of a voice goes most of the way to where it is wanted: long enough to make one movement of
/// the places the game sets thirty or sixty times a second.
const TURNING: f32 = 0.025;

/// Where a voice is being played from.
#[derive(Clone, Debug)]
pub(crate) struct Placing {
    /// The direction reached: right, up and ahead, no longer than 1.
    way: [f32; 3],
    /// Nothing of it was heard yet, so there is nothing to go over from.
    fresh: bool,
    /// The volumes on the planes reached.
    feeds: [f32; PLANES],
    /// The unit of its own, and how much of the voice goes there.
    unit: Option<usize>,
    share: f32,
    /// It is among those to have one.
    pub near: bool,
}

impl Default for Placing {
    fn default() -> Self {
        Self {
            way: [0.0; 3],
            fresh: true,
            feeds: [0.0; PLANES],
            unit: None,
            share: 0.0,
            near: false,
        }
    }
}

impl Placing {
    pub fn has_unit(&self) -> bool {
        self.unit.is_some()
    }
}

pub(crate) struct Stage {
    mode: OutputMode,
    rate: f32,
    head: Head,
    planes: [[f32; BLOCK]; PLANES],
    /// What is left of the sounds which broke off.
    tails: [f32; PLANES],
    units: Vec<(Unit, [f32; 3])>,
    bed: Vec<(Unit, [f32; 3])>,
    turning: f32,
    uhj: uhj::Encoder,
}

/// The volumes of the directions of the bed: along the circle and between the circles in proportion. The parts of a sound
/// meet again at the ears, where the low tones add up by amplitude, not by power.
fn share_out(way: [f32; 3], gains: &mut [f32; PLANES]) {
    gains.fill(0.0);
    let placed = length(way);
    if placed < 1e-4 {
        gains[NOWHERE] = 1.0;
        return;
    }
    gains[NOWHERE] = (1.0 - placed).max(0.0);
    let placed = placed.min(1.0);
    let height = (way[1] / length(way)).clamp(-1.0, 1.0).asin().to_degrees();
    let around = way[0].atan2(way[2]) / std::f32::consts::TAU;
    let mut circle = |first: usize, count: usize, gain: f32| {
        let at = around.rem_euclid(1.0) * count as f32;
        let (index, share) = (at as usize, at.fract());
        gains[first + index % count] += gain * (1.0 - share);
        gains[first + (index + 1) % count] += gain * share;
    };
    let (ring, upper, pole) = if height < 0.0 {
        (1.0 + height / 90.0, 0.0, NADIR)
    } else if height < UPPER_HEIGHT {
        (1.0 - height / UPPER_HEIGHT, height / UPPER_HEIGHT, ZENITH)
    } else {
        (0.0, (90.0 - height) / (90.0 - UPPER_HEIGHT), ZENITH)
    };
    circle(0, RING, ring * placed);
    circle(RING, UPPER, upper * placed);
    gains[pole] += (1.0 - ring - upper).max(0.0) * placed;
}

/// The direction of a part of the bed.
fn bed_way(index: usize) -> [f32; 3] {
    let circle = |index: usize, count: usize, height: f32| {
        let (x, z) = (index as f32 / count as f32 * std::f32::consts::TAU).sin_cos();
        let (up, level) = height.to_radians().sin_cos();
        [x * level, up, z * level]
    };
    match index {
        0..RING => circle(index, RING, 0.0),
        RING..ZENITH => circle(index - RING, UPPER, UPPER_HEIGHT),
        ZENITH => [0.0, 1.0, 0.0],
        NADIR => [0.0, -1.0, 0.0],
        _ => [0.0; 3],
    }
}

/// Adds samples at a volume going from one to another.
fn feed(out: &mut [f32; BLOCK], samples: &[f32; BLOCK], from: f32, to: f32) {
    if from == 0.0 && to == 0.0 {
        return;
    }
    let step = (to - from) / BLOCK as f32;
    for (index, (out, sample)) in out.iter_mut().zip(samples).enumerate() {
        *out += sample * (from + step * (index + 1) as f32);
    }
}

impl Stage {
    pub fn new(rate: f32, mode: OutputMode) -> Self {
        let units = |count: usize, way: fn(usize) -> [f32; 3]| {
            (0..count).map(|index| (Unit::new(rate), way(index))).collect()
        };
        Self {
            mode,
            rate,
            head: Head::new(rate, HEAD_RADIUS),
            planes: [[0.0; BLOCK]; PLANES],
            tails: [0.0; PLANES],
            units: units(UNITS, |_| [0.0; 3]),
            bed: units(BED, bed_way),
            turning: 1.0 - (-(BLOCK as f32) / (TURNING * rate)).exp(),
            uhj: uhj::Encoder::default(),
        }
    }

    pub fn mode(&self) -> OutputMode {
        self.mode
    }

    pub fn set_head(&mut self, radius: f32) {
        self.head = Head::new(self.rate, radius);
    }

    /// Goes over to another mode, or starts anew. What sounds at this moment is cut off: the mixer sees to it that nothing
    /// does. The voices have to be placed anew.
    pub fn reset(&mut self, mode: OutputMode) {
        self.mode = mode;
        self.tails.fill(0.0);
        self.planes.as_flattened_mut().fill(0.0);
        self.uhj = uhj::Encoder::default();
        for (unit, _) in self.units.iter_mut().chain(&mut self.bed) {
            unit.reset();
            unit.held = false;
        }
    }

    /// Lets go of what a voice holds, one which isn't heard any more or for now.
    pub fn release(&mut self, voice: &mut Voice) {
        if voice.placing.fresh {
            return;
        }
        if let Some((unit, _)) = voice.placing.unit.and_then(|index| self.units.get_mut(index)) {
            unit.held = false;
        }
        voice.placing = Placing::default();
    }

    /// Adds a block of a voice.
    pub fn place(&mut self, voice: &mut Voice, sound: &Sound) {
        if matches!(self.mode, OutputMode::Stereo | OutputMode::Mono) {
            for side in 0..2 {
                feed(
                    &mut self.planes[side],
                    &sound.samples,
                    sound.from[side],
                    sound.to[side],
                );
                if let Some(last) = sound.ended {
                    self.tails[side] += last * sound.to[side];
                }
            }
            return;
        }
        // the volumes of the two sides are one power shared out; here the direction does that
        let [from, to] = [sound.from, sound.to].map(|sides| sides[0].hypot(sides[1]));
        let mut samples = [0.0; BLOCK];
        feed(&mut samples, &sound.samples, from, to);

        let wanted = voice.control.way.each_ref().map(|part| part.get());
        let size = length(wanted).max(1.0);
        let placing = &mut voice.placing;
        for (way, wanted) in placing.way.iter_mut().zip(wanted) {
            let wanted = wanted / size;
            *way = if placing.fresh {
                wanted
            } else {
                *way + (wanted - *way) * self.turning
            };
            settle(way);
        }
        let mut gains = [0.0; PLANES];
        if self.mode == OutputMode::Headphones {
            share_out(placing.way, &mut gains);
            if placing.near && placing.unit.is_none() {
                placing.unit = self
                    .units
                    .iter()
                    .position(|(unit, _)| !unit.held && unit.is_silent());
                if let Some((unit, _)) = placing.unit.and_then(|index| self.units.get_mut(index)) {
                    unit.reset();
                    unit.held = true;
                    placing.share = if placing.fresh { 1.0 } else { 0.0 };
                }
            }
        } else if self.mode == OutputMode::Uhj {
            // the interface stays in front
            let ahead = voice.bus == Bus::Interface;
            let way = if ahead { [0.0, 0.0, 1.0] } else { placing.way };
            gains[..3].copy_from_slice(&uhj::volumes(way));
        } else {
            self.mode.pan(placing.way, voice.bus, &mut gains[..MAX_CHANNELS]);
        }
        if let Some((unit, way)) = placing.unit.and_then(|index| self.units.get_mut(index)) {
            let before = placing.share;
            placing.share = if placing.near {
                (before + FADE).min(1.0)
            } else {
                (before - FADE).max(0.0)
            };
            feed(&mut unit.input, &samples, before, placing.share);
            *way = placing.way;
            if let Some(last) = sound.ended {
                unit.tail += last * to * placing.share;
            }
            if placing.share <= 0.0 {
                unit.held = false;
                placing.unit = None;
            }
        }
        for (index, gain) in gains.iter().enumerate() {
            let gain = gain * (1.0 - placing.share);
            let before = if placing.fresh { gain } else { placing.feeds[index] };
            feed(&mut self.planes[index], &samples, before, gain);
            placing.feeds[index] = gain;
            if let Some(last) = sound.ended {
                self.tails[index] += last * to * gain;
            }
        }
        placing.fresh = false;
    }

    /// Takes the block all the voices were put into, and empties it for the next one.
    pub fn finish(&mut self) -> Channels {
        for (plane, tail) in self.planes.iter_mut().zip(&mut self.tails) {
            if *tail != 0.0 {
                for sample in plane.iter_mut() {
                    *sample += *tail;
                    *tail *= MIXER_TAIL;
                }
                settle(tail);
            }
        }
        let mut out = [[0.0; BLOCK]; MAX_CHANNELS];
        if self.mode == OutputMode::Headphones {
            for ((unit, _), plane) in self.bed.iter_mut().zip(&self.planes) {
                unit.input = *plane;
            }
            for (unit, way) in self.units.iter_mut().chain(&mut self.bed) {
                unit.process(&self.head, *way, MIXER_TAIL, &mut out);
            }
        } else if self.mode == OutputMode::Uhj {
            let [w, x, y, ..] = &self.planes;
            self.uhj.process([w, x, y], &mut out);
        } else {
            out.copy_from_slice(&self.planes[..MAX_CHANNELS]);
        }
        self.planes.as_flattened_mut().fill(0.0);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bed_has_every_direction_whole_and_without_jumps() {
        for index in 0..BED {
            let mut gains = [0.0; PLANES];
            share_out(bed_way(index), &mut gains);
            assert!((gains[index] - 1.0).abs() < 1e-4, "{index}: {gains:?}");
        }
        let mut random = rsz_core::Rng::named(4, "bed");
        for _ in 0..50_000 {
            let mut draw = || random.range(-1.0, 1.0) as f32;
            let way = [draw(), draw(), draw()];
            let size = length(way).max(1.0);
            let way = way.map(|v| v / size);
            let near = way.map(|v| v + 1e-4);
            let (mut a, mut b) = ([0.0; PLANES], [0.0; PLANES]);
            share_out(way, &mut a);
            share_out(near, &mut b);
            assert!((a.iter().sum::<f32>() - 1.0).abs() < 1e-4, "{way:?} {a:?}");
            assert!(a.iter().all(|gain| *gain >= 0.0));
            // the pole lies where the circles are smallest, and so do the largest changes
            let jump = a.iter().zip(b).fold(0.0_f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(jump < 0.03, "{way:?}: {jump}");
        }
    }
}
