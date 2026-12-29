// SPDX-License-Identifier: MPL-2.0
//! People, and models which bend: what has bones.

use super::*;
use crate::material::Features;

impl Collector {
    /// Puts the bones a part follows into the list, once for each skeleton of a thing. Gives where they are, and a ball around the part.
    pub(super) fn bend(
        &mut self,
        resources: &Resources,
        placed: &Placed<'_>,
        last: &Last,
        skeleton: u32,
        part: &Part,
    ) -> Option<(u32, Vec3, f32)> {
        let model = &resources.models[placed.instance.model.index()].model;
        // without the weights of its corners it doesn't bend
        resources.weights.first(placed.instance.model.0)?;
        let number = skeleton as usize;
        let bones = model.bending.skeletons.get(number)?;
        if self.bent.len() <= number {
            self.bent.resize(number + 1, None);
        }
        let rest_of = |submodel: u32| {
            let joint = model.joints.get(submodel as usize);
            joint.map_or(Mat4::IDENTITY, |joint| joint.rest)
        };
        let place = |submodel: u32| pose_of(placed.instance, submodel, rest_of(submodel));
        if self.turned_bones.is_empty() {
            self.turned_bones.take(&model.bending, &placed.now, place);
        }
        let turned = self.turned_bones.of(number);
        if let Some((first, ..)) = self.bent[number] {
            let (centre, radius) = crate::bending::ball(turned.iter().copied(), part.centre, part.radius)?;
            return Some((first, centre, radius));
        }
        let head = self.bones.len();
        self.bones.push([0.0; 4]);
        let first = self.bones.len() as u32;
        for matrix in turned {
            self.bones.extend(rows(matrix));
        }
        self.bones[head][0] = ((self.bones.len() - head - 1) / 3) as f32;
        match last {
            Last::Same(moved) => {
                for matrix in bones.matrices(&shifted(&placed.now, *moved), place) {
                    self.bones.extend(rows(&matrix));
                }
            }
            Last::Moved(transform, pose) => {
                let place = |submodel: u32| {
                    let posed = pose
                        .as_ref()
                        .and_then(|pose| pose.get(submodel as usize))
                        .copied();
                    posed.filter(Mat4::is_finite).unwrap_or_else(|| rest_of(submodel))
                };
                for matrix in bones.matrices(transform, place) {
                    self.bones.extend(rows(&matrix));
                }
            }
        }
        let (centre, radius) = crate::bending::ball(turned.iter().copied(), part.centre, part.radius)?;
        self.bent[number] = Some((first, centre, radius));
        self.bent[number]
    }

    /// Adds a person.
    pub fn person(&mut self, eye: &Eye<'_>, frame: u64, plain: MaterialId, avatar: &Avatar) {
        if !avatar.transform.is_finite() {
            return;
        }
        self.counts.looked_at += 1;
        let now = eye.camera.relative(&avatar.transform);
        let (centre, radius) = (
            now.transform_point3(Vec3::new(0.0, 0.95, 0.0)),
            1.4 * scale_of(&now),
        );
        if radius < eye.smallest * (centre.length() - radius) {
            return;
        }
        let seen = eye.sees(centre, radius);
        let casts = |map: &ShadowMap| {
            map.casts.take(false, avatar.inside)
                && radius > map.texel * 0.7
                && map.volume.sees(centre, radius)
        };
        if !seen && !eye.shadows.iter().any(casts) {
            return;
        }
        self.counts.seen += u32::from(seen);
        let skinning = {
            let build = &self.simple;
            avatar.motion.pose(build, avatar.time).skinning(build)
        };
        let trace = self
            .steps
            .get(&avatar.id)
            .filter(|steps| steps.frame + 1 == frame);
        let (last_skinning, last) = match (trace, eye.last) {
            (Some(steps), Some(camera)) => (
                steps.skinning,
                Camera {
                    position: camera,
                    ..eye.camera
                }
                .relative(&steps.transform),
            ),
            (_, camera) => (
                skinning,
                shifted(
                    &now,
                    camera.map_or(Vec3::ZERO, |last| (eye.camera.position - last).as_vec3()),
                ),
            ),
        };
        let bones = self.bones.len() as u32;
        self.bones.extend(avatar.outfit.palette(avatar.headless));
        for set in [&skinning, &last_skinning] {
            self.bones
                .extend(set.iter().flat_map(|bone| rows(&Mat4::from(*bone))));
        }
        let record = self.records.len() as u32;
        self.records.push(Record {
            now: rows(&now),
            last: rows(&last),
            colour: [1.0; 4],
            fade: 1.0,
            emission: 0.0,
            flags: if avatar.inside { INSIDE } else { 0 },
            bones,
        });
        let draw = Draw {
            key: Draw::key(Way::Person, false, plain.0, PERSON, 0),
            record,
            known: Known::of(Features::COLOURED, avatar.inside, false, true),
        };
        if seen {
            self.solid.push(draw);
        }
        for (list, map) in self.casting.iter_mut().zip(eye.shadows) {
            if casts(map) {
                list.push(Draw {
                    known: Known::NOTHING,
                    ..draw
                });
            }
        }
        self.next_steps.insert(
            avatar.id,
            Steps {
                transform: avatar.transform,
                skinning,
                frame,
            },
        );
    }
}
