// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp, world/Segment.cpp
//! The lines of the map of a scenery: the rail tracks as polylines, and which of them are set, taken, or ahead of the trains.

use std::collections::BTreeSet;

use rsz_core::TrackId;
use rsz_core::glam::DVec3;
use rsz_scenery::{TrackKind, Way};

use crate::network::Network;

/// A path of a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MapPath {
    /// The track.
    pub track: TrackId,
    /// Of a switch: 0 the main path, 1 the branch. 0 of any other.
    pub path: u8,
}

/// A line of the map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapLine {
    /// The path it shows.
    pub of: MapPath,
    /// Its points in the world, from the start of the path to its end.
    pub points: Vec<DVec3>,
}

/// What is told apart on the map by its colour.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MapMarks {
    /// The way each switch is set to.
    pub set: Vec<MapPath>,
    /// The tracks with vehicles on them.
    pub occupied: Vec<MapPath>,
    /// The tracks around those, with the switches as they are set. Of a switch the path it is set to.
    pub around: Vec<MapPath>,
}

impl Network {
    fn is_on_map(&self, track: TrackId) -> bool {
        self.track(track).is_some_and(|track| {
            let shape = matches!(track.kind, TrackKind::Plain | TrackKind::Switch);
            track.way == Way::Rail && shape && !track.made
        })
    }

    fn taken_path(&self, track: TrackId) -> MapPath {
        let switch = self
            .track(track)
            .is_some_and(|owner| owner.kind == TrackKind::Switch);
        MapPath {
            track,
            path: if switch { self.state(track).set & 1 } else { 0 },
        }
    }

    /// The lines of the rail tracks: of a plain one its path, of a switch both. They have a point for every second interval of the
    /// path, which is enough for a map.
    pub fn map_lines(&self) -> Vec<MapLine> {
        let mut lines = Vec::new();
        for track in (0..self.tracks().len()).map(TrackId::from) {
            if !self.is_on_map(track) {
                continue;
            }
            for (path, segment) in (0..).zip(self.tracks()[track.index()].paths.iter().take(2)) {
                let steps = segment.intervals() / 2;
                let mut points = vec![segment.end(0)];
                points.extend((1..steps).map(|step| segment.point(step as f64 / steps as f64)));
                points.push(segment.end(1));
                lines.push(MapLine {
                    of: MapPath { track, path },
                    points,
                });
            }
        }
        lines
    }

    /// What of the lines is marked now. From each track with a vehicle on it `reach` metres of tracks are marked each way.
    pub fn map_marks(&self, reach: f64) -> MapMarks {
        let mut marks = MapMarks::default();
        let mut around = BTreeSet::new();
        for track in (0..self.tracks().len())
            .map(TrackId::from)
            .filter(|track| self.is_on_map(*track))
        {
            let taken = self.taken_path(track);
            if self.tracks()[track.index()].kind == TrackKind::Switch {
                marks.set.push(taken);
            }
            if self.is_empty(track) {
                continue;
            }
            marks.occupied.push(taken);
            for end in [0, 1] {
                let mut left = reach;
                let mut at = (track, taken.path, end);
                let mut seen = BTreeSet::from([track]);
                while left > 0.0
                    && let Some((link, _)) = self.onward(at.0, at.1, at.2)
                    && self.is_on_map(link.track)
                    && seen.insert(link.track)
                {
                    let next = self.taken_path(link.track);
                    around.insert(next);
                    left -= self.tracks()[link.track.index()].path(next.path).length();
                    // from behind a switch the route goes on past its points only the way it is set
                    at = (link.track, next.path, 1 - (link.end & 1));
                }
            }
        }
        marks.around = around.into_iter().collect();
        marks
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::VehicleId;
    use rsz_scenery::Way;

    use super::*;
    use crate::Train;
    use crate::tests::{Layout, at};

    #[test]
    fn the_lines_and_what_is_marked() {
        let mut layout = Layout::default();
        layout.plain("a", at(0.0, 0.0), at(0.0, 100.0));
        layout.switch("sw", at(0.0, 100.0));
        layout.plain("b", at(0.0, 130.0), at(0.0, 230.0));
        layout.plain("c", at(3.0, 130.0), at(3.0, 230.0));
        layout.plain("d", at(0.0, 230.0), at(0.0, 330.0));
        layout.plain("road", at(9.0, 0.0), at(9.0, 100.0)).way = Way::Road;
        let mut network = layout.build();
        let lines = network.map_lines();
        let paths: Vec<_> = lines.iter().map(|line| (line.of.track.0, line.of.path)).collect();
        assert_eq!(paths, [(0, 0), (1, 0), (1, 1), (2, 0), (3, 0), (4, 0)]);
        for line in &lines {
            let segment = network.tracks()[line.of.track.index()].path(line.of.path);
            assert_eq!(
                [line.points[0], *line.points.last().unwrap()],
                [segment.end(0), segment.end(1)]
            );
            let length: f64 = line.points.windows(2).map(|pair| pair[0].distance(pair[1])).sum();
            assert!((length - segment.length()).abs() < 0.05);
        }

        let names = |paths: &[MapPath]| {
            paths
                .iter()
                .map(|path| (path.track.0, path.path))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            network.map_marks(500.0),
            MapMarks {
                set: vec![MapPath {
                    track: TrackId(1),
                    path: 0
                }],
                ..MapMarks::default()
            }
        );
        network.add_vehicle(TrackId(0), VehicleId(1), &Train::default(), &mut Vec::new());
        let marks = network.map_marks(100.0);
        assert_eq!(
            (names(&marks.occupied), names(&marks.around)),
            (vec![(0, 0)], vec![(1, 0), (2, 0)])
        );
        network.throw(TrackId(1), 1, 0.0, -1.0, &mut Vec::new());
        let marks = network.map_marks(500.0);
        assert_eq!(
            (names(&marks.set), names(&marks.around)),
            (vec![(1, 1)], vec![(1, 1), (3, 0)])
        );
    }
}
