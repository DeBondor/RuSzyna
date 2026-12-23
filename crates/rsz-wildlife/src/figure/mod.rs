// SPDX-License-Identifier: MPL-2.0
//! Shapes of our own for a caller without models: a deer, a boar, a bird, a butterfly, a fly, a moth, made of a few hundred
//! triangles with a colour at each vertex. They were drawn for RuSzyna in numbers and come from nowhere else.
//!
//! The frame is that of the instances: metres, `x` to the left, `y` up, `z` to the front; the zero on the ground under a deer or a
//! boar and in the body of whatever flies. Insects are in half spans of their wings, see [`crate::Instance::scale`].

mod beast;
mod bird;
mod build;
mod insect;
#[cfg(test)]
mod tests;

use crate::stance::{Clip, Instance, Kind, LOOKS, Stance};

/// A corner of a triangle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Of length 1.
    pub normal: [f32; 3],
    /// Red, green and blue, linear, 0 .. 1.
    pub color: [f32; 3],
}

/// Triangles whose fronts are seen counterclockwise. What is thin has both sides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u16>,
}

/// Makes `mesh` the shape of an animal in its stance: after the first time without allocating. The number of the vertices and the
/// triangles are the same in every stance of a kind, so vertices of two stances may be blended.
pub fn shape(kind: Kind, stance: Stance, mesh: &mut Mesh) {
    mesh.vertices.clear();
    mesh.indices.clear();
    let (clip, variant, seconds) = match stance {
        Stance::Clip {
            clip,
            variant,
            seconds,
        } => (clip, variant, held(clip, seconds)),
        Stance::Wings(_) => (standing(kind), 0, 0.0),
    };
    let wings = match stance {
        Stance::Wings(angle) if angle.is_finite() => angle,
        _ => 0.3,
    };
    match kind {
        Kind::Deer => beast::deer(clip, variant, seconds, mesh),
        Kind::Boar => beast::boar(clip, variant, seconds, mesh),
        Kind::Sparrow => bird::sparrow(clip, seconds, mesh),
        Kind::Raven => bird::raven(clip, seconds, mesh),
        Kind::Butterfly(species) => insect::butterfly(species, wings, mesh),
        Kind::Moth(kind) => insect::moth(kind, wings, mesh),
        Kind::Fly => insect::fly(wings, mesh),
    }
}

/// What a kind does when it is given no clip.
fn standing(kind: Kind) -> Clip {
    match kind {
        Kind::Boar => Clip::BoarRooting,
        Kind::Sparrow => Clip::SparrowBounding,
        Kind::Raven => Clip::RavenGliding,
        _ => Clip::DeerGrazing,
    }
}

/// The moment within the clip.
fn held(clip: Clip, seconds: f32) -> f32 {
    let length = clip.length() as f32;
    if !seconds.is_finite() {
        0.0
    } else if clip.repeats() {
        seconds.rem_euclid(length)
    } else {
        seconds.clamp(0.0, length)
    }
}

/// Shapes of a kind in a few poses, made once: for many instances of few meshes.
#[derive(Clone, Debug)]
pub struct Poses {
    kind: Kind,
    rate: f32,
    /// The first pose of each clip of the kind, how many there are of each of its variants, and the variants.
    clips: Vec<(Clip, usize, usize, usize)>,
    meshes: Vec<Mesh>,
}

/// Positions of the wings of an insect.
const WINGS: usize = 8;
/// From the lowest to the highest, radians.
const WING_RANGE: [f32; 2] = [-0.44, 1.4];

impl Poses {
    /// `rate` poses a second, 1 .. 60. 12 is enough for a deer, 30 for a bird; the wings of an insect have 8 poses.
    pub fn new(kind: Kind, rate: f32) -> Self {
        let rate = if rate.is_finite() {
            rate.clamp(1.0, 60.0)
        } else {
            12.0
        };
        let mut poses = Self {
            kind,
            rate,
            clips: Vec::new(),
            meshes: Vec::new(),
        };
        let mut add = |stance| {
            let mut mesh = Mesh::default();
            shape(kind, stance, &mut mesh);
            poses.meshes.push(mesh);
        };
        let clips = clips_of(kind);
        if clips.is_empty() {
            for index in 0..WINGS {
                let share = index as f32 / (WINGS - 1) as f32;
                add(Stance::Wings(
                    WING_RANGE[0] + (WING_RANGE[1] - WING_RANGE[0]) * share,
                ));
            }
        }
        for clip in clips {
            let length = clip.length() as f32;
            let count = (length * rate).ceil() as usize + usize::from(!clip.repeats());
            let variants = match clip {
                Clip::DeerStartled | Clip::BoarStartled => 16,
                Clip::DeerFlight | Clip::BoarStart => LOOKS.len(),
                _ => 1,
            };
            let first = poses
                .clips
                .last()
                .map_or(0, |(_, first, count, variants)| first + count * variants);
            poses.clips.push((*clip, first, count, variants));
            for variant in 0..variants {
                for index in 0..count {
                    let seconds = index as f32 / rate;
                    let variant = variant as u8;
                    add(Stance::Clip {
                        clip: *clip,
                        variant,
                        seconds,
                    });
                }
            }
        }
        poses
    }

    /// All the shapes.
    pub fn meshes(&self) -> &[Mesh] {
        &self.meshes
    }

    /// The number of the shape nearest to the stance of an instance of this kind.
    pub fn pose(&self, instance: &Instance) -> usize {
        debug_assert_eq!(self.kind, instance.kind);
        let index = match instance.stance {
            Stance::Wings(angle) => {
                let share = (angle - WING_RANGE[0]) / (WING_RANGE[1] - WING_RANGE[0]);
                (share.clamp(0.0, 1.0) * (WINGS - 1) as f32).round() as usize
            }
            Stance::Clip {
                clip,
                variant,
                seconds,
            } => {
                let found = self.clips.iter().find(|(other, ..)| *other == clip);
                found.map_or(0, |(_, first, count, variants)| {
                    let at = (held(clip, seconds) * self.rate).round() as usize;
                    let at = if clip.repeats() {
                        at % count
                    } else {
                        at.min(count - 1)
                    };
                    first + usize::from(variant).min(variants - 1) * count + at
                })
            }
        };
        index.min(self.meshes.len() - 1)
    }
}

/// The clips of a kind, none for one which has its wings only.
pub fn clips_of(kind: Kind) -> &'static [Clip] {
    match kind {
        Kind::Deer => &[Clip::DeerGrazing, Clip::DeerStartled, Clip::DeerFlight],
        Kind::Boar => &[
            Clip::BoarRooting,
            Clip::BoarStartled,
            Clip::BoarStart,
            Clip::BoarGallop,
            Clip::BoarStop,
        ],
        Kind::Sparrow => &[Clip::SparrowBounding, Clip::SparrowBeating],
        Kind::Raven => &[Clip::RavenBeating, Clip::RavenGliding],
        Kind::Butterfly(_) | Kind::Moth(_) | Kind::Fly => &[],
    }
}
