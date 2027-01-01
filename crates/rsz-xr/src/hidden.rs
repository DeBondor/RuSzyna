// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp
//! The parts of both pictures the lenses never show. A runtime gives them as directions of view, and where such a direction lies in the
//! picture depends on the field of view of the eye, which is known only with the first frame and may change later.

use crate::types::{Eye, Fov, HiddenAreaMesh};

/// Angles which differ by less than this are the same: a runtime may count them anew for every frame.
const SAME: f32 = 1e-4;

/// What the runtime gave for one eye, and what it comes to in the picture.
#[derive(Clone, Debug, Default)]
struct Area {
    /// Directions on the plane one metre ahead.
    vertices: Vec<[f32; 2]>,
    indices: Vec<u32>,
    /// The field of view `mesh` was made for.
    fov: Option<Fov>,
    mesh: Option<HiddenAreaMesh>,
}

/// The hidden areas of both eyes.
#[derive(Clone, Debug, Default)]
pub struct HiddenAreas([Area; 2]);

impl HiddenAreas {
    /// Takes the mask of an eye as `xrGetVisibilityMaskKHR` gives it. Nothing at all is taken too: then the whole picture is seen.
    pub fn set_mask(&mut self, eye: Eye, vertices: Vec<[f32; 2]>, indices: Vec<u32>) {
        self.0[eye.index()] = Area {
            vertices,
            indices,
            fov: None,
            mesh: None,
        };
    }

    /// Puts the masks into the pictures of eyes with these fields of view, if they aren't there yet.
    pub fn look(&mut self, fovs: [Fov; 2]) {
        for (area, fov) in self.0.iter_mut().zip(fovs) {
            if area.vertices.is_empty() || area.fov.is_some_and(|known| same(known, fov)) {
                continue;
            }
            let mesh = HiddenAreaMesh::from_openxr_mask(&area.vertices, &area.indices, fov);
            area.mesh = (!mesh.is_empty()).then_some(mesh);
            area.fov = Some(fov);
        }
    }

    /// The hidden area in the picture of an eye. `None` before the first [`Self::look`], and for an eye which sees all of its picture.
    pub fn mesh(&self, eye: Eye) -> Option<&HiddenAreaMesh> {
        self.0[eye.index()].mesh.as_ref()
    }
}

fn same(a: Fov, b: Fov) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < SAME;
    near(a.left, b.left) && near(a.right, b.right) && near(a.down, b.down) && near(a.up, b.up)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lens which hides the lower left corner of its picture, from the middle of the left edge to the middle of the lower one.
    fn corner(fov: Fov) -> Vec<[f32; 2]> {
        let [left, right, down, up] = fov.slopes();
        let (x, y) = ((left + right) / 2.0, (down + up) / 2.0);
        vec![[left, down], [x, down], [left, y]]
    }

    fn close(mesh: &HiddenAreaMesh, wanted: [[f32; 2]; 3]) -> bool {
        let pairs = mesh.vertices.iter().flatten().zip(wanted.iter().flatten());
        mesh.vertices.len() == 3 && pairs.into_iter().all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn the_mask_of_an_eye_with_unequal_angles_lies_where_the_eye_has_it() {
        let degrees = |left: f32, right: f32, down: f32, up: f32| Fov {
            left: left.to_radians(),
            right: right.to_radians(),
            down: down.to_radians(),
            up: up.to_radians(),
        };
        let fovs = [
            degrees(-54.0, 40.0, -50.0, 44.0),
            degrees(-40.0, 54.0, -50.0, 44.0),
        ];
        let mut areas = HiddenAreas::default();
        for eye in Eye::BOTH {
            areas.set_mask(eye, corner(fovs[eye.index()]), vec![0, 1, 2]);
        }
        assert!(
            areas.mesh(Eye::Left).is_none(),
            "nobody knows yet how the eyes look"
        );
        areas.look(fovs);
        let wanted = [[-1.0, -1.0], [0.0, -1.0], [-1.0, 0.0]];
        for eye in Eye::BOTH {
            let mesh = areas.mesh(eye).expect("a mask");
            assert!(close(mesh, wanted), "{eye:?}: {mesh:?}");
        }
        // other angles: the same directions lie elsewhere
        let wider = degrees(-60.0, 60.0, -60.0, 60.0);
        areas.look([wider; 2]);
        let mesh = areas.mesh(Eye::Left).expect("a mask");
        assert!(!close(mesh, wanted));
        let [x, y] = mesh.vertices[0];
        assert!((x - fovs[0].slopes()[0] / 60_f32.to_radians().tan()).abs() < 1e-5);
        assert!((y - fovs[0].slopes()[2] / 60_f32.to_radians().tan()).abs() < 1e-5);
    }

    #[test]
    fn a_new_mask_takes_the_place_of_the_old_one() {
        let fov = Fov::default();
        let mut areas = HiddenAreas::default();
        areas.set_mask(Eye::Right, corner(fov), vec![0, 1, 2]);
        areas.look([fov; 2]);
        assert!(areas.mesh(Eye::Left).is_none());
        assert!(areas.mesh(Eye::Right).is_some());
        areas.set_mask(Eye::Right, Vec::new(), Vec::new());
        areas.look([fov; 2]);
        assert!(areas.mesh(Eye::Right).is_none());
    }

    #[test]
    fn a_damaged_triangle_takes_no_other_with_it() {
        let fov = Fov::default();
        let mut areas = HiddenAreas::default();
        areas.set_mask(Eye::Left, corner(fov), vec![0, 9, 2, 0, 1, 2, 1]);
        areas.look([fov; 2]);
        assert_eq!(areas.mesh(Eye::Left).expect("a mask").indices, [0, 1, 2]);
    }
}
