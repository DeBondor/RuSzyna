// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackPoint.h, world/TrackPoint.cpp
//! The points of the train protection put on their tracks, and which of them an antenna passes over.

use std::collections::BTreeMap;

use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{EventId, MemCellId, TrackId, math};
use rsz_scenery::{TrackKind, Way};
use rsz_text::Diagnostics;

use super::balise::{self, SPACING};
use super::point::{Facing, TrackPoint};
use crate::follower::Passage;
use crate::network::Network;
use crate::num::clamp;
use crate::segment::Segment;
use crate::settings::Names;
use crate::track::Track;
use crate::words::Described;

/// How far a point may be from the axis of a track it doesn't name, metres.
pub const REACH: f64 = 1.0;
/// Each way of a point, for the way its track goes there, metres.
const WAY_REACH: f64 = 0.25;
/// The most samples of a path; more than the longest track of a scenery has metres.
const MOST_SAMPLES: f64 = 100_000.0;

/// A point of a scenery on its track.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedPoint {
    /// Its name; empty for none.
    pub name: String,
    /// What the scenery says of it.
    pub point: TrackPoint,
    /// The track it lies on.
    pub track: TrackId,
    /// From the start of the path of the track, metres.
    pub distance: f64,
    /// On the axis of the track.
    pub place: DVec3,
    /// The way the path goes there, towards its end: a level unit vector.
    pub way: DVec3,
    /// The memory cell which switches it.
    pub cell: Option<MemCellId>,
    /// Its events: whichever way, to the end of the path, to its start.
    events: [Option<EventId>; 3],
}

/// Where a model of a point stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelStand {
    /// In the world.
    pub position: DVec3,
    /// Degrees about the axes, as the models of a scenery are turned.
    pub rotation: DVec3,
    /// How much larger than it is made.
    pub scale: DVec3,
}

/// A point an antenna passed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pass {
    /// Its number in [`TrackPoints::points`].
    pub point: usize,
    /// To the end of the path of its track, or to its start.
    pub along: bool,
}

/// The points of a scenery which lie on a track.
#[derive(Clone, Debug, Default)]
pub struct TrackPoints {
    points: Vec<PlacedPoint>,
    /// The points of each track, by their distance.
    on: BTreeMap<TrackId, Vec<usize>>,
}

/// A track a point can lie on.
fn takes_points(track: &Track) -> bool {
    track.way == Way::Rail && track.kind == TrackKind::Plain && !track.made
}

/// The distance along a path of its place nearest to a point, and how far the point is from there.
fn nearest_on(path: &Segment, point: DVec3) -> (f64, f64) {
    let length = path.length();
    let steps = clamp(length.ceil(), 1.0, MOST_SAMPLES);
    let step = length / steps;
    let away = |distance: f64| path.point_at(distance).distance(point);
    let (mut best, mut least) = (0.0, away(0.0));
    for sample in 1..=steps as u32 {
        let sample = f64::from(sample);
        let far = away(sample * step);
        if far < least {
            (best, least) = (sample, far);
        }
    }
    // within a sample of the nearest one: narrowed down to a millimetre or so
    let (mut low, mut high) = (((best - 1.0) * step).max(0.0), ((best + 1.0) * step).min(length));
    for _ in 0..40 {
        if high - low <= 1e-4 {
            break;
        }
        let third = (high - low) / 3.0;
        if away(low + third) < away(high - third) {
            high -= third;
        } else {
            low += third;
        }
    }
    let distance = 0.5 * (low + high);
    (distance, away(distance))
}

impl TrackPoints {
    /// Puts points on their tracks: on the one they name, or on the nearest one passing within [`REACH`]. One which lies on none
    /// is told of and left out.
    pub fn new(
        network: &Network,
        points: impl IntoIterator<Item = Described<TrackPoint>>,
        names: &dyn Names,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut table = Self::default();
        for described in points {
            let report = |message: &str| described.report("trackpoint", message, diagnostics);
            let point = &described.what;
            let Some((track, distance)) = find_track(network, point) else {
                let named = point
                    .track
                    .as_ref()
                    .map(|track| format!(" (it names \"{track}\")"));
                report(&format!("it lies on no rail track{}", named.unwrap_or_default()));
                continue;
            };
            let place = network.placement(track, 0, distance).position;
            let path = network.tracks[track.index()].path(0);
            let mut way = path.point_at((distance + WAY_REACH).min(path.length()))
                - path.point_at((distance - WAY_REACH).max(0.0));
            way.y = 0.0;
            let cell = point.cell.as_deref().and_then(|name| {
                let cell = names.cell(name);
                if cell.is_none() {
                    report(&format!("there is no memory cell \"{name}\""));
                }
                cell
            });
            let events = [&point.event, &point.event_along, &point.event_against].map(|name| {
                let event = names.event(name.as_deref()?);
                if event.is_none() {
                    report(&format!(
                        "there is no event \"{}\"",
                        name.as_deref().unwrap_or_default()
                    ));
                }
                event
            });
            table.points.push(PlacedPoint {
                name: described.name().to_owned(),
                track,
                distance,
                place,
                way: way.normalize_or(DVec3::Z),
                cell,
                events,
                point: described.what,
            });
        }
        for (index, point) in table.points.iter().enumerate() {
            table.on.entry(point.track).or_default().push(index);
        }
        for points in table.on.values_mut() {
            points.sort_by(|a, b| table.points[*a].distance.total_cmp(&table.points[*b].distance));
        }
        table
    }

    /// The points.
    pub fn points(&self) -> &[PlacedPoint] {
        &self.points
    }

    /// Whether there are none: no antenna has to be taken along.
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The point with a name, the first one if there are several.
    pub fn find(&self, name: &str) -> Option<&PlacedPoint> {
        self.points.iter().find(|point| point.name == name)
    }

    /// The points on a track, by their distance from the start of its path.
    pub fn on(&self, track: TrackId) -> impl Iterator<Item = (usize, &PlacedPoint)> {
        let points = self.on.get(&track).map_or(&[][..], Vec::as_slice);
        points.iter().map(|index| (*index, &self.points[*index]))
    }

    /// The points something passed over along the stretches a [`crate::Follower::probe`] gave, in the order it did. The place reached
    /// counts, and the one it started from was counted with the move before. Whether a train reads a point is for
    /// [`PlacedPoint::is_read`]; its events are for others too.
    pub fn passed(&self, passages: &[Passage]) -> Vec<Pass> {
        let mut passed = Vec::new();
        for passage in passages.iter().filter(|passage| passage.from != passage.to) {
            let along = passage.to > passage.from;
            let within = |distance: f64| match along {
                true => distance > passage.from && distance <= passage.to,
                false => distance < passage.from && distance >= passage.to,
            };
            let first = passed.len();
            passed.extend(
                self.on(passage.track)
                    .filter(|(_, point)| within(point.distance))
                    .map(|(point, _)| Pass { point, along }),
            );
            if !along {
                // those at one place stay in their order
                passed[first..].sort_by(|a: &Pass, b: &Pass| {
                    let distance = |pass: &Pass| self.points[pass.point].distance;
                    distance(b).total_cmp(&distance(a))
                });
            }
        }
        passed
    }
}

impl PlacedPoint {
    /// Whether a train going to the end of the path (`along`) or to its start reads it.
    pub fn is_read(&self, along: bool) -> bool {
        self.point.facing.is_read(along)
    }

    /// The events set off as a train goes over it, whose protection has read it or not.
    pub fn events(&self, along: bool, read: bool) -> impl Iterator<Item = EventId> {
        let events = [self.events[0], self.events[if along { 1 } else { 2 }]];
        let wanted = read || !self.point.event_if_read;
        events.into_iter().flatten().filter(move |_| wanted)
    }

    /// The way the trains it faces go, a level unit vector: to the end of the path, unless it faces the others.
    pub fn facing(&self) -> DVec3 {
        if self.point.facing == Facing::Against {
            -self.way
        } else {
            self.way
        }
    }

    /// Where its models stand: one, or one for each balise of a group, from the point on the way the trains go. None without a
    /// model.
    pub fn models(&self, network: &Network) -> Vec<ModelStand> {
        let (Some(model), Some(track)) = (&self.point.model, network.track(self.track)) else {
            return Vec::new();
        };
        if model.file.is_empty() {
            return Vec::new();
        }
        let facing = self.facing();
        // turned as a signal which faces the trains
        let mut turn = math::atan2(facing.x, facing.z).to_degrees() + 180.0;
        if turn >= 360.0 {
            turn -= 360.0;
        }
        let shift = DQuat::from_rotation_y(turn.to_radians()) * model.offset;
        let ahead = if self.point.facing == Facing::Against {
            -1.0
        } else {
            1.0
        };
        (0..balise::group_size(&self.point).count)
            .map(|number| {
                let distance = self.distance + ahead * SPACING * number as f64;
                let distance = clamp(distance, 0.0, track.path(0).length());
                ModelStand {
                    position: network.placement(self.track, 0, distance).position + shift,
                    rotation: model.rotation + DVec3::new(0.0, turn, 0.0),
                    scale: model.scale,
                }
            })
            .collect()
    }
}

/// The track of a point and the distance along it.
fn find_track(network: &Network, point: &TrackPoint) -> Option<(TrackId, f64)> {
    let named = point.track.as_deref().and_then(|name| network.find(name));
    if let Some(track) = named
        && takes_points(&network.tracks[track.index()])
    {
        return Some((
            track,
            nearest_on(network.tracks[track.index()].path(0), point.position).0,
        ));
    }
    let mut best = None;
    let mut least = REACH;
    for track in network.near(point.position, REACH) {
        let owner = &network.tracks[track.index()];
        let path = owner.path(0);
        let (low, high) = path.bounds();
        let to_box = point
            .position
            .distance(point.position.clamp(low.min(high), high.max(low)));
        if !takes_points(owner) || to_box > REACH {
            continue;
        }
        let (distance, away) = nearest_on(path, point.position);
        // of two as near, the later one
        if away <= least {
            least = away;
            best = Some((track, distance));
        }
    }
    best
}
