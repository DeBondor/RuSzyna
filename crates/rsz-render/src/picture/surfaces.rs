// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/screenreflections.cpp
//! What the surfaces need to know to ask the picture for the occlusion and for what is mirrored in them.

use std::collections::HashMap;

use bytemuck::{Pod, Zeroable};
use glam::{DMat4, DVec3, Mat4, Vec3};

use super::{Carried, PictureSettings};
use crate::effects::slots::{Uniform, uniform_buffer};
use crate::effects::{Slots, Work};
use crate::gpu::Gpu;

/// The camera went farther than this in a frame: the last picture is of another place.
const JUMP: f32 = 50.0;
/// The boxes are larger than the vehicles by this much on each side, metres.
const MARGIN: f32 = 0.5;
const MOST_CARRIED: usize = 8;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct CarriedData {
    to_box: Mat4,
    back: Mat4,
}

/// The same as `PictureData` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct PictureData {
    back: Mat4,
    occlusion: [f32; 4],
    reflection: [f32; 4],
    more: [f32; 4],
    carried: [CarriedData; MOST_CARRIED],
}

/// How the picture which is mirrored was taken.
#[derive(Clone, Debug, Default)]
struct Past {
    camera: DVec3,
    clip: Mat4,
    carried: HashMap<u64, DMat4>,
}

#[derive(Debug)]
pub(super) struct Surroundings {
    /// For the opaque things, which mirror the picture of the last frame, and for the transparent ones, which mirror that of this one.
    buffers: [wgpu::Buffer; 2],
    transparent: bool,
    /// Of the frame the copy of the picture is of, and of the last one.
    past: Option<Past>,
    last: Option<Past>,
}

impl Surroundings {
    pub fn new(gpu: &Gpu) -> Self {
        Self {
            buffers: [0, 1].map(|_| uniform_buffer::<PictureData>(gpu, "picture")),
            transparent: false,
            past: None,
            last: None,
        }
    }

    pub fn prepare(&mut self, work: &Work<'_, '_>, settings: &PictureSettings) {
        self.transparent = false;
        let look = work.scene.look;
        let share = |on: bool| if on { 1.0 } else { 0.0 };
        let steps = settings.reflection_steps as f32;
        let small = look.drawn.0.max(look.drawn.1).max(1).ilog2() as f32;
        let carried = nearest(look.frame.picture.carried, look.camera.position);
        let mut data = PictureData {
            back: look.view.clip,
            occlusion: [
                share(settings.occlusion()),
                settings.occlusion_strength,
                settings.occlusion_inside,
                0.0,
            ],
            reflection: [
                steps,
                settings.reflection_range,
                settings.reflection_roughness,
                2.0 / (look.view.projection.y_axis.y * look.drawn.1 as f32),
            ],
            more: [small, 0.0, 0.0, 0.0],
            carried: Zeroable::zeroed(),
        };
        let queue = &look.gpu.queue;
        queue.write_buffer(&self.buffers[1], 0, bytemuck::bytes_of(&data));

        if look.cut {
            (self.past, self.last) = (None, None);
        } else if work.kept.is_of_last_frame() {
            self.past = self.last.take();
        }
        let moved = |past: &Past| (look.camera.position - past.camera).as_vec3();
        let past = self.past.as_ref().filter(|past| {
            // without the picture itself nothing is mirrored
            moved(past).length() < JUMP && work.kept.copy().is_some()
        });
        match past {
            Some(past) => {
                data.back = past.clip * Mat4::from_translation(moved(past));
                let mut count = 0;
                for thing in &carried {
                    if let Some(last) = past.carried.get(&thing.id) {
                        data.carried[count] = box_of(thing, look.camera.position, past, last);
                        count += 1;
                    }
                }
                data.more[1] = count as f32;
            }
            None => data.reflection[0] = 0.0,
        }
        queue.write_buffer(&self.buffers[0], 0, bytemuck::bytes_of(&data));
        self.last = Some(Past {
            camera: look.camera.position,
            clip: look.view.clip,
            carried: carried.iter().map(|thing| (thing.id, thing.transform)).collect(),
        });
    }

    /// From here on the picture is that of this frame.
    pub fn this_frame(&mut self) {
        self.transparent = true;
    }

    pub fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        slots.uniform(Uniform::Picture, &self.buffers[usize::from(self.transparent)]);
    }
}

fn nearest(carried: &[Carried], camera: DVec3) -> Vec<Carried> {
    let mut found: Vec<Carried> = carried
        .iter()
        .filter(|thing| {
            thing.transform.is_finite()
                && thing.transform.determinant().abs() > 1e-9
                && thing.centre.is_finite()
                && thing.half.is_finite()
        })
        .copied()
        .collect();
    let far = |thing: &Carried| (thing.transform.w_axis.truncate() - camera).length_squared();
    found.sort_by(|a, b| far(a).total_cmp(&far(b)));
    found.truncate(MOST_CARRIED);
    found
}

fn box_of(thing: &Carried, camera: DVec3, past: &Past, last: &DMat4) -> CarriedData {
    // from the place around the camera to the vehicle, and from there to where it was around the camera of that time
    let to_vehicle = thing.transform.inverse() * DMat4::from_translation(camera);
    let half = thing.half.abs().max(Vec3::splat(0.1)) + MARGIN;
    let to_box = DMat4::from_scale(1.0 / half.as_dvec3()) * DMat4::from_translation(-thing.centre.as_dvec3());
    let before = DMat4::from_translation(-past.camera) * *last * to_vehicle;
    CarriedData {
        to_box: (to_box * to_vehicle).as_mat4(),
        back: past.clip * before.as_mat4(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, View};
    use crate::shaders::{SURFACE, parsed};
    use glam::Vec2;

    #[test]
    fn what_moves_with_the_camera_is_mirrored_where_it_was_in_the_picture() {
        let (before, now) = (DVec3::new(80_000.0, 5.0, 10.0), DVec3::new(80_000.0, 5.0, 11.0));
        let look = |at: DVec3| Camera::looking_at(at, at + DVec3::new(3.0, -1.0, 8.0));
        let past = Past {
            camera: before,
            clip: View::new(&look(before), 1.5, Vec2::ZERO).clip,
            carried: HashMap::new(),
        };
        let vehicle = |at: DVec3| DMat4::from_translation(at + DVec3::new(3.0, -4.0, 9.0));
        let thing = Carried {
            id: 1,
            transform: vehicle(now),
            centre: Vec3::Y * 2.0,
            half: Vec3::new(1.5, 2.0, 8.0),
        };
        let data = box_of(&thing, now, &past, &vehicle(before));
        // the camera and the vehicle went on together, so the place in the picture stays
        let corner = (vehicle(now).w_axis.truncate() - now).as_vec3() + Vec3::new(1.0, 3.0, -2.0);
        let clip = |matrix: Mat4| {
            let clip = matrix * corner.extend(1.0);
            clip.truncate() / clip.w
        };
        let same = View::new(&look(now), 1.5, Vec2::ZERO).clip;
        assert!((clip(data.back) - clip(same)).length() < 1e-3);
        let inner = data.to_box.transform_point3(corner);
        assert!(
            (inner - Vec3::new(1.0 / 2.0, 1.0 / 2.5, -2.0 / 8.5)).length() < 1e-3,
            "{inner}"
        );
    }

    #[test]
    fn only_the_nearest_and_the_sane_are_taken() {
        let thing = |id: u64, z: f64| Carried {
            id,
            transform: DMat4::from_translation(DVec3::Z * z),
            centre: Vec3::ZERO,
            half: Vec3::ONE,
        };
        let mut all: Vec<_> = (0..20_u32)
            .map(|id| thing(u64::from(id), 100.0 - f64::from(id)))
            .collect();
        all.push(thing(77, f64::NAN));
        all.push(Carried {
            transform: DMat4::ZERO,
            ..thing(78, 0.0)
        });
        let ids: Vec<_> = nearest(&all, DVec3::ZERO).iter().map(|thing| thing.id).collect();
        assert_eq!(ids, [19, 18, 17, 16, 15, 14, 13, 12]);
    }

    #[test]
    fn the_shader_knows_the_same_numbers() {
        let module = parsed(&SURFACE, true);
        let (_, kind) = module
            .types
            .iter()
            .find(|(_, kind)| kind.name.as_deref() == Some("PictureData"))
            .expect("the shader has it");
        let naga::TypeInner::Struct { span, .. } = kind.inner else {
            panic!("it is a structure");
        };
        assert_eq!(span as usize, size_of::<PictureData>());
    }
}
