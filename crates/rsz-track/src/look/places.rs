// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackSleepers.cpp
//! Where the beams of a track, what holds the rails on them and the fishplates of its joints are.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_core::glam::{DMat4, DVec3, Mat4};

use super::crossings::SIDES;
use super::lay::Stretch;
use super::models::{BeamModel, ModelShape, Put};
use super::{Level, Look, RailMeasures, Shape, fastenings};

impl Look {
    /// The shapes of the models the scenery names for its sleepers and timbers, for who has to make their materials beforehand.
    pub fn model_shapes(&self) -> impl Iterator<Item = &Arc<ModelShape>> {
        self.world.models.iter().flat_map(BeamModel::all_shapes)
    }

    /// Puts the beams of a stretch of a track with what holds the rails on them. `own`: the models of
    /// the scenery.
    pub(super) fn place_beams(
        &self,
        track: usize,
        stretch: Stretch,
        level: Level,
        origin: DVec3,
        places: &mut BTreeMap<Shape, Vec<Mat4>>,
        own: &mut Put,
    ) {
        let world = &self.world;
        let rail = &world.rails[track];
        let mut put = |shape: Shape, at: DMat4| {
            let at = DMat4::from_translation(-origin) * at;
            places.entry(shape).or_default().push(at.as_mat4());
        };
        let Some(beams) = rail.beams else { return };
        let laid = world.beams(track);
        // of its own model, or as most of its timbers; where that one isn't found as those made here
        let timbers = if rail.own.names_timbers {
            rail.own.timbers
        } else {
            laid.panel(track).and_then(|panel| world.rails[panel].own.timbers)
        };
        let near: Vec<usize> = if level == Level::Near {
            let mut near = world.near(track, 6.0);
            near.push(track);
            near
        } else {
            Vec::new()
        };
        let mut parts = Vec::new();
        for beam in laid.beams.get(&track).into_iter().flatten() {
            if !rail.switch && !(stretch.from..stretch.to).contains(&beam.at) {
                continue;
            }
            let mut beam = *beam;
            if rail.settles {
                let (at, across) = world.station(track, beam.path, beam.at);
                let moved = |point: DVec3| point + world.settle(track, beam.path, beam.at, at, across, point);
                (beam.from, beam.to) = (moved(beam.from), moved(beam.to));
            }
            let Some((x, y, z)) = fastenings::axes(&beam) else {
                continue;
            };
            let length = beam.from.distance(beam.to);
            let frame = |x: DVec3| {
                DMat4::from_cols(
                    x.extend(0.0),
                    y.extend(0.0),
                    z.extend(0.0),
                    (0.5 * (beam.from + beam.to)).extend(1.0),
                )
            };
            let model = if beam.plain { rail.own.plain } else { timbers };
            if let Some((index, model)) = model.and_then(|index| Some((index, world.models.get(index)?))) {
                let mut lay = |part: usize, at: DMat4| {
                    let at = DMat4::from_translation(-origin) * at;
                    own.entry((index, part)).or_default().push(at.as_mat4());
                };
                if beam.plain {
                    // its origin at the top of the rails, moved as the scenery has it; its own fastenings are part of it
                    let up = world.seat(track) + rail.own.lift;
                    model.plain(up, &mut |part, at| lay(part, frame(x) * at));
                } else {
                    model.timber(length, &mut |part, at| lay(part, frame(x) * at));
                    if level == Level::Near {
                        model.fastenings(&world.seats(&beam, &near), y, &mut lay);
                    }
                }
                continue;
            }
            let shape = if beam.plain {
                Shape::Sleeper(beams.kind)
            } else {
                Shape::Bearer(beams.kind)
            };
            put(shape, frame(x * length));
            if level == Level::Near {
                world.fastenings(&beam, beams.kind, &near, &mut parts);
            }
        }
        parts.into_iter().for_each(|(shape, at)| put(shape, at));
    }

    /// Puts the fishplates at the joints of a stretch of a track.
    pub(super) fn place_fishplates(
        &self,
        track: usize,
        stretch: Stretch,
        origin: DVec3,
        places: &mut BTreeMap<Shape, Vec<Mat4>>,
    ) {
        let world = &self.world;
        let rail = &world.rails[track];
        let height = world.shape(track).size.height / RailMeasures::E60.height;
        for (path, side) in (0..rail.paths.len()).flat_map(|path| SIDES.map(|side| (path, side))) {
            for joint in world.joints(track, path, side, Level::Near) {
                if joint < stretch.from || joint >= stretch.to {
                    continue;
                }
                let (point, across) = world.station(track, path, joint);
                let (sin, cos) = f64::from(rail.paths[path].roll_at(joint)).sin_cos();
                let x = (across * cos - DVec3::Y * sin) * side;
                let y = across * sin + DVec3::Y * cos;
                let mut at = point + x * (0.5 * rail.gauge);
                at += world.settle(track, path, joint, point, across, at);
                let at = DMat4::from_cols(
                    x.extend(0.0),
                    (y * height).extend(0.0),
                    x.cross(y).extend(0.0),
                    (at - origin).extend(1.0),
                );
                places.entry(Shape::Fishplates).or_default().push(at.as_mat4());
            }
        }
    }
}
