// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (RaAnimate, RaPrepare)
//! The lights of the models of a scenery: on, off, flashing, or on when it is dark.

use std::sync::Arc;

use rsz_core::glam::{DVec3, Vec3};
use rsz_model::Kind;
use rsz_model::rig::Animator;
use rsz_render::frame::SubmodelState;

use crate::content::behaviour::Behaviour;
use crate::content::models::{LIGHTS, ModelInfo};

/// A lamp which goes on in the dark does so below this brightness, unless the scenery says another.
const USUAL_DARKNESS: f32 = 0.325;
/// Seconds a flashing light is on, and off.
const HALF: f32 = 0.5;
/// Seconds a light takes to come up and to go out, at most.
const COMES: f32 = 0.25;
const GOES: f32 = 0.45;

/// Whether it is dark enough for the lamps along streets.
pub fn is_dark(around: Around) -> bool {
    around.luminance < USUAL_DARKNESS
}

/// The brightness lamps go by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Around {
    /// Brightness of the scene, about 1.25 at noon.
    pub luminance: f32,
    /// Cover of clouds, over 1 something falls.
    pub overcast: f32,
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The time of the picture, as the renderer gets it, seconds.
    pub time: f64,
    /// The time of the world the lights flash by, [`Scene::moment`](crate::world::scene::Scene::moment).
    pub moment: f64,
}

/// What a light does, by the whole part of its state. The fraction says more, see [`Lights::step`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Off,
    On,
    Blink,
    /// On when it is dark.
    Dark,
    /// The same, but not between one and five at night.
    Home,
    /// Numbers with no meaning leave it dark.
    Unknown,
}

fn mode(state: f32) -> (Mode, f32) {
    let state = if state.is_finite() { state.abs() } else { 0.0 };
    let mode = match state as u32 {
        0 => Mode::Off,
        1 => Mode::On,
        2 => Mode::Blink,
        3 => Mode::Dark,
        4 => Mode::Home,
        _ => Mode::Unknown,
    };
    (mode, state.fract())
}

/// The lights of one model, as they are now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lights {
    level: [f32; LIGHTS],
    /// How far each is in its period, seconds.
    timer: [f64; LIGHTS],
    /// When each was made to flash, for those which flash together with others.
    since: [Option<f64>; LIGHTS],
    /// The moment of the world the timers are at.
    clock: f64,
    /// The part of their periods those begin with which flash from the beginning.
    share: f64,
    begun: bool,
}

impl Default for Lights {
    fn default() -> Self {
        Self {
            level: [1.0; LIGHTS],
            timer: [0.0; LIGHTS],
            since: [None; LIGHTS],
            clock: 0.0,
            share: 0.0,
            begun: false,
        }
    }
}

/// The longest time without a picture of a light which is still one picture after another, seconds.
const MISSED: f64 = 0.1;

/// Whether a light in this state goes on and off by itself.
pub fn flashes(state: f32) -> bool {
    match mode(state) {
        (Mode::Off | Mode::On, fraction) => fraction >= 0.01,
        (mode, _) => mode == Mode::Blink,
    }
}

/// Since when the lights of a model flash, of those which were made to. `old` and `new` are their states, `since` is what it was before.
pub fn flash_since(
    old: &[f32],
    new: &[f32],
    since: Option<&Arc<[Option<f64>]>>,
    moment: f64,
) -> Option<Arc<[Option<f64>]>> {
    let starts = |number: usize| {
        let was = old.get(number).copied().unwrap_or(0.0);
        flashes(new[number]) && !flashes(was)
    };
    if !(0..new.len()).any(starts) {
        return since.cloned();
    }
    let of = |number| {
        let before = since.and_then(|since| since.get(number).copied().flatten());
        if starts(number) { Some(moment) } else { before }
    };
    Some((0..new.len()).map(of).collect())
}

impl Lights {
    /// Those of a model at a place. The same place gives the same moment in every drive, and two lamps side by side don't flash together.
    pub fn at(place: DVec3) -> Self {
        let spread = place.x * 0.618_033_988_7 + place.z * 0.754_877_666_2;
        let share = spread - spread.floor();
        Self {
            share: if share.is_finite() { share } else { 0.0 },
            ..Self::default()
        }
    }

    /// Says when each light was made to flash, if it was: those of a level crossing are switched on at once and flash together,
    /// whichever of them are looked at.
    pub fn switched(&mut self, since: &[Option<f64>]) {
        for (number, at) in since.iter().enumerate().take(LIGHTS) {
            if self.since[number] != *at {
                self.since[number] = *at;
                self.timer[number] = at.map_or(0.0, |at| self.clock - at);
            }
        }
    }

    /// Lets `dt` seconds pass. The fraction of a state means: with 0 how long a quick flash takes, with 1 which part of a second it is
    /// on, with 2 how often it flashes in a second. A negative state flashes in the other half. True if something changed.
    pub fn step(&mut self, states: &[f32], count: usize, gradual: bool, around: Around, dt: f32) -> bool {
        let before = self.level;
        let gradual = gradual && self.begun;
        if !self.begun {
            self.spread(states, count);
        }
        // the timers catch up with the pictures the model wasn't in, and so do the lights
        let elapsed = (around.moment - self.clock).max(0.0);
        self.clock = around.moment;
        let dt = if elapsed - f64::from(dt) > MISSED {
            elapsed as f32
        } else {
            dt
        };
        for number in 0..count.min(LIGHTS) {
            let state = states.get(number).copied().unwrap_or(0.0);
            let (mode, fraction) = mode(state);
            let on = match mode {
                Mode::Dark | Mode::Home => {
                    let limit = if fraction == 0.0 { USUAL_DARKNESS } else { fraction };
                    let brightness = around.luminance - (around.overcast - 1.0).max(0.0);
                    let asleep = mode == Mode::Home && (1..5).contains(&around.hour);
                    // these switch at once
                    self.level[number] = if brightness <= limit && !asleep { 1.0 } else { 0.0 };
                    continue;
                }
                Mode::Unknown => {
                    self.level[number] = 0.0;
                    continue;
                }
                Mode::Off | Mode::On if fraction < 0.01 => mode == Mode::On,
                Mode::Off | Mode::On | Mode::Blink => {
                    let (lit, dark) = periods(mode, fraction);
                    let whole = lit + dark;
                    self.timer[number] = (self.timer[number] + elapsed).rem_euclid(f64::from(whole));
                    let shift = if state > 0.0 { 0.0 } else { 0.5 };
                    (self.timer[number] as f32 + shift).rem_euclid(whole) < lit
                }
            };
            let (lit, dark) = periods(mode, fraction);
            let shorter = lit.min(dark) * 0.95;
            let step = |longest: f32| {
                if gradual {
                    dt / longest.min(shorter).max(1e-4)
                } else {
                    1.0
                }
            };
            let level = &mut self.level[number];
            *level = if on {
                *level + step(COMES)
            } else {
                *level - step(GOES)
            }
            .clamp(0.0, 1.0);
        }
        let changed = !self.begun || self.level != before;
        self.begun = true;
        changed
    }

    /// Those which flash from the beginning begin somewhere in their periods.
    fn spread(&mut self, states: &[f32], count: usize) {
        for (number, state) in states.iter().enumerate().take(count.min(LIGHTS)) {
            if self.since[number].is_none() && flashes(*state) {
                let (mode, fraction) = mode(*state);
                let (lit, dark) = periods(mode, fraction);
                self.timer[number] = self.share * f64::from(lit + dark);
            }
        }
    }

    /// How strongly a light shines, 0 to 1.
    pub fn level(&self, number: usize) -> f32 {
        self.level.get(number).copied().unwrap_or(0.0)
    }

    /// What it comes to for the submodels.
    pub fn states(&self, info: &ModelInfo, colours: &[Option<[f32; 3]>], states: &mut Vec<SubmodelState>) {
        for (number, [on, off]) in info.lights.iter().enumerate().take(info.light_count) {
            let level = self.level(number);
            if let Some(on) = on {
                states.push(SubmodelState {
                    submodel: *on,
                    visible: Some(level > 0.0),
                    ..SubmodelState::default()
                });
                let colour = colours.get(number).copied().flatten().map(Vec3::from);
                if level > 0.0 {
                    shine(info, *on, level, colour, states);
                }
            }
            if let Some(off) = off {
                states.push(SubmodelState {
                    submodel: *off,
                    visible: Some(level < 1.0),
                    ..SubmodelState::default()
                });
            }
        }
        // those which share a mesh show one part or the other, whole, so the two switch over at half of the way
        for (slot, lit, submodel) in &info.shared_lamps {
            states.push(SubmodelState {
                submodel: *submodel,
                visible: Some((self.level(usize::from(*slot)) >= 0.5) == *lit),
                ..SubmodelState::default()
            });
        }
    }
}

impl Lights {
    /// What the variants and the lamps of its components come to, after all else that was said of the submodels. Only for a model which has them.
    pub fn components(
        &self,
        info: &ModelInfo,
        behaviour: &Behaviour,
        animator: &Animator,
        colours: &[Option<[f32; 3]>],
        states: &mut Vec<SubmodelState>,
    ) {
        let level = |slot: u16, state: f32| match usize::from(slot) {
            slot if slot < LIGHTS => self.level(slot),
            _ => f32::from(u8::from(mode(state).0 == Mode::On)),
        };
        let lamps = behaviour.show(animator, &|slot, state| level(slot, state) > 0.0, states);
        for (lamp, parts) in lamps.into_iter().filter(|(lamp, _)| lamp.lit) {
            let given = colours.get(usize::from(lamp.slot)).copied().flatten();
            let colour = given.map(Vec3::from).or(lamp.colour);
            let named = info.lights.get(usize::from(lamp.slot)).and_then(|[on, _]| *on);
            for part in parts.into_iter().filter(|part| Some(*part) != named) {
                let mut own = Vec::new();
                shine(info, part, level(lamp.slot, lamp.state), colour, &mut own);
                for new in own {
                    match states.iter_mut().find(|state| state.submodel == new.submodel) {
                        Some(state) => {
                            (state.emission, state.colour, state.opacity) =
                                (new.emission, new.colour, new.opacity);
                        }
                        None => states.push(new),
                    }
                }
            }
        }
    }
}

/// Seconds a light is on and off, by its mode.
fn periods(mode: Mode, fraction: f32) -> (f32, f32) {
    if fraction < 0.01 {
        return (HALF, HALF);
    }
    match mode {
        Mode::Off => (fraction * 0.5, fraction * 0.5),
        Mode::On => (fraction * 2.0 * HALF, (1.0 - fraction) * 2.0 * HALF),
        Mode::Blink => (0.5 / fraction, 0.5 / fraction),
        _ => (HALF, HALF),
    }
}

/// The points of light in the lit part, with their strength, and all of it with its colour. Its glass and its glow fade with the light: what
/// is seen through, for the renderer leaves the rest whole.
fn shine(info: &ModelInfo, on: u32, level: f32, colour: Option<Vec3>, states: &mut Vec<SubmodelState>) {
    let Some((top, _)) = info.tree.iter().nth(on as usize) else {
        return;
    };
    for id in info.tree.branch(top) {
        let Some(submodel) = info.tree.get(id) else {
            continue;
        };
        let is_light = matches!(submodel.kind, Kind::Light(_));
        let opacity = (!is_light && level < 1.0).then_some(level);
        if !is_light && colour.is_none() && opacity.is_none() {
            continue;
        }
        let number = id.index() as u32;
        let emission = is_light.then_some(level);
        match states.last_mut().filter(|state| state.submodel == number) {
            Some(state) => (state.emission, state.colour, state.opacity) = (emission, colour, opacity),
            None => states.push(SubmodelState {
                submodel: number,
                emission,
                colour,
                opacity,
                ..SubmodelState::default()
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_model::{Light, Model, Submodel};

    const DAY: Around = Around {
        luminance: 1.2,
        overcast: 0.2,
        hour: 12,
        time: 0.0,
        moment: 0.0,
    };

    /// The same a while later.
    fn later(around: Around, seconds: f64) -> Around {
        Around {
            moment: around.moment + seconds,
            ..around
        }
    }

    fn after(state: f32, around: Around, seconds: f32) -> f32 {
        let mut lights = Lights::default();
        let steps = (seconds * 100.0).round() as u32;
        lights.step(&[state], 1, true, around, 0.0);
        for step in 1..=steps {
            lights.step(&[state], 1, true, later(around, 0.01 * f64::from(step)), 0.01);
        }
        lights.level(0)
    }

    #[test]
    fn the_first_look_shows_a_light_as_it_is() {
        assert_eq!(after(0.0, DAY, 0.0), 0.0);
        assert_eq!(after(1.0, DAY, 0.0), 1.0);
    }

    #[test]
    fn a_light_goes_out_gradually_unless_told_otherwise() {
        let mut lights = Lights::default();
        lights.step(&[1.0], 1, true, DAY, 0.0);
        lights.step(&[0.0], 1, true, DAY, 0.1);
        let level = lights.level(0);
        assert!(level > 0.7 && level < 0.8, "{level}: 0.1 s of 0.45 s");
        lights.step(&[0.0], 1, false, DAY, 0.1);
        assert_eq!(lights.level(0), 0.0);
    }

    #[test]
    fn a_light_flashes_once_a_second() {
        let mut lights = Lights::default();
        let mut turns = 0;
        let mut last = true;
        for step in 1..=1000 {
            lights.step(&[2.0], 1, false, later(DAY, 0.01 * f64::from(step)), 0.01);
            let on = lights.level(0) > 0.5;
            turns += u32::from(on != last);
            last = on;
        }
        assert!((19..=21).contains(&turns), "{turns} turns in 10 s");
        // the negative one is on while the other is off
        let mut both = Lights::default();
        for step in 1..=137 {
            both.step(&[2.0, -2.0], 2, false, later(DAY, 0.01 * f64::from(step)), 0.01);
            assert!((both.level(0) - both.level(1)).abs() > 0.5);
        }
    }

    #[test]
    fn a_fraction_of_two_slows_the_flashing() {
        // 0.2 of a hertz: 2.5 s on, 2.5 s off
        assert_eq!(after(2.2, DAY, 2.0), 1.0);
        assert_eq!(after(2.2, DAY, 4.0), 0.0);
        // a quarter of a second in each, in which it comes up as well
        let rises = after(1.25, DAY, 1.1);
        assert!(rises > 0.3 && rises < 0.6, "{rises}");
        assert_eq!(after(1.25, DAY, 1.24), 1.0);
        assert_eq!(after(1.25, DAY, 1.9), 0.0);
    }

    #[test]
    fn some_lights_go_on_in_the_dark() {
        let night = Around {
            luminance: 0.1,
            hour: 22,
            ..DAY
        };
        assert_eq!((after(3.0, DAY, 0.1), after(3.0, night, 0.1)), (0.0, 1.0));
        assert_eq!(after(4.0, night, 0.1), 1.0);
        assert_eq!(after(4.0, Around { hour: 3, ..night }, 0.1), 0.0);
        assert_eq!(
            after(
                3.5,
                Around {
                    luminance: 0.45,
                    ..DAY
                },
                0.1
            ),
            1.0
        );
        // heavy rain makes it darker
        let storm = Around {
            luminance: 1.0,
            overcast: 1.8,
            ..DAY
        };
        assert_eq!(after(3.0, storm, 0.1), 1.0);
    }

    #[test]
    fn lamps_which_share_a_mesh_show_one_part_or_the_other() {
        let info = ModelInfo {
            light_count: 1,
            shared_lamps: vec![(0, true, 7), (0, false, 8)],
            ..ModelInfo::of(&Model::default())
        };
        for (level, lit) in [(0.0, false), (1.0, true)] {
            let mut lights = Lights::default();
            lights.step(&[level], 1, false, DAY, 1.0);
            let mut states = Vec::new();
            lights.states(&info, &[], &mut states);
            let shown: Vec<_> = states
                .iter()
                .map(|state| (state.submodel, state.visible))
                .collect();
            assert_eq!(shown, [(7, Some(lit)), (8, Some(!lit))]);
        }
    }

    #[test]
    fn the_parts_of_a_light_change_places() {
        let mut model = Model::default();
        let on = model.add(None, Submodel::new("Light_On00", Kind::Group));
        model.add(Some(on), Submodel::new("bulb", Kind::Light(Light::default())));
        model.add(None, Submodel::new("Light_Off00", Kind::Group));
        let info = ModelInfo::of(&model);
        let mut lights = Lights::default();
        let states = |lights: &Lights| {
            let mut states = Vec::new();
            lights.states(&info, &[Some([1.0, 0.0, 0.0])], &mut states);
            states
        };
        lights.step(&[1.0], 1, true, DAY, 0.0);
        let lit = states(&lights);
        assert_eq!((lit[0].submodel, lit[0].visible), (0, Some(true)));
        let bulb = lit.iter().find(|state| state.submodel == 1).expect("the bulb");
        assert_eq!((bulb.emission, bulb.colour), (Some(1.0), Some(Vec3::X)));
        assert_eq!(
            lit.last().map(|state| (state.submodel, state.visible)),
            Some((2, Some(false)))
        );
        lights.step(&[0.0], 1, false, DAY, 0.0);
        let dark = states(&lights);
        assert_eq!((dark[0].visible, dark[1].visible), (Some(false), Some(true)));
    }

    /// The turns of a light between two moments, looked at so often in a second.
    fn lit(lights: &mut Lights, moment: f64) -> bool {
        lights.step(&[2.0], 1, false, later(DAY, moment), 0.02);
        lights.level(0) > 0.5
    }

    #[test]
    fn lights_switched_together_flash_together_whichever_are_looked_at() {
        // one is seen all the time, the other comes into view after a while, and both were switched on at 10.3 s
        let since = [Some(10.3)];
        let (mut seen, mut late) = (Lights::at(DVec3::X * 3.3), Lights::at(DVec3::X * 77.7));
        for lights in [&mut seen, &mut late] {
            lights.step(&[0.0], 1, false, later(DAY, 5.0), 0.02);
        }
        seen.switched(&since);
        for step in 0..100 {
            lit(&mut seen, 10.3 + 0.02 * f64::from(step));
        }
        late.switched(&since);
        for step in 0..100 {
            let moment = 20.01 + 0.02 * f64::from(step);
            let on = lit(&mut seen, moment);
            assert_eq!(on, lit(&mut late, moment), "{moment}");
            assert_eq!(on, (moment - 10.3).rem_euclid(1.0) < 0.5, "{moment}");
        }
    }

    #[test]
    fn a_light_is_known_to_flash_since_it_was_made_to() {
        assert!(flash_since(&[0.0, 2.0], &[1.0, 2.0], None, 7.0).is_none());
        let first = flash_since(&[0.0, 2.0], &[2.0, 2.0], None, 7.0).expect("the first flashes");
        assert_eq!(*first, [Some(7.0), None]);
        let kept = flash_since(&[2.0, 2.0], &[-2.0, 2.0], Some(&first), 9.0);
        assert_eq!(kept.as_ref(), Some(&first), "it flashed already");
    }

    #[test]
    fn lights_which_flash_from_the_beginning_dont_flash_together() {
        let firsts: Vec<f64> = (0..8)
            .map(|number| {
                let mut lights = Lights::at(DVec3::new(f64::from(number) * 10.0, 0.0, 4.0));
                let was = lit(&mut lights, 100.0);
                let mut moment = 100.0;
                while lit(&mut lights, moment) == was {
                    moment += 0.02;
                }
                moment
            })
            .collect();
        let differ = firsts.windows(2).filter(|pair| (pair[0] - pair[1]).abs() > 0.03);
        assert!(differ.count() >= 6, "{firsts:?}");
    }

    #[test]
    fn a_light_switched_out_of_sight_is_not_seen_going_out() {
        let mut lights = Lights::default();
        lights.step(&[1.0], 1, true, DAY, 0.02);
        lights.step(&[0.0], 1, true, later(DAY, 60.0), 0.02);
        assert_eq!(lights.level(0), 0.0);
    }

    #[test]
    fn the_glass_of_a_light_fades_with_it() {
        let mut model = Model::default();
        let on = model.add(None, Submodel::new("Light_On00", Kind::Group));
        model.add(Some(on), Submodel::new("glass", Kind::Group));
        let info = ModelInfo::of(&model);
        let opacity = |level| {
            let mut lights = Lights::default();
            lights.level[0] = level;
            let mut states = Vec::new();
            lights.states(&info, &[], &mut states);
            [0, 1].map(|submodel| {
                let state = states.iter().find(|state| state.submodel == submodel);
                state.and_then(|state| state.opacity)
            })
        };
        assert_eq!(opacity(0.4), [Some(0.4); 2]);
        assert_eq!(opacity(1.0), [None; 2], "a light which is on is whole");
    }

    #[test]
    fn nonsense_is_dark() {
        assert_eq!(after(9.0, DAY, 0.2), 0.0);
        assert_eq!(after(f32::NAN, DAY, 0.2), 0.0);
    }
}
