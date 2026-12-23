// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackCheck.cpp
//! Checks the shape of the rail tracks of a scenery: curves with too high a speed limit, cant where there should be none or
//! too much of it, and joints which don't close. The rules of the first are those of [`rsz_track::check`], in words an author
//! can do something with; the joints are our own.

use std::collections::{HashMap, HashSet};

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_scenery::{Entry, Includes, Item, Name, TrackKind, Way};
use rsz_text::{Diagnostics, Location};
use rsz_track::check::{CheckedTrack, Criteria, Finding, Reference};
use rsz_track::{Names, Network, Settings};

use crate::fault::{By, Fault, Kind};
use crate::work::Work;

/// The name of a track without one, as it is written in a scenery.
const NAMELESS: &str = "none";

/// Two ends which join nothing and are nearer to each other than this were meant to be joined, metres. Tracks beside each
/// other are farther apart, even on a narrow gauge.
const NEAR: f64 = 0.5;

/// The rail tracks of a scenery, as they are read.
#[derive(Default)]
pub(crate) struct Tracks {
    entries: Vec<Entry>,
    /// A turntable is joined to its tracks only if there is a model of its name.
    models: HashSet<Name>,
}

impl Tracks {
    pub fn entry(&mut self, entry: &Entry) {
        match &entry.item {
            Item::Track(track) if track.way == Way::Rail => self.entries.push(entry.clone()),
            Item::Model(model) => self.models.extend(model.node.name.clone()),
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

impl Work<'_> {
    /// Checks the tracks of a scenery. Gives how many there are.
    pub fn check_tracks(&self, tracks: Tracks, user: &str) -> usize {
        let Tracks { entries, models } = tracks;
        let diagnostics = Diagnostics::default();
        let network = Network::new(&entries, &AllThere(&models), Settings::default(), &diagnostics);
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
}
