// SPDX-License-Identifier: MPL-2.0
//! What is heard of somebody on foot: each foot as it comes down, by what is under it, a jump and its landing, the rungs of a ladder,
//! and the clothes of who pulls themselves up or sits down. The same for the player and for the others.

use std::collections::HashMap;

use rsz_audio::{Audio, Placement, Play, SampleId, SourceId, SourceSetup};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, Rng, VehicleId};
use rsz_walk::Avatar;

use super::recorded;
use crate::content::footing::Floor;
use crate::world::scene::{Scene, VehicleModel, WeatherScene};

/// Steps are heard so far \[m\]. Within a sixteenth of it, from the feet to the ears of a person, they lose nothing.
pub const RANGE: f32 = 28.0;
/// More of them at once aren't told apart.
const MOST: usize = 24;
/// From so much snow on one treads in it and not on what is below, metres.
const SNOW: f32 = 0.02;
/// From so much water on a hard floor a sole splashes, 0 to 1.
const WET: f32 = 0.5;
/// How much later in a pair of steps the foot of a runner comes down than that of somebody walking: they are in the air before it.
const FLIGHT: f64 = 0.08;
/// Who comes down more slowly than this only went down a step, m/s.
const SOFT: f64 = 1.0;
/// A landing at this speed is as loud as they get, m/s.
const HARD: f64 = 7.5;
/// The feet are so far to the side of the middle, metres.
const ASIDE: f64 = 0.12;

/// What a foot comes down on, as one hears it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Underfoot {
    /// Bare ground.
    Earth,
    /// Grass, leaves.
    Grass,
    /// Ballast, gravel.
    Gravel,
    /// Concrete, slabs, asphalt.
    Stone,
    /// The same after rain.
    Wet,
    /// Planks, sleepers.
    Wood,
    /// Sheets, gratings, rungs.
    Metal,
    /// Snow which lies.
    Snow,
    /// The floor of a cab or a coach: rubber, linoleum.
    Rubber,
}

/// A way to come down on it, or to leave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Fall {
    /// A foot of somebody walking.
    Walk,
    /// A foot of a runner.
    Run,
    /// Both feet after a jump or a fall.
    Land,
    /// Both feet push off.
    Push,
}

impl Underfoot {
    /// All of them.
    pub const ALL: [Self; 9] = [
        Self::Earth,
        Self::Grass,
        Self::Gravel,
        Self::Stone,
        Self::Wet,
        Self::Wood,
        Self::Metal,
        Self::Snow,
        Self::Rubber,
    ];

    /// Out in the world, by the floor and what the weather put on it.
    pub fn outside(floor: Floor, weather: &WeatherScene) -> Self {
        match floor {
            Floor::Wood => Self::Wood,
            Floor::Metal => Self::Metal,
            _ if weather.snow_depth >= SNOW => Self::Snow,
            Floor::Stone if weather.wetness > WET => Self::Wet,
            Floor::Stone => Self::Stone,
            Floor::Earth => Self::Earth,
            Floor::Grass => Self::Grass,
            Floor::Gravel => Self::Gravel,
        }
    }

    /// In or on a vehicle: a wagon without a room has a floor of sheets.
    pub fn aboard(has_room: bool) -> Self {
        if has_room { Self::Rubber } else { Self::Metal }
    }

    /// The recordings of it. Only some floors have a sound of their own for pushing off.
    pub fn set(self, fall: Fall) -> Option<String> {
        let floor = match self {
            Self::Earth => "earth",
            Self::Grass => "grass",
            Self::Gravel => "gravel",
            Self::Stone => "stone",
            Self::Wet => "wet",
            Self::Wood => "wood",
            Self::Metal => "metal",
            Self::Snow => "snow",
            Self::Rubber => "rubber",
        };
        let fall = match fall {
            Fall::Walk => "walk",
            Fall::Run => "run",
            Fall::Land => "land",
            Fall::Push if matches!(self, Self::Earth | Self::Gravel) => "push",
            Fall::Push => return None,
        };
        Some(format!("{floor}_{fall}"))
    }

    /// How loud it is beside the others. All recordings are as loud, and the floors aren't.
    fn loudness(self) -> f32 {
        match self {
            Self::Gravel | Self::Metal => 1.0,
            Self::Wood | Self::Stone | Self::Wet => 0.8,
            Self::Snow | Self::Earth => 0.65,
            Self::Grass => 0.55,
            Self::Rubber => 0.5,
        }
    }
}

/// Which foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Foot {
    /// The left one.
    Left,
    /// The right one.
    Right,
}

/// Something of a person which is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tread {
    /// A foot comes down, of who runs so much and bends so much.
    Step(Foot, f64, f64),
    /// A foot or a hand comes onto a rung.
    Rung(Foot),
}

/// Watches the legs of a person for the moments their feet come down.
#[derive(Clone, Copy, Debug, Default)]
pub struct Gait {
    phase: f64,
    rung: f64,
    /// The foot which came down last, while they walk: the other one is next.
    last: Option<Foot>,
    side: bool,
}

impl Gait {
    /// Goes on to how the person moves now.
    pub fn follow(&mut self, avatar: &Avatar) -> Option<Tread> {
        let phase = avatar.phase.rem_euclid(1.0);
        let before = std::mem::replace(&mut self.phase, phase);
        let rung = avatar.rung.rem_euclid(1.0);
        let rung_before = std::mem::replace(&mut self.rung, rung);
        if avatar.ladder > 0.5 {
            self.last = None;
            // from the end of the way between two rungs to its beginning, or back
            if (rung - rung_before).abs() <= 0.5 {
                return None;
            }
            self.side = !self.side;
            let foot = if self.side { Foot::Left } else { Foot::Right };
            return Some(Tread::Rung(foot));
        }
        let steps = avatar.walk.max(avatar.run) > 0.3;
        if !steps || avatar.air > 0.3 || avatar.sit > 0.3 || avatar.climb > 0.3 {
            self.last = None;
            return None;
        }
        let run = avatar.run.clamp(0.0, 1.0);
        // the left heel comes down at 0, the right one half a turn later
        let half = |phase: f64| (phase - FLIGHT * run).rem_euclid(1.0) >= 0.5;
        let (was, is) = (half(before), half(phase));
        if was == is {
            return None;
        }
        // backwards, too: there the right toe is what comes down where the left heel would
        let foot = if is { Foot::Right } else { Foot::Left };
        if self.last == Some(foot) {
            // the moment moved with the speed, and came twice
            return None;
        }
        self.last = Some(foot);
        Some(Tread::Step(foot, run, avatar.bend.clamp(0.0, 1.0)))
    }
}

/// Where somebody stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    /// What the place is in.
    pub frame: Frame,
    /// The feet, in it.
    pub feet: DVec3,
    /// Where they face, in it.
    pub yaw: f64,
    /// What is under them.
    pub on: Underfoot,
}

impl Stand {
    /// By the scene, with the floor of the world below them, if it is known.
    pub fn new(scene: &Scene, frame: Frame, feet: DVec3, yaw: f64, floor: Option<Floor>) -> Self {
        let is_room = |model: &VehicleModel| matches!(model, VehicleModel::Interior | VehicleModel::Cab(_));
        let has_room = |id: VehicleId| {
            let vehicle = scene.vehicle(id);
            vehicle.is_none_or(|own| own.kind.models.iter().any(|(model, _)| is_room(model)))
        };
        let on = match frame {
            Frame::World => Underfoot::outside(floor.unwrap_or_default(), &scene.weather),
            Frame::Vehicle(id) => Underfoot::aboard(has_room(id)),
        };
        Self { frame, feet, yaw, on }
    }

    /// The source of a sound of a foot, or of both.
    fn source(&self, audio: &Audio, scene: &Scene, foot: Option<Foot>) -> Option<SourceSetup> {
        let aside = match foot {
            Some(Foot::Left) => ASIDE,
            Some(Foot::Right) => -ASIDE,
            None => 0.0,
        };
        let (sin, cos) = (rsz_core::math::sin(self.yaw), rsz_core::math::cos(self.yaw));
        let place = self.feet + DVec3::new(cos, 0.0, -sin) * aside;
        let setup = match self.frame {
            // it goes along with the vehicle, and its walls are around it
            Frame::Vehicle(id) if audio.carrier_position(id).is_some() => SourceSetup {
                owner: Some(id),
                offset: place,
                range: RANGE,
                placement: match self.on {
                    Underfoot::Rubber => Placement::Internal,
                    _ => Placement::External,
                },
                ..SourceSetup::default()
            },
            frame => SourceSetup::at(scene.pose(frame)?.to_parent(place), RANGE),
        };
        Some(SourceSetup {
            bus: Some(rsz_audio::Bus::Environment),
            ..setup
        })
    }
}

/// Plays them, and never the same one twice in a row.
pub struct Footfalls {
    sets: HashMap<String, Set>,
    sounding: Vec<SourceId>,
    rng: Rng,
}

struct Set {
    samples: Vec<SampleId>,
    last: Option<usize>,
}

impl Default for Footfalls {
    fn default() -> Self {
        Self {
            sets: HashMap::new(),
            sounding: Vec::new(),
            rng: Rng::named(0, "footfalls"),
        }
    }
}

impl Footfalls {
    /// Has the steps of all floors decoded before the first one is needed.
    pub fn prepare(&mut self, audio: &mut Audio) {
        for floor in Underfoot::ALL {
            for fall in [Fall::Walk, Fall::Run, Fall::Land, Fall::Push] {
                if let Some(set) = floor.set(fall) {
                    self.set(audio, &set);
                }
            }
        }
        self.set(audio, "cloth");
    }

    fn set(&mut self, audio: &mut Audio, name: &str) -> &mut Set {
        self.sets.entry(name.to_owned()).or_insert_with(|| Set {
            samples: recorded::samples(audio.bank(), name),
            last: None,
        })
    }

    /// Another one of a set than the last time.
    fn next(&mut self, audio: &mut Audio, name: &str) -> Option<SampleId> {
        let turn = self.rng.unit();
        let set = self.set(audio, name);
        let count = set.samples.len();
        let others = if set.last.is_some() {
            count.saturating_sub(1).max(1)
        } else {
            count
        };
        let mut number = ((turn * others as f64) as usize).min(others.saturating_sub(1));
        if count > 1 && set.last.is_some_and(|last| number >= last) {
            number += 1;
        }
        set.last = Some(number);
        set.samples.get(number).copied()
    }

    /// Lets go of what has ended.
    pub fn clear(&mut self, audio: &mut Audio) {
        self.sounding.retain(|source| {
            let plays = audio.is_playing(*source);
            if !plays {
                audio.remove(*source);
            }
            plays
        });
    }

    fn play(&mut self, audio: &mut Audio, set: &str, setup: SourceSetup, gain: f32, pitch: f32) {
        if self.sounding.len() >= MOST {
            return;
        }
        let Some(sample) = self.next(audio, set) else {
            return;
        };
        // each source has a pitch a little of its own already
        let varied = 1.0 + self.rng.range(-0.14, 0.14) as f32;
        let source = audio.add_sample(sample, setup);
        audio.set_gain(source, gain * varied);
        audio.set_pitch(source, pitch);
        audio.play(source, Play::ONCE);
        self.sounding.push(source);
    }

    /// A foot came down.
    pub fn tread(&mut self, audio: &mut Audio, scene: &Scene, stand: &Stand, tread: Tread) {
        let (on, fall, foot, gain) = match tread {
            Tread::Step(foot, run, bend) => {
                let fall = if run > 0.5 { Fall::Run } else { Fall::Walk };
                // who bends sneaks
                let gain = (0.5 + 0.4 * run) * (1.0 - 0.65 * bend);
                (stand.on, fall, foot, gain as f32)
            }
            Tread::Rung(foot) => (Underfoot::Metal, Fall::Walk, foot, 0.32),
        };
        // nobody has two feet alike
        let pitch = if foot == Foot::Left { 1.01 } else { 0.99 };
        if let (Some(set), Some(setup)) = (on.set(fall), stand.source(audio, scene, Some(foot))) {
            self.play(audio, &set, setup, gain * on.loudness(), pitch);
        }
    }

    /// Somebody jumps up.
    pub fn jump(&mut self, audio: &mut Audio, scene: &Scene, stand: &Stand) {
        self.cloth(audio, scene, stand, 0.3);
        let set = stand.on.set(Fall::Push);
        if let (Some(set), Some(setup)) = (set, stand.source(audio, scene, None)) {
            self.play(audio, &set, setup, 0.5 * stand.on.loudness(), 1.0);
        }
    }

    /// Somebody came down with both feet at a speed, m/s: the faster, the louder and the deeper.
    pub fn land(&mut self, audio: &mut Audio, scene: &Scene, stand: &Stand, speed: f64) {
        let Some(gain) = landing(speed) else { return };
        let set = stand.on.set(Fall::Land);
        if let (Some(set), Some(setup)) = (set, stand.source(audio, scene, None)) {
            let pitch = 1.03 - 0.12 * gain;
            self.play(
                audio,
                &set,
                setup,
                gain * (0.4 + 0.6 * stand.on.loudness()),
                pitch,
            );
        }
    }

    /// The clothes of somebody who moves more than by walking.
    pub fn cloth(&mut self, audio: &mut Audio, scene: &Scene, stand: &Stand, gain: f32) {
        if let Some(setup) = stand.source(audio, scene, None) {
            self.play(audio, "cloth", setup, gain, 1.0);
        }
    }

    /// How many sound now.
    pub fn count(&self) -> usize {
        self.sounding.len()
    }
}

/// How loud a landing at a speed is, m/s. None for one which isn't heard.
fn landing(speed: f64) -> Option<f32> {
    let hard = ((speed - SOFT) / (HARD - SOFT)).clamp(0.0, 1.0);
    (speed > SOFT).then_some((0.55 + 0.45 * hard) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_render::avatar::motion;

    fn walking(run: f64) -> Avatar {
        let mut avatar = crate::world::walking::Walking::new(DVec3::ZERO, 0.0)
            .show(0.0)
            .expect("the player")
            .avatar;
        (avatar.walk, avatar.run) = (1.0, run);
        avatar
    }

    /// The phases at which the feet come down in two pairs of steps.
    fn falls(run: f64, step: f64) -> Vec<(Foot, f64)> {
        let (mut gait, mut avatar) = (Gait::default(), walking(run));
        let mut all = Vec::new();
        for turn in 0..=(2.0 / step.abs()) as i32 {
            avatar.phase = 0.25 + f64::from(turn) * step;
            if let Some(Tread::Step(foot, ..)) = gait.follow(&avatar) {
                all.push((foot, avatar.phase));
            }
        }
        // the first look only finds out where the legs are
        all.into_iter()
            .filter(|(_, phase)| (phase - 0.25).abs() > 1e-9)
            .collect()
    }

    #[test]
    fn a_foot_is_heard_as_it_comes_down() {
        use Foot::{Left, Right};
        let feet = |all: &[(Foot, f64)]| all.iter().map(|(foot, _)| *foot).collect::<Vec<_>>();
        let walk = falls(0.0, 0.01);
        assert_eq!(feet(&walk), [Right, Left, Right, Left]);
        for ((_, phase), due) in walk.iter().zip([0.5, 1.0, 1.5, 2.0]) {
            assert!((0.0..0.011).contains(&(phase - due)), "{phase} for {due}");
        }
        assert_eq!(feet(&falls(0.0, -0.01)), [Right, Left, Right, Left]);
        // a runner's foot comes to the ground there in the picture: above it before, on it after
        for (foot, phase) in falls(1.0, 0.01) {
            let height = |phase: f64| motion::run(phase.rem_euclid(1.0) as f32).sole_height();
            assert!(height(phase - 0.05) > 0.012, "{foot:?}: {}", height(phase - 0.05));
            assert!(height(phase) < 0.012, "{foot:?}: {}", height(phase));
            assert!(height(phase + 0.02) < 0.003, "{foot:?}: {}", height(phase + 0.02));
        }
        assert_eq!(falls(1.0, 0.01).len(), 4);
    }

    #[test]
    fn who_sets_off_running_steps_with_one_foot_after_the_other() {
        let (mut gait, mut avatar) = (Gait::default(), walking(0.0));
        let mut last = None;
        for turn in 0..4000 {
            avatar.phase = f64::from(turn) * 0.004;
            avatar.run = 0.5 - 0.5 * (f64::from(turn) * 0.011).cos();
            if let Some(Tread::Step(foot, ..)) = gait.follow(&avatar) {
                assert_ne!(last, Some(foot), "at {}", avatar.phase);
                last = Some(foot);
            }
        }
        assert!(last.is_some());
    }

    #[test]
    fn nobody_steps_in_the_air_on_a_seat_or_standing() {
        let count = |change: &dyn Fn(&mut Avatar)| {
            let (mut gait, mut avatar) = (Gait::default(), walking(0.0));
            change(&mut avatar);
            (0..200)
                .filter(|turn| {
                    avatar.phase = f64::from(*turn) * 0.02;
                    avatar.rung = f64::from(*turn) * 0.02;
                    gait.follow(&avatar).is_some()
                })
                .count()
        };
        assert!(count(&|_| {}) >= 7);
        assert_eq!(count(&|avatar| avatar.air = 1.0), 0);
        assert_eq!(count(&|avatar| avatar.sit = 1.0), 0);
        assert_eq!(count(&|avatar| avatar.climb = 1.0), 0);
        assert_eq!(count(&|avatar| avatar.walk = 0.0), 0);
        // a rung for each turn of the way between two
        assert_eq!(count(&|avatar| avatar.ladder = 1.0), 3);
    }

    #[test]
    fn the_weather_lies_on_the_floor() {
        let mut weather = WeatherScene::default();
        let on = |floor, weather: &WeatherScene| Underfoot::outside(floor, weather);
        assert_eq!(on(Floor::Stone, &weather), Underfoot::Stone);
        weather.wetness = 1.0;
        assert_eq!(on(Floor::Stone, &weather), Underfoot::Wet);
        assert_eq!(on(Floor::Gravel, &weather), Underfoot::Gravel);
        weather.snow_depth = 0.05;
        for floor in [Floor::Stone, Floor::Gravel, Floor::Grass, Floor::Earth] {
            assert_eq!(on(floor, &weather), Underfoot::Snow);
        }
        assert_eq!(on(Floor::Metal, &weather), Underfoot::Metal);
        assert_eq!(Underfoot::aboard(true), Underfoot::Rubber);
        assert_eq!(Underfoot::aboard(false), Underfoot::Metal);
    }

    #[test]
    fn a_landing_from_higher_is_louder() {
        assert_eq!(landing(0.8), None);
        let all = [1.5, 2.6, 4.0, 6.0, 7.5].map(|speed| landing(speed).expect("heard"));
        assert!(all.windows(2).all(|two| two[1] > two[0]), "{all:?}");
        assert_eq!(landing(20.0), Some(1.0));
    }

    #[test]
    fn no_recording_comes_twice_in_a_row() {
        let mut sound = crate::sound::Sound::new(None);
        let mut falls = Footfalls::default();
        for floor in Underfoot::ALL {
            for fall in [Fall::Walk, Fall::Run, Fall::Land] {
                let set = floor.set(fall).expect("a set");
                let mut last = None;
                let mut heard = std::collections::HashSet::new();
                for _ in 0..300 {
                    let next = falls.next(&mut sound.audio, &set);
                    assert!(next.is_some() && next != last, "{set}");
                    heard.insert(next);
                    last = next;
                }
                assert_eq!(heard.len(), falls.sets[&set].samples.len(), "{set}");
            }
        }
    }
}
