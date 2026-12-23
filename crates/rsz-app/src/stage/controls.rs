// SPDX-License-Identifier: MPL-2.0
//! The controls in the cab the player is in, for the ray from their eyes: levers, buttons and needles, by the names of their submodels.

use std::collections::HashSet;

use rsz_core::glam::{Mat4, Vec3};
use rsz_model::{Model, SubmodelId};
use rsz_scenery::Name;

use crate::content::vehicle::VehicleKind;

/// A control smaller than this is hard to hit, so the ray may pass by it at this distance, metres.
const NEARLY: f32 = 0.012;

struct Part {
    /// The submodel the triangles are of.
    submodel: SubmodelId,
    /// The control it is, or hangs on.
    control: Name,
    triangles: Vec<[Vec3; 3]>,
}

/// The controls of a model of a cab.
pub struct Controls {
    parts: Vec<Part>,
    /// The model without them, for its pose at rest.
    rest: Vec<Mat4>,
}

/// The names of the submodels of the controls and of the needles of a vehicle, in lower case.
pub fn names_of(kind: &VehicleKind) -> HashSet<String> {
    let cabs = &kind.def.mmd.cabs;
    let all = [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten();
    all.flat_map(|cab| &cab.controls)
        .flat_map(|control| {
            let name = control.gauge.submodel.to_lowercase();
            [format!("{name}_on"), format!("{name}_off"), name]
        })
        .collect()
}

impl Controls {
    /// Looks for the named submodels in a model. What hangs on a control is a part of it, unless it is a control itself.
    pub fn of(model: &Model, names: &HashSet<String>) -> Self {
        let mut parts = Vec::new();
        for (id, submodel) in model.iter() {
            let Some(geometry) = submodel.geometry() else {
                continue;
            };
            let mut above = Some(id);
            let control = loop {
                let Some(here) = above.and_then(|id| model.get(id)) else {
                    break None;
                };
                if names.contains(&here.name.to_lowercase()) {
                    break Some(here.name.to_lowercase());
                }
                above = here.parent();
            };
            let Some(control) = control else { continue };
            let vertices = geometry.vertices();
            let corner = |index: u32| vertices.get(index as usize).map(|vertex| vertex.position);
            let triangles = geometry
                .indices()
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|&[a, b, c]| Some([corner(a)?, corner(b)?, corner(c)?]))
                .collect();
            parts.push(Part {
                submodel: id,
                control: control.into(),
                triangles,
            });
        }
        Self {
            parts,
            rest: model.rest_transforms(),
        }
    }

    /// Whether there is nothing to touch.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    /// The control a ray in the frame of the model meets first, or goes close by, and how far away. `pose` is that of the submodels as
    /// they are now, `is_shown` tells which are seen.
    pub fn hit(
        &self,
        pose: Option<&[Mat4]>,
        is_shown: impl Fn(SubmodelId) -> bool,
        origin: Vec3,
        way: Vec3,
    ) -> Option<(f32, Name)> {
        let pose = pose.unwrap_or(&self.rest);
        let mut met: Option<(f32, &Name)> = None;
        // how far aside, how far away
        let mut close: Option<(f32, f32, &Name)> = None;
        for part in self.parts.iter().filter(|part| is_shown(part.submodel)) {
            let Some(place) = pose.get(part.submodel.index()) else {
                continue;
            };
            for triangle in &part.triangles {
                let [a, b, c] = triangle.map(|corner| place.transform_point3(corner) - origin);
                if let Some(distance) = meets([a, b, c], way) {
                    if met.is_none_or(|(nearest, _)| distance < nearest) {
                        met = Some((distance, &part.control));
                    }
                } else if met.is_none() {
                    let middle = (a + b + c) / 3.0;
                    let along = middle.dot(way);
                    let aside = (middle - way * along).length();
                    if along > 0.0 && aside < NEARLY && close.is_none_or(|(least, ..)| aside < least) {
                        close = Some((aside, along, &part.control));
                    }
                }
            }
        }
        let (distance, name) = met.or(close.map(|(_, along, name)| (along, name)))?;
        Some((distance, name.clone()))
    }
}

/// Where a ray from the origin meets a triangle, from either side.
fn meets([a, b, c]: [Vec3; 3], way: Vec3) -> Option<f32> {
    let (ab, ac) = (b - a, c - a);
    let across = way.cross(ac);
    let area = ab.dot(across);
    if area.abs() < 1e-12 {
        return None;
    }
    let u = -a.dot(across) / area;
    let q = (-a).cross(ab);
    let v = way.dot(q) / area;
    let distance = ac.dot(q) / area;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0).then_some(distance)
}

#[cfg(test)]
mod tests {
    use rsz_model::{Kind, Submodel};

    use super::*;

    #[test]
    fn a_ray_meets_a_triangle_from_both_sides() {
        let triangle = [
            Vec3::new(-1.0, -1.0, 2.0),
            Vec3::new(1.0, -1.0, 2.0),
            Vec3::new(0.0, 1.0, 2.0),
        ];
        assert_eq!(meets(triangle, Vec3::Z), Some(2.0));
        assert_eq!(meets(triangle, Vec3::NEG_Z), None, "it lies behind");
        let [a, b, c] = triangle;
        assert_eq!(meets([a, c, b], Vec3::Z), Some(2.0));
        assert_eq!(meets(triangle, Vec3::new(0.8, 0.0, 0.6)), None);
    }

    #[test]
    fn what_hangs_on_a_lever_is_the_lever() {
        let lever = Part {
            submodel: Model::default().add(None, Submodel::new("knob", Kind::Group)),
            control: "lever".into(),
            triangles: vec![[Vec3::ZERO, Vec3::X * 0.02, Vec3::Y * 0.02]],
        };
        let controls = Controls {
            parts: vec![lever],
            rest: vec![Mat4::from_translation(Vec3::Z * 0.7)],
        };
        let hit = |origin: Vec3| controls.hit(None, |_| true, origin, Vec3::Z);
        let (distance, name) = hit(Vec3::new(0.005, 0.005, 0.0)).expect("the lever");
        assert_eq!((&*name, distance), ("lever", 0.7));
        assert!(hit(Vec3::new(-0.001, 0.005, 0.0)).is_some(), "nearly");
        assert!(hit(Vec3::new(-0.1, 0.0, 0.0)).is_none());
        // it was moved away
        let pose = [Mat4::from_translation(Vec3::new(0.5, 0.0, 0.7))];
        assert!(controls.hit(Some(&pose), |_| true, Vec3::splat(0.005) * Vec3::new(1.0, 1.0, 0.0), Vec3::Z).is_none());
        assert!(controls.hit(None, |_| false, Vec3::new(0.005, 0.005, 0.0), Vec3::Z).is_none());
    }
}
