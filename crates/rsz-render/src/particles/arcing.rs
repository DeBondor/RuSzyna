// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_arcing.cpp, world/catenary_arcing.h,
// vehicle/dynamic/update.cpp (pantograph_arcing), rendering/common/arcflicker.h, rendering/common/locallights.cpp
//! Arcs between a pantograph and its wire: when they strike, how they flicker, and their light.
//!
//! [`Arcing`] tells from the contact of the strips with the wires which arcs burn. Whoever knows it already gives the renderer
//! [`ElectricArc`]s of his own. Nothing here acts back on the simulation.

use std::collections::BTreeMap;

use glam::{DVec3, Vec3};
use rsz_core::Rng;

use crate::frame::{Lamp, LampShape};

/// An arc burning now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElectricArc {
    /// The same as long as it burns, and no other's: of the pantograph.
    pub id: u64,
    /// Where the strip meets the wire, in the world.
    pub position: DVec3,
    /// Of the strip, metres per second. The sparks take a part of it along.
    pub velocity: Vec3,
    /// 0 nothing, 1 the strongest. The renderer makes it flicker by itself.
    pub strength: f32,
}

/// How many times a second an arc flickers to another brightness.
const FLICKER_RATE: f64 = 30.0;

/// The share of its brightness an arc has at a moment, 0.55 to 1: the same for its glow and its light, at any frame rate, and
/// it stands still in a pause.
pub fn flicker(id: u64, time: f64) -> f32 {
    let tick = (time * FLICKER_RATE).floor() as i64 as u64;
    let mut value = id ^ tick.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    value ^= value >> 30;
    value = value.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value ^= value >> 27;
    value = value.wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^= value >> 31;
    0.55 + 0.45 * ((value >> 40) as f32 / (1_u32 << 24) as f32)
}

/// Colours an arc changes between: blue and bluish white, linear.
const COLOURS: [Vec3; 2] = [Vec3::new(0.25, 0.4, 1.0), Vec3::new(0.5, 0.62, 1.0)];
/// Strength of the light of the strongest arc, and how far it reaches at most, metres.
const LIGHT: f32 = 60.0;
const LIGHT_RANGE: f32 = 60.0;

impl ElectricArc {
    pub(crate) fn is_sound(&self) -> bool {
        self.position.is_finite() && self.velocity.is_finite() && self.strength > 0.001
    }

    /// How bright it is now, 0 to 1.
    pub(crate) fn brightness(&self, time: f64) -> f32 {
        self.strength.clamp(0.0, 1.0) * flicker(self.id, time)
    }

    /// Its colour now, linear.
    pub(crate) fn colour(&self, time: f64) -> Vec3 {
        COLOURS[0].lerp(COLOURS[1], (flicker(!self.id, time) - 0.55) / 0.45)
    }

    /// Its light. The renderer lights it by itself.
    pub(crate) fn lamp(&self, time: f64) -> Lamp {
        let colour = self.colour(time) * (LIGHT * self.brightness(time));
        Lamp {
            position: self.position,
            colour,
            radius: 0.05,
            range: (colour.max_element() / 0.01).sqrt().min(LIGHT_RANGE),
            shape: LampShape::Point,
            shadows: false,
            beam: 0.0,
        }
    }
}

/// The strip of a pantograph in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Strip {
    /// Of the pantograph, the same in all steps.
    pub id: u64,
    /// Where it meets the wire, or would.
    pub position: DVec3,
    /// It is on a live wire.
    pub touching: bool,
    /// Ice holds it off the wire for a moment.
    pub kept_off: bool,
    /// Another pantograph joined to it on the roof is on the wire: nothing has to be charged at a touch, and the other one takes
    /// the current over when this one leaves.
    pub joined: bool,
    /// The vehicle has converters, whose filter is charged at the first touch.
    pub filter: bool,
    /// Current through it, amperes.
    pub current: f64,
    /// Which piece of the wire it is on.
    pub wire: u32,
    /// What feeds that piece, if it is known.
    pub supply: Option<u32>,
    /// It is in a tunnel, where no ice is.
    pub sheltered: bool,
}

/// What the weather does to the wires.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WireWeather {
    /// Of the air, degrees Celsius.
    pub temperature: f32,
    /// Distance one sees, metres.
    pub visibility: f32,
    /// Cover of clouds; over 1 something falls.
    pub overcast: f32,
    /// The ice on the wires, metres, if the weather knows it.
    pub ice: Option<f32>,
}

impl WireWeather {
    /// How icy the wires are, 0 to 1. Rime and glaze grow from +1 degree down, the most at -3; in a hard frost the air is dry.
    pub fn icing(&self) -> f32 {
        const START: f32 = 1.0;
        const PEAK: f32 = -3.0;
        const COLD_SPAN: f32 = 20.0;
        const COLD_FLOOR: f32 = 0.25;
        const DRY: f32 = 0.25;
        const FULL: f32 = 0.004;
        let icing = if let Some(ice) = self.ice {
            ice / FULL
        } else if self.temperature < START {
            let frost = if self.temperature > PEAK {
                (START - self.temperature) / (START - PEAK)
            } else {
                COLD_FLOOR.max(1.0 - (PEAK - self.temperature) / COLD_SPAN)
            };
            let fog = ((2000.0 - self.visibility) / 1700.0).clamp(0.0, 1.0);
            let falling = (self.overcast - 1.0).clamp(0.0, 1.0);
            frost * (DRY + (1.0 - DRY) * fog.max(falling))
        } else {
            0.0
        };
        if icing.is_finite() {
            icing.clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// An arc which struck in a step, for the sounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Struck {
    /// Of the pantograph.
    pub id: u64,
    /// 0 to 1.
    pub strength: f32,
}

#[derive(Clone, Debug, Default)]
struct State {
    position: DVec3,
    velocity: DVec3,
    wire: Option<u32>,
    supply: Option<u32>,
    /// It was on the wire in the last step, and no ice kept it off.
    contact: bool,
    known: bool,
    /// It was somewhere in a step before.
    placed: bool,
    current: f64,
    /// How long the arc still burns, seconds, and how strong it is.
    time: f32,
    strength: f32,
    /// The weak arc which burns all the time on thick ice.
    lasting: f32,
    seen: bool,
}

impl State {
    fn ignite(&mut self, strength: f32, time: f32) -> f32 {
        let strength = strength.clamp(0.0, 1.0);
        self.strength = self.strength.max(strength);
        self.time = self.time.max(time);
        strength
    }
}

/// Finds out which arcs burn at the pantographs.
#[derive(Clone, Debug)]
pub struct Arcing {
    states: BTreeMap<u64, State>,
    dice: Rng,
    arcs: Vec<ElectricArc>,
    /// What the number of arcs from ice is multiplied by, 0 to 10.
    pub scale: f32,
}

impl Arcing {
    /// Without any arcs yet. The seed is only for the look.
    pub fn new(seed: u64) -> Self {
        Self {
            states: BTreeMap::new(),
            dice: Rng::named(seed, "arcing"),
            arcs: Vec::new(),
            scale: 1.0,
        }
    }

    /// The arcs burning since the last step, for [`ParticleInput::arcs`](super::ParticleInput::arcs).
    pub fn arcs(&self) -> &[ElectricArc] {
        &self.arcs
    }

    /// Goes on by `dt` seconds. `strips` are all pantographs near the camera, `icing` is that of [`WireWeather::icing`]. Tells what
    /// struck.
    pub fn step(&mut self, strips: &[Strip], icing: f32, dt: f32) -> Vec<Struck> {
        let mut struck = Vec::new();
        self.arcs.clear();
        if !(dt > 0.0 && dt.is_finite()) {
            return struck;
        }
        let (scale, icing) = (self.scale.clamp(0.0, 10.0), icing.clamp(0.0, 1.0));
        for strip in strips.iter().filter(|strip| strip.position.is_finite()) {
            let state = self.states.entry(strip.id).or_default();
            let ice = if strip.sheltered { 0.0 } else { icing };
            let strength = follow(state, strip, ice, scale, &mut self.dice, dt);
            if strength > 0.0 {
                struck.push(Struck {
                    id: strip.id,
                    strength,
                });
            }
        }
        for (&id, state) in &mut self.states {
            // on thick ice the arc is weak and flickers more than the flashes
            let lasting = if state.seen {
                state.lasting * LASTING_LEVEL * uniform(&mut self.dice, 0.2, 1.0)
            } else {
                0.0
            };
            let strength = if state.time > 0.0 { state.strength } else { 0.0 }.max(lasting);
            if strength > 0.0 {
                self.arcs.push(ElectricArc {
                    id,
                    position: state.position,
                    velocity: state.velocity.as_vec3(),
                    strength,
                });
            }
            state.time -= dt;
            if state.time <= 0.0 {
                state.strength = 0.0;
            }
        }
        self.states
            .retain(|_, state| std::mem::take(&mut state.seen) || state.time > 0.0);
        struck
    }
}

const LASTING_LEVEL: f32 = 0.3;

fn uniform(dice: &mut Rng, low: f32, high: f32) -> f32 {
    dice.range(f64::from(low), f64::from(high)) as f32
}

/// A strip in a step: the first touch, the slide along the wire, the loss of it. Gives the strength of an arc which struck.
fn follow(state: &mut State, strip: &Strip, icing: f32, scale: f32, dice: &mut Rng, dt: f32) -> f32 {
    let moved = (strip.position - state.position) / f64::from(dt);
    // a strip put elsewhere hasn't gone there
    state.velocity = if state.placed && moved.length() < 150.0 {
        state.velocity.lerp(moved, 0.3)
    } else {
        DVec3::ZERO
    };
    state.position = strip.position;
    (state.seen, state.placed) = (true, true);
    state.lasting = 0.0;
    let current = if strip.current.is_finite() {
        strip.current.abs()
    } else {
        0.0
    };
    let on = strip.touching && !strip.kept_off;
    let mut struck = 0.0_f32;
    if on {
        if !state.contact && !strip.joined && state.known {
            // the wire charges what is behind the pantograph: hardly seen with the breaker open, clearly with a filter
            let filter = if strip.filter { 0.35 } else { 0.0 };
            let strength = 0.08 + filter + 0.45 * icing + (current as f32 / 1500.0).min(0.4);
            let strength = strength.clamp(0.0, 1.0);
            let time = uniform(dice, 0.03, 0.06) + 0.08 * strength;
            struck = struck.max(state.ignite(strength, time));
        }
        struck = struck.max(slide(state, strip, icing, current as f32, scale, dice, dt));
        state.current = current;
    } else if state.contact {
        // drawn off under load the arc follows the strip until it breaks
        let current = current.max(state.current) as f32;
        if !strip.joined && current >= 15.0 {
            let strength = (current / 800.0).clamp(0.25, 1.0);
            struck = struck.max(state.ignite(strength, 0.12 + 0.35 * strength));
        }
        (state.wire, state.supply, state.current) = (None, None, 0.0);
    }
    state.contact = on;
    // back on the wire after the ice let it go isn't the pantograph coming up to it: no flash of the touch
    state.known = !strip.kept_off;
    struck
}

fn slide(
    state: &mut State,
    strip: &Strip,
    icing: f32,
    current: f32,
    scale: f32,
    dice: &mut Rng,
    dt: f32,
) -> f32 {
    let mut struck = 0.0_f32;
    if state.wire != Some(strip.wire) {
        // from one section to another: the strip joins them or parts them
        let other = matches!((state.supply, strip.supply), (Some(a), Some(b)) if a != b);
        if state.wire.is_some() && other && current > 20.0 {
            let strength = (current / 1500.0).clamp(0.2, 1.0);
            struck = state.ignite(strength, uniform(dice, 0.05, 0.15));
        }
        (state.wire, state.supply) = (Some(strip.wire), strip.supply);
    }
    // ice makes the strip jump, the more often the faster it goes and the more current flows; standing it doesn't. Each piece of
    // the wire has its own share of ice: in a cutting, over water, behind trees
    let share = (strip.wire.wrapping_mul(2_654_435_761) >> 8) as f32 / 0xff_ffff as f32;
    let ice = (icing * (0.4 + 1.2 * share)).clamp(0.0, 1.0);
    let speed = state.velocity.length() as f32;
    if speed <= 1.0 {
        return struck;
    }
    if ice > 0.45 && current > 5.0 {
        let level = (ice - 0.45) / 0.55;
        let (load, pace) = ((current / 1000.0).clamp(0.1, 1.0), (speed / 25.0).clamp(0.2, 1.0));
        state.lasting = (level * (load * pace).sqrt()).clamp(0.0, 1.0);
    }
    if ice > 0.0 {
        let (load, pace) = ((current / 1000.0).clamp(0.05, 1.5), (speed / 25.0).min(1.6));
        let rate = 10.0 * ice * pace * load.sqrt() * scale;
        if uniform(dice, 0.0, 1.0) < 1.0 - (-rate * dt).exp() {
            let strength = (uniform(dice, 0.2, 1.0) * load.sqrt() * (0.5 + 0.5 * ice)).clamp(0.05, 1.0);
            let time = uniform(dice, 0.02, 0.12) * (0.5 + strength);
            struck = struck.max(state.ignite(strength, time));
        }
    }
    struck
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 0.01;

    fn on_wire(step: u32, speed: f64) -> Strip {
        Strip {
            id: 7,
            position: DVec3::new(0.0, 5.6, speed * f64::from(step) * f64::from(DT)),
            touching: true,
            current: 900.0,
            wire: 1,
            supply: Some(1),
            ..Strip::default()
        }
    }

    /// Seconds of arcs, and how many struck, in 20 s at 30 m/s.
    fn run(icing: f32, change: impl Fn(&mut Strip, u32)) -> (f32, usize) {
        let mut arcing = Arcing::new(1);
        let (mut burning, mut struck) = (0.0, 0);
        for step in 0..2000 {
            let mut strip = on_wire(step, 30.0);
            change(&mut strip, step);
            struck += arcing.step(&[strip], icing, DT).len();
            burning += DT * arcing.arcs().len() as f32;
        }
        (burning, struck)
    }

    #[test]
    fn a_good_contact_gives_no_arc() {
        assert_eq!(run(0.0, |_, _| {}), (0.0, 0));
        // sections with the same supply don't either, and without a current none does
        assert_eq!(run(0.0, |strip, step| strip.wire = step / 100).1, 0);
        let powerless = |strip: &mut Strip, step: u32| {
            (strip.wire, strip.supply, strip.current) = (step / 100, Some(step / 100), 0.0);
        };
        assert_eq!(run(0.0, powerless).1, 0);
    }

    #[test]
    fn ice_makes_arcs_the_more_the_thicker_it_is() {
        let (some, more) = (run(0.2, |_, _| {}), run(1.0, |_, _| {}));
        assert!(some.1 > 3 && more.1 > 2 * some.1, "{some:?} {more:?}");
        assert!(more.0 > some.0);
        assert_eq!(run(1.0, |strip, _| strip.position = DVec3::ZERO).1, 0, "standing");
        assert_eq!(run(1.0, |strip, _| strip.sheltered = true).1, 0);
    }

    #[test]
    fn a_section_and_the_loss_of_the_wire_under_load_strike_once() {
        let sections = run(0.0, |strip, step| {
            (strip.wire, strip.supply) = (step / 500, Some(step / 500));
        });
        assert_eq!(sections.1, 3);
        let lost = |joined, current| {
            run(0.0, move |strip, step| {
                (strip.joined, strip.current) = (joined, current);
                strip.touching = step < 1000;
            })
        };
        let single = lost(false, 900.0);
        assert_eq!(single.1, 1);
        assert!((0.4..0.55).contains(&single.0), "{}", single.0);
        assert_eq!(lost(true, 900.0).1, 0);
        assert_eq!(lost(false, 5.0).1, 0);
    }

    #[test]
    fn the_first_touch_flashes_and_the_end_of_the_ice_does_not() {
        let mut arcing = Arcing::new(3);
        let up = |step| Strip {
            position: DVec3::Y,
            touching: step > 2,
            current: 0.0,
            ..on_wire(0, 0.0)
        };
        let struck: Vec<_> = (0..10)
            .flat_map(|step| arcing.step(&[up(step)], 0.0, DT))
            .collect();
        assert_eq!(struck.len(), 1);
        assert!((struck[0].strength - 0.08).abs() < 1e-6);
        let mut arcing = Arcing::new(3);
        let iced = |step| Strip {
            kept_off: (3..6).contains(&step),
            current: 0.0,
            ..on_wire(step, 0.0)
        };
        assert_eq!(
            (0..10)
                .map(|step| arcing.step(&[iced(step)], 0.0, DT).len())
                .sum::<usize>(),
            0
        );
        // whoever is no longer there is forgotten
        arcing.step(&[], 0.0, DT);
        assert!(arcing.states.is_empty());
    }

    #[test]
    fn rime_is_thickest_a_little_under_zero_in_damp_air() {
        let icing = |temperature, visibility, overcast| {
            WireWeather {
                temperature,
                visibility,
                overcast,
                ice: None,
            }
            .icing()
        };
        assert_eq!(icing(5.0, 100.0, 1.5), 0.0);
        assert_eq!(icing(-3.0, 200.0, 0.0), 1.0);
        assert!((icing(-3.0, 20_000.0, 0.0) - 0.25).abs() < 1e-6);
        assert!(icing(-25.0, 200.0, 0.0) < 0.3 && icing(-1.0, 200.0, 0.0) == 0.5);
        let known = WireWeather {
            temperature: 20.0,
            visibility: 9000.0,
            overcast: 0.0,
            ice: Some(0.002),
        };
        assert_eq!(known.icing(), 0.5);
    }

    #[test]
    fn it_flickers_thirty_times_a_second() {
        let level = |time: f64| flicker(5, time);
        assert_eq!(level(1.001), level(1.03));
        let mut levels: Vec<f32> = (0..60)
            .map(|tick| level((f64::from(tick) + 0.5) / 30.0))
            .collect();
        assert!(levels.iter().all(|level| (0.55..=1.0).contains(level)));
        levels.sort_by(f32::total_cmp);
        levels.dedup();
        assert!(levels.len() > 55 && levels[59.min(levels.len() - 1)] - levels[0] > 0.35);
        let arc = ElectricArc {
            id: 5,
            position: DVec3::X,
            velocity: Vec3::ZERO,
            strength: 1.0,
        };
        let lamp = arc.lamp(1.0);
        assert!(lamp.colour.z > lamp.colour.x && lamp.colour.z > 30.0 && lamp.range > 40.0);
    }
}
