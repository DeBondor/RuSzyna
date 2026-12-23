// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/flankzones.h, vehicle/dynamic/flankzones.cpp, vehicle/flankcontact.h (ZoneReach)
//! The fouling zones of the switches: the tracks along each way of a switch from its points on, up to its fouling point and a
//! vehicle length past it, over both ways of the switches of a ladder beyond it.
//!
//! Made once from the tracks. A vehicle with an axle on none of these tracks is never looked at for a contact from the side.

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{TrackKind, Way};
use rsz_track::{Link, Network, Segment};

use super::fouling::{self, NOMINAL, nearest_on};

/// How far along each way of a switch its fouling point is looked for \[m\]: past the frogs of the flattest turnouts.
const TRACE_LENGTH: f64 = 200.0;
/// How far the zone goes on past the fouling point \[m\]: a vehicle with an axle there reaches back over it with its end.
const ZONE_MARGIN: f64 = 30.0;
/// Between the points of the axis of a way \[m\].
const SAMPLE_STEP: f64 = 1.0;
/// The most ways of tracks the zone of one way of a switch walks: a guard against tracks which loop back on themselves.
pub const ZONE_WAYS: usize = 256;
/// The most tracks the axis of a way goes over.
const TRACE_TRACKS: usize = 64;

/// A way of a track a walk goes over.
pub trait Step: Copy {
    /// Names a track.
    type Track: Copy + PartialEq;

    /// The track.
    fn track(&self) -> Self::Track;
    /// The way of it.
    fn path(&self) -> u8;
}

/// The tracks the fouling zone of a switch takes along one of its ways: from the switch on, over every way of the switches the
/// walk runs onto from their points, as long as a track starts short of the limit \[m\] from the points of the first switch.
/// `next` gives the steps that follow one, `length` that of its way \[m\]. Each way of a track is walked once, from the nearest
/// start it is met at; each track is told once, in the order the walk met them, the first switch among them.
pub fn zone_reach<S: Step>(
    first: S,
    limit: f64,
    next: impl Fn(&S) -> Vec<S>,
    length: impl Fn(&S) -> f64,
) -> Vec<S::Track> {
    let mut tracks = Vec::new();
    let mut walked: Vec<(S::Track, u8)> = Vec::new();
    let mut open = vec![(first, 0.0)];
    while walked.len() < ZONE_WAYS {
        // the nearest first: a way met again further on is walked already
        let nearest = (0..open.len()).reduce(
            |best, index| {
                if open[index].1 < open[best].1 { index } else { best }
            },
        );
        let Some((step, start)) = nearest.map(|index| open.remove(index)) else {
            break;
        };
        let way = (step.track(), step.path());
        let long = length(&step);
        if long.is_nan() || long <= 0.0 || walked.contains(&way) {
            continue;
        }
        walked.push(way);
        if !tracks.contains(&step.track()) {
            tracks.push(step.track());
        }
        if start + long < limit {
            open.extend(next(&step).into_iter().map(|following| (following, start + long)));
        }
    }
    tracks
}

#[derive(Clone, Copy)]
struct Walk {
    track: TrackId,
    path: u8,
    forwards: bool,
}

impl Step for Walk {
    type Track = TrackId;

    fn track(&self) -> TrackId {
        self.track
    }

    fn path(&self) -> u8 {
        self.path
    }
}

/// The rail track a walk goes on to, with the end it comes in by.
fn onto(network: &Network, step: Walk) -> Option<Link> {
    let (link, _) = network.onward(step.track, step.path, u8::from(step.forwards))?;
    let next = network.track(link.track)?;
    (next.kind != TrackKind::Cross && next.way == Way::Rail).then_some(link)
}

/// Both ways of a switch run onto from its points, the one joined to where the walk comes from of one run onto from its frog.
fn next_steps(network: &Network, step: Walk) -> Vec<Walk> {
    let Some(link) = onto(network, step) else {
        return Vec::new();
    };
    let is_switch = network
        .track(link.track)
        .is_some_and(|track| track.kind == TrackKind::Switch);
    let forwards = link.end == 0;
    let along = |path| Walk {
        track: link.track,
        path,
        forwards,
    };
    match (is_switch, forwards) {
        (true, true) => vec![along(0), along(1)],
        (true, false) => vec![along(link.path & 1)],
        (false, _) => vec![along(0)],
    }
}

fn segment(network: &Network, track: TrackId, path: u8) -> Option<&Segment> {
    network.track(track)?.paths.get(usize::from(path))
}

/// The axis of a way of a switch from its points on, over the first way of the switches it runs onto from their points.
#[derive(Default)]
struct Trace {
    points: Vec<DVec3>,
    /// Along it to each point \[m\].
    along: Vec<f64>,
}

impl Trace {
    fn of(network: &Network, switch: TrackId, path: u8) -> Self {
        let mut trace = Self::default();
        let mut done = 0.0;
        let mut step = Walk {
            track: switch,
            path,
            forwards: true,
        };
        for _ in 0..TRACE_TRACKS {
            let Some(segment) = segment(network, step.track, step.path).filter(|way| way.length() > 0.0)
            else {
                break;
            };
            trace.sample(segment, step.forwards, done);
            done += segment.length();
            if done >= TRACE_LENGTH {
                break;
            }
            // over the first way of a switch run onto from its points
            let Some(next) = next_steps(network, step).first().copied() else {
                break;
            };
            step = next;
        }
        trace
    }

    /// The points of a path from the end the way runs onto it at, which had run so far before it \[m\].
    fn sample(&mut self, segment: &Segment, forwards: bool, done: f64) {
        let length = segment.length();
        let mut at = if self.points.is_empty() { 0.0 } else { SAMPLE_STEP };
        loop {
            let distance = at.min(length);
            self.points
                .push(segment.point_at(if forwards { distance } else { length - distance }));
            self.along.push(done + distance);
            if distance >= length || done + distance >= TRACE_LENGTH {
                return;
            }
            at += SAMPLE_STEP;
        }
    }

    /// Along the way to the point of it nearest to the given one \[m\].
    fn along_to(&self, point: DVec3) -> f64 {
        let foot = nearest_on(&self.points, point);
        match (self.along.get(foot.segment), self.points.get(foot.segment)) {
            (Some(along), Some(start)) => {
                along + DVec3::new(foot.point.x - start.x, 0.0, foot.point.z - start.z).length()
            }
            _ => 0.0,
        }
    }
}

/// The zone of a switch.
#[derive(Clone, Debug, Default)]
struct Ways {
    /// The tracks past the switch along each of its ways.
    tracks: [Vec<TrackId>; 2],
    /// From the points along each way to the fouling point \[m\].
    fouling: [f64; 2],
    /// The axis of each way from the points up to the fouling point.
    axes: [Vec<DVec3>; 2],
}

/// The zone of a switch a track lies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Zone {
    /// The switch.
    pub switch: TrackId,
    /// The way of it the track lies on; none on the switch itself, where it is the one the axle is on.
    pub path: Option<u8>,
}

/// The fouling zones of all switches of the rails.
#[derive(Clone, Debug, Default)]
pub struct FlankZones {
    by_track: Vec<Vec<Zone>>,
    switches: Vec<Option<Box<Ways>>>,
}

impl FlankZones {
    /// Of all the tracks. The tracks a network adds on the run, for a vehicle which ran off the end of one, leave them as they
    /// are.
    pub fn new(network: &Network) -> Self {
        let count = network.tracks().len();
        let mut zones = Self {
            by_track: vec![Vec::new(); count],
            switches: vec![None; count],
        };
        for (index, track) in network.tracks().iter().enumerate() {
            if track.kind != TrackKind::Switch || track.way != Way::Rail || track.paths.len() < 2 {
                continue;
            }
            let switch = TrackId::from(index);
            let ways = ways_of(network, switch);
            zones.add(switch, Zone { switch, path: None });
            for (path, tracks) in (0..).zip(&ways.tracks) {
                for on in tracks {
                    zones.add(
                        *on,
                        Zone {
                            switch,
                            path: Some(path),
                        },
                    );
                }
            }
            zones.switches[index] = Some(Box::new(ways));
        }
        zones
    }

    fn add(&mut self, track: TrackId, zone: Zone) {
        if let Some(zones) = self.by_track.get_mut(track.index()) {
            zones.push(zone);
        }
    }

    /// The zones a track lies in.
    pub fn of_track(&self, track: TrackId) -> &[Zone] {
        self.by_track.get(track.index()).map_or(&[], Vec::as_slice)
    }

    fn ways(&self, switch: TrackId, path: u8) -> Option<(&Ways, usize)> {
        let ways = self.switches.get(switch.index())?.as_deref()?;
        (path < 2).then_some((ways, usize::from(path)))
    }

    /// The tracks of the zone of a switch along one of its ways, past the switch.
    pub fn tracks_of(&self, switch: TrackId, path: u8) -> &[TrackId] {
        self.ways(switch, path)
            .map_or(&[], |(ways, path)| &ways.tracks[path])
    }

    /// From the points of a switch along its way to its fouling point \[m\].
    pub fn fouling(&self, switch: TrackId, path: u8) -> f64 {
        self.ways(switch, path)
            .map_or(0.0, |(ways, path)| ways.fouling[path])
    }

    /// From a point to the axis of the way of a switch, from its points up to its fouling point, seen from above \[m\]; very far
    /// for a switch without a zone.
    pub fn clearance(&self, switch: TrackId, path: u8, point: DVec3) -> f64 {
        let Some((ways, path)) = self.ways(switch, path) else {
            return f64::MAX;
        };
        match ways.axes[path].as_slice() {
            [only] => DVec3::new(point.x - only.x, 0.0, point.z - only.z).length(),
            axis => nearest_on(axis, point).distance,
        }
    }

    /// How many switches have a zone.
    pub fn len(&self) -> usize {
        self.switches.iter().flatten().count()
    }

    /// Whether no switch has a zone.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

fn ways_of(network: &Network, switch: TrackId) -> Ways {
    let traces = [0, 1].map(|path| Trace::of(network, switch, path));
    let place = fouling::find(traces[0].points[..].into(), traces[1].points[..].into(), NOMINAL);
    let mut ways = Ways::default();
    for (path, trace) in traces.iter().enumerate() {
        let fouling = match place {
            Some(place) => trace.along_to(if path == 0 { place.main } else { place.branch }),
            // never far enough apart: the whole of the way walked
            None => trace.along.last().copied().unwrap_or(0.0),
        };
        ways.fouling[path] = fouling;
        // up to the fouling point, and the point past it
        let short = trace.along.iter().take_while(|along| **along < fouling).count();
        ways.axes[path] = trace.points.iter().take(short + 1).copied().collect();
        let first = Walk {
            track: switch,
            path: path as u8,
            forwards: true,
        };
        ways.tracks[path] = zone_reach(
            first,
            fouling + ZONE_MARGIN,
            |step| next_steps(network, *step),
            |step| segment(network, step.track, step.path).map_or(0.0, Segment::length),
        );
        ways.tracks[path].retain(|on| *on != switch);
    }
    // a track on both ways (they meet again) is no zone of either: the vehicles on it are in line
    let both: Vec<_> = ways.tracks[0]
        .iter()
        .filter(|on| ways.tracks[1].contains(on))
        .copied()
        .collect();
    for tracks in &mut ways.tracks {
        tracks.retain(|on| !both.contains(on));
    }
    ways
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Layout, at};

    #[derive(Clone, Copy)]
    struct Ladder(i32, u8);

    impl Step for Ladder {
        type Track = i32;

        fn track(&self) -> i32 {
            self.0
        }

        fn path(&self) -> u8 {
            self.1
        }
    }

    /// The switch 1, its way 0 on to the track 2, its way 1 onto the switch 3 from its points, whose way 0 goes on to the track
    /// 4 and its way 1 to the track 5, then 6. The track 4 runs on to 7, which joins it again.
    fn after(step: &Ladder) -> Vec<Ladder> {
        match *step {
            Ladder(1, 0) => vec![Ladder(2, 0)],
            Ladder(1, _) => vec![Ladder(3, 0), Ladder(3, 1)],
            Ladder(3, path) => vec![Ladder(4 + i32::from(path), 0)],
            Ladder(4, _) => vec![Ladder(7, 0)],
            Ladder(5, _) => vec![Ladder(6, 0)],
            Ladder(7, _) => vec![Ladder(4, 0)],
            _ => Vec::new(),
        }
    }

    #[test]
    fn the_zone_of_a_switch_of_a_ladder_takes_both_ways_of_the_next_switch() {
        // the switch 1 ends 30 m from its points, the switch 3 55 m on both its ways
        let reached = |path, limit| {
            let mut tracks = zone_reach(Ladder(1, path), limit, after, |step| match step.0 {
                1 => 30.0,
                3 => 25.0,
                5 => 100.0,
                _ => 50.0,
            });
            tracks.sort_unstable();
            tracks
        };
        assert_eq!(reached(1, 70.0), [1, 3, 4, 5]);
        // 3 starts short of 40 m, the tracks past it don't
        assert_eq!(reached(1, 40.0), [1, 3]);
        assert_eq!(reached(0, 70.0), [1, 2]);
        // far enough the whole ladder, each track once, the loop of 4 and 7 walked once
        assert_eq!(reached(1, 1.0e6), [1, 3, 4, 5, 6, 7]);
    }

    #[test]
    fn the_zone_of_a_switch_ends_a_vehicle_length_past_its_fouling_point() {
        let mut layout = Layout::default();
        layout.switch("switch", at(0.0, 0.0));
        layout.plain("main", at(0.0, 30.0), at(0.0, 60.0));
        layout.plain("main 2", at(0.0, 60.0), at(0.0, 160.0));
        layout.plain("branch", at(3.0, 30.0), at(8.0, 80.0));
        layout.plain("branch 2", at(8.0, 80.0), at(9.0, 90.0));
        layout.plain("before", at(0.0, -50.0), at(0.0, 0.0));
        let network = layout.build();
        let zones = FlankZones::new(&network);
        assert_eq!(zones.len(), 1);
        let id = |name| network.find(name).expect("the track is there");
        let switch = id("switch");
        // the branch is 3 m away at the frog and goes on 1:10 off the main track: 3.5 m is 5 m on
        assert!(
            (zones.fouling(switch, 0) - 35.0).abs() < 0.3,
            "{}",
            zones.fouling(switch, 0)
        );
        assert_eq!(zones.tracks_of(switch, 0), [id("main"), id("main 2")]);
        assert_eq!(zones.tracks_of(switch, 1), [id("branch")]);
        assert_eq!(
            zones.of_track(id("branch")),
            [Zone {
                switch,
                path: Some(1)
            }]
        );
        assert_eq!(zones.of_track(switch), [Zone { switch, path: None }]);
        assert!(zones.of_track(id("before")).is_empty() && zones.of_track(id("branch 2")).is_empty());
        assert!((zones.clearance(switch, 0, at(2.0, 20.0)) - 2.0).abs() < 1e-6);
        assert!(zones.clearance(switch, 0, at(0.0, 45.0)) > 9.0);
        assert_eq!(zones.clearance(id("main"), 0, at(0.0, 45.0)), f64::MAX);
    }
}
