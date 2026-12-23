// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/ravens.cpp, world/ravens.h
//! Loose flocks of ravens which cross the sky ahead of the train, mostly slantwise and going away from it, and don't care about it.

use rsz_core::glam::DVec3;
use rsz_core::{Rng, math};
use serde::{Deserialize, Serialize};

use super::Air;
use crate::input::{Place, Switches, Way};
use crate::motion::{left_of, lerp, turned};
use crate::stance::{Clip, Instance, Kind, Stance, yaw_of};

/// At this moment of a beat (there are two in the clip) the wings are where the glide holds them, so that one follows the other there.
const GLIDE_POSE: f64 = 4.16 / 60.0;
const BEAT: f64 = 20.0 / 60.0;
// beating for so long, then gliding for so long, seconds; and how many of a new flock beat at first
const BEATING: [f64; 2] = [6.0, 12.0];
const GLIDING: [f64; 2] = [1.5, 3.5];
const BEATING_SHARE: f64 = 0.8;
// a flock is over the line when the front of the train is still so far from there; the place is no farther than FARTHEST ahead
const AHEAD: [f64; 2] = [150.0, 300.0];
const FARTHEST: f64 = 1500.0;
// off square to the line: some within ASKEW degrees, most SLANT degrees towards the way the train goes; from so far aside
const ASKEW: f64 = 20.0;
const SQUARE_CHANCE: f64 = 0.25;
const SLANT: [f64; 2] = [35.0, 60.0];
const START: [f64; 2] = [150.0, 250.0];
const RETRY: f64 = 5.0;
// now and then along the line instead, towards the train, a little to one side
const ALONG_CHANCE: f64 = 0.15;
const ALONG: [f64; 2] = [350.0, 550.0];
const ALONGSIDE: [f64; 2] = [2.0, 12.0];
// over the line, metres; metres a second; turning by up to so many degrees a second, another turn so often
const HEIGHT: [f64; 2] = [15.0, 30.0];
const SPEED: [f64; 2] = [11.0, 14.0];
const TURN_RATE: f64 = 2.0;
const TURN_EVERY: [f64; 2] = [4.0, 10.0];
// out of sight so far from the camera, or gone when so old
const GONE: f64 = 600.0;
const OLDEST: f64 = 240.0;
/// None are made while the camera is farther than this from the train, metres.
const CAMERA_NEAR: f64 = 500.0;
/// Banking, degrees for a degree a second of the turn.
const ROLL_RATE: f64 = 1.2;
// a flock: the fewest, and their places: across, up and down, behind the leader; weaving about them
const FEWEST: f64 = 5.0;
const SPREAD: f64 = 15.0;
const SPREAD_UP: f64 = 4.0;
const BEHIND: f64 = 30.0;
const WOBBLE: f64 = 1.5;
// the next flock not sooner than this, the first one after so long, seconds
const NEXT: f64 = 8.0;
const FIRST: [f64; 2] = [3.0, 10.0];
// where the line ends before, a nearer place is looked for
const TRIES: u32 = 7;
const NEARER: f64 = 0.7;
/// The most ravens there may be, whatever the settings.
const MOST_RAVENS: usize = 200;

/// How many ravens there are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RavenSettings {
    /// The most flocks in the sky at a time, up to 10; 0 for none.
    pub flocks: u32,
    /// The most ravens in a flock, 2 to 20 (flocks are of 5 at least, but for a lower budget).
    pub flock_size: u32,
    /// The longest time between two flocks, seconds, 5 to 600.
    pub interval: f64,
    /// The most ravens at a time.
    pub birds: usize,
}

impl Default for RavenSettings {
    fn default() -> Self {
        Self {
            flocks: 4,
            flock_size: 12,
            interval: 20.0,
            birds: 48,
        }
    }
}

#[derive(Clone, Debug)]
struct Raven {
    flock: u32,
    /// Its place in the flock: across the way, up, back from the leader.
    offset: DVec3,
    wobble_rate: f64,
    wobble_phase: f64,
    glides: bool,
    /// How far into the clip it is, seconds.
    into: f64,
    /// The beats or the glide end after so many seconds more.
    left: f64,
}

#[derive(Clone, Debug)]
struct Flock {
    id: u32,
    leader: DVec3,
    heading: DVec3,
    speed: f64,
    /// Degrees a second to the left.
    turn_rate: f64,
    next_turn: f64,
    roll: f64,
    age: f64,
}

/// The ravens in the sky.
#[derive(Clone, Debug)]
pub struct Ravens {
    settings: RavenSettings,
    rng: Rng,
    flocks: Vec<Flock>,
    /// Those of all the flocks, a flock after another.
    ravens: Vec<Raven>,
    next: u32,
    /// So many flocks at a time now, picked anew with each new one.
    wanted: usize,
    /// The next one after so many seconds.
    wait: f64,
}

impl Ravens {
    pub fn new(seed: u64, settings: RavenSettings) -> Self {
        let interval = if settings.interval.is_finite() {
            settings.interval
        } else {
            20.0
        };
        let settings = RavenSettings {
            flocks: settings.flocks.min(10),
            flock_size: settings.flock_size.clamp(2, 20),
            interval: interval.clamp(5.0, 600.0),
            birds: settings.birds.min(MOST_RAVENS),
        };
        let mut ravens = Self {
            settings,
            rng: Rng::named(seed, "ravens"),
            flocks: Vec::with_capacity(settings.flocks as usize),
            ravens: Vec::with_capacity(settings.birds),
            next: 0,
            wanted: 0,
            wait: 0.0,
        };
        ravens.wait = ravens.between(FIRST);
        ravens.wanted = ravens.pick_wanted();
        ravens
    }

    /// How many there are.
    pub fn count(&self) -> usize {
        self.ravens.len()
    }

    /// Takes all of them away.
    pub fn clear(&mut self) {
        self.flocks.clear();
        self.ravens.clear();
    }

    fn between(&mut self, bounds: [f64; 2]) -> f64 {
        self.rng.range(bounds[0], bounds[1])
    }

    fn pick_wanted(&mut self) -> usize {
        let most = f64::from(self.settings.flocks);
        if most < 1.0 {
            0
        } else {
            self.between([1.0, most + 0.99]) as usize
        }
    }

    /// A frame of `dt` seconds.
    pub fn update(&mut self, dt: f64, air: &Air<'_>) {
        let Some(train) = air
            .train
            .filter(|train| self.settings.flocks > 0 && train.is_sound())
        else {
            self.clear();
            return;
        };
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        self.wait -= dt;
        if self.wait <= 0.0
            && self.flocks.len() < self.wanted
            && air.sky.birds_fly()
            && air.camera.distance(train.position) < CAMERA_NEAR
        {
            self.wait = if self.appear(train.way, train.speed) {
                self.wanted = self.pick_wanted();
                let longest = self.settings.interval;
                self.between([NEXT.min(longest), longest])
            } else {
                RETRY
            };
        }
        self.fly(dt, air.camera);
    }

    /// Puts a flock into the sky now. `false` where the line ends ahead, or there is no room for more.
    pub fn appear(&mut self, way: &dyn Way, train_speed: f64) -> bool {
        let speed = self.between(SPEED);
        let aside = self.between(START);
        let along = self.rng.unit() < ALONG_CHANCE;
        let slant = if self.rng.unit() < SQUARE_CHANCE {
            self.between([-ASKEW, ASKEW])
        } else {
            self.between(SLANT)
        };
        let away = math::sin(slant.to_radians());
        // the train nears the place over the line at its speed less the part of the flock's along the line; the flock starts
        // `aside * away` metres nearer the train than that place
        let closing = (train_speed - speed * away).max(1.0);
        let distance = if along {
            self.between(ALONG)
        } else {
            (self.between(AHEAD) + closing * aside / speed + (aside * away).max(0.0)).min(FARTHEST)
        };
        let Some(place) = place_ahead(way, distance) else {
            return false;
        };
        self.put(&place, speed, (!along).then_some((aside, slant)))
    }

    /// A flock across the line at a place, from so far aside and so slantwise, or along the line from there towards the train.
    fn put(&mut self, place: &Place, speed: f64, across: Option<(f64, f64)>) -> bool {
        let room = self.settings.birds - self.ravens.len();
        if self.flocks.len() >= self.settings.flocks as usize || room == 0 {
            return false;
        }
        let side = if self.rng.unit() < 0.5 { -1.0 } else { 1.0 };
        let (heading, mut leader, next_turn) = if let Some((aside, slant)) = across {
            // straight till over the line
            let slant = slant.to_radians();
            let heading = (left_of(place.forward) * (side * math::cos(slant))
                + place.forward * math::sin(slant))
            .normalize();
            (heading, place.position - heading * aside, aside / speed)
        } else {
            let heading = -place.forward;
            let aside = left_of(heading) * (side * self.between(ALONGSIDE));
            (heading, place.position + aside, OLDEST)
        };
        leader.y = place.position.y + self.between(HEIGHT);
        let most = f64::from(self.settings.flock_size).max(FEWEST);
        let count = (self.between([FEWEST, most + 0.99]) as usize).min(room);
        for index in 0..count {
            let offset = DVec3::new(
                self.between([-SPREAD, SPREAD]),
                self.between([-SPREAD_UP, SPREAD_UP]),
                self.between([3.0, BEHIND]),
            );
            let glides = self.rng.unit() >= BEATING_SHARE;
            let raven = Raven {
                flock: self.next,
                offset: if index == 0 { DVec3::ZERO } else { offset },
                wobble_rate: self.between([0.05, 0.15]),
                wobble_phase: self.between([0.0, std::f64::consts::TAU]),
                glides,
                into: self.between([0.0, Clip::RavenBeating.length()]),
                left: self.between([0.0, if glides { GLIDING[1] } else { BEATING[1] }]),
            };
            self.ravens.push(raven);
        }
        self.flocks.push(Flock {
            id: self.next,
            leader,
            heading,
            speed,
            turn_rate: 0.0,
            next_turn,
            roll: 0.0,
            age: 0.0,
        });
        self.next = self.next.wrapping_add(1);
        true
    }

    fn fly(&mut self, dt: f64, camera: DVec3) {
        let (ravens, rng) = (&mut self.ravens, &mut self.rng);
        self.flocks.retain_mut(|flock| {
            flock.age += dt;
            let apart = DVec3::new(flock.leader.x - camera.x, 0.0, flock.leader.z - camera.z);
            if flock.age > OLDEST || (apart.length() > GONE && apart.dot(flock.heading) > 0.0) {
                ravens.retain(|raven| raven.flock != flock.id);
                return false;
            }
            if flock.age >= flock.next_turn {
                flock.turn_rate = rng.range(-TURN_RATE, TURN_RATE);
                flock.next_turn = flock.age + rng.range(TURN_EVERY[0], TURN_EVERY[1]);
            }
            flock.heading = turned(flock.heading, flock.turn_rate * dt);
            flock.leader += flock.heading * (flock.speed * dt);
            flock.roll = lerp(flock.roll, flock.turn_rate * ROLL_RATE, dt.min(1.0));
            true
        });
        for raven in ravens {
            pace(raven, dt, rng);
        }
    }

    /// Adds the ravens as they are now.
    pub fn show(&self, out: &mut Vec<Instance>) {
        let mut flocks = self.flocks.iter();
        let mut flock = flocks.next();
        for raven in &self.ravens {
            while flock.is_some_and(|flock| flock.id != raven.flock) {
                flock = flocks.next();
            }
            let Some(flock) = flock else { return };
            let turns = raven.wobble_rate * std::f64::consts::TAU * flock.age;
            let weave = math::sin(turns + raven.wobble_phase) * WOBBLE;
            let position = flock.leader + left_of(flock.heading) * (raven.offset.x + weave)
                - flock.heading * raven.offset.z
                + DVec3::Y * (raven.offset.y + weave * 0.5);
            out.push(Instance {
                kind: Kind::Raven,
                position,
                yaw: yaw_of(flock.heading),
                pitch: 0.0,
                roll: flock.roll.to_radians(),
                scale: 1.0,
                stance: Stance::Clip {
                    clip: if raven.glides {
                        Clip::RavenGliding
                    } else {
                        Clip::RavenBeating
                    },
                    variant: 0,
                    seconds: raven.into as f32,
                },
            });
        }
    }
}

/// The beats and the glide of a raven, one after the other when their time is up.
fn pace(raven: &mut Raven, dt: f64, rng: &mut Rng) {
    let before = raven.into % BEAT;
    raven.into += dt;
    raven.left -= dt;
    if raven.left <= 0.0 {
        if raven.glides {
            raven.glides = false;
            raven.into = GLIDE_POSE;
            raven.left = rng.range(BEATING[0], BEATING[1]);
        } else {
            // from a beat with the wings where the glide holds them, whatever the frame rate
            let to_go = (GLIDE_POSE - before).rem_euclid(BEAT);
            if to_go <= dt {
                raven.glides = true;
                raven.into = 0.0;
                raven.left = rng.range(GLIDING[0], GLIDING[1]);
            }
        }
    }
    raven.into %= Clip::RavenBeating.length();
}

/// The place so far ahead, or nearer where the line ends before.
fn place_ahead(way: &dyn Way, mut distance: f64) -> Option<Place> {
    for _ in 0..TRIES {
        if distance < AHEAD[0] {
            break;
        }
        if let Some(place) = way.place(distance, Switches::AsSet) {
            return Some(place);
        }
        distance *= NEARER;
    }
    None
}
