// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/sparrows.cpp, world/sparrows.h
//! Flocks of sparrows. The horn flushes some off the wires ahead, up steeply and away to a side; now and then a flock crosses the
//! line before the train. Each bird follows a leader that weaves its way a little later than another, so that a turn goes through
//! the flock as a wave, darts about on its own and keeps apart from the others.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Rng, math};
use serde::{Deserialize, Serialize};

use super::Air;
use crate::input::{Place, Season, Switches, Train, Way, Wire};
use crate::motion::{angle_to, left_of, lerp, level, turned};
use crate::stance::{Clip, Instance, Kind, Stance, yaw_of};

// the leader: its speed, how soon it turns after it crossed the line, how fast it turns
const LEADER_SPEED: f64 = 6.5;
const TURN_EVERY: [f64; 2] = [1.2, 2.4];
const TURN_RATE: f64 = 260.0;
// how high it flies over the ground: across the line, and up from the wires (over the rails)
const ALTITUDE: [f64; 2] = [2.0, 5.5];
const WIRE_ALTITUDE: [f64; 2] = [7.0, 11.0];
// the take-off: steeply up, the leader turning so often by up to so many degrees
const TAKE_OFF_CLIMB: f64 = 4.0;
const TAKE_OFF_TURN: [f64; 2] = [0.35, 0.7];
const TAKE_OFF_ANGLE: f64 = 70.0;
// the birds: follow the leader up to DELAY late, keep SPACING apart, the speeds and the sharpest turn they fly
const DELAY: f64 = 0.35;
const SPACING: f64 = 0.7;
const SPEED: [f64; 2] = [3.0, 9.0];
const MOST_ACCELERATION: f64 = 45.0;
// the place in a flock: this far from the leader across and along, and up and down
const SPREAD: f64 = 3.0;
const SPREAD_UP: f64 = 0.8;
// each darts about: a pull of so many m/s^2 in a way of its own, another one so often; and weaves about its place
const JITTER: f64 = 14.0;
const TAKE_OFF_JITTER: f64 = 26.0;
const JITTER_EVERY: [f64; 2] = [0.15, 0.35];
const WOBBLE: f64 = 1.4;
// the wings beat without a break in a take-off, and in a turn sharper than this, m/s^2
const TAKE_OFF_TIME: f64 = 2.0;
const SHARP_TURN: f64 = 15.0;
// banking, degrees for a m/s^2 of the turn, and how fast it gets there
const ROLL_RATE: f64 = 1.6;
const MOST_ROLL: f64 = 50.0;
const ROLL_SMOOTH: f64 = 13.4;
// a flock flushed doesn't turn back to the line nearer than this; past GONE_ASIDE it is out of sight
const KEEP_AWAY: f64 = 12.0;
const GONE_ASIDE: f64 = 80.0;
const AWAY_ANGLE: f64 = 35.0;
const AWAY_TURN: [f64; 2] = [0.8, 1.5];
// the wires they sit on: this far ahead of the train, this far from the middle of the line and this high over it
const WIRE_TIME: f64 = 2.5;
const WIRE_NEAR: f64 = 40.0;
const WIRE_FAR: f64 = 150.0;
const WIRE_STEP: f64 = 15.0;
const WIRE_ASIDE: f64 = 7.5;
const WIRE_HEIGHT: [f64; 2] = [4.0, 9.0];
const WIRE_BIRDS: [f64; 2] = [15.0, 30.99];
const WIRE_SPREAD: f64 = 6.0;
// a crossing flock starts this far aside and is over the line about so many seconds before the train
const CROSS_ASIDE: f64 = 35.0;
const CROSS_MARGIN: f64 = 1.0;
const RETRY_DISTANCE: f64 = 200.0;
// a flock is gone when the train is past it, when it is this far, or this old
const PASSED_CLOSE: f64 = 200.0;
const PASSED_MARGIN: f64 = 150.0;
const FARTHEST: f64 = 900.0;
const OLDEST: f64 = 45.0;
/// The newest flock off the wires keeps another one off this long, seconds.
const FLUSH_PAUSE: f64 = 8.0;
const LONGEST_STEP: f64 = 1.0 / 60.0;
const MOST_STEPS: f64 = 10.0;
const MOST_FLOCKS: usize = 8;
/// The most birds there may be, whatever the settings.
const MOST_BIRDS: usize = 200;

/// How many sparrows there are.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SparrowSettings {
    /// The chance of a flock off the wires at each sounding of the horn, 0 .. 1.
    pub flush_chance: f64,
    /// Metres the train covers between the flocks across the line, 0 for none.
    pub cross_interval: f64,
    /// The chance of one at each interval, 0 .. 1.
    pub cross_chance: f64,
    /// The most birds at a time, up to 200; 0 for none.
    pub birds: usize,
}

impl Default for SparrowSettings {
    fn default() -> Self {
        Self {
            flush_chance: 0.35,
            cross_interval: 3000.0,
            cross_chance: 0.3,
            birds: 50,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Purpose {
    /// Off the wires over the line, away from it.
    Flushed,
    /// Across the line ahead of the train.
    Crossing,
}

/// Where the leader was at a moment.
#[derive(Clone, Copy, Debug, Default)]
struct Sample {
    time: f64,
    position: DVec3,
    velocity: DVec3,
}

/// Enough for the longest delay.
const SAMPLES: usize = 64;
/// The samples are at least this far apart, seconds, so that they last at any frame rate.
const SAMPLE_STEP: f64 = 1.0 / 120.0;

/// Where the leader was in the last half a second.
#[derive(Clone, Debug)]
struct History {
    samples: [Sample; SAMPLES],
    /// The number of the newest one, counted from the first there was.
    newest: usize,
}

impl History {
    fn new(sample: Sample) -> Self {
        Self {
            samples: [sample; SAMPLES],
            newest: 0,
        }
    }

    fn get(&self, number: usize) -> Sample {
        self.samples[number % SAMPLES]
    }

    fn push(&mut self, sample: Sample) {
        // the newest is always of now; it is kept once it is far enough from the one before
        if self.newest == 0 || self.get(self.newest).time - self.get(self.newest - 1).time >= SAMPLE_STEP {
            self.newest += 1;
        }
        self.samples[self.newest % SAMPLES] = sample;
    }

    /// Where it was at a moment, the oldest known place for one before.
    fn at(&self, time: f64) -> Sample {
        let mut later = self.get(self.newest);
        let oldest = self.newest.saturating_sub(SAMPLES - 1);
        for number in (oldest..self.newest).rev() {
            let earlier = self.get(number);
            if earlier.time <= time {
                let span = later.time - earlier.time;
                let share = if span > 0.0 {
                    ((time - earlier.time) / span).min(1.0)
                } else {
                    1.0
                };
                return Sample {
                    time,
                    position: earlier.position.lerp(later.position, share),
                    velocity: earlier.velocity.lerp(later.velocity, share),
                };
            }
            later = earlier;
        }
        later
    }
}

#[derive(Clone, Debug)]
struct Bird {
    flock: u32,
    position: DVec3,
    velocity: DVec3,
    /// Its place in the flock, from the leader.
    offset: DVec3,
    /// It follows the leader this late, seconds.
    delay: f64,
    /// Its weaving about its place, turns a second and radians.
    wobble_rate: [f64; 3],
    wobble_phase: [f64; 3],
    clip: Clip,
    /// How far into the clip it is, seconds.
    into: f64,
    roll: f64,
    /// Its acceleration to its left, m/s^2.
    lateral: f64,
    jitter: DVec3,
    next_jitter: f64,
}

#[derive(Clone, Debug)]
struct Flock {
    id: u32,
    purpose: Purpose,
    /// The place on the line it is about.
    origin: DVec3,
    /// Towards the side of the line it goes to.
    across: DVec3,
    crossed: bool,
    born: f64,
    closest: f64,
    leader: DVec3,
    velocity: DVec3,
    heading: DVec3,
    target: DVec3,
    altitude: f64,
    next_turn: f64,
    history: History,
}

impl Flock {
    fn aside(&self) -> f64 {
        (self.leader - self.origin).dot(self.across)
    }

    fn takes_off(&self, now: f64) -> bool {
        self.purpose == Purpose::Flushed && now - self.born < TAKE_OFF_TIME
    }
}

/// The sparrows about.
#[derive(Clone, Debug)]
pub struct Sparrows {
    settings: SparrowSettings,
    rng: Rng,
    flocks: Vec<Flock>,
    /// Those of all the flocks, a flock after another.
    birds: Vec<Bird>,
    /// Seconds they have flown altogether.
    now: f64,
    next: u32,
    travelled: f64,
    horn: bool,
}

impl Sparrows {
    pub fn new(seed: u64, settings: SparrowSettings) -> Self {
        let birds = settings.birds.min(MOST_BIRDS);
        Self {
            settings: SparrowSettings { birds, ..settings },
            rng: Rng::named(seed, "sparrows"),
            flocks: Vec::with_capacity(MOST_FLOCKS),
            birds: Vec::with_capacity(birds),
            now: 0.0,
            next: 0,
            travelled: 0.0,
            horn: false,
        }
    }

    /// How many there are.
    pub fn count(&self) -> usize {
        self.birds.len()
    }

    /// Takes all of them away.
    pub fn clear(&mut self) {
        self.flocks.clear();
        self.birds.clear();
        self.travelled = 0.0;
    }

    /// A frame of `dt` seconds. A frame longer than a sixth of a second moves them by that much only.
    pub fn update(&mut self, dt: f64, air: &Air<'_>) {
        let Some(train) = air
            .train
            .filter(|train| self.settings.birds > 0 && train.is_sound())
        else {
            self.clear();
            return;
        };
        let dt = if dt.is_finite() {
            dt.clamp(0.0, MOST_STEPS * LONGEST_STEP)
        } else {
            0.0
        };
        let begun = self.now;
        let flying = air.sky.birds_fly();
        if train.horn && !self.horn && flying && self.rng.unit() < self.settings.flush_chance {
            let another =
                |flock: &Flock| flock.purpose == Purpose::Flushed && begun - flock.born < FLUSH_PAUSE;
            if !self.flocks.iter().any(another) {
                self.flush(train, air.wires);
            }
        }
        self.horn = train.horn;
        self.travelled += train.speed * dt;
        if self.settings.cross_interval > 0.0 && self.travelled >= self.settings.cross_interval {
            self.travelled = 0.0;
            if flying
                && self.rng.unit() < self.settings.cross_chance
                && !self.cross(train, air.sky.season == Season::Winter)
            {
                self.travelled = (self.settings.cross_interval - RETRY_DISTANCE).max(0.0);
            }
        }
        self.drop_gone(train.position);
        let steps = (dt / LONGEST_STEP).ceil().clamp(1.0, MOST_STEPS);
        for _ in 0..steps as u32 {
            self.now += dt / steps;
            self.fly(dt / steps);
        }
        self.beat(dt);
    }

    /// Flushes a flock off the wires ahead of the train, whatever the chance. `false` where there are none, or no room for more
    /// birds.
    pub fn flush(&mut self, train: &Train<'_>, wires: &[Wire]) -> bool {
        let Some((place, point, along)) = wires_ahead(train.way, train.speed, wires) else {
            return false;
        };
        let rng = &mut self.rng;
        let across = left_of(place.forward) * side(rng);
        // up off the wires and away to a side, a little askew
        let heading = turned(across, rng.range(-35.0, 35.0));
        let flock = Flock {
            id: self.next,
            purpose: Purpose::Flushed,
            origin: place.position,
            across,
            crossed: false,
            born: self.now,
            closest: f64::INFINITY,
            leader: point,
            velocity: heading * (LEADER_SPEED * 0.4) + DVec3::Y * TAKE_OFF_CLIMB,
            heading,
            target: heading,
            altitude: between(rng, WIRE_ALTITUDE),
            next_turn: self.now + between(rng, TAKE_OFF_TURN),
            history: History::new(Sample::default()),
        };
        let count = between(rng, WIRE_BIRDS) as usize;
        self.populate(flock, count, Some(along))
    }

    /// Sends a flock across the line ahead of the train, a bigger one in winter, whatever the chance. `false` where the line ends or
    /// there is no room for more birds.
    pub fn cross(&mut self, train: &Train<'_>, winter: bool) -> bool {
        let distance = (train.speed * (CROSS_ASIDE / LEADER_SPEED + CROSS_MARGIN) + 30.0).clamp(50.0, 400.0);
        let Some(place) = train.way.place(distance, Switches::AsSet) else {
            return false;
        };
        let rng = &mut self.rng;
        let across = left_of(place.forward) * side(rng);
        let altitude = rng.range(ALTITUDE[0] + 0.5, ALTITUDE[1]);
        let heading = turned(across, rng.range(-25.0, 25.0));
        let flock = Flock {
            id: self.next,
            purpose: Purpose::Crossing,
            origin: place.position,
            across,
            crossed: false,
            born: self.now,
            closest: f64::INFINITY,
            leader: place.position - across * CROSS_ASIDE + DVec3::Y * altitude,
            velocity: heading * LEADER_SPEED,
            heading,
            target: heading,
            altitude,
            next_turn: self.now,
            history: History::new(Sample::default()),
        };
        let count = between(rng, if winter { [10.0, 18.99] } else { [6.0, 12.99] }) as usize;
        self.populate(flock, count, None)
    }

    /// Adds a flock with its birds, which take off from a wire going `along` or are in the air already.
    fn populate(&mut self, mut flock: Flock, count: usize, wire: Option<DVec3>) -> bool {
        let count = count.min(self.settings.birds - self.birds.len());
        if count == 0 || self.flocks.len() >= MOST_FLOCKS {
            return false;
        }
        flock.history = History::new(Sample {
            time: self.now,
            position: flock.leader,
            velocity: flock.velocity,
        });
        let rng = &mut self.rng;
        for index in 0..count {
            let leads = index == 0;
            let offset = DVec3::new(
                rng.range(-SPREAD, SPREAD),
                rng.range(-SPREAD_UP, SPREAD_UP),
                rng.range(-SPREAD, SPREAD),
            );
            let offset = if leads { DVec3::ZERO } else { offset };
            let (position, velocity, clip) = if let Some(along) = wire {
                let seat = flock.leader + along * rng.range(-WIRE_SPREAD, WIRE_SPREAD) + DVec3::Y * 0.06;
                let jump = DVec3::new(rng.range(-1.5, 1.5), rng.range(2.0, 4.5), rng.range(-1.5, 1.5));
                (
                    seat,
                    flock.across * rng.range(0.5, 2.5) + jump,
                    Clip::SparrowBeating,
                )
            } else {
                (flock.leader + offset, flock.velocity, Clip::SparrowBounding)
            };
            self.birds.push(Bird {
                flock: flock.id,
                position,
                velocity,
                offset,
                delay: if leads { 0.0 } else { rng.range(0.0, DELAY) },
                wobble_rate: std::array::from_fn(|_| rng.range(0.3, 0.9)),
                wobble_phase: std::array::from_fn(|_| rng.range(0.0, std::f64::consts::TAU)),
                clip,
                into: rng.range(0.0, clip.length()),
                roll: 0.0,
                lateral: 0.0,
                jitter: DVec3::ZERO,
                next_jitter: 0.0,
            });
        }
        self.next = self.next.wrapping_add(1);
        self.flocks.push(flock);
        true
    }

    fn drop_gone(&mut self, train: DVec3) {
        let now = self.now;
        let birds = &mut self.birds;
        self.flocks.retain_mut(|flock| {
            let distance = flock.leader.distance(train);
            flock.closest = flock.closest.min(distance);
            let age = now - flock.born;
            let passed =
                flock.closest < PASSED_CLOSE && distance > flock.closest + PASSED_MARGIN && age > 5.0;
            let gone = flock.aside() > GONE_ASIDE || distance > FARTHEST || age > OLDEST || passed;
            if gone {
                birds.retain(|bird| bird.flock != flock.id);
            }
            !gone
        });
    }

    /// A step of all the flocks.
    fn fly(&mut self, step: f64) {
        let mut first = 0;
        for flock in &mut self.flocks {
            lead(flock, step, self.now, &mut self.rng);
            let count = self.birds[first..]
                .iter()
                .take_while(|bird| bird.flock == flock.id)
                .count();
            for index in first..first + count {
                let apart = keep_apart(&self.birds[first..first + count], index - first);
                steer(
                    flock,
                    &mut self.birds[index],
                    apart,
                    step,
                    self.now,
                    &mut self.rng,
                );
            }
            first += count;
        }
    }

    /// The wings and the banking of a frame.
    fn beat(&mut self, dt: f64) {
        let mut flocks = self.flocks.iter();
        let mut flock = flocks.next();
        for bird in &mut self.birds {
            while flock.is_some_and(|flock| flock.id != bird.flock) {
                flock = flocks.next();
            }
            let young = flock.is_some_and(|flock| self.now - flock.born < TAKE_OFF_TIME);
            let wanted = if young || bird.lateral.abs() > SHARP_TURN {
                Clip::SparrowBeating
            } else {
                Clip::SparrowBounding
            };
            bird.into += dt;
            let length = bird.clip.length();
            if bird.into >= length {
                // both clips start with the wings up, so one follows the other there
                bird.into %= length;
                bird.clip = wanted;
            }
            let roll = (bird.lateral * ROLL_RATE).clamp(-MOST_ROLL, MOST_ROLL);
            bird.roll = lerp(bird.roll, roll, 1.0 - math::exp(-ROLL_SMOOTH * dt));
        }
    }

    /// Adds the birds as they are now.
    pub fn show(&self, out: &mut Vec<Instance>) {
        out.extend(self.birds.iter().map(|bird| Instance {
            kind: Kind::Sparrow,
            position: bird.position,
            yaw: yaw_of(level(bird.velocity)),
            pitch: 0.0,
            roll: bird.roll.to_radians(),
            scale: 1.0,
            stance: Stance::Clip {
                clip: bird.clip,
                variant: 0,
                seconds: bird.into as f32,
            },
        }));
    }
}

fn between(rng: &mut Rng, bounds: [f64; 2]) -> f64 {
    rng.range(bounds[0], bounds[1])
}

fn side(rng: &mut Rng) -> f64 {
    if rng.unit() < 0.5 { -1.0 } else { 1.0 }
}

/// The contact wire ahead of the train: the place of the line under it, its nearest point and the way along it.
fn wires_ahead(way: &dyn Way, speed: f64, wires: &[Wire]) -> Option<(Place, DVec3, DVec3)> {
    let nearest = (speed * WIRE_TIME).clamp(WIRE_NEAR, WIRE_FAR);
    let steps = ((WIRE_FAR + WIRE_STEP * 4.0 - nearest) / WIRE_STEP + 1e-6).floor() as u32;
    for step in 0..=steps {
        let place = way.place(nearest + WIRE_STEP * f64::from(step), Switches::AsSet)?;
        if let Some((point, along)) = nearest_wire(wires, place.position) {
            return Some((place, point, along));
        }
    }
    None
}

/// The point of the wires nearest to the place in the plan, over this track or the one beside, and the way along that wire.
fn nearest_wire(wires: &[Wire], place: DVec3) -> Option<(DVec3, DVec3)> {
    let plan = |point: DVec3| DVec2::new(point.x, point.z);
    let mut found = None;
    let mut least = WIRE_ASIDE;
    for wire in wires {
        let span = plan(wire.end - wire.start);
        if !(span.length_squared() >= 1.0) {
            continue;
        }
        let share = (plan(place - wire.start).dot(span) / span.length_squared()).clamp(0.0, 1.0);
        let point = wire.start.lerp(wire.end, share);
        let distance = plan(point - place).length();
        let height = point.y - place.y;
        if distance < least && height > WIRE_HEIGHT[0] && height < WIRE_HEIGHT[1] {
            least = distance;
            found = Some((point, level(wire.end - wire.start)));
        }
    }
    found
}

/// A step of the leader.
fn lead(flock: &mut Flock, step: f64, now: f64, rng: &mut Rng) {
    if flock.purpose == Purpose::Crossing && !flock.crossed && flock.aside() > 15.0 {
        flock.crossed = true;
        flock.next_turn = now + between(rng, TURN_EVERY);
    }
    if now >= flock.next_turn {
        turn(flock, now, rng);
    }
    let most = TURN_RATE * step;
    let angle = angle_to(flock.heading, flock.target).clamp(-most, most);
    flock.heading = turned(flock.heading, angle);
    let climb = if flock.takes_off(now) { TAKE_OFF_CLIMB } else { 3.0 };
    let mut velocity = flock.heading * LEADER_SPEED;
    velocity.y = ((flock.origin.y + flock.altitude - flock.leader.y) * 1.2).clamp(-2.0, climb);
    flock.velocity = velocity;
    flock.leader += velocity * step;
    flock.history.push(Sample {
        time: now,
        position: flock.leader,
        velocity,
    });
}

/// The leader picks where it turns to.
fn turn(flock: &mut Flock, now: f64, rng: &mut Rng) {
    if flock.purpose == Purpose::Crossing && !flock.crossed {
        // straight across the line first
        flock.next_turn = now + TURN_EVERY[0];
        return;
    }
    if flock.takes_off(now) {
        // up off the wires this way and that, not back to the line
        let mut target = turned(flock.heading, rng.range(-TAKE_OFF_ANGLE, TAKE_OFF_ANGLE));
        let back = target.dot(flock.across);
        if flock.aside() < KEEP_AWAY && back < 0.0 {
            target -= flock.across * (2.0 * back);
        }
        flock.target = level(target);
        flock.next_turn = now + between(rng, TAKE_OFF_TURN);
        return;
    }
    // then away from the line for good, weaving a little, till out of sight
    flock.target = turned(flock.across, rng.range(-AWAY_ANGLE, AWAY_ANGLE));
    flock.next_turn = now + between(rng, AWAY_TURN);
}

/// What keeps a bird of a flock off the others, m/s^2.
fn keep_apart(birds: &[Bird], index: usize) -> DVec3 {
    let mut push = DVec3::ZERO;
    let position = birds[index].position;
    for (other, bird) in birds.iter().enumerate() {
        let apart = position - bird.position;
        let length = apart.length();
        if other != index && length > 1e-4 && length < SPACING {
            push += apart / length * ((SPACING - length) * 25.0);
        }
    }
    push
}

/// A step of a bird.
fn steer(flock: &Flock, bird: &mut Bird, apart: DVec3, step: f64, now: f64, rng: &mut Rng) {
    let lead = flock.history.at(now - bird.delay);
    let age = now - flock.born;
    let sway = |axis: usize| {
        math::sin(bird.wobble_rate[axis] * std::f64::consts::TAU * age + bird.wobble_phase[axis])
    };
    let wobble = DVec3::new(sway(0), 0.4 * sway(2), sway(1));
    let target = lead.position + bird.offset + wobble * WOBBLE;
    if now >= bird.next_jitter {
        // darts off another way, up rather than down in the take-off
        let takes_off = flock.takes_off(now);
        let strength = if takes_off { TAKE_OFF_JITTER } else { JITTER };
        let up = if takes_off {
            rng.range(0.0, 0.9)
        } else {
            rng.range(-0.6, 0.6)
        };
        let aside = level(DVec3::new(rng.range(-1.0, 1.0), 0.0, rng.range(-1.0, 1.0)));
        bird.jitter = (aside + DVec3::Y * up) * strength;
        bird.next_jitter = now + between(rng, JITTER_EVERY);
    }
    let pull = (lead.velocity + (target - bird.position) * 1.8 - bird.velocity) * 6.0;
    let acceleration = (pull + bird.jitter + apart).clamp_length_max(MOST_ACCELERATION);
    bird.lateral = acceleration.dot(left_of(level(bird.velocity)));
    bird.velocity += acceleration * step;
    let speed = bird.velocity.length();
    if speed > SPEED[1] {
        bird.velocity *= SPEED[1] / speed;
    } else if speed > 1e-3 && speed < SPEED[0] && age > TAKE_OFF_TIME * 0.5 {
        bird.velocity *= SPEED[0] / speed;
    }
    bird.position += bird.velocity * step;
    // not into the ground it flies over
    bird.position.y = bird.position.y.max(flock.origin.y + 0.1);
}
