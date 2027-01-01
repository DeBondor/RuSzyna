// SPDX-License-Identifier: MPL-2.0
//! The controls in the cab the player is in, for the ray from their eyes: levers, buttons and needles, by the names of their submodels,
//! and the walls and desks nobody sees through.

use std::collections::HashSet;

use rsz_core::glam::{Mat4, Vec3};
use rsz_model::{Model, SubmodelId};
use rsz_scenery::Name;
use rsz_vehicle::destination::Sign;
use rsz_vehicle_def::cab::Motion;

use crate::content::knob::PIECE;
use crate::content::models::SEASONS;
use crate::content::vehicle::VehicleKind;
use crate::stage::effects::wipers::PART;

/// A control smaller than this is hard to hit, so the ray may pass by it at this distance, metres.
const NEARLY: f32 = 0.012;

/// What the names of the rooms of the simple interior begin with, before their numbers.
const SECTIONS: [&str; 6] = [
    "cab",
    "corridor",
    "korytarz",
    "compartment",
    "przedzial",
    "external_load",
];

struct Part {
    /// The submodel the triangles are of.
    submodel: SubmodelId,
    /// The control it is, or hangs on. None: a wall.
    control: Option<Name>,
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

/// What turns by itself below a control and has no name of its own in the definition: the drums of a counter, and the arm and the
/// blade of a wiper.
pub fn turning_below(kind: &VehicleKind, model: &Model) -> HashSet<u32> {
    let cabs = &kind.def.mmd.cabs;
    let cabs = [&cabs.front, &cabs.middle, &cabs.rear].into_iter().flatten();
    let gauges = cabs.flat_map(|cab| &cab.controls).map(|control| &control.gauge);
    let mut found = HashSet::new();
    for gauge in gauges.filter(|gauge| matches!(gauge.motion, Motion::Wiper | Motion::Digits)) {
        for id in model.find_all(&gauge.submodel) {
            if gauge.motion == Motion::Digits {
                found.extend(model[id].children().iter().map(|drum| drum.index() as u32));
                continue;
            }
            let arm = model[id].children().first();
            let blade = arm.and_then(|arm| model[*arm].children().first());
            found.extend([arm, blade].into_iter().flatten().map(|id| id.index() as u32));
        }
    }
    found
}

/// The submodels of a model of a vehicle the game moves, shows, hides or lights: they aren't melted into what is around them.
/// `is_load`: it is that of a load, of which more or fewer pieces are seen.
pub fn apart(kind: &VehicleKind, model: &Model, is_load: bool) -> HashSet<u32> {
    let mut apart = turning_below(kind, model);
    for (id, submodel) in model.iter() {
        let name = submodel.name.to_ascii_lowercase();
        let is_section = is_section(&name);
        if kind.moves(&name)
            || name.ends_with("_xon")
            || name == PART
            || name == PIECE
            || is_section
            || SEASONS.contains(&name.as_str())
        {
            apart.insert(id.index() as u32);
        }
        if is_section && is_load {
            apart.extend(submodel.children().iter().map(|piece| piece.index() as u32));
        }
    }
    apart.extend(Sign::find(model).map(|sign| sign.submodel.index() as u32));
    apart
}

/// Whether a name is that of a room of the simple interior, or of the load outside: lit, and filled, one by one.
fn is_section(name: &str) -> bool {
    let number = SECTIONS.iter().find_map(|section| name.strip_prefix(section));
    number.is_some_and(|number| !number.is_empty() && number.bytes().all(|digit| digit.is_ascii_digit()))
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
            let is_opaque = submodel.passes.resolve([false; 4], false).0;
            if control.is_none() && !is_opaque {
                continue;
            }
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
                control: control.map(Name::from),
                triangles,
            });
        }
        Self {
            parts,
            rest: model.rest_transforms(),
        }
    }

    /// The rest transform of a submodel in the cab model.
    pub(crate) fn rest_transform(&self, submodel: usize) -> Option<Mat4> {
        self.rest.get(submodel).copied()
    }

    /// Visits every visible triangle of every cab control in its live posed cab-model coordinates, with its submodel and its control.
    pub(crate) fn for_each_visible_control(
        &self,
        pose: Option<&[Mat4]>,
        is_shown: &dyn Fn(u32) -> bool,
        mut visit: impl FnMut(u32, &str, [Vec3; 3]),
    ) {
        let pose = pose.unwrap_or(&self.rest);
        for part in &self.parts {
            let Some(control) = part.control.as_deref() else {
                continue;
            };
            let idx = part.submodel.index();
            if !is_shown(idx as u32) {
                continue;
            }
            let Some(&place) = pose.get(idx) else {
                continue;
            };
            for triangle in &part.triangles {
                visit(
                    idx as u32,
                    control,
                    triangle.map(|corner| place.transform_point3(corner)),
                );
            }
        }
    }

    /// The box around a control as it stands now, in the frame of the model: its least and its greatest corner. `name` in lower case.
    pub fn around(
        &self,
        pose: Option<&[Mat4]>,
        is_shown: impl Fn(SubmodelId) -> bool,
        name: &str,
    ) -> Option<[Vec3; 2]> {
        let pose = pose.unwrap_or(&self.rest);
        let own = self
            .parts
            .iter()
            .filter(|part| part.control.as_deref() == Some(name) && is_shown(part.submodel));
        let points = own
            .filter_map(|part| Some((part, pose.get(part.submodel.index())?)))
            .flat_map(|(part, place)| {
                let corners = part.triangles.iter().flatten();
                corners.map(|corner| place.transform_point3(*corner))
            });
        points.fold(None, |around, point| {
            let [low, high] = around.unwrap_or([point; 2]);
            Some([low.min(point), high.max(point)])
        })
    }

    /// What a ray in the frame of the model meets first, and how far away: a control, also one it goes close by, or a wall, which has no
    /// name. `pose` is that of the submodels as they are now, `is_shown` tells which are seen.
    pub fn hit(
        &self,
        pose: Option<&[Mat4]>,
        is_shown: impl Fn(SubmodelId) -> bool,
        origin: Vec3,
        way: Vec3,
    ) -> Option<(f32, Option<Name>)> {
        let pose = pose.unwrap_or(&self.rest);
        let mut met: Option<(f32, Option<&Name>)> = None;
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
                        met = Some((distance, part.control.as_ref()));
                    }
                } else if let Some(control) = &part.control {
                    let middle = (a + b + c) / 3.0;
                    let along = middle.dot(way);
                    let aside = (middle - way * along).length();
                    if along > 0.0 && aside < NEARLY && close.is_none_or(|(least, ..)| aside < least) {
                        close = Some((aside, along, control));
                    }
                }
            }
        }
        // a button is as good as touched when the ray meets the desk right beside it
        let beside = close.filter(|(_, along, _)| {
            met.is_none_or(|(distance, control)| control.is_none() && *along < distance + NEARLY)
        });
        let (distance, name) = beside.map(|(_, along, name)| (along, Some(name))).or(met)?;
        Some((distance, name.cloned()))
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
            control: Some("lever".into()),
            triangles: vec![[Vec3::ZERO, Vec3::X * 0.02, Vec3::Y * 0.02]],
        };
        let mut controls = Controls {
            parts: vec![lever],
            rest: vec![Mat4::from_translation(Vec3::Z * 0.7)],
        };
        let hit =
            |controls: &Controls, x: f32, y: f32| controls.hit(None, |_| true, Vec3::new(x, y, 0.0), Vec3::Z);
        let lever = Some((0.7, Some(Name::from("lever"))));
        assert_eq!(hit(&controls, 0.005, 0.005), lever);
        assert_eq!(hit(&controls, -0.001, 0.005), lever, "nearly");
        assert_eq!(hit(&controls, -0.1, 0.0), None);
        assert_eq!(
            controls.around(None, |_| true, "lever"),
            Some([Vec3::Z * 0.7, Vec3::new(0.02, 0.02, 0.7)])
        );
        assert_eq!(controls.around(None, |_| true, "knob"), None);
        assert_eq!(controls.around(None, |_| false, "lever"), None);
        // it was moved away
        let pose = [Mat4::from_translation(Vec3::new(0.5, 0.0, 0.7))];
        let from = Vec3::new(0.005, 0.005, 0.0);
        assert!(controls.hit(Some(&pose), |_| true, from, Vec3::Z).is_none());
        assert!(controls.hit(None, |_| false, from, Vec3::Z).is_none());

        // a wall behind it changes nothing, one before it hides it
        let wall = |z: f32| Part {
            submodel: controls.parts[0].submodel,
            control: None,
            triangles: vec![[
                Vec3::new(-9.0, -9.0, z),
                Vec3::new(9.0, -9.0, z),
                Vec3::new(0.0, 9.0, z),
            ]],
        };
        let (behind, before) = (wall(0.1), wall(-0.2));
        controls.parts.push(behind);
        assert_eq!(hit(&controls, 0.005, 0.005), lever);
        assert_eq!(hit(&controls, -0.001, 0.005), lever);
        assert_eq!(hit(&controls, -0.1, 0.0).map(|hit| hit.1), Some(None));
        controls.parts.push(before);
        assert_eq!(hit(&controls, 0.005, 0.005).map(|hit| hit.1), Some(None));
    }
}
