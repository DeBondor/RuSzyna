// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp
//! A herd of wild boars: what each does at any moment follows from the [`HerdState`] alone.

use rsz_core::glam::DVec3;

use super::state::{BOARS, BoarState, Curve, HerdState, Moment, bed_of, metres};
use super::{Shown, lean};
use crate::motion::{angle_to, left_of, lerp, ramp_integral, slope, smoothstep, smoothstep5, turned};
use crate::stance::Clip;

/// The startle begins at one of these moments of the rooting, seconds apart.
pub(crate) const WINDOW: f64 = 0.5;
pub(crate) const STARTLE_TIME: f64 = 0.4;
/// The start: turned along the track between the first two moments, set off between the last two.
const START_TIME: f64 = 1.6;
const TURN: [f64; 2] = [0.40, 0.85];
const GALLOP: [f64; 2] = [0.85, 1.30];
/// Metres a second.
pub(crate) const SPEED: f64 = 8.0;
const STRIDE: f64 = 0.25;
/// The stop: slowed down between these moments, and rooting from the moment `ROOT_AFTER` of it.
const BRAKE: [f64; 2] = [0.05, 0.85];
const STOP_TIME: f64 = 2.0;
const ROOT_AFTER: f64 = 0.3;
/// Turned off the track by so many degrees in so many seconds, galloping so many more.
const VEER_ANGLE: f64 = 65.0;
const VEER_TURN: f64 = 0.9;
const AFTER_VEER: f64 = 1.2;
/// Places of the way off the track, seconds apart, and the ground under every so many of them.
const VEER_STEP: f64 = 0.05;
const VEER_SAMPLE: usize = 6;
/// The most of these places: the turn, the gallop to the end of a stride, the stop.
const PLACES: usize = 90;
/// The body leans by the ground this far before and behind its middle, metres.
const HALF_BODY: f64 = 0.35;

fn start_way(time: f64) -> f64 {
    SPEED * ramp_integral(time, GALLOP[0], GALLOP[1])
}

fn stop_way(time: f64) -> f64 {
    SPEED * (time - ramp_integral(time, BRAKE[0], BRAKE[1]))
}

/// Which part of a stride the figure of a boar is in so far into a clip, and how much of a gallop that is, 0 .. 1.
pub(crate) fn gait(clip: Clip, time: f64) -> (f64, f64) {
    let stride = SPEED * STRIDE;
    match clip {
        Clip::BoarStart => {
            // it ends at the start of a stride
            let left = start_way(START_TIME) - start_way(time);
            (-left / stride, smoothstep(GALLOP[0], GALLOP[1], time))
        }
        Clip::BoarStop => (
            stop_way(time) / stride,
            1.0 - smoothstep(BRAKE[0], BRAKE[1], time),
        ),
        _ => (time / STRIDE, 1.0),
    }
}

/// The way of a boar off the track in full numbers.
#[derive(Clone, Debug)]
pub(crate) struct Veer {
    time: f64,
    /// How long it had galloped by then, seconds.
    gallop: f64,
    /// It slows down so many seconds after it turned off.
    brake: f64,
    count: usize,
    places: [DVec3; PLACES],
    headings: [DVec3; PLACES],
    ways: [f64; PLACES],
}

impl Veer {
    /// The way from `start`, where it gallops along `forward`, `side` 1 to the left and -1 to the right. All of it is as high as
    /// the start.
    pub(crate) fn plan(time: f64, gallop: f64, start: DVec3, forward: DVec3, side: f64) -> Self {
        // it slows down from the start of a stride
        let strides = ((gallop + VEER_TURN + AFTER_VEER) / STRIDE - 1e-6).ceil();
        let brake = strides * STRIDE - gallop;
        let count = (((brake + STOP_TIME) / VEER_STEP).ceil() as usize + 1).min(PLACES);
        let mut veer = Self {
            time,
            gallop,
            brake,
            count,
            places: [start; PLACES],
            headings: [forward; PLACES],
            ways: [0.0; PLACES],
        };
        let (mut position, mut way) = (start, 0.0);
        for i in 0..count {
            let time = i as f64 * VEER_STEP;
            let heading = turned(forward, side * VEER_ANGLE * smoothstep5(time / VEER_TURN));
            if i > 0 {
                let before = time - VEER_STEP;
                let step = if time <= brake {
                    SPEED * VEER_STEP
                } else {
                    stop_way(time - brake) - stop_way((before - brake).max(0.0))
                };
                position += heading * step;
                way += step;
            }
            veer.places[i] = position;
            veer.headings[i] = heading;
            veer.ways[i] = way;
        }
        veer
    }

    /// The places under which the ground is sampled: their numbers.
    pub(crate) fn samples(&self) -> impl Iterator<Item = usize> + use<> {
        let last = self.count - 1;
        (1..)
            .map(move |i| (i * VEER_SAMPLE).min(last))
            .take(last.div_ceil(VEER_SAMPLE))
    }

    pub(crate) fn place(&self, index: usize) -> DVec3 {
        self.places[index]
    }

    pub(crate) fn way(&self, index: usize) -> f64 {
        self.ways[index]
    }

    /// Puts it on the ground whose heights (over the start) are given for the samples, never under the bed of the track, whose
    /// middle is `aside` metres to the right of the start.
    pub(crate) fn settle(&mut self, ground: &[i16], bed: &dyn Fn(DVec3) -> Option<f64>) {
        let start = self.places[0].y;
        let (mut previous, mut sampled) = (start, 0);
        for (sample, height) in self.samples().zip(ground) {
            let height = start + metres(*height);
            let (from, span) = (self.ways[sampled], self.ways[sample] - self.ways[sampled]);
            for i in sampled + 1..=sample {
                let share = if span > 1e-6 {
                    (self.ways[i] - from) / span
                } else {
                    1.0
                };
                self.places[i].y = lerp(previous, height, share);
            }
            (previous, sampled) = (height, sample);
        }
        for place in &mut self.places[..self.count] {
            if let Some(bed) = bed(*place) {
                place.y = place.y.max(bed);
            }
        }
    }

    fn end(&self) -> f64 {
        self.brake + STOP_TIME
    }

    /// Where it is `elapsed` seconds after it turned off, its heading and the metres it has gone.
    fn at(&self, elapsed: f64) -> (DVec3, DVec3, f64) {
        let step = (elapsed / VEER_STEP).clamp(0.0, (self.count - 1) as f64);
        let index = (step as usize).min(self.count - 2);
        let part = step - index as f64;
        (
            self.places[index].lerp(self.places[index + 1], part),
            self.headings[index]
                .lerp(self.headings[index + 1], part)
                .normalize_or(DVec3::Z),
            lerp(self.ways[index], self.ways[index + 1], part),
        )
    }

    fn height(&self, way: f64) -> f64 {
        let ways = &self.ways[..self.count];
        let after = ways.partition_point(|other| *other <= way);
        if after == 0 {
            return self.places[0].y;
        }
        if after == self.count {
            return self.places[self.count - 1].y;
        }
        let span = ways[after] - ways[after - 1];
        let share = if span > 1e-6 {
            (way - ways[after - 1]) / span
        } else {
            0.0
        };
        lerp(self.places[after - 1].y, self.places[after].y, share)
    }

    fn slope(&self, elapsed: f64) -> f64 {
        let (_, _, way) = self.at(elapsed);
        let rise = self.height(way + HALF_BODY) - self.height(way - HALF_BODY);
        slope(rise, 2.0 * HALF_BODY, super::MOST_LEAN)
    }
}

/// A herd with what follows from its state, so that it isn't worked out in every frame.
#[derive(Clone, Debug)]
pub(crate) struct Herd {
    pub(crate) state: HerdState,
    curve: Curve,
    veers: [Option<Box<Veer>>; BOARS],
}

impl Herd {
    pub(crate) fn new(state: HerdState) -> Self {
        let mut herd = Self {
            curve: Curve::new(&state.route),
            state,
            veers: Default::default(),
        };
        for boar in 0..BOARS {
            herd.work_out(boar);
        }
        herd
    }

    /// Works the way of a boar off the track out of its state.
    pub(crate) fn work_out(&mut self, boar: usize) {
        self.veers[boar] = self.state.boars[boar].veer.as_ref().and_then(|veer| {
            let mut way =
                self.off_the_track(boar, veer.time.seconds(), if veer.left { 1.0 } else { -1.0 })?;
            let bed = self.bed_under(boar, veer.time.seconds());
            way.settle(&veer.ground, &bed);
            Some(Box::new(way))
        });
    }

    /// The way of a boar which turns off the track at `time`, all of it as high as its start.
    pub(crate) fn off_the_track(&self, boar: usize, time: f64, side: f64) -> Option<Veer> {
        let (start, forward) = self.running(boar, time)?;
        let gallop = time - self.gallops(boar)?;
        Some(Veer::plan(time, gallop, start, forward, side))
    }

    /// The height of the bed of the track under a point on the way of a boar which turns off it at `time`; `None` off the bed.
    pub(crate) fn bed_under(&self, boar: usize, time: f64) -> impl Fn(DVec3) -> Option<f64> + use<> {
        let (start, forward) = self.running(boar, time).unwrap_or((DVec3::ZERO, DVec3::Z));
        let across = left_of(forward);
        let aside = metres(self.state.boars[boar].aside);
        let bed = bed_of(self.state.bed);
        move |point| bed.height_at((aside + (point - start).dot(across)).abs(), start.y)
    }

    /// When a boar has set off and gallops at its full speed.
    pub(crate) fn gallops(&self, boar: usize) -> Option<f64> {
        let alarm = self.state.boars[boar].alarm?;
        Some(alarm.time.seconds() + STARTLE_TIME + START_TIME)
    }

    /// How far along the track from where it rooted a boar is at the moment, metres, if it hasn't turned off.
    pub(crate) fn run_by(&self, boar: usize, now: f64) -> f64 {
        self.gallops(boar).map_or(0.0, |gallops| {
            if now < gallops {
                start_way(now - gallops + START_TIME)
            } else {
                start_way(START_TIME) + SPEED * (now - gallops)
            }
        })
    }

    /// The place on the track `way` metres on from where a boar rooted, and the way there.
    fn beside(&self, boar: &BoarState, way: f64) -> Option<(DVec3, DVec3)> {
        let (point, forward) = self.curve.place(metres(boar.along) + way)?;
        Some((point + left_of(forward) * metres(boar.aside), forward))
    }

    /// Where a boar on the track is at the moment and the way of the track there. Past the end of the known track it is `None`.
    fn running(&self, boar: usize, now: f64) -> Option<(DVec3, DVec3)> {
        self.beside(&self.state.boars[boar], self.run_by(boar, now))
    }

    /// Whether the known track ends before the boar.
    pub(crate) fn is_past_the_end(&self, boar: usize, now: f64) -> bool {
        self.running(boar, now).is_none()
    }

    /// Where a boar is.
    pub(crate) fn position(&self, boar: usize, now: f64) -> DVec3 {
        match &self.veers[boar] {
            Some(veer) if now >= veer.time => veer.at(now - veer.time).0,
            _ => self.on_track(boar, now).0,
        }
    }

    /// Where a boar on the track is, held at the end of the known track.
    fn on_track(&self, boar: usize, now: f64) -> (DVec3, DVec3) {
        let state = &self.state.boars[boar];
        self.running(boar, now)
            .or_else(|| self.beside(state, self.curve.length() - metres(state.along)))
            .unwrap_or((self.state.route.start.point(), DVec3::Z))
    }

    /// How far into its rooting a boar is at the moment, seconds, as long as nothing frightens it.
    pub(crate) fn rooting(&self, boar: usize, now: f64) -> f64 {
        let state = &self.state.boars[boar];
        let seconds = f64::from(state.rooted) / 1000.0 + (now - self.state.born.seconds());
        seconds.rem_euclid(Clip::BoarRooting.length())
    }

    /// How the ground slopes under a boar in its flight, degrees.
    fn slope(&self, boar: usize, now: f64) -> f64 {
        if let Some(veer) = self.veers[boar].as_ref().filter(|veer| now >= veer.time) {
            return veer.slope((now - veer.time).min(veer.end()));
        }
        let state = &self.state.boars[boar];
        let way = self.run_by(boar, now);
        let (ahead, behind) = (
            self.beside(state, way + HALF_BODY),
            self.beside(state, way - HALF_BODY),
        );
        ahead.zip(behind).map_or(0.0, |(ahead, behind)| {
            slope(ahead.0.y - behind.0.y, 2.0 * HALF_BODY, super::MOST_LEAN)
        })
    }

    pub(crate) fn shown(&self, boar: usize, now: f64) -> Option<Shown> {
        let state = &self.state.boars[boar];
        if state.gone {
            return None;
        }
        let rooted = state.heading.vector();
        let shown = |clip, variant, seconds: f64, heading, pitch| {
            Some(Shown {
                position: self.position(boar, now),
                heading,
                pitch,
                clip,
                variant,
                seconds,
            })
        };
        let Some(alarm) = state.alarm.filter(|alarm| Moment::at(now) >= alarm.time) else {
            return shown(Clip::BoarRooting, 0, self.rooting(boar, now), rooted, 0.0);
        };
        let startled = now - alarm.time.seconds();
        if startled < STARTLE_TIME {
            return shown(Clip::BoarStartled, alarm.startle, startled.max(0.0), rooted, 0.0);
        }
        let set_off = alarm.time.seconds() + STARTLE_TIME;
        let until = self.veers[boar]
            .as_ref()
            .map_or(now, |veer| now.min(veer.time + veer.end()));
        let pitch = lean(until - set_off, |time| self.slope(boar, set_off + time));
        if let Some(veer) = self.veers[boar].as_ref().filter(|veer| now >= veer.time) {
            let elapsed = now - veer.time;
            let (_, heading, _) = veer.at(elapsed);
            return if elapsed < veer.brake {
                let seconds = (veer.gallop + elapsed).rem_euclid(Clip::BoarGallop.length());
                shown(Clip::BoarGallop, 0, seconds, heading, pitch)
            } else if elapsed < veer.end() {
                shown(Clip::BoarStop, 0, elapsed - veer.brake, heading, pitch)
            } else {
                // rooting again, where it stopped
                let seconds = (ROOT_AFTER + elapsed - veer.end()).rem_euclid(Clip::BoarRooting.length());
                shown(Clip::BoarRooting, 0, seconds, heading, pitch)
            };
        }
        let (_, forward) = self.on_track(boar, now);
        let elapsed = now - set_off;
        if elapsed < START_TIME {
            // turned along the track, the shorter way, while it treads on the spot
            let share = smoothstep5((elapsed - TURN[0]) / (TURN[1] - TURN[0]));
            let heading = turned(rooted, angle_to(rooted, forward) * share);
            return shown(Clip::BoarStart, alarm.look, elapsed, heading, pitch);
        }
        let seconds = (elapsed - START_TIME).rem_euclid(Clip::BoarGallop.length());
        shown(Clip::BoarGallop, 0, seconds, forward, pitch)
    }
}
