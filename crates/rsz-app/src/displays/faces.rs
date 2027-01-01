// SPDX-License-Identifier: MPL-2.0
//! The faces of screens and signs: the triangles of a model a drawn picture lies on, as a model of their own which is laid a hair before
//! them. The models of the vehicles and of the scenery stay as they are, shared by all which look alike.

use rsz_core::glam::{Mat4, Vec2, Vec3};
use rsz_model::{Geometry, Kind, Model, Skin, Submodel, SubmodelId, Surface};
use rsz_render::PreparedModel;
use rsz_render::frame::SubmodelState;
use rsz_render::material::ModelMaterials;
use rsz_render::mesh::PrepareOptions;

/// A face lies so far before the surface it covers, metres: under it nothing is seen of the old picture, and nobody sees the step.
const BEFORE: f32 = 0.0008;
/// A sign or a station board is seen from farther away.
const FAR_BEFORE: f32 = 0.003;

/// Triangles with their places in the texture.
type Triangle = [(Vec3, Vec2); 3];

/// A face somebody may touch.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    /// Its submodel, by its number in the model, and in that of the faces.
    pub submodel: u32,
    /// It shines by itself, so it is a display. Otherwise it is a sheet of paper, or a strip a pen writes on.
    pub shines: bool,
    /// How strongly it shines when it does, 0 to 1.
    pub level: f32,
    /// The skin a picture is given to it by when it doesn't shine, from 0 on. There are four.
    pub skin: usize,
    /// In the frame of the submodel.
    triangles: Vec<Triangle>,
    /// All submodels sharing this screen's material, for splitting multi-display textures and tap hit-testing.
    surfaces: Vec<(u32, String, Vec<Triangle>)>,
}

/// The faces of a model, ready for the card. The submodels keep their numbers, so the pose of the model fits.
#[derive(Clone, Debug)]
pub struct Faces {
    /// For the card.
    pub model: PreparedModel,
    /// Where the submodels are at rest.
    pub rest: Vec<Mat4>,
    /// The faces, in the order they were asked for. Nothing for one the model hasn't got.
    pub faces: Vec<Option<Face>>,
}

/// Rebuilds a model with nothing but some of its triangles, moved a little along their normals. Each gets the skin `keep` says.
fn only(model: &Model, before: f32, keep: impl Fn(SubmodelId, &Submodel) -> Option<Skin>) -> Model {
    let mut own = Model::default();
    let mut ids: Vec<SubmodelId> = Vec::with_capacity(model.len());
    for (id, submodel) in model.iter() {
        let kept = keep(id, submodel).zip(submodel.geometry());
        let mesh = kept.and_then(|(skin, geometry)| {
            let vertices = geometry.vertices().iter().map(|vertex| {
                let mut vertex = *vertex;
                vertex.position += vertex.normal.normalize_or_zero() * before;
                vertex
            });
            let moved = Geometry::new(vertices.collect(), Some(geometry.indices().to_vec()))?;
            Some((skin, moved))
        });
        let mut new = Submodel::new(submodel.name.clone(), Kind::Group);
        if let Some((skin, geometry)) = mesh {
            new = Submodel::new(submodel.name.clone(), Kind::Mesh(geometry));
            new.surface = Surface::Skin(skin);
            new.passes = submodel.passes;
            new.diffuse = submodel.diffuse;
            new.specular = submodel.specular;
            new.self_illumination = submodel.self_illumination;
            new.light_level = submodel.light_level;
        }
        new.animation = submodel.animation;
        new.animated = submodel.animated;
        new.transform = submodel.transform;
        new.visible = submodel.visible;
        new.min_distance_squared = submodel.min_distance_squared;
        new.max_distance_squared = submodel.max_distance_squared;
        // what a submodel hangs on comes before it
        let parent = submodel
            .parent()
            .and_then(|parent| ids.get(parent.index()).copied());
        ids.push(own.add(parent, new));
    }
    own
}

fn ready(model: &Model) -> PreparedModel {
    // each on its own, so that a picture can be given to it alone
    PreparedModel::new(model, &ModelMaterials::default(), &PrepareOptions { join: None })
}

impl Faces {
    /// Those of the screens of a cab, by the names of their submodels. `shines` tells of a submodel whether it is a lit display.
    pub fn of_screens(model: &Model, targets: &[String], shines: impl Fn(&Submodel) -> bool) -> Self {
        // the first of a name counts, as in the original
        let found: Vec<Option<SubmodelId>> = targets.iter().map(|name| model.find(name)).collect();
        let lit: Vec<bool> = found
            .iter()
            .map(|id| id.and_then(|id| model.get(id)).is_none_or(&shines))
            .collect();
        // a sheet of paper is lit as all else, by its material: each needs a skin of its own
        let mut sheets = 0;
        let skins: Vec<usize> = lit
            .iter()
            .map(|lit| {
                let skin = sheets;
                sheets += usize::from(!lit);
                if *lit { 0 } else { skin }
            })
            .collect();
        let skin_of = |id: SubmodelId| {
            let place = found.iter().position(|found| *found == Some(id))?;
            Skin::numbered(skins[place].min(Skin::COUNT - 1) as u32 + 1)
        };
        let own = only(model, BEFORE, |id, _| skin_of(id));
        let faces = found.iter().enumerate().map(|(place, id)| {
            let id = (*id)?;
            let submodel = model.get(id)?;
            let geometry = submodel.geometry()?;
            let vertices = geometry.vertices();
            let corner = |index: u32| {
                vertices
                    .get(index as usize)
                    .map(|vertex| (vertex.position, vertex.uv))
            };
            let triangles: Vec<Triangle> = geometry
                .indices()
                .as_chunks::<3>()
                .0
                .iter()
                .filter_map(|&[a, b, c]| Some([corner(a)?, corner(b)?, corner(c)?]))
                .collect();
            let surfaces = match &submodel.surface {
                Surface::Material(mat) if !mat.is_empty() => model
                    .iter()
                    .filter_map(|(other_id, other)| {
                        let Surface::Material(other_mat) = &other.surface else {
                            return None;
                        };
                        if !other_mat.eq_ignore_ascii_case(mat) {
                            return None;
                        }
                        let geom = other.geometry()?;
                        let verts = geom.vertices();
                        let c = |idx: u32| verts.get(idx as usize).map(|v| (v.position, v.uv));
                        let tris: Vec<Triangle> = geom
                            .indices()
                            .as_chunks::<3>()
                            .0
                            .iter()
                            .filter_map(|&[a, b, d]| Some([c(a)?, c(b)?, c(d)?]))
                            .collect();
                        (!tris.is_empty()).then(|| (other_id.index() as u32, other.name.to_lowercase(), tris))
                    })
                    .collect(),
                _ => vec![(id.index() as u32, submodel.name.to_lowercase(), triangles.clone())],
            };
            Some(Face {
                submodel: id.index() as u32,
                shines: lit[place] || skins[place] >= Skin::COUNT,
                level: submodel.light_level,
                skin: skins[place],
                triangles,
                surfaces,
            })
        });
        Self {
            faces: faces.collect(),
            rest: model.rest_transforms(),
            model: ready(&own),
        }
    }

    /// Everything with a replaceable texture of some numbers, from 1 on. Nothing if the model has none.
    pub fn of_skins(model: &Model, wanted: &[u32]) -> Option<Self> {
        let is_wanted = |submodel: &Submodel| match submodel.surface {
            Surface::Skin(skin) => wanted.contains(&(skin.index() as u32 + 1)).then_some(skin),
            _ => None,
        };
        let has_any = model
            .iter()
            .any(|(_, submodel)| submodel.geometry().is_some() && is_wanted(submodel).is_some());
        has_any.then(|| Self {
            faces: Vec::new(),
            rest: model.rest_transforms(),
            model: ready(&only(model, FAR_BEFORE, |_, submodel| is_wanted(submodel))),
        })
    }
}

impl Face {
    /// How strongly the picture on a shining face shines: as the model of the cab is told at the moment, or else as the model says.
    /// Nothing for its full strength, which a display has without any word.
    pub fn strength(&self, told: &[SubmodelState]) -> Option<f32> {
        let told = told.iter().find(|state| state.submodel == self.submodel);
        let level = told.and_then(|state| state.emission).unwrap_or(self.level);
        // what isn't a number doesn't dim it either
        (level < 1.0).then(|| level.max(0.0))
    }

    /// Submodels sharing this screen's material, for phone screen splitting and tap hit-testing.
    pub(crate) fn phone_surfaces(&self) -> Vec<crate::phone::ScreenSurface> {
        self.surfaces
            .iter()
            .map(|(submodel, name, triangles)| crate::phone::ScreenSurface {
                submodel: *submodel,
                name: name.clone(),
                triangles: triangles.clone(),
            })
            .collect()
    }

    /// Where a ray in the frame of the model meets the face: how far away, and the place in its texture, from 0 to 1, to the right and
    /// up. `place` is how its submodel stands in the model. From behind it isn't met.
    pub fn hit(&self, place: &Mat4, origin: Vec3, way: Vec3) -> Option<(f32, [f32; 2])> {
        if place.determinant() == 0.0 {
            return None;
        }
        let back = place.inverse();
        // not made as long as 1, so that the distance along it is that in the model
        let (origin, way) = (back.transform_point3(origin), back.transform_vector3(way));
        let met = self.triangles.iter().filter_map(|corners| {
            let [a, b, c] = corners.map(|(point, _)| point - origin);
            let (ab, ac) = (b - a, c - a);
            let across = way.cross(ac);
            let area = ab.dot(across);
            if area.abs() < 1e-14 {
                return None;
            }
            let u = -a.dot(across) / area;
            let q = (-a).cross(ab);
            let v = way.dot(q) / area;
            let distance = ac.dot(q) / area;
            let is_inside = u >= 0.0 && v >= 0.0 && u + v <= 1.0 && distance > 0.0;
            is_inside.then(|| {
                let uv = corners[0].1 * (1.0 - u - v) + corners[1].1 * u + corners[2].1 * v;
                (distance, uv.fract_gl().to_array())
            })
        });
        met.min_by(|one, other| one.0.total_cmp(&other.0))
    }
}

#[cfg(test)]
mod tests {
    use rsz_model::Vertex;

    use super::*;

    fn quad(name: &str, surface: Surface, x: f32) -> Submodel {
        let corner = |x: f32, y: f32| Vertex {
            position: Vec3::new(x, y, 0.0),
            normal: Vec3::NEG_Z,
            uv: Vec2::new(x, y),
            tangent: Vec3::X.extend(1.0),
        };
        let corners = vec![
            corner(0.0, 0.0),
            corner(1.0, 0.0),
            corner(1.0, 1.0),
            corner(0.0, 1.0),
        ];
        let geometry = Geometry::new(corners, Some(vec![0, 1, 2, 0, 2, 3])).expect("two triangles");
        let mut submodel = Submodel::new(name, Kind::Mesh(geometry));
        submodel.transform = Mat4::from_translation(Vec3::new(x, 0.0, 2.0));
        submodel.surface = surface;
        submodel
    }

    fn cab() -> Model {
        let mut model = Model::default();
        let root = model.add(None, Submodel::new("cab", Kind::Group));
        model.add(Some(root), quad("wall", Surface::Colour, 5.0));
        let mut screen = quad("Screen01", Surface::Material("screen".into()), 0.0);
        screen.self_illumination = 2.0;
        model.add(Some(root), screen);
        model.add(
            Some(root),
            quad("sign", Surface::Skin(Skin::numbered(4).expect("four")), 9.0),
        );
        model
    }

    #[test]
    fn a_touch_is_a_place_in_the_texture() {
        let model = cab();
        let targets = ["screen01".to_owned(), "not there".to_owned()];
        let faces = Faces::of_screens(&model, &targets, |submodel| submodel.self_illumination > 0.0);
        assert!(faces.faces[1].is_none());
        let face = faces.faces[0].as_ref().expect("a screen");
        assert!(face.shines && face.submodel == 2);
        let place = faces.rest[face.submodel as usize];
        let (distance, [u, v]) = face
            .hit(&place, Vec3::new(0.25, 0.75, 0.0), Vec3::Z)
            .expect("it is met");
        assert!((distance - 2.0).abs() < 1e-5 && (u - 0.25).abs() < 1e-5 && (v - 0.75).abs() < 1e-5);
        assert_eq!(face.hit(&place, Vec3::new(1.5, 0.5, 0.0), Vec3::Z), None);
        assert_eq!(face.hit(&place, Vec3::new(0.5, 0.5, 0.0), Vec3::NEG_Z), None);
        // the screen on a door which was opened
        let opened = Mat4::from_translation(Vec3::X * 3.0) * place;
        assert_eq!(face.hit(&opened, Vec3::new(0.5, 0.5, 0.0), Vec3::Z), None);
    }

    #[test]
    fn a_screen_shines_as_strongly_as_its_model_says_and_the_cab_is_told() {
        let model = cab();
        let strength = |model: &Model, told: &[SubmodelState]| {
            let faces = Faces::of_screens(model, &["screen01".to_owned()], |_| true);
            faces.faces[0].as_ref().expect("a screen").strength(told)
        };
        let told = |submodel: u32, emission: Option<f32>| SubmodelState {
            submodel,
            emission,
            ..SubmodelState::default()
        };
        assert_eq!(strength(&model, &[]), None);
        assert_eq!(strength(&model, &[told(1, Some(0.2)), told(2, None)]), None);
        assert_eq!(
            strength(&model, &[told(1, Some(0.2)), told(2, Some(0.5))]),
            Some(0.5)
        );
        for (level, expected) in [
            (0.25, Some(0.25)),
            (1.0, None),
            (7.0, None),
            (-1.0, Some(0.0)),
            (f32::NAN, None),
        ] {
            let mut dimmed = cab();
            let mut screen = quad("dim", Surface::Material("screen".into()), 0.0);
            screen.light_level = level;
            let root = dimmed.add(None, Submodel::new("dimmed", Kind::Group));
            let id = dimmed.add(Some(root), screen);
            let faces = Faces::of_screens(&dimmed, &["dim".to_owned()], |_| true);
            let face = faces.faces[0].as_ref().expect("a screen");
            assert_eq!(face.strength(&[]), expected, "{level}");
            assert_eq!(face.strength(&[told(id.index() as u32, Some(0.75))]), Some(0.75));
        }
    }

    #[test]
    fn the_faces_have_nothing_but_the_asked_triangles_under_the_same_numbers() {
        let model = cab();
        let own = only(&model, BEFORE, |_, submodel| {
            (submodel.name == "Screen01").then(|| Skin::numbered(1)).flatten()
        });
        assert_eq!(own.len(), model.len());
        let with_triangles: Vec<_> = own
            .iter()
            .filter(|(_, submodel)| submodel.geometry().is_some())
            .collect();
        assert_eq!(with_triangles.len(), 1);
        let (id, screen) = with_triangles[0];
        assert_eq!(id.index(), 2);
        let first = screen.geometry().expect("triangles").vertices()[0].position;
        assert!(
            (first.z + BEFORE).abs() < 1e-7,
            "it lies before the old one: {first}"
        );
        assert!(Faces::of_skins(&model, &[4]).is_some());
        assert!(Faces::of_skins(&model, &[1, 2]).is_none());
    }
}
