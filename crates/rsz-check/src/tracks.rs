// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackCheck.cpp
//! Checks the shape of the rail tracks of a scenery: curves with too high a speed limit, cant where there should be none or
//! too much of it, and joints which don't close. The rules of the first are those of [`rsz_track::check`], in words an author
//! can do something with; the joints are our own.

use std::collections::{HashMap, HashSet};

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{EventId, InstanceId, MemCellId, TrackId, math};
use rsz_scenery::{Entry, Includes, Item, Name, TrackKind, Way};
use rsz_text::{Diagnostics, Location};
use rsz_track::check::{CheckedTrack, Criteria, Finding, Reference};
use rsz_track::{Names, Network, Segment, Settings};

use crate::fault::{By, Fault, Kind};
use crate::track_foul::check_foul_vehicles;
use crate::work::Work;

/// The name of a track without one, as it is written in a scenery.
const NAMELESS: &str = "none";

/// Two ends which join nothing and are nearer to each other than this were meant to be joined, metres. Tracks beside each
/// other are farther apart, even on a narrow gauge.
const NEAR: f64 = 0.5;
/// A horizontal angle change at a joined rail end above this is a kink, degrees. Our own number, as the original has no such check:
/// a bogie with 3 m between its axles goes over it as over a curve of 57 m, tighter than any track vehicles are built for.
const MOST_KINK_DEG: f64 = 3.0;
/// Two tracks which turn back on each other by more than this lie over each other: mostly the same one written twice, degrees.
const FOLDED_DEG: f64 = 170.0;
/// A vertical gradient change at a joined rail end above this is a grade jump, permille (‰). Our own number.
const MOST_GRADE_JUMP: f64 = 15.0;
/// A cant change within a single track steeper than this (with more than [`MOST_CANT_RAMP_DELTA`] mm total) is too steep, mm/m.
/// Our own number, about the twist of a track at which trains are stopped.
const MOST_CANT_RAMP_RATE: f64 = 7.0;
/// An abrupt design cant step at a joined rail end above this is cant without a ramp, millimetres: under a bogie with 3 m between its
/// axles the track is twisted as by the steepest ramp allowed.
const MOST_CANT_JUMP: f64 = 3.0 * MOST_CANT_RAMP_RATE;
/// Minimum cant change over a single track to trigger the steep-ramp check, millimetres.
const MOST_CANT_RAMP_DELTA: f64 = 15.0;

/// The rail tracks of a scenery, as they are read.
#[derive(Default)]
pub(crate) struct Tracks {
    entries: Vec<Entry>,
    /// A turntable is joined to its tracks only if there is a model of its name.
    models: HashSet<Name>,
    /// Trainsets and loose vehicles placed in the scenery, for the fouling-point check.
    trains: Vec<Entry>,
}

impl Tracks {
    pub fn entry(&mut self, entry: &Entry) {
        match &entry.item {
            Item::Track(track) if track.way == Way::Rail => self.entries.push(entry.clone()),
            Item::Model(model) => self.models.extend(model.node.name.clone()),
            Item::Trainset(_) | Item::Vehicle(_) => self.trains.push(entry.clone()),
            _ => {}
        }
    }
}

/// Whatever a track names is there: what isn't, the check of the events tells.
struct AllThere<'t>(&'t HashSet<Name>);

impl Names for AllThere<'_> {
    fn event(&self, _: &str) -> Option<EventId> {
        Some(EventId(0))
    }

    fn cell(&self, _: &str) -> Option<MemCellId> {
        Some(MemCellId(0))
    }

    fn model(&self, name: &str) -> Option<InstanceId> {
        self.0.contains(name).then_some(InstanceId(0))
    }
}

/// How fast a curve can be gone through, and what happens then.
struct Bound<'c> {
    /// km/h.
    speed: f64,
    vehicle: &'c Reference,
    overturns: bool,
}

/// What the slowest of the vehicles makes of a curve.
fn bound<'c>(track: &CheckedTrack, criteria: &'c Criteria) -> Option<Bound<'c>> {
    let with = |vehicle: &Reference, velocity| {
        let track = CheckedTrack {
            velocity,
            ..track.clone()
        };
        track.check(&Criteria {
            references: vec![vehicle.clone()],
            unlimited_velocity: f64::INFINITY,
            ..criteria.clone()
        })
    };
    let bounds = criteria.references.iter().filter_map(|vehicle| {
        // a curve without a limit is told with the speed it takes
        let speed = with(vehicle, None).unlimited_speed?;
        let past = with(vehicle, Some(speed * (1.0 + 1e-9)));
        Some(Bound {
            speed,
            vehicle,
            overturns: past.kinds.contains(&Finding::Overturning),
        })
    });
    bounds.min_by(|one, other| one.speed.total_cmp(&other.speed))
}

/// The kinds of vehicles of the original in words which can be translated.
fn vehicle_name(vehicle: &Reference) -> &str {
    match &*vehicle.name {
        "EU07" => "an EU07 locomotive",
        "coach" => "a coach",
        other => other,
    }
}

impl Bound<'_> {
    fn text(&self) -> String {
        format!(
            "{} {} at {:.0} km/h",
            vehicle_name(self.vehicle),
            if self.overturns {
                "overturns"
            } else {
                "climbs the rail"
            },
            // rounded down, for whoever writes it into the scenery as the limit
            self.speed.floor()
        )
    }
}

/// The faults of the shape of one track, but for where it is.
fn faults_of(track: &CheckedTrack, criteria: &Criteria) -> Vec<Fault> {
    let found = track.check(criteria);
    let mut faults: Vec<Fault> = Vec::new();
    let name = match &*track.name {
        "" | "(none)" => NAMELESS,
        name => name,
    };
    let [first, last] = track.cant;
    let shape = format!(
        "radius {:.0} m, cant {first:.0} / {last:.0} mm",
        track.radius.max(0.0)
    );
    let limit = track.velocity.unwrap_or_default();
    for kind in &found.kinds {
        let bound = || {
            bound(track, criteria)
                .map(|bound| bound.text())
                .unwrap_or_default()
        };
        let (kind, detail) = match kind {
            // a curve which does both is told of once, with what happens first
            Finding::Overturning | Finding::Climbing => (
                Kind::TrackTooFast,
                format!("limit {limit:.0} km/h, but {}; {shape}", bound()),
            ),
            Finding::UnlimitedCurve => (Kind::CurveWithoutLimit, format!("{}; {shape}", bound())),
            Finding::CantOnStraight => (
                Kind::CantOnStraight,
                format!("cant {first:.0} / {last:.0} mm at its ends"),
            ),
            Finding::CantExcess => (
                Kind::CantTooHigh,
                format!(
                    "cant {first:.0} / {last:.0} mm at its ends, {:.0} mm at most",
                    criteria.most_cant
                ),
            ),
            Finding::TightCurve => (
                Kind::TightCurve,
                format!("radius {:.0} m, limit {limit:.0} km/h", track.radius),
            ),
            Finding::Uneven => {
                let mut parts = found.text.split("; ");
                let values = parts
                    .find_map(|part| part.strip_prefix("uneven "))
                    .and_then(|part| part.split(" mm out of range").next());
                (Kind::TrackUneven, values.unwrap_or_default().to_owned())
            }
        };
        if faults.last().is_none_or(|last| last.kind != kind) {
            faults.push(Fault::new(kind, Location::new("", 0), name).detail(detail));
        }
    }
    faults
}

/// Whether trains are to go along it. Buffer stops and wheel chocks are put together of short pieces of rail which rise steeply,
/// lie crosswise or are closed; that those don't join is no fault.
fn is_way(network: &Network, id: TrackId) -> bool {
    const SHORTEST: f64 = 1.0;
    const STEEPEST: f64 = 0.1;
    network.velocity(id) != 0.0
        && network.track(id).is_some_and(|track| {
            // the tracks around a turntable are joined when it turns to them
            track.kind != TrackKind::Table
                && track.paths.iter().all(|path| {
                    let length = path.length();
                    length >= SHORTEST && (path.end(1).y - path.end(0).y).abs() <= STEEPEST * length
                })
        })
}

/// An end which joins nothing.
struct FreeEnd {
    track: usize,
    place: DVec3,
}

fn free_ends(network: &Network) -> Vec<FreeEnd> {
    let mut ends = Vec::new();
    for (index, track) in network.tracks().iter().enumerate() {
        let id = TrackId::from(index);
        if !is_way(network, id) {
            continue;
        }
        let paths = track.paths.iter().zip(&network.state(id).links);
        for (path, (segment, links)) in paths.enumerate() {
            for (end, link) in links.iter().enumerate() {
                // both ways of a switch begin at one point
                let is_twin = track.kind == TrackKind::Switch && path == 1 && end == 0;
                let place = segment.end(end);
                if !is_twin && place.is_finite() && link.is_none() {
                    ends.push(FreeEnd { track: index, place });
                }
            }
        }
    }
    ends
}

/// The pairs of ends which nearly meet, each end with the nearest of the others, and how far apart they are.
fn gaps(ends: &[FreeEnd]) -> Vec<(&FreeEnd, &FreeEnd, DVec3)> {
    let cell = |place: DVec3| ((place.x / NEAR).floor() as i64, (place.z / NEAR).floor() as i64);
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (index, end) in ends.iter().enumerate() {
        cells.entry(cell(end.place)).or_default().push(index);
    }
    let nearest = |index: usize| {
        let own = &ends[index];
        let (x, z) = cell(own.place);
        let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| (dx, dz)));
        around
            .filter_map(|(dx, dz)| cells.get(&(x.saturating_add(dx), z.saturating_add(dz))))
            .flatten()
            .filter(|other| ends[**other].track != own.track)
            .map(|other| (*other, (ends[*other].place - own.place).length()))
            .filter(|(_, gap)| *gap < NEAR)
            .min_by(|one, other| one.1.total_cmp(&other.1).then(one.0.cmp(&other.0)))
            .map(|(other, _)| other)
    };
    let nearest: Vec<Option<usize>> = (0..ends.len()).map(nearest).collect();
    let pairs = nearest.iter().enumerate().filter_map(|(index, other)| {
        let other = (*other)?;
        // told once, by the later of the two; one whose neighbour has a nearer one tells it alone
        let is_mutual = nearest.get(other).copied().flatten() == Some(index);
        (!is_mutual || other < index).then(|| {
            let (own, other) = (&ends[index], &ends[other]);
            (own, other, other.place - own.place)
        })
    });
    pairs.collect()
}

/// Direction pointing into `segment` from `end` (0 = start, 1 = end).
fn end_tangent(segment: &Segment, end: usize) -> Option<DVec3> {
    let dir = segment.end_direction(end);
    let dir = if dir.x * dir.x + dir.z * dir.z > 1e-8 {
        dir
    } else {
        let step = 0.5_f64.min(0.25 * segment.length());
        if end == 0 {
            segment.point_at(step) - segment.end(0)
        } else {
            segment.point_at(segment.length() - step) - segment.end(1)
        }
    };
    (dir.x * dir.x + dir.z * dir.z > 1e-8).then_some(dir)
}

/// Design cant at an end of a track \[mm\], signed along the track's own 0 -> 1 direction.
fn design_cant_mm(segment: &Segment, end: usize, gauge: f64) -> f64 {
    let spacing = 1000.0 * rsz_dynamics::derailment::contact_spacing(gauge);
    spacing * math::sin(f64::from(segment.design_roll(end)))
}

/// Checks every joined pair of rail tracks for kinks, gradient jumps, and cant jumps without a ramp,
/// and each track for overly steep cant ramps.
fn check_joints(network: &Network, tell: &dyn Fn(usize, Fault)) {
    let track_name = |index: usize| {
        network
            .tracks()
            .get(index)
            .and_then(|track| track.name.as_deref())
            .unwrap_or(NAMELESS)
            .to_owned()
    };
    for (a_idx, track_a) in network.tracks().iter().enumerate() {
        let a_id = TrackId::from(a_idx);
        if !is_way(network, a_id) || matches!(track_a.kind, TrackKind::Cross | TrackKind::Table) {
            continue;
        }
        let gauge_a = f64::from(track_a.width);
        // Check steep cant ramp within a single plain track
        if track_a.kind == TrackKind::Plain {
            let seg = track_a.path(0);
            let length = seg.length();
            if length >= 1.0 {
                let c0 = design_cant_mm(seg, 0, gauge_a);
                let c1 = design_cant_mm(seg, 1, gauge_a);
                let delta = (c1 - c0).abs();
                let rate = delta / length;
                if delta > MOST_CANT_RAMP_DELTA && rate > MOST_CANT_RAMP_RATE {
                    let detail = format!("cant changes by {delta:.0} mm over {length:.0} m ({rate:.1} mm/m)");
                    tell(
                        a_idx,
                        Fault::new(Kind::CantJump, Location::new("", 0), track_name(a_idx)).detail(detail),
                    );
                }
            }
        }
        let links_a = &network.state(a_id).links;
        for (a_path, (seg_a, path_links)) in track_a.paths.iter().zip(links_a).enumerate() {
            for (a_end, link) in path_links.iter().enumerate() {
                let Some(link) = link else { continue };
                let b_idx = link.track.index();
                let b_path = usize::from(link.path);
                let b_end = usize::from(link.end);
                // Visit each unordered pair of joined ends once.
                if (a_idx, a_path, a_end) >= (b_idx, b_path, b_end) {
                    continue;
                }
                if !is_way(network, link.track) {
                    continue;
                }
                let Some(track_b) = network.track(link.track) else {
                    continue;
                };
                if matches!(track_b.kind, TrackKind::Cross | TrackKind::Table) {
                    continue;
                }
                let Some(seg_b) = track_b.paths.get(b_path) else {
                    continue;
                };
                let place = seg_a.end(a_end);
                if !place.is_finite() {
                    continue;
                }
                let name_a = track_name(a_idx);
                let name_b = track_name(b_idx);
                let at_place = format!("x {:.2}, z {:.2}", place.x, place.z);
                if let (Some(tan_a), Some(tan_b)) = (end_tangent(seg_a, a_end), end_tangent(seg_b, b_end)) {
                    // Direction leaving A across the joint and entering B across the joint.
                    let out_a = -tan_a;
                    let in_b = tan_b;
                    let ha = DVec2::new(out_a.x, out_a.z).normalize();
                    let hb = DVec2::new(in_b.x, in_b.z).normalize();
                    let angle = ha.dot(hb).clamp(-1.0, 1.0).acos().to_degrees();
                    // Diverging switch points intentionally branch off the incoming track at the blade angle.
                    let is_switch_branch = (track_a.kind == TrackKind::Switch && a_path == 1 && a_end == 0)
                        || (track_b.kind == TrackKind::Switch && b_path == 1 && b_end == 0);
                    if !is_switch_branch && angle > MOST_KINK_DEG {
                        let detail = if angle > FOLDED_DEG {
                            format!(
                                "goes back the way of the track \"{name_b}\", as if laid over it; at {at_place}"
                            )
                        } else {
                            format!("{angle:.1}° to the track \"{name_b}\"; at {at_place}")
                        };
                        tell(
                            a_idx,
                            Fault::new(Kind::TrackKink, Location::new("", 0), name_a.clone()).detail(detail),
                        );
                    }
                    let grade_a = 1000.0 * out_a.y / out_a.x.hypot(out_a.z);
                    let grade_b = 1000.0 * in_b.y / in_b.x.hypot(in_b.z);
                    let grade_jump = (grade_b - grade_a).abs();
                    if grade_jump > MOST_GRADE_JUMP {
                        let detail = format!(
                            "{grade_jump:.0}‰ ({grade_a:+.0}‰ to {grade_b:+.0}‰) at the track \"{name_b}\"; at {at_place}"
                        );
                        tell(
                            a_idx,
                            Fault::new(Kind::GradeJump, Location::new("", 0), name_a.clone()).detail(detail),
                        );
                    }
                }
                // Design cant jump across the joint (using un-averaged design_roll).
                let gauge_b = f64::from(track_b.width);
                let sign_a = if a_end == 1 { 1.0 } else { -1.0 };
                let sign_b = if b_end == 0 { 1.0 } else { -1.0 };
                let cant_a = sign_a * design_cant_mm(seg_a, a_end, gauge_a);
                let cant_b = sign_b * design_cant_mm(seg_b, b_end, gauge_b);
                let cant_jump = (cant_b - cant_a).abs();
                if cant_jump > MOST_CANT_JUMP {
                    let detail = format!(
                        "{cant_a:.0} to {cant_b:.0} mm ({cant_jump:.0} mm) at the track \"{name_b}\"; at {at_place}"
                    );
                    tell(
                        a_idx,
                        Fault::new(Kind::CantJump, Location::new("", 0), name_a).detail(detail),
                    );
                }
            }
        }
    }
}

impl Work<'_> {
    /// Checks the tracks of a scenery. Gives how many there are.
    pub fn check_tracks(&self, tracks: Tracks, user: &str) -> usize {
        let Tracks {
            entries,
            models,
            trains,
        } = tracks;
        let diagnostics = Diagnostics::default();
        let mut network = Network::new(&entries, &AllThere(&models), Settings::default(), &diagnostics);
        let ways: HashMap<(&str, u32), &Includes> = entries
            .iter()
            .rev()
            .map(|entry| ((&*entry.at.file, entry.at.line), &entry.from))
            .collect();
        let mut said = diagnostics.take();
        for one in &mut said {
            let from = ways.get(&(&*one.at.file, one.at.line));
            one.included_from = from.into_iter().flat_map(|from| from.iter()).cloned().collect();
        }
        self.faults.add_text(said, user);

        // a track of the network has the number of its entry, for all of them are tracks
        let tell = |index: usize, mut fault: Fault| {
            let Some(entry) = entries.get(index) else { return };
            fault.at = entry.at.clone();
            let from = Some(&entry.from);
            self.faults.add(fault.by(By { name: user, from }));
        };
        let criteria = Criteria::default();
        let mut count = 0;
        for index in 0..entries.len() {
            if self.watch.cancel.is_cancelled() {
                return count;
            }
            if let Some(track) = network.checked(TrackId::from(index)) {
                count += 1;
                for fault in faults_of(&track, &criteria) {
                    tell(index, fault);
                }
            }
        }
        check_joints(&network, &tell);
        let ends = free_ends(&network);
        let name = |end: &FreeEnd| {
            let track = network.tracks().get(end.track);
            track
                .and_then(|track| track.name.as_deref())
                .unwrap_or(NAMELESS)
                .to_owned()
        };
        for (own, other, gap) in gaps(&ends) {
            let place = own.place;
            let detail = format!(
                "{:.1} cm to the track \"{}\", {:.1} cm of it in height; at x {:.2}, z {:.2}",
                gap.length() * 100.0,
                name(other),
                gap.y.abs() * 100.0,
                // without the height: that of the network is of the top of the rails, not as it is written
                place.x,
                place.z
            );
            let fault = Fault::new(Kind::BrokenJoint, Location::new("", 0), name(own));
            tell(own.track, fault.detail(detail));
        }
        check_foul_vehicles(self, &mut network, &trains, user);
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stage;
    use crate::testing::{Game, faults_of as faults_in};

    /// A track from one point to another, `middle` being the control points of its curve.
    fn track(
        name: &str,
        limit: f64,
        cant: f64,
        [from, to]: [[f64; 2]; 2],
        middle: Option<[[f64; 2]; 2]>,
    ) -> String {
        let turn = middle.map_or([[0.0; 2]; 2], |[one, other]| {
            [
                [one[0] - from[0], one[1] - from[1]],
                [other[0] - to[0], other[1] - to[1]],
            ]
        });
        let point = |[x, z]: [f64; 2]| format!("{x} 0 {z}");
        format!(
            "node -1 0 {name} track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 {} {cant} {} {} {} {cant} 0 \
             velocity {limit} endtrack\n",
            point(from),
            point(turn[0]),
            point(turn[1]),
            point(to)
        )
    }

    /// A quarter of a circle to the right, by the usual length of the control vectors.
    fn quarter(name: &str, limit: f64, radius: f64) -> String {
        let pull = radius * 0.552_285;
        track(
            name,
            limit,
            0.0,
            [[0.0, 0.0], [radius, radius]],
            Some([[0.0, pull], [radius - pull, radius]]),
        )
    }

    fn told(scenery: &str) -> Vec<Fault> {
        let game = Game::new(&[("scenery/a.scn", scenery)]);
        faults_in(&game, &[Stage::Tracks])
    }

    #[test]
    fn a_good_line_has_no_faults() {
        let line = [
            track("t1", 100.0, 0.0, [[0.0, -100.0], [0.0, 0.0]], None),
            quarter("t2", 60.0, 300.0),
            // it joins within the 2 cm the game allows
            track("t3", 100.0, 0.0, [[300.01, 300.0], [400.0, 300.0]], None),
            // beside it
            track("t4", 100.0, 0.0, [[300.0, 304.0], [400.0, 304.0]], None),
        ];
        assert_eq!(told(&line.concat()), []);
    }

    #[test]
    fn a_curve_which_overturns_what_goes_by_its_limit() {
        let faults = told(
            &(quarter("fast", 140.0, 300.0) + &track("lean", 80.0, 3.0, [[900.0, 0.0], [900.0, 90.0]], None)),
        );
        let [fast, lean] = &faults[..] else {
            panic!("{faults:#?}")
        };
        assert_eq!(
            (fast.kind, &*fast.target, fast.at.line),
            (Kind::TrackTooFast, "fast", 1)
        );
        assert!(
            fast.detail
                .starts_with("limit 140 km/h, but an EU07 locomotive overturns at 10"),
            "{}",
            fast.detail
        );
        assert!(
            fast.detail.contains("; radius 29") || fast.detail.contains("; radius 30"),
            "{}",
            fast.detail
        );
        assert_eq!((lean.kind, lean.at.line), (Kind::CantOnStraight, 2));
        assert_eq!(lean.detail, "cant 79 / 79 mm at its ends");
    }

    #[test]
    fn limits_which_arent_there_and_tight_curves() {
        let faults = told(&quarter("free", -1.0, 150.0));
        assert_eq!(
            (faults[0].kind, faults.len()),
            (Kind::CurveWithoutLimit, 1),
            "{faults:#?}"
        );
        assert_eq!(faults[0].severity, rsz_text::Severity::Info);
        let faults = told(&quarter("loop", 60.0, 30.0));
        let kinds: Vec<Kind> = faults.iter().map(|fault| fault.kind).collect();
        assert_eq!(kinds, [Kind::TrackTooFast, Kind::TightCurve]);
        assert!(
            faults[1].detail.ends_with("limit 60 km/h"),
            "{}",
            faults[1].detail
        );
        // nobody goes over a closed track
        assert_eq!(told(&quarter("shut", 0.0, 30.0)), []);
    }

    #[test]
    fn unevenness_is_told_by_its_words() {
        let mut one = CheckedTrack {
            name: "x".into(),
            velocity: Some(100.0),
            radius: 300.0,
            cant: [170.0, 170.0],
            ..CheckedTrack::default()
        };
        one.uneven.side = Some(40.0);
        one.uneven.cross = Some(26.0);
        let faults = faults_of(&one, &Criteria::default());
        let found: Vec<_> = faults.iter().map(|fault| (fault.kind, &*fault.detail)).collect();
        assert_eq!(
            found,
            [
                (Kind::CantTooHigh, "cant 170 / 170 mm at its ends, 160 mm at most"),
                (Kind::TrackUneven, "side 40, cross 26"),
            ]
        );
    }

    #[test]
    fn a_joint_which_doesnt_close_is_told_once() {
        let line = [
            track("t1", 100.0, 0.0, [[0.0, 0.0], [0.0, 100.0]], None),
            track("t2", 100.0, 0.0, [[0.05, 100.0], [0.0, 200.0]], None),
        ];
        let faults = told(&line.concat());
        let [joint] = &faults[..] else {
            panic!("{faults:#?}")
        };
        assert_eq!(
            (joint.kind, &*joint.target, joint.at.line),
            (Kind::BrokenJoint, "t2", 2)
        );
        assert_eq!(
            joint.detail,
            "5.0 cm to the track \"t1\", 0.0 cm of it in height; at x 0.05, z 100.00"
        );
    }

    #[test]
    fn a_buffer_stop_made_of_rails_is_no_broken_line() {
        let ramp = "node -1 0 r track normal 1 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0.9 100.3 0  0 0 0  0 0 0  0 0 101 0  0 endtrack\n";
        let line = [
            track("t1", 100.0, 0.0, [[0.0, 0.0], [0.0, 100.0]], None),
            ramp.to_owned(),
            track("t2", 0.0, 0.0, [[0.1, 100.0], [30.0, 100.0]], None),
            track("t3", 100.0, 0.0, [[-0.1, 100.0], [-0.1, 100.5]], None),
        ];
        assert_eq!(told(&line.concat()), []);
    }

    #[test]
    fn a_template_is_told_with_its_use() {
        let scenery = "\ninclude curve.inc 5 end\n";
        let curve = quarter("c(p1)", 140.0, 300.0);
        let game = Game::new(&[("scenery/a.scn", scenery), ("scenery/curve.inc", &curve)]);
        let faults = faults_in(&game, &[Stage::Tracks]);
        assert_eq!(&*faults[0].target, "c5");
        assert_eq!(faults[0].included_from, [Location::new("scenery/a.scn", 2)]);
    }

    #[test]
    fn a_track_which_is_no_track() {
        let faults = told(&track("t1", 100.0, 0.0, [[5.0, 5.0], [5.0, 5.0]], None));
        assert_eq!(faults[0].kind, Kind::Text);
        assert!(faults[0].target.contains("it has no length"), "{faults:#?}");
    }

    #[test]
    fn kinks_grade_jumps_and_cant_jumps_are_found_and_translated() {
        // Horizontal kink: 0 -> (0,0,100) then (0,0,100) -> (20,0,200) (~11.3 deg kink)
        let kinked = [
            track("t1", 100.0, 0.0, [[0.0, 0.0], [0.0, 100.0]], None),
            track("t2", 100.0, 0.0, [[0.0, 100.0], [20.0, 200.0]], None),
        ];
        let faults = told(&kinked.concat());
        let [kink] = &faults[..] else {
            panic!("{faults:#?}")
        };
        assert_eq!((kink.kind, &*kink.target), (Kind::TrackKink, "t1"));
        assert!(
            kink.detail.contains("11.3° to the track \"t2\""),
            "{}",
            kink.detail
        );
        assert_ne!(
            crate::texts::detail_of(kink, rsz_addon::Language::Polish),
            kink.detail
        );

        // the same track written twice: both leave their joint the same way
        let twice = [
            track("t1", 100.0, 0.0, [[0.0, 0.0], [0.0, 100.0]], None),
            track("t2", 100.0, 0.0, [[0.0, 0.0], [0.0, 100.0]], None),
        ];
        let faults = told(&twice.concat());
        let folded = faults.first().unwrap_or_else(|| panic!("nothing was found"));
        assert_eq!(folded.kind, Kind::TrackKink);
        assert!(folded.detail.contains("laid over it"), "{}", folded.detail);
        assert_ne!(
            crate::texts::detail_of(folded, rsz_addon::Language::Polish),
            folded.detail
        );

        // Grade jump: flat (0‰) into +30‰ climb
        let grade = "node -1 0 g1 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 0 0  0 0 0  0 0 0  0 0 100 0  0 velocity 100 endtrack\n\
             node -1 0 g2 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 100 0  0 0 0  0 0 0  0 3 200 0  0 velocity 100 endtrack\n";
        let faults = told(grade);
        let [jump] = &faults[..] else {
            panic!("{faults:#?}")
        };
        assert_eq!((jump.kind, &*jump.target), (Kind::GradeJump, "g1"));
        assert!(jump.detail.contains("30‰"), "{}", jump.detail);
        assert_ne!(
            crate::texts::detail_of(jump, rsz_addon::Language::Polish),
            jump.detail
        );

        // Cant jump at joint: 0 mm meeting ~38 mm (1.5 deg) without a ramp (keeps centerline within 2 cm join tolerance)
        let pull = 300.0 * 0.552_285;
        let cant = format!(
            "node -1 0 s1 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 -100 0  0 0 0  0 0 0  0 0 0 0  0 velocity 80 endtrack\n\
             node -1 0 c1 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 0 1.5  0 0 {pull}  {} 0 0  300 0 300 1.5  0 velocity 80 endtrack\n",
            -pull
        );
        let faults = told(&cant);
        let cant_jump = faults
            .iter()
            .find(|fault| fault.kind == Kind::CantJump)
            .unwrap_or_else(|| panic!("{faults:#?}"));
        assert_eq!(&*cant_jump.target, "s1");
        assert!(cant_jump.detail.contains("39 mm"), "{}", cant_jump.detail);
        assert_ne!(
            crate::texts::detail_of(cant_jump, rsz_addon::Language::Polish),
            cant_jump.detail
        );

        // Steep cant ramp on a single track: 0 -> 3 deg (79 mm) over 10 m = 7.9 mm/m (> 7 mm/m)
        let ramp = "node -1 0 r1 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 0 0  0 0 3  0 0 -3  0.2 0 10 3  0 velocity 40 endtrack\n";
        let faults = told(ramp);
        let steep_ramp = faults
            .iter()
            .find(|fault| fault.kind == Kind::CantJump)
            .unwrap_or_else(|| panic!("{faults:#?}"));
        assert_eq!(&*steep_ramp.target, "r1");
        assert!(steep_ramp.detail.contains("mm/m"), "{}", steep_ramp.detail);
        assert_ne!(
            crate::texts::detail_of(steep_ramp, rsz_addon::Language::Polish),
            steep_ramp.detail
        );
    }

    #[test]
    fn a_vehicle_foul_of_a_switch_at_the_start_is_found() {
        let scenery = "\
node -1 0 sw track switch 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
 0 0 0 0  0 0 10  0 0 -10  0 0 30 0  0 \
 0 0 0 0  0 0 10  -1 0 -10  2 0 30 0  0 endtrack
node -1 0 main track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
 0 0 30 0  0 0 0  0 0 0  0 0 130 0  0 endtrack
node -1 0 branch track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
 2 0 30 0  0 0 0  0 0 0  12 0 130 0  0 endtrack
trainset none branch 14 0
node -1 0 wagon1 dynamic car skin w1 0 nobody 0 0 enddynamic
endtrainset
";
        let fiz = "Param. Category=train\nDimensions: L=16 W=3 H=4\nWheels: Ad=0 Bd=10\n";
        let game = Game::new(&[("scenery/a.scn", scenery), ("dynamic/car/w1.fiz", fiz)]);
        let faults = faults_in(&game, &[Stage::Tracks]);
        let foul = faults
            .iter()
            .find(|fault| fault.kind == Kind::VehicleFoul)
            .unwrap_or_else(|| panic!("{faults:#?}"));
        assert_eq!(&*foul.target, "wagon1");
        assert!(foul.detail.contains("switch \"sw\""), "{}", foul.detail);
        assert_ne!(
            crate::texts::detail_of(foul, rsz_addon::Language::Polish),
            foul.detail
        );
    }
}
