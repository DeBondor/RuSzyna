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

use super::arc_settings::ArcSettings;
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
    /// The sparks it throws in a second. `None`: by its strength.
    pub sparks: Option<f32>,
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

/// Strength of the light of the strongest arc, and how far it reaches at most, metres, with the usual settings.
const LIGHT: f32 = 60.0;
const LIGHT_RANGE: f32 = 60.0;

/// Of a flicker, 0 to 1.
fn part(flicker: f32) -> f32 {
    (flicker - 0.55) / 0.45
}

impl ElectricArc {
    pub(crate) fn is_sound(&self) -> bool {
        self.position.is_finite() && self.velocity.is_finite() && self.strength > 0.001
    }

    /// How bright it is now, 0 to 1.
    pub(crate) fn brightness(&self, time: f64, settings: &ArcSettings) -> f32 {
        let least = settings.arc_flicker.clamp(0.0, 1.0);
        self.strength.clamp(0.0, 1.0) * (least + (1.0 - least) * part(flicker(self.id, time)))
    }

    /// Its colour now, linear.
    pub(crate) fn colour(&self, time: f64, settings: &ArcSettings) -> Vec3 {
        let [one, other] = settings.arc_color;
        one.lerp(other, part(flicker(!self.id, time)))
    }

    /// Its light. The renderer lights it by itself.
    pub(crate) fn lamp(&self, time: f64, settings: &ArcSettings) -> Lamp {
        let usual = &ArcSettings::USUAL;
        let light = LIGHT * (settings.arc_light / usual.arc_light).clamp(0.0, 1000.0);
        let most = LIGHT_RANGE * (settings.arc_light_range / usual.arc_light_range).clamp(0.0, 100.0);
        let colour = self.colour(time, settings) * (light * self.brightness(time, settings));
        Lamp {
            position: self.position,
            colour,
            radius: 0.05,
            range: (colour.max_element() / 0.01).sqrt().min(most),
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
    pub fn icing(&self, settings: &ArcSettings) -> f32 {
        const FULL: f32 = 0.004;
        let (start, peak) = (settings.icing_start, settings.icing_peak);
        let [fog_from, fog_full] = settings.icing_fog;
        let icing = if let Some(ice) = self.ice {
            ice / FULL
        } else if self.temperature < start {
            let frost = if self.temperature > peak {
                (start - self.temperature) / (start - peak).max(0.1)
            } else {
                let below = (peak - self.temperature) / settings.icing_cold_span.max(0.1);
                settings.icing_cold_floor.max(1.0 - below)
            };
            let fog = ((fog_from - self.visibility) / (fog_from - fog_full).max(1.0)).clamp(0.0, 1.0);
            let falling = (self.overcast - 1.0).clamp(0.0, 1.0);
            frost * (settings.icing_dry + (1.0 - settings.icing_dry) * fog.max(falling)).clamp(0.0, 1.0)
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
    settings: ArcSettings,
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
            settings: ArcSettings::USUAL,
            scale: 1.0,
        }
    }

    /// With the numbers of an installation.
    #[must_use]
    pub fn with_settings(mut self, settings: ArcSettings) -> Self {
        self.settings = settings;
        self
    }

    /// The numbers it goes by, for [`ParticleInput::arcing`](super::ParticleInput::arcing).
    pub fn settings(&self) -> &ArcSettings {
        &self.settings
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
        let (settings, dice) = (&self.settings, &mut self.dice);
        for strip in strips.iter().filter(|strip| strip.position.is_finite()) {
            let state = self.states.entry(strip.id).or_default();
            let ice = if strip.sheltered { 0.0 } else { icing };
            let strength = follow(state, strip, ice, scale, settings, dice, dt);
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
                state.lasting * settings.sustain_level.clamp(0.0, 1.0) * uniform(dice, 0.2, 1.0)
            } else {
                0.0
            };
            let flash = if state.time > 0.0 { state.strength } else { 0.0 };
            let [always, more] = settings.sparks_rate;
            let flying = if flash > 0.0 { always + more * flash } else { 0.0 };
            let lasting_sparks = if state.seen {
                settings.sustain_sparks * state.lasting
            } else {
                0.0
            };
            let strength = flash.max(lasting);
            if strength > 0.0 {
                self.arcs.push(ElectricArc {
                    id,
                    position: state.position,
                    velocity: state.velocity.as_vec3(),
                    strength,
                    sparks: Some(((flying + lasting_sparks) * scale).max(0.0)),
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

fn uniform(dice: &mut Rng, low: f32, high: f32) -> f32 {
    dice.range(f64::from(low), f64::from(high.max(low))) as f32
}

/// A strip in a step: the first touch, the slide along the wire, the loss of it. Gives the strength of an arc which struck.
fn follow(
    state: &mut State,
    strip: &Strip,
    icing: f32,
    scale: f32,
    settings: &ArcSettings,
    dice: &mut Rng,
    dt: f32,
) -> f32 {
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
            let filter = if strip.filter { settings.touch_filter } else { 0.0 };
            let load = (current as f32 / settings.touch_current.max(1.0)).min(0.4);
            let strength = settings.touch_base + filter + settings.touch_ice * icing + load;
            let strength = strength.clamp(0.0, 1.0);
            let time =
                uniform(dice, settings.touch_duration[0], settings.touch_duration[1]) + 0.08 * strength;
            struck = struck.max(state.ignite(strength, time));
        }
        struck = struck.max(slide(
            state,
            strip,
            icing,
            current as f32,
            scale,
            settings,
            dice,
            dt,
        ));
        state.current = current;
    } else if state.contact {
        // drawn off under load the arc follows the strip until it breaks
        let current = current.max(state.current) as f32;
        if !strip.joined && current >= settings.release_current {
            let strength = (current / settings.release_reference.max(1.0)).clamp(0.25, 1.0);
            let [always, more] = settings.release_duration;
            struck = struck.max(state.ignite(strength, always + more * strength));
        }
        (state.wire, state.supply, state.current) = (None, None, 0.0);
    }
    state.contact = on;
    // back on the wire after the ice let it go isn't the pantograph coming up to it: no flash of the touch
    state.known = !strip.kept_off;
    struck
}

#[expect(clippy::too_many_arguments, reason = "all of a step of a strip")]
fn slide(
    state: &mut State,
    strip: &Strip,
    icing: f32,
    current: f32,
    scale: f32,
    settings: &ArcSettings,
    dice: &mut Rng,
    dt: f32,
) -> f32 {
    let mut struck = 0.0_f32;
    if state.wire != Some(strip.wire) {
        // from one section to another: the strip joins them or parts them
        let other = matches!((state.supply, strip.supply), (Some(a), Some(b)) if a != b);
        if state.wire.is_some() && other && current > settings.section_current {
            let strength = (current / settings.section_reference.max(1.0)).clamp(0.2, 1.0);
            let [least, most] = settings.section_duration;
            struck = state.ignite(strength, uniform(dice, least, most));
        }
        (state.wire, state.supply) = (Some(strip.wire), strip.supply);
    }
    // ice makes the strip jump, the more often the faster it goes and the more current flows; standing it doesn't. Each piece of
    // the wire has its own share of ice: in a cutting, over water, behind trees
    let share = (strip.wire.wrapping_mul(2_654_435_761) >> 8) as f32 / 0xff_ffff as f32;
    let [least, most] = settings.icing_spread;
    let ice = (icing * (least + (most - least) * share)).clamp(0.0, 1.0);
    let speed = state.velocity.length() as f32;
    if speed <= settings.ice_min_speed {
        return struck;
    }
    let (load, pace) = (
        current / settings.ice_current.max(1.0),
        speed / settings.ice_speed.max(1.0),
    );
    if ice > settings.sustain_from && current > 5.0 {
        let level = (ice - settings.sustain_from) / (1.0 - settings.sustain_from).max(0.01);
        let (load, pace) = (load.clamp(0.1, 1.0), pace.clamp(0.2, 1.0));
        state.lasting = (level * (load * pace).sqrt()).clamp(0.0, 1.0);
    }
    if ice > 0.0 {
        let (load, pace) = (load.clamp(0.05, 1.5), pace.min(1.6));
        let rate = settings.ice_rate * ice * pace * load.sqrt() * scale;
        if uniform(dice, 0.0, 1.0) < 1.0 - (-rate * dt).exp() {
            let strength = (uniform(dice, 0.2, 1.0) * load.sqrt() * (0.5 + 0.5 * ice)).clamp(0.05, 1.0);
            let time = uniform(dice, settings.ice_duration[0], settings.ice_duration[1]) * (0.5 + strength);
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
            .icing(&ArcSettings::USUAL)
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
        assert_eq!(known.icing(&ArcSettings::USUAL), 0.5);
    }

    #[test]
    fn the_numbers_of_an_installation_count() {
        let counted = |settings: ArcSettings| {
            let mut arcing = Arcing::new(1).with_settings(settings);
            (0..2000)
                .map(|step| arcing.step(&[on_wire(step, 30.0)], 0.2, DT).len())
                .sum::<usize>()
        };
        let usual = counted(ArcSettings::USUAL);
        let more = counted(ArcSettings {
            ice_rate: 40.0,
            ..ArcSettings::USUAL
        });
        assert!(more > 2 * usual, "{usual} {more}");
        let none = counted(ArcSettings {
            ice_min_speed: 50.0,
            ..ArcSettings::USUAL
        });
        assert_eq!(none, 0);
        let red = ArcSettings {
            arc_color: [Vec3::X; 2],
            arc_light: 20.0,
            arc_light_range: 4.0,
            arc_flicker: 1.0,
            ..ArcSettings::USUAL
        };
        let arc = ElectricArc {
            id: 5,
            position: DVec3::X,
            velocity: Vec3::ZERO,
            strength: 1.0,
            sparks: None,
        };
        let lamp = arc.lamp(1.0, &red);
        assert_eq!((lamp.colour, lamp.range), (Vec3::X * 120.0, 6.0));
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
            sparks: None,
        };
        let lamp = arc.lamp(1.0, &ArcSettings::USUAL);
        assert!(lamp.colour.z > lamp.colour.x && lamp.colour.z > 30.0 && lamp.range > 40.0);
    }
}
