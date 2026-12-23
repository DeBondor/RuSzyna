// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/moths.cpp, shaders/vk14/moths.vert
//! Moths about the lit lamps of the scenery on warm nights. Some of the lamps, always the same ones, have a swarm of ten.

use rsz_core::glam::DVec3;
use rsz_core::math;
use serde::{Deserialize, Serialize};

use super::{CLOCK, Draw, cyclic, mix, winged};
use crate::input::{Season, Sky};
use crate::motion::lerp;
use crate::stance::{Instance, Kind};

const MOTHS: u32 = 10;

/// How many moths there are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MothSettings {
    /// The part of the lamps with a swarm, 0 .. 1.
    pub share: f64,
    /// They are drawn so many metres from the camera, up to 500.
    pub range: f64,
    /// None fly when it is colder, degrees Celsius.
    pub temperature: f64,
    /// The most swarms at a time, up to 200; the nearest ones are kept.
    pub swarms: usize,
}

impl Default for MothSettings {
    fn default() -> Self {
        Self {
            share: 0.4,
            range: 80.0,
            temperature: 8.0,
            swarms: 24,
        }
    }
}

/// A light of the scenery which shines in this frame. Not the signals.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    pub position: DVec3,
    /// Where it shines, of length 1. Only lamps which shine downwards have moths.
    pub direction: DVec3,
}

#[derive(Clone, Copy, Debug)]
struct Swarm {
    position: DVec3,
    away: f64,
    lit: bool,
}

/// The moths at the lamps near the camera.
#[derive(Clone, Debug)]
pub struct Moths {
    settings: MothSettings,
    swarms: Vec<Swarm>,
}

impl Moths {
    pub fn new(settings: MothSettings) -> Self {
        let range = if settings.range.is_finite() {
            settings.range.clamp(0.0, 500.0)
        } else {
            0.0
        };
        let swarms = settings.swarms.min(200);
        Self {
            settings: MothSettings {
                range,
                swarms,
                ..settings
            },
            swarms: Vec::with_capacity(swarms),
        }
    }

    /// Forgets the lamps: another scenery.
    pub fn clear(&mut self) {
        self.swarms.clear();
    }

    /// How many lamps have a swarm now.
    pub fn count(&self) -> usize {
        self.swarms.len()
    }

    /// A frame with the lamps which shine in it.
    pub fn update(&mut self, camera: DVec3, sky: &Sky, lamps: &[Lamp]) {
        let MothSettings {
            share,
            range,
            temperature,
            swarms,
        } = self.settings;
        let warm = sky.season != Season::Winter && sky.temperature >= temperature;
        if !warm || !(share > 0.0 && range > 0.0) || swarms == 0 || !camera.is_finite() {
            self.swarms.clear();
            return;
        }
        for swarm in &mut self.swarms {
            swarm.away = swarm.position.distance(camera);
            swarm.lit = false;
        }
        for lamp in lamps {
            let away = lamp.position.distance(camera);
            if !(away <= range) || lamp.direction.y > -0.5 || place_number(lamp.position) >= share {
                continue;
            }
            // two lights of one lamp don't both get a swarm: the one which came first has it
            if let Some(swarm) = self
                .swarms
                .iter_mut()
                .find(|swarm| swarm.position.distance(lamp.position) < 1.0)
            {
                swarm.lit |= swarm.position.distance(lamp.position) < 0.5;
                continue;
            }
            let swarm = Swarm {
                position: lamp.position,
                away,
                lit: true,
            };
            if self.swarms.len() < swarms {
                self.swarms.push(swarm);
            } else if let Some(farthest) = self.swarms.iter_mut().max_by(|a, b| a.away.total_cmp(&b.away))
                && farthest.away > away
            {
                *farthest = swarm;
            }
        }
        // a swarm shown stays while its lamp is left out of the lights by its distance, not each time the camera passes their range
        self.swarms
            .retain(|swarm| swarm.away <= range.ceil() && (swarm.lit || swarm.away > range * 0.9));
    }

    /// Adds the moths as they are at the time `time`, seconds.
    pub fn show(&self, time: f64, out: &mut Vec<Instance>) {
        let time = time.rem_euclid(CLOCK);
        for swarm in &self.swarms {
            let seed = swarm_seed(swarm.position);
            out.extend((0..MOTHS).map(|index| moth(swarm.position, seed, index, time)));
        }
    }
}

/// A number 0 .. 1 of a place, to half a metre.
fn place_number(position: DVec3) -> f64 {
    let [x, y, z] = position
        .to_array()
        .map(|value| (value * 2.0).floor() as i64 as u64);
    let mut hash = x.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ y.wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ z.wrapping_mul(0x1656_67B1_9E37_79F9);
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    hash ^= hash >> 33;
    (hash >> 11) as f64 / (1_u64 << 53) as f64
}

/// The seed of a swarm, of the whole metres of its place, with the edges away from the round values.
fn swarm_seed(position: DVec3) -> u32 {
    let [x, y, z] = position
        .to_array()
        .map(|value| (value + 0.37).floor() as i64 as u32);
    mix(x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663) ^ z.wrapping_mul(83_492_791))
}

/// A wander along an axis: two sines of their own speeds and a quick dart; its value and how fast it changes.
fn wander(draw: &mut Draw, time: f64, big: f64, small: f64) -> (f64, f64) {
    const DART: f64 = 0.022;
    let [w1, w2, w3] =
        [(4.0, 7.0), (9.0, 13.0), (18.0, 26.0)].map(|(low, high)| cyclic(draw.range(low, high)));
    let [p1, p2, p3] = [(); 3].map(|()| draw.angle());
    let (a1, a2, a3) = (w1 * time + p1, w2 * time + p2, w3 * time + p3);
    (
        big * math::sin(a1) + small * math::sin(a2) + DART * math::sin(a3),
        big * w1 * math::cos(a1) + small * w2 * math::cos(a2) + DART * w3 * math::cos(a3),
    )
}

fn moth(lamp: DVec3, seed: u32, index: u32, time: f64) -> Instance {
    let own = mix(index.wrapping_mul(0x9E37_79B9).wrapping_add(0x632B_E5AB));
    let mut draw = Draw(mix(seed ^ own));
    let pick = draw.unit();
    let kind = if pick < 0.5 {
        0
    } else if pick < 0.85 {
        1
    } else {
        2
    };
    let half_span = draw.range(0.026, 0.032);
    // it circles the lamp a little under it, one way or the other
    let a0 = draw.angle();
    let r0 = draw.range(0.08, 0.28);
    let y0 = draw.range(-0.40, -0.12);
    let speed = draw.range(0.3, 2.5);
    let w0 = cyclic(speed * draw.way());
    let flap = cyclic(std::f64::consts::TAU * draw.range(12.0, 16.0));
    let flap_phase = draw.angle();
    // and wanders about that, quick and jerky
    let x = wander(&mut draw, time, 0.16, 0.08);
    let y = wander(&mut draw, time, 0.11, 0.05);
    let z = wander(&mut draw, time, 0.16, 0.08);
    let around = a0 + w0 * time;
    let (sin, cos) = (math::sin(around), math::cos(around));
    let mut body = DVec3::new(r0 * cos + x.0, y0 + y.0, r0 * sin + z.0);
    let velocity = DVec3::new(-r0 * w0 * sin + x.1, y.1, r0 * w0 * cos + z.1);
    // not into the lamp, nor far off it
    body.y = body.y.min(0.03);
    let across = body.x.hypot(body.z);
    if across > 0.55 {
        body.x *= 0.55 / across;
        body.z *= 0.55 / across;
    }
    let beat = 0.5 + 0.5 * math::sin(flap * time + flap_phase);
    let angle = lerp(-25.0, 65.0, beat).to_radians();
    winged(Kind::Moth(kind), lamp + body, velocity, angle, half_span)
}

#[cfg(test)]
pub(super) fn has_swarm(position: DVec3, share: f64) -> bool {
    place_number(position) < share
}
