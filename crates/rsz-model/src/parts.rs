// SPDX-License-Identifier: MPL-2.0
//! The triangles of a model, for those who don't draw them: floors to walk on, things to bump into, sizes.

use rsz_core::glam::{Mat4, Vec3};

use crate::bounds::Aabb;
use crate::geometry::Geometry;
use crate::model::{Model, Submodel, SubmodelId, Surface};

/// A submodel with triangles, placed in the model.
#[derive(Clone, Copy, Debug)]
pub struct Part<'m> {
    /// Which submodel it is.
    pub id: SubmodelId,
    /// The submodel, with the name and what covers it.
    pub submodel: &'m Submodel,
    /// Its triangles, in its own frame.
    pub geometry: &'m Geometry,
    /// From its frame to that of the model.
    pub transform: Mat4,
}

impl<'m> Part<'m> {
    /// The name of the submodel.
    pub fn name(&self) -> &'m str {
        &self.submodel.name
    }

    /// What covers the submodel.
    pub fn surface(&self) -> &'m Surface {
        &self.submodel.surface
    }

    /// The vertices in the frame of the model, for [`Geometry::indices`].
    pub fn positions(&self) -> Vec<Vec3> {
        let vertices = self.geometry.vertices().iter();
        vertices
            .map(|vertex| self.transform.transform_point3(vertex.position))
            .collect()
    }

    /// The corners of the triangles in the frame of the model. The order of the corners is that of the file, also under a
    /// transform which mirrors: the original shows the same side of them.
    pub fn triangles(&self) -> impl ExactSizeIterator<Item = [Vec3; 3]> + 'm {
        let transform = self.transform;
        self.geometry
            .triangles()
            .map(move |corners| corners.map(|corner| transform.transform_point3(corner)))
    }

    /// The box around the part in the frame of the model.
    pub fn bounds(&self) -> Option<Aabb> {
        let vertices = self.geometry.vertices().iter();
        Aabb::around(vertices.map(|vertex| self.transform.transform_point3(vertex.position)))
    }
}

impl Model {
    /// The submodels with triangles, everything at rest. One which isn't to be kept is left out with all that hangs on it,
    /// as it is when drawing; `|submodel| submodel.visible && submodel.drawn_at(0.0)` gives what is seen close by.
    pub fn parts(&self, keep: impl Fn(&Submodel) -> bool) -> Vec<Part<'_>> {
        self.parts_posed(&self.rest_transforms(), keep)
    }

    /// The same with the transforms of [`Model::pose`].
    pub fn parts_posed(&self, pose: &[Mat4], keep: impl Fn(&Submodel) -> bool) -> Vec<Part<'_>> {
        let mut kept = Vec::with_capacity(self.len());
        let mut parts = Vec::new();
        for ((id, submodel), &transform) in self.iter().zip(pose) {
            // parents come first in the table
            let parent_kept = submodel
                .parent()
                .is_none_or(|parent: SubmodelId| kept[parent.index()]);
            let keep = parent_kept && keep(submodel);
            kept.push(keep);
            if keep && let Some(geometry) = submodel.geometry() {
                parts.push(Part {
                    id,
                    submodel,
                    geometry,
                    transform,
                });
            }
        }
        parts
    }

    /// The box around all triangles, points of light included, everything at rest.
    pub fn bounds(&self) -> Option<Aabb> {
        let transforms = self.rest_transforms();
        self.branches_bounds(&self.roots, &transforms)
    }

    /// The box around a submodel and all that hangs on it, in the frame of the model, everything at rest.
    pub fn branch_bounds(&self, top: SubmodelId) -> Option<Aabb> {
        self.branches_bounds(&[top], &self.rest_transforms())
    }

    fn branches_bounds(&self, tops: &[SubmodelId], transforms: &[Mat4]) -> Option<Aabb> {
        let ids = tops.iter().flat_map(|&top| self.branch(top));
        Aabb::around(ids.flat_map(|id| {
            let transform = transforms[id.index()];
            self.points(id)
                .map(move |point| transform.transform_point3(point))
        }))
    }

    /// The radius of the smallest ball around the origin of the model which holds all of it at rest, m.
    pub fn radius(&self) -> f32 {
        let transforms = self.rest_transforms();
        let farthest = |(id, _)| {
            let transform = transforms[SubmodelId::index(id)];
            self.points(id)
                .map(|point| transform.transform_point3(point).length_squared())
                .fold(0.0, f32::max)
        };
        self.iter().map(farthest).fold(0.0, f32::max).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Vertex;
    use crate::model::Kind;

    fn plate(name: &str) -> Submodel {
        let points = [Vec3::ZERO, Vec3::X, Vec3::Z];
        let vertices = points.map(|position| Vertex {
            position,
            ..Vertex::default()
        });
        Submodel::new(name, Kind::Mesh(Geometry::new(vertices.to_vec(), None).unwrap()))
    }

    #[test]
    fn parts_are_in_the_frame_of_the_model() {
        let mut model = Model::default();
        let mut floor = plate("floor");
        floor.transform = Mat4::from_translation(Vec3::new(0.0, 1.5, 0.0));
        floor.surface = Surface::Material("carpet".into());
        let floor = model.add(None, floor);
        let mut step = plate("step");
        step.transform = Mat4::from_translation(Vec3::new(2.0, -0.5, 0.0));
        model.add(Some(floor), step);
        let mut lamp = plate("lamp_on");
        lamp.visible = false;
        let lamp = model.add(None, lamp);
        model.add(Some(lamp), plate("below the lamp"));

        let parts = model.parts(|submodel| submodel.visible);
        let names: Vec<_> = parts.iter().map(Part::name).collect();
        assert_eq!(names, ["floor", "step"]);
        assert_eq!(parts[0].surface(), &Surface::Material("carpet".into()));
        let corners = [
            Vec3::new(2.0, 1.0, 0.0),
            Vec3::new(3.0, 1.0, 0.0),
            Vec3::new(2.0, 1.0, 1.0),
        ];
        assert_eq!(parts[1].triangles().collect::<Vec<_>>(), [corners]);
        assert_eq!(parts[1].positions(), corners);
        assert_eq!(parts[1].bounds().unwrap().max, Vec3::new(3.0, 1.0, 1.0));
        assert_eq!(model.parts(|_| true).len(), 4);

        let bounds = model.bounds().unwrap();
        assert_eq!((bounds.min, bounds.max), (Vec3::ZERO, Vec3::new(3.0, 1.5, 1.0)));
        assert_eq!(model.branch_bounds(floor).unwrap().min, Vec3::Y);
        assert_eq!(model.radius(), 10.0_f32.sqrt());
        assert_eq!(Model::default().bounds(), None);
    }
}
