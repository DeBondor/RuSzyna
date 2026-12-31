// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailCrossings.cpp, world/Track.cpp
//! The rail tracks as they are laid out here: a copy of what matters of the network, with what is worked out of it kept for each track.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use rsz_core::TrackId;
use rsz_core::glam::{DVec2, DVec3};
use rsz_scenery::{Name, TrackKind};

use super::beams::Laid;
use super::blades::Blade;
use super::crossings::Crossing;
use super::gauge::{Gauge, GaugePoints, plan};
use super::layout::{CheckSet, Design, Layout, Sides};
use super::models::{BeamModel, Own};
use super::shape::RailShape;
use super::wear::Wear;
use crate::network::Network;
use crate::segment::Segment;
use crate::state::Link;

/// The side of the cells tracks are looked for in, metres.
const CELL: f64 = 64.0;

/// What of a sleeper there is under a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Beams {
    pub kind: super::SleeperKind,
    /// Half the length of the plain sleepers, metres.
    pub half: f64,
}

/// The ballast of a track.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Bed {
    pub texture: Name,
    /// Metres of the track one length of the texture covers.
    pub length: f64,
    pub height: f64,
    pub width: f64,
    pub slope: f64,
}

/// A plain rail track or a switch.
#[derive(Clone, Debug)]
pub(super) struct Rail {
    pub id: TrackId,
    pub name: Option<Name>,
    pub switch: bool,
    pub gauge: f64,
    pub paths: Vec<Segment>,
    /// The neighbours by the path and its end, as numbers in the list of the rail tracks, with the end of theirs.
    pub links: [[Option<(usize, Link)>; 2]; 2],
    pub turns_right: bool,
    /// The rails are drawn.
    pub visible: bool,
    /// The rails are cut where they cross others.
    pub cut: bool,
    pub movable_nose: bool,
    /// Where the blades end by the scenery, and how far their tips move. 0: worked out.
    pub blades: [f64; 2],
    pub joints: f64,
    /// The number of the shape of the rails.
    pub shape: usize,
    pub wear: [Wear; 2],
    pub beams: Option<Beams>,
    /// The models the scenery has for them.
    pub own: Own,
    pub bed: Option<Bed>,
    /// How far the rails and the ballast blend into those of the neighbours, by the end: the start, the end and that of the branch.
    pub blend: [[f32; 3]; 2],
    /// It follows the unevenness of the ground, or is buckled.
    pub settles: bool,
    pub low: DVec2,
    pub high: DVec2,
}

impl Rail {
    /// The side of the rail which is the blade of a path of a switch: 1 the right one, -1 the left one.
    pub fn blade_side(&self, path: usize) -> f64 {
        if self.turns_right == (path == 0) {
            1.0
        } else {
            -1.0
        }
    }

    pub fn length(&self, path: usize) -> f64 {
        self.paths[path].length()
    }

    /// The bounds of what the paths of a track take in plan.
    pub fn measure(&mut self) {
        (self.low, self.high) = (DVec2::INFINITY, DVec2::NEG_INFINITY);
        for path in &self.paths {
            let (low, high) = path.bounds();
            self.low = self.low.min(plan(low));
            self.high = self.high.max(plan(high));
        }
    }

    /// One of the parts of a double slip, by the way they are named: ending in `_a` to `_d`.
    pub fn is_slip(&self) -> bool {
        self.switch
            && self.name.as_deref().is_some_and(|name| {
                name.len() > 2 && name.contains('_') && name.ends_with(['a', 'b', 'c', 'd'])
            })
    }
}

/// What is worked out of a track, each once, when it is first asked for.
#[derive(Debug, Default)]
pub(super) struct Memo {
    /// By the path, the side and whether from behind the blades.
    lines: [[[OnceLock<GaugePoints>; 2]; 2]; 2],
    pub own: OnceLock<Vec<Crossing>>,
    pub joined: OnceLock<Vec<Crossing>>,
    pub checks: OnceLock<CheckSet>,
    pub blades: [OnceLock<Blade>; 2],
    pub design: OnceLock<Design>,
    pub plan: OnceLock<Layout>,
    /// The tracks its sleepers would meet those of.
    pub mates: OnceLock<Vec<usize>>,
    /// Its rails as they lie on timbers.
    pub runs: OnceLock<Vec<super::fastenings::Run>>,
    pub beams: OnceLock<Arc<Laid>>,
}

/// All the rail tracks.
#[derive(Debug, Default)]
pub(super) struct World {
    pub rails: Vec<Rail>,
    pub memo: Vec<Memo>,
    pub shapes: Vec<RailShape>,
    /// The models of sleepers and timbers.
    pub models: Vec<BeamModel>,
    /// The number of a track in the lists above.
    pub index: HashMap<TrackId, usize>,
    /// Kept only if some track is uneven or buckled.
    pub ground: Option<Arc<Network>>,
    /// The timbers being laid, by the first track of each group, so that two threads don't lay the same ones.
    pub laying: Mutex<HashMap<usize, Arc<OnceLock<Arc<Laid>>>>>,
    cells: HashMap<(i64, i64), Vec<u32>>,
}

fn cell(value: f64) -> i64 {
    (value / CELL).floor() as i64
}

impl World {
    /// Gets ready to look for tracks near others.
    pub fn arrange(&mut self) {
        self.memo.clear();
        self.memo.resize_with(self.rails.len(), Memo::default);
        self.laying = Mutex::default();
        self.cells.clear();
        for (index, rail) in self.rails.iter_mut().enumerate() {
            rail.measure();
            for path in &rail.paths {
                let steps = (path.length() / 32.0).ceil().clamp(1.0, 1e5) as usize;
                let point = |i: usize| plan(path.point_at(path.length() * i as f64 / steps as f64));
                let mut from = point(0);
                for i in 1..=steps {
                    let to = point(i);
                    // a little more than the chord, for the bow of the curve
                    let (low, high) = (from.min(to) - 1.0, from.max(to) + 1.0);
                    from = to;
                    if !low.is_finite() || !high.is_finite() || (high - low).max_element() > 1e4 {
                        continue;
                    }
                    for x in cell(low.x)..=cell(high.x) {
                        for z in cell(low.y)..=cell(high.y) {
                            let here = self.cells.entry((x, z)).or_default();
                            if here.last() != Some(&(index as u32)) {
                                here.push(index as u32);
                            }
                        }
                    }
                }
            }
        }
    }

    /// The other tracks whose bounds are within a margin of those of a track, in their order.
    pub fn near(&self, track: usize, margin: f64) -> Vec<usize> {
        let rail = &self.rails[track];
        let (low, high) = (rail.low - margin, rail.high + margin);
        let mut found = self.within(low, high);
        found.retain(|other| *other != track);
        found
    }

    /// The tracks whose bounds touch a box.
    pub fn within(&self, low: DVec2, high: DVec2) -> Vec<usize> {
        let mut found = Vec::new();
        if !low.is_finite() || !high.is_finite() || (high - low).max_element() > 1e5 {
            return found;
        }
        for x in cell(low.x)..=cell(high.x) {
            for z in cell(low.y)..=cell(high.y) {
                found.extend(self.cells.get(&(x, z)).into_iter().flatten().map(|i| *i as usize));
            }
        }
        found.sort_unstable();
        found.dedup();
        found.retain(|other| {
            let other = &self.rails[*other];
            other.low.cmple(high).all() && other.high.cmpge(low).all()
        });
        found
    }

    pub fn shape(&self, track: usize) -> &RailShape {
        &self.shapes[self.rails[track].shape]
    }

    /// How far under the top of the rails the tops of the beams of a track are.
    pub fn seat(&self, track: usize) -> f64 {
        self.shape(track).size.height + super::rules::PLATE
    }

    /// Where the rails of a jointed track meet, between two distances.
    pub fn joints(&self, track: usize, low: f64, high: f64) -> Vec<f64> {
        let rail = &self.rails[track];
        // longer ones, and what isn't a length, stand for welded rails
        if rail.switch || !(5.0..=60.0).contains(&rail.joints) {
            return Vec::new();
        }
        let first = (low / rail.joints).ceil().max(1.0) as i64;
        let last = (high.min(rail.length(0)) / rail.joints).floor() as i64;
        (first..=last).map(|i| i as f64 * rail.joints).collect()
    }

    /// The gauge line of a rail; of a switch from behind the blades if asked for.
    pub fn line(&self, track: usize, path: usize, side: f64, blades: bool) -> Gauge<'_> {
        let rail = &self.rails[track];
        let blades = blades && rail.switch;
        let segment = &rail.paths[path];
        self.memo[track].lines[path][usize::from(side > 0.0)][usize::from(blades)]
            .get_or_init(|| {
                let from = if blades {
                    self.blade_length(track, path)
                } else {
                    0.0
                };
                GaugePoints::new(segment, side * 0.5 * rail.gauge, from)
            })
            .of(segment)
    }

    pub fn neighbour(&self, track: usize, path: usize, end: usize) -> Option<usize> {
        self.rails[track].links[path][end].map(|(other, _)| other)
    }

    /// Whether two tracks are joined.
    pub fn joined(&self, one: usize, other: usize) -> bool {
        let leads = |from: usize, to: usize| {
            (self.rails[from].links.iter().flatten().flatten()).any(|(track, _)| *track == to)
        };
        leads(one, other) || leads(other, one)
    }

    /// The point a place on a path is drawn at, before the unevenness, and the unit vector across. The ends lie halfway to the ends
    /// of the neighbours, so that nothing gapes.
    pub fn station(&self, track: usize, path: usize, distance: f64) -> (DVec3, DVec3) {
        let segment = &self.rails[track].paths[path];
        let joint = if distance < 0.001 {
            segment.joint(0)
        } else if distance > segment.length() - 0.001 {
            segment.joint(1)
        } else {
            None
        };
        joint.unwrap_or_else(|| segment.plan_frame(distance))
    }

    /// The state of a rail at a distance: near the ends it goes over into that of the next track, half way at the joint.
    pub fn wear(&self, track: usize, path: usize, distance: f64) -> Wear {
        let rail = &self.rails[track];
        let mut wear = rail.wear[path];
        for (end, away) in [(0, distance), (1, rail.length(path) - distance)] {
            let over = f64::from(rail.blend[0][if end == 0 { 0 } else { 1 + path }]);
            let Some((other, link)) = rail.links[path][end].filter(|_| away < over) else {
                continue;
            };
            let theirs = self.rails[other].wear[usize::from(link.path & 1)];
            let share = (0.5 * (1.0 - away.max(0.0) / over)) as f32;
            wear.polish += (theirs.polish - wear.polish) * share;
            wear.rust += (theirs.rust - wear.rust) * share;
        }
        wear
    }

    /// How far a point beside a path is moved by the unevenness of the track and by a buckle.
    pub fn settle(
        &self,
        track: usize,
        path: usize,
        distance: f64,
        at: DVec3,
        across: DVec3,
        point: DVec3,
    ) -> DVec3 {
        let rail = &self.rails[track];
        let Some(network) = self.ground.as_ref().filter(|_| rail.settles) else {
            return DVec3::ZERO;
        };
        let index = rail.id.index();
        let amount = network.uneven_at(rail.id, path as u8, distance);
        let aside = (point - at)
            .dot(across)
            .clamp(-0.5 * rail.gauge, 0.5 * rail.gauge);
        let depth = at.y - point.y;
        let height = rail.bed.as_ref().map_or(0.6, |bed| bed.height);
        let share = crate::uneven::bed_share(depth, super::BED, height);
        let level = network.field().level(at, across);
        let mut moved = network.stray(index, point, amount, distance, across);
        moved.y -= crate::uneven::UP_PER_MM * amount.cross * level * aside / rail.gauge.max(0.1);
        moved * share
    }
}

/// Whether two boxes touch.
pub(super) fn overlap(one: (DVec2, DVec2), other: (DVec2, DVec2)) -> bool {
    one.0.cmple(other.1).all() && other.0.cmple(one.1).all()
}

/// A value for each rail of a track: by the path, then the left and the right one.
pub(super) fn by_rail<T>(sides: &Sides<T>, path: usize, side: f64) -> &T {
    &sides[path][usize::from(side > 0.0)]
}

pub(super) fn by_rail_mut<T>(sides: &mut Sides<T>, path: usize, side: f64) -> &mut T {
    &mut sides[path][usize::from(side > 0.0)]
}

/// What kind of a track is laid out here.
pub(super) fn is_rail(track: &crate::Track) -> bool {
    track.way == rsz_scenery::Way::Rail
        && match track.kind {
            TrackKind::Plain => !track.paths.is_empty(),
            TrackKind::Switch => track.paths.len() == 2,
            _ => false,
        }
}
