// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp, world/TrackBlend.cpp, world/TrackBlendWeigh.cpp,
// world/TrackBedJoint.cpp
//! The ballast, with the texture of the scenery, and how it passes into that of the tracks joined at its ends.

use rsz_core::glam::{DVec3, Vec2, dvec2};
use rsz_scenery::Name;

use super::bed_joint::{self, Ramp, Section};
use super::knots::mix;
use super::lay::Stretch;
use super::loft;
use super::rules::BEAMS_OUT;
use super::world::{Bed, World};
use super::{Ballast, Ground, Level, Mesh};
use crate::mesh::Vertex;

/// How far the ballast of one path of a switch is put under that of the other one, metres.
const UNDER: f64 = 0.025;
/// Marks the weight of an end whose neighbour doesn't pass into this one: this one goes all the way into it.
const SINGLE: f32 = -100.0;
/// Marks an end where nothing passes.
const NONE: f32 = 10_000.0;

/// An end of a track which passes into its neighbour.
struct Passing {
    point: DVec3,
    /// From the end into the track.
    inward: DVec3,
    length: f64,
    /// The neighbour passes into this one too, so that they meet halfway.
    mutual: bool,
    texture: Name,
}

/// The weights of the textures of the three neighbours for the values [`Ballast::passing`] has at a place, as a shader works them out
/// for each pixel; the rest is the own texture.
pub fn passing_weights(values: [f32; 3]) -> [f32; 3] {
    let weights = values.map(|value| {
        let single = value < -50.0;
        let share = if single { SINGLE - value } else { value };
        (if single { 1.0 } else { 0.5 }) * (1.0 - share).clamp(0.0, 1.0)
    });
    let total: f32 = weights.iter().sum();
    weights.map(|weight| weight / total.max(1.0))
}

/// The path and the end of it an end of a track is: the start, the end, that of the branch.
fn end_of(end: usize) -> (usize, usize) {
    [(0, 0), (0, 1), (1, 1)][end.min(2)]
}

impl World {
    fn end_frame(&self, track: usize, end: usize) -> Option<(DVec3, DVec3)> {
        let (path, side) = end_of(end);
        let segment = self.rails[track].paths.get(path)?;
        let length = segment.length();
        let point = segment.end(side);
        let step = (0.25_f64).min(0.5 * length);
        let inside = segment.point_at(if side == 0 { step } else { length - step });
        Some((point, (inside - point).try_normalize()?))
    }

    /// The neighbour at an end, and the end of it.
    fn joined_at(&self, track: usize, end: usize) -> Option<(usize, usize)> {
        let rail = &self.rails[track];
        let (path, side) = end_of(end);
        let (other, link) = rail.links.get(path)?[side].filter(|_| path < rail.paths.len())?;
        let their_end = if link.end == 0 {
            0
        } else {
            1 + usize::from(link.path & 1) * usize::from(self.rails[other].switch)
        };
        Some((other, their_end))
    }

    /// The neighbour an end passes into, and the end of it: where both ask for it and their textures differ.
    fn passes_into(&self, track: usize, end: usize) -> Option<(usize, usize)> {
        let rail = &self.rails[track];
        let (other, their_end) = self.joined_at(track, end)?;
        let next = &self.rails[other];
        let (own, theirs) = (rail.bed.as_ref()?, next.bed.as_ref()?);
        (other != track
            && rail.blend[1][end] > 0.0
            && next.blend[1][their_end] > 0.0
            && own.texture != theirs.texture)
            .then_some((other, their_end))
    }

    fn passing(&self, track: usize) -> [Option<Passing>; 3] {
        [0, 1, 2].map(|end| {
            let (other, their_end) = self.passes_into(track, end)?;
            let (point, inward) = self.end_frame(track, end)?;
            Some(Passing {
                point,
                inward,
                length: f64::from(self.rails[track].blend[1][end]),
                mutual: self.passes_into(other, their_end).is_some(),
                texture: self.rails[other].bed.as_ref()?.texture.clone(),
            })
        })
    }

    /// How far under the top of the rails the top of the ballast is.
    fn bed_top(&self, track: usize, level: Level) -> f64 {
        let own = &self.rails[track].own;
        if self.rails[track].beams.is_some() && own.plain.is_some() {
            // as the scenery has it for the model of its own, from anywhere
            return self.shape(track).size.height - own.raised;
        }
        // from afar there are no beams, but those painted on the texture
        if self.rails[track].beams.is_some() && level != Level::Far {
            self.seat(track) + BEAMS_OUT
        } else {
            super::BED
        }
    }

    /// The ballast at both ends of a path, and how far under the top of the rails its top is there.
    fn bed_ends(&self, track: usize, path: usize, level: Level) -> Option<[(&Bed, f64); 2]> {
        let rail = &self.rails[track];
        let bed = rail.bed.as_ref()?;
        // the ballast of the neighbours at both ends
        let ends = [0, 1].map(|end| {
            let neighbour = self
                .neighbour(track, path, end)
                .map(|other| (other, &self.rails[other]));
            neighbour
                .filter(|(_, other)| !other.switch)
                .and_then(|(other, next)| next.bed.as_ref().map(|bed| (bed, self.bed_top(other, level))))
        });
        let own = (bed, self.bed_top(track, level));
        // towards a track without beams, whose ballast lies higher, that of a track with them rises
        let joined = |end: usize| {
            let top = self
                .neighbour(track, path, end)
                .map(|other| self.bed_top(other, level));
            (own.0, top.map_or(own.1, |top| top.min(own.1)))
        };
        let start = if rail.switch {
            ends[0].or(ends[1]).unwrap_or(own)
        } else {
            joined(0)
        };
        let end = if rail.switch {
            ends[1].unwrap_or(start)
        } else {
            joined(1)
        };
        Some([start, end])
    }

    /// The section of the ballast at an end, without the cant.
    fn bed_section(&self, track: usize, end: usize, level: Level) -> Option<Section> {
        let (path, side) = end_of(end);
        let (bed, top) = self.bed_ends(track, path, level)?[side];
        let shoulder = 0.5 * self.rails[track].gauge + bed.width;
        let foot = dvec2(shoulder + bed.slope, -super::BED - bed.height);
        Some([
            foot,
            dvec2(shoulder, -top),
            dvec2(0.0, 0.01 - top),
            dvec2(-shoulder, -top),
            dvec2(-foot.x, foot.y),
        ])
    }

    /// How the ballast is led into that of the track joined at an end.
    fn bed_ramp(&self, track: usize, end: usize, level: Level, limit: f64) -> Option<Ramp> {
        let (other, their_end) = self.joined_at(track, end).filter(|(other, _)| *other != track)?;
        bed_joint::meet_halfway(
            &self.bed_section(track, end, level)?,
            &self.bed_section(other, their_end, level)?,
            (end == 0) == (their_end == 0),
            limit,
        )
    }

    /// The ramps at the start and the end of each path.
    fn bed_ramps(&self, track: usize, level: Level) -> [[Option<Ramp>; 2]; 2] {
        let rail = &self.rails[track];
        let shorter = (rail.paths.iter()).fold(f64::INFINITY, |least, path| least.min(path.length()));
        let ramp = |end: usize| self.bed_ramp(track, end, level, 0.5 * shorter);
        let start = ramp(0);
        if !rail.switch {
            return [[start, ramp(1)], [None; 2]];
        }
        // those at the ends of the two paths are of one length
        let mut ends = [ramp(1), ramp(2)];
        let length = ends
            .iter()
            .flatten()
            .fold(0.0_f64, |most, ramp| most.max(ramp.length));
        ends.iter_mut().flatten().for_each(|ramp| ramp.length = length);
        ends.map(|end| [start, end])
    }

    /// The ballast of a stretch of a track.
    pub fn ballast(
        &self,
        track: usize,
        level: Level,
        stretch: Stretch,
        origin: DVec3,
        ground: Ground<'_>,
    ) -> Option<Ballast> {
        let rail = &self.rails[track];
        let bed = rail.bed.as_ref()?;
        let mut mesh = Mesh::default();
        let ramps = self.bed_ramps(track, level);
        for path in 0..rail.paths.len() {
            // the edge of each path of a switch which the other one covers
            let under = rail
                .switch
                .then_some(if rail.turns_right == (path == 0) { 1 } else { 3 });
            self.lay_bed(
                track,
                path,
                self.bed_ends(track, path, level)?,
                ramps[path.min(1)],
                under,
                level,
                stretch,
                origin,
                ground,
                &mut mesh,
            );
        }
        let passing = self.passing(track);
        let values = |vertex: &Vertex| {
            let point = origin + vertex.position.as_dvec3();
            [0, 1, 2].map(|end| {
                passing[end].as_ref().map_or(NONE, |passing| {
                    let share = ((point - passing.point).dot(passing.inward) / passing.length) as f32;
                    if passing.mutual { share } else { SINGLE - share }
                })
            })
        };
        let passes = passing.iter().any(Option::is_some);
        Some(Ballast {
            texture: bed.texture.clone(),
            beams: rail.beams.is_some(),
            passing: if passes {
                mesh.vertices.iter().map(values).collect()
            } else {
                Vec::new()
            },
            neighbours: passing.map(|passing| passing.map(|passing| passing.texture)),
            mesh,
        })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "one caller, which has all of them at hand"
    )]
    fn lay_bed(
        &self,
        track: usize,
        path: usize,
        ends: [(&Bed, f64); 2],
        ramps: [Option<Ramp>; 2],
        under: Option<usize>,
        level: Level,
        stretch: Stretch,
        origin: DVec3,
        ground: Ground<'_>,
        mesh: &mut Mesh,
    ) {
        let rail = &self.rails[track];
        let segment = &rail.paths[path];
        let length = segment.length();
        let texture = rail.bed.as_ref().map_or(4.0, |bed| bed.length).max(0.01);
        let (from, to) = (stretch.from.max(0.0), stretch.to.min(length));
        let v0 = (from / texture).floor();
        let half = 0.5 * rail.gauge;
        let mut last: Option<u32> = None;
        let mut steps = loft::steps(self, track, path, from, to, 2.0 * level.tolerance());
        for (end, ramp) in ramps.iter().enumerate() {
            let Some(ramp) = ramp else { continue };
            let at = if end == 0 {
                ramp.length
            } else {
                length - ramp.length
            };
            if at > from && at < to && !steps.contains(&at) {
                steps.insert(steps.partition_point(|step| *step < at), at);
            }
        }
        for distance in steps {
            let share = if length > 0.0 { distance / length } else { 0.0 };
            let value = |of: fn(&Bed) -> f64| mix(of(ends[0].0), of(ends[1].0), share);
            let (side, slope, height) = (value(|b| b.width), value(|b| b.slope), value(|b| b.height));
            let top = -mix(ends[0].1, ends[1].1, share);
            let (shoulder, foot) = (half + side, half + side + slope);
            let slant = (slope * slope + height * height).sqrt();
            let u = if texture == 4.0 {
                // the textures of old have a part for each face
                [0.0, 0.33, 0.5, 0.67, 1.0]
            } else {
                let (edge, far) = (shoulder / texture, (shoulder + slant) / texture);
                [0.5 - far, 0.5 - edge, 0.5, 0.5 + edge, 0.5 + far]
            };
            let (point, across) = self.station(track, path, distance);
            let (sin, cos) = f64::from(segment.roll_at(distance)).sin_cos();
            // the foot stays level on the ground, the top is on the cant
            let foot_height = -super::BED - height;
            // where the ground of a scenery reaches higher than the ballast lies under the beams, that is as high as the ground
            let over = if rail.beams.is_some() && level != Level::Far {
                let higher = ground(point).map_or(0.0, |ground| ground + 0.015 - (point.y + top));
                higher.clamp(0.0, BEAMS_OUT - 0.004)
            } else {
                0.0
            };
            let top = top + over;
            let turned = |x: f64, y: f64| dvec2(x * cos + y * sin, y - x * sin);
            let normal = dvec2(height, slope).normalize_or(dvec2(1.0, 0.0));
            let outline = [
                (dvec2(foot, foot_height), normal),
                (turned(shoulder, top), dvec2(0.25, 0.97)),
                (turned(0.0, top + 0.01), dvec2(0.0, 1.0)),
                (turned(-shoulder, top), dvec2(-0.25, 0.97)),
                (dvec2(-foot, foot_height), dvec2(-normal.x, normal.y)),
            ];
            let first = mesh.vertices.len() as u32;
            for (index, (mut at, normal)) in outline.into_iter().enumerate() {
                if under == Some(index) {
                    at.y -= UNDER;
                }
                let mut place = point + across * at.x + DVec3::Y * at.y;
                let mut normal = (across * normal.x + DVec3::Y * normal.y).normalize_or(DVec3::Y);
                for (end, ramp) in ramps.iter().enumerate() {
                    let Some(ramp) = ramp else { continue };
                    let (away, turn) = if end == 0 {
                        (distance, 1.0)
                    } else {
                        (length - distance, -1.0)
                    };
                    let share = ramp.share(away);
                    if share > 0.0 {
                        let inward = DVec3::Y.cross(across) * turn;
                        ramp.lay(index, share, across, inward, &mut place, &mut normal);
                    }
                }
                place += self.settle(track, path, distance, point, across, place);
                mesh.vertices.push(Vertex {
                    position: (place - origin).as_vec3(),
                    normal: normal.as_vec3(),
                    uv: Vec2::new(u[index] as f32, (1.0 + v0 - distance / texture) as f32),
                });
            }
            if let Some(last) = last {
                for j in 0..4 {
                    let [a, b, c, d] = [last + j, last + j + 1, first + j, first + j + 1];
                    mesh.push_sound([a, c, b, b, c, d]);
                }
            }
            last = Some(first);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_tracks_which_pass_into_each_other_meet_halfway() {
        // the values and weights of trackblend.glsl
        assert_eq!(passing_weights([NONE; 3]), [0.0; 3]);
        assert_eq!(passing_weights([0.0, NONE, NONE]), [0.5, 0.0, 0.0]);
        assert_eq!(passing_weights([0.5, NONE, NONE]), [0.25, 0.0, 0.0]);
        assert_eq!(passing_weights([1.5, NONE, NONE]), [0.0; 3]);
        // into one which doesn't pass back, all the way
        assert_eq!(passing_weights([SINGLE, NONE, NONE]), [1.0, 0.0, 0.0]);
        assert_eq!(passing_weights([SINGLE - 0.25, NONE, NONE]), [0.75, 0.0, 0.0]);
        // never more than all
        let sum: f32 = passing_weights([SINGLE, SINGLE, 0.0]).iter().sum();
        assert!((sum - 1.0).abs() < 1e-6);
    }
}
