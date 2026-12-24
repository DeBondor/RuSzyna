// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp
//! Where animals may be put, and where they may run.

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{Rng, math};

use super::boar::{Herd, Veer};
use super::deer::spacing;
use super::state::{
    Animals, BOARS, BoarState, DeerState, GROUND, Heading, HerdState, Moment, ROUTE, ROUTE_STEP, Route, Spot,
    VeerState, bed_numbers, centimetres, metres,
};
use crate::input::{Land, Place, Switches, Way};
use crate::motion::{left_of, turned};
use crate::stance::Clip;

/// The ground beside the track is looked for up to so much above the sleepers, metres.
const GROUND_CEILING: f64 = 3.0;
/// The ground they run over may be so much below or above the sleepers: down an embankment, up a cutting, metres.
const WAY_BELOW: f64 = 6.0;
const WAY_ABOVE: f64 = 4.0;
/// And is looked for up to so much above them.
const WAY_CEILING: f64 = WAY_ABOVE + 1.0;
/// No steeper than this between the samples, rise to run: not over a wall, a cliff, a steep ditch.
const WAY_SLOPE: f64 = 0.7;
/// The track is plain from the train to this much past the place, metres.
const CLEAR_PAST: f64 = 100.0;
/// A platform is where the ground this far from the middle of the track is this much over the sleepers, metres.
const PLATFORM_SIDE: [f64; 2] = [2.5, 4.0];
const PLATFORM_RISE: f64 = 0.45;
/// A deer stands across the track, askew by up to so many degrees.
const ASKEW: f64 = 25.0;
/// The boars root along the track up to so many metres from the place of the herd and up to so many from its middle, no nearer each
/// other than the last of these.
const HERD_LENGTH: f64 = 7.0;
const HERD_WIDTH: f64 = 1.3;
const BOAR_GAP: f64 = 1.1;
/// A boar turns off the track after so many metres at the latest.
pub(crate) const RUN_ALONG: f64 = 80.0;

/// Why no animal was put on the line.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Refusal {
    /// A switch, a crossing of roads or the end of the track is ahead.
    Track,
    /// A platform is near.
    Platform { at: DVec3 },
    /// The ground beside the track is as high as a platform.
    RaisedGround { at: DVec3, height: f64 },
    /// There is no way off the track they could run, on neither side: no ground, water, a wall or a cliff.
    NoWayOff { at: DVec3 },
    /// Another train or somebody on foot would see them appear, or there are animals already.
    Seen,
}

/// The way ahead, plain to `distance` and some more: the place there.
fn plain_way(way: &dyn Way, distance: f64) -> Option<Place> {
    way.place(distance + CLEAR_PAST, Switches::Stop)?;
    way.place(distance, Switches::Stop)
}

fn no_platform(place: &Place, land: &dyn Land) -> Result<(), Refusal> {
    let at = place.position;
    if land.platform(at) {
        return Err(Refusal::Platform { at });
    }
    for side in [-1.0, 1.0] {
        for distance in PLATFORM_SIDE {
            let point = at + left_of(place.forward) * (side * distance);
            if let Some(ground) = land.ground(point, at.y + GROUND_CEILING)
                && ground.height > at.y + PLATFORM_RISE
            {
                let height = ground.height - at.y;
                return Err(Refusal::RaisedGround { at, height });
            }
        }
    }
    Ok(())
}

/// The ground along the way of a deer from `start`, centimetres over it; `None` where it can't run there.
pub(crate) fn run_way(start: DVec3, heading: DVec3, land: &dyn Land) -> Option<[i16; GROUND]> {
    let mut ground = [0; GROUND];
    let mut last = 0.0;
    for (sample, height) in (1..).zip(&mut ground) {
        let point = start + heading * (spacing() * f64::from(sample));
        let here = land.ground(point, start.y + WAY_CEILING)?;
        let rise = here.height - start.y;
        if here.water
            || !(-WAY_BELOW..=WAY_ABOVE).contains(&rise)
            || (rise - last).abs() > WAY_SLOPE * spacing()
        {
            return None;
        }
        *height = centimetres(rise);
        last = rise;
    }
    Some(ground)
}

/// One side or the other, -1 or 1, and then the other one.
fn sides(rng: &mut Rng) -> [f64; 2] {
    let first = if rng.unit() < 0.5 { -1.0 } else { 1.0 };
    [first, -first]
}

/// Milliseconds into a clip at random.
fn into(clip: Clip, rng: &mut Rng) -> u16 {
    (rng.range(0.0, clip.length()) * 1000.0) as u16
}

/// A deer `distance` metres ahead.
pub(crate) fn deer(
    way: &dyn Way,
    distance: f64,
    land: &dyn Land,
    rng: &mut Rng,
    now: f64,
) -> Result<Animals, Refusal> {
    let place = plain_way(way, distance).ok_or(Refusal::Track)?;
    no_platform(&place, land)?;
    let start = Spot::at(place.position);
    let askew = rng.range(-ASKEW, ASKEW).to_radians();
    // across the track to the side with ground it can run away over
    let (heading, ground) = sides(rng)
        .into_iter()
        .find_map(|side| {
            let across = left_of(place.forward) * side;
            let heading = Heading::along(across * math::cos(askew) + place.forward * math::sin(askew));
            Some((heading, run_way(start.point(), heading.vector(), land)?))
        })
        .ok_or(Refusal::NoWayOff { at: place.position })?;
    Ok(Animals::Deer(DeerState {
        start,
        heading,
        born: Moment::at(now),
        grazed: into(Clip::DeerGrazing, rng),
        ground,
        alarm: None,
    }))
}

/// A herd of boars `distance` metres ahead, and which side it had better run to: whether the left one.
pub(crate) fn boars(
    way: &dyn Way,
    distance: f64,
    land: &dyn Land,
    rng: &mut Rng,
    now: f64,
) -> Result<(Animals, bool), Refusal> {
    // plain track to where they root, the way they run along it and some more past that
    plain_way(way, distance + RUN_ALONG).ok_or(Refusal::Track)?;
    let place = plain_way(way, distance).ok_or(Refusal::Track)?;
    no_platform(&place, land)?;
    let side = sides(rng)
        .into_iter()
        .find(|side| run_way(place.position, left_of(place.forward) * *side, land).is_some())
        .ok_or(Refusal::NoWayOff { at: place.position })?;
    let points = (0..=ROUTE).map_while(|i| {
        let distance = distance + i as f64 * ROUTE_STEP;
        way.place(distance, Switches::Stop).map(|place| place.position)
    });
    let route = Route::of(points).ok_or(Refusal::Track)?;
    let mut taken = [[0.0; 2]; BOARS];
    let boars = std::array::from_fn(|boar| {
        // each its own place, not too near another
        let mut spot = [0.0; 2];
        for _ in 0..60 {
            spot = [rng.range(0.0, HERD_LENGTH), rng.range(-HERD_WIDTH, HERD_WIDTH)];
            let near = |other: &[f64; 2]| DVec2::from(*other).distance(DVec2::from(spot)) < BOAR_GAP;
            if !taken[..boar].iter().any(near) {
                break;
            }
        }
        taken[boar] = spot;
        BoarState {
            along: centimetres(spot[0]),
            aside: centimetres(spot[1]),
            heading: Heading::along(turned(place.forward, rng.range(-180.0, 180.0))),
            rooted: into(Clip::BoarRooting, rng),
            alarm: None,
            veer: None,
            gone: false,
        }
    });
    let herd = HerdState {
        route,
        bed: bed_numbers(way.bed(distance)),
        born: Moment::at(now),
        boars,
    };
    Ok((Animals::Boars(Box::new(herd)), side > 0.0))
}

/// The way of a boar off the track to a side, `None` where it can't run there: the ground has to be as for a deer, but for the bed
/// of the track itself, which the ground of a scenery doesn't have.
pub(crate) fn veer(herd: &Herd, boar: usize, time: Moment, left: bool, land: &dyn Land) -> Option<VeerState> {
    let seconds = time.seconds();
    let way: Veer = herd.off_the_track(boar, seconds, if left { 1.0 } else { -1.0 })?;
    let bed = herd.bed_under(boar, seconds);
    let start = way.place(0).y;
    let (mut last, mut last_way) = (0.0, 0.0);
    let mut ground = Vec::with_capacity(super::state::VEER_GROUND);
    for sample in way.samples() {
        let point = way.place(sample);
        let here = land.ground(point, start + WAY_CEILING);
        let rise = if let Some(bed) = bed(point) {
            here.filter(|here| !here.water)
                .map_or(bed, |here| here.height.max(bed))
                - start
        } else {
            let here = here.filter(|here| !here.water)?;
            let rise = here.height - start;
            let run = (way.way(sample) - last_way).max(0.5);
            if !(-WAY_BELOW..=WAY_ABOVE).contains(&rise) || (rise - last).abs() > WAY_SLOPE * run {
                return None;
            }
            rise
        };
        ground.push(centimetres(rise));
        (last, last_way) = (metres(centimetres(rise)), way.way(sample));
    }
    Some(VeerState { time, left, ground })
}
