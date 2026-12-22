// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.h, model/Model3d.cpp
//! What a model is made of.

use std::fmt;
use std::ops::{Index, IndexMut};

use rsz_core::glam::{Mat4, Vec3};

use crate::animation::Animation;
use crate::geometry::Geometry;

/// A submodel of a [`Model`]: its place in the table of the submodels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SubmodelId(pub(crate) u32);

impl SubmodelId {
    /// The place in the table, for a table of one's own beside that of the model.
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// One of the four textures a vehicle or a scenery puts on a model in place of those marked as replaceable.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Skin(u8);

impl Skin {
    /// How many there are.
    pub const COUNT: usize = 4;

    /// By the number the files give it, 1 to 4 (written as -1 to -4).
    pub fn numbered(number: u32) -> Option<Self> {
        (1..=4).contains(&number).then(|| Self(number as u8 - 1))
    }

    /// Counted from 0.
    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

/// What a submodel is covered with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Surface {
    /// Nothing but its colour. The original has a material named `colored` for it.
    Colour,
    /// A material, or a texture alone, by the name in the file: see [`material_name`](crate::material_name).
    Material(String),
    /// The texture the one who uses the model gives.
    Skin(Skin),
}

impl fmt::Display for Surface {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Surface::Colour => f.write_str("colored"),
            Surface::Material(name) => f.write_str(name),
            Surface::Skin(skin) => write!(f, "-{}", skin.0 + 1),
        }
    }
}

/// In which pass a submodel is drawn. The translucent ones come after all the opaque ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Passes {
    /// In none: there is nothing to draw.
    #[default]
    None,
    /// With the opaque ones.
    Opaque,
    /// With the translucent ones.
    Translucent,
    /// In both: a point of light and its glare.
    Both,
    /// By whether the texture given as this skin has an alpha channel.
    BySkin(Skin),
    /// The file doesn't say: translucent if the opacity of the material is 0, see
    /// [`Material::opacity_or_guess`](crate::Material::opacity_or_guess).
    ByMaterial,
}

impl Passes {
    /// Whether the submodel is drawn in the opaque pass and in the translucent one, once it is known which skins have an
    /// alpha channel and whether the opacity of its own material is 0.
    pub fn resolve(self, skin_has_alpha: [bool; Skin::COUNT], material_translucent: bool) -> (bool, bool) {
        let translucent = match self {
            Passes::None => return (false, false),
            Passes::Both => return (true, true),
            Passes::Opaque => false,
            Passes::Translucent => true,
            Passes::BySkin(skin) => skin_has_alpha[skin.index()],
            Passes::ByMaterial => material_translucent,
        };
        (!translucent, translucent)
    }
}

/// What the transform of a submodel does to the length of its normals.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Normals {
    /// Nothing.
    #[default]
    Unit,
    /// They are all scaled alike.
    Rescale,
    /// They have to be normalized one by one.
    Normalize,
}

/// A point of light which shines along `-z` of its submodel, in the diffuse colour of the submodel.
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    /// 1 is as bright as the original's lights are by default.
    pub power: f32,
    /// The radius of the shining ball, m; 0 is a point.
    pub radius: f32,
    /// Where the light begins and where it is at its full, m, if it isn't at its full from the start.
    pub near_fade: Option<(f32, f32)>,
    /// How the light gets weaker: 0 it doesn't, 1 with the distance, 2 with its square.
    pub decay: i32,
    /// The distance the weakening is counted from, m.
    pub decay_radius: f32,
    /// The cosine of half of the cone the light is seen in; -1 is seen from all around.
    pub cos_falloff: f32,
    /// The cosine of half of the cone the light is the strongest in.
    pub cos_hotspot: f32,
    /// Things cast shadows in this light.
    pub casts_shadows: bool,
    /// The model the light belongs to casts them too.
    pub shades_own_model: bool,
    /// The light falls off as `1 / (d^2 + r^2)` in place of that of a ball.
    pub soft_falloff: bool,
    /// It lights things but no point nor glare of it is seen.
    pub unseen: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            power: 1.0,
            radius: 0.0,
            near_fade: None,
            decay: 0,
            decay_radius: 100.0,
            cos_falloff: 0.5,
            cos_hotspot: 0.3,
            casts_shadows: true,
            shades_own_model: false,
            soft_falloff: false,
            unseen: false,
        }
    }
}

/// A point which shines all around.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Star {
    /// In the frame of the submodel, m.
    pub position: Vec3,
    /// Red, green and blue, 0 to 1.
    pub colour: Vec3,
}

/// What a submodel shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Nothing of its own: a transform for what is below it, or a mark of a place.
    Group,
    /// Triangles.
    Mesh(Geometry),
    /// A light.
    Light(Light),
    /// Points of light.
    Stars(Vec<Star>),
    /// A display of a text, whose letters are the submodels below it: see [`Model::letters`].
    Text,
}

/// A piece of a model with its own transform and look. The transform and what is below it move as one.
#[derive(Clone, Debug, PartialEq)]
pub struct Submodel {
    /// As the file has it. It may be empty, and more than one submodel may have the same.
    pub name: String,
    pub(crate) parent: Option<SubmodelId>,
    pub(crate) children: Vec<SubmodelId>,
    /// What it shows.
    pub kind: Kind,
    /// How it moves on its own.
    pub animation: Animation,
    /// It is made to be moved. One with neither this nor a transform of its own stays where it is whatever is asked of
    /// it: see [`Submodel::can_move`].
    pub animated: bool,
    /// From the frame of this submodel to that of its parent.
    pub transform: Mat4,
    /// What it is covered with.
    pub surface: Surface,
    /// When it is drawn.
    pub passes: Passes,
    /// The colour in the shade, 0 to 1.
    pub ambient: Vec3,
    /// The colour in the light, 0 to 1; that of a light is its colour.
    pub diffuse: Vec3,
    /// The colour of the highlights, 0 to 1.
    pub specular: Vec3,
    /// It shines when the light around is below this: 2 always, -1 never. A material may say otherwise.
    pub self_illumination: f32,
    /// How strongly it shines when it does; 0 is not at all.
    pub light_level: f32,
    /// It is drawn from this distance on, squared, m^2.
    pub min_distance_squared: f32,
    /// It is drawn closer than this distance, squared, m^2.
    pub max_distance_squared: f32,
    /// Shown until somebody says otherwise. The lit parts of lamps (`Light_On..`, `.._on`) start hidden.
    pub visible: bool,
    /// What has to be done to its normals.
    pub normals: Normals,
}

impl Submodel {
    /// A submodel which is drawn at any distance, white, without a texture, where its parent is.
    pub fn new(name: impl Into<String>, kind: Kind) -> Self {
        let passes = match kind {
            Kind::Group | Kind::Text => Passes::None,
            Kind::Mesh(_) | Kind::Stars(_) => Passes::Opaque,
            Kind::Light(_) => Passes::Both,
        };
        Self {
            name: name.into(),
            parent: None,
            children: Vec::new(),
            animated: matches!(kind, Kind::Light(_)),
            kind,
            animation: Animation::None,
            transform: Mat4::IDENTITY,
            surface: Surface::Colour,
            passes,
            ambient: Vec3::ONE,
            diffuse: Vec3::ONE,
            specular: Vec3::ZERO,
            self_illumination: -1.0,
            light_level: 1.0,
            min_distance_squared: 0.0,
            max_distance_squared: 15_000.0 * 15_000.0,
            visible: true,
            normals: Normals::Unit,
        }
    }

    /// The submodel it hangs on.
    pub fn parent(&self) -> Option<SubmodelId> {
        self.parent
    }

    /// The submodels which hang on it, in the order they are drawn in.
    pub fn children(&self) -> &[SubmodelId] {
        &self.children
    }

    /// The triangles, if it is a mesh.
    pub fn geometry(&self) -> Option<&Geometry> {
        match &self.kind {
            Kind::Mesh(geometry) => Some(geometry),
            _ => None,
        }
    }

    /// Whether it is drawn at a distance of the model from the eye, given squared.
    pub fn drawn_at(&self, distance_squared: f32) -> bool {
        (self.min_distance_squared..self.max_distance_squared).contains(&distance_squared)
    }

    /// Whether a [`Motion`](crate::Motion) has any effect on it. The original skips the transform and the animation of the
    /// other submodels, so an event which turns one of those does nothing.
    pub fn can_move(&self) -> bool {
        self.animated || self.transform != Mat4::IDENTITY
    }

    /// A place smoke comes from.
    pub fn is_smoke_source(&self) -> bool {
        let mark = b"smokesource_";
        self.kind == Kind::Group
            && self
                .name
                .as_bytes()
                .get(..mark.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(mark))
    }
}

/// A 3D model: a tree of submodels. A submodel always comes after its parent in the table, and in a model read from a
/// file the table is in the order they are drawn in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Model {
    pub(crate) submodels: Vec<Submodel>,
    pub(crate) roots: Vec<SubmodelId>,
}

impl Model {
    /// The most submodels a model can have.
    pub const MAX_SUBMODELS: usize = 1 << 20;

    /// Hangs a submodel on another one, or on none, after those which hang there already.
    ///
    /// # Panics
    /// If the parent isn't of this model, or the model has [`Model::MAX_SUBMODELS`] submodels.
    pub fn add(&mut self, parent: Option<SubmodelId>, mut submodel: Submodel) -> SubmodelId {
        assert!(self.submodels.len() < Self::MAX_SUBMODELS, "too many submodels");
        let id = SubmodelId(self.submodels.len() as u32);
        match parent {
            Some(parent) => self[parent].children.push(id),
            None => self.roots.push(id),
        }
        submodel.parent = parent;
        submodel.children.clear();
        self.submodels.push(submodel);
        id
    }

    /// The submodels which hang on none, in the order they are drawn in.
    pub fn roots(&self) -> &[SubmodelId] {
        &self.roots
    }

    /// How many submodels there are.
    pub fn len(&self) -> usize {
        self.submodels.len()
    }

    /// There are none.
    pub fn is_empty(&self) -> bool {
        self.submodels.is_empty()
    }

    /// All submodels, each after its parent.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = (SubmodelId, &Submodel)> + DoubleEndedIterator {
        self.submodels
            .iter()
            .enumerate()
            .map(|(index, submodel)| (SubmodelId(index as u32), submodel))
    }

    /// The submodel, if the id is of this model.
    pub fn get(&self, id: SubmodelId) -> Option<&Submodel> {
        self.submodels.get(id.index())
    }
}

impl Index<SubmodelId> for Model {
    type Output = Submodel;
    fn index(&self, id: SubmodelId) -> &Submodel {
        &self.submodels[id.index()]
    }
}

impl IndexMut<SubmodelId> for Model {
    fn index_mut(&mut self, id: SubmodelId) -> &mut Submodel {
        &mut self.submodels[id.index()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passes_follow_what_covers_the_submodel() {
        let second = Skin::numbered(2).unwrap();
        let alpha = [false, true, false, false];
        assert_eq!(Passes::BySkin(second).resolve(alpha, false), (false, true));
        assert_eq!(Passes::BySkin(second).resolve([false; 4], true), (true, false));
        assert_eq!(Passes::ByMaterial.resolve(alpha, false), (true, false));
        assert_eq!(Passes::ByMaterial.resolve(alpha, true), (false, true));
        assert_eq!(Passes::Both.resolve(alpha, false), (true, true));
        assert_eq!(Passes::None.resolve(alpha, true), (false, false));
        assert_eq!((Skin::numbered(0), Skin::numbered(5)), (None, None));
    }

    #[test]
    fn range_has_its_near_end_but_not_its_far_one() {
        let mut submodel = Submodel::new("x", Kind::Group);
        (submodel.min_distance_squared, submodel.max_distance_squared) = (100.0, 400.0);
        let drawn = [99.9, 100.0, 399.0, 400.0].map(|distance| submodel.drawn_at(distance));
        assert_eq!(drawn, [false, true, true, false]);
    }

    #[test]
    fn smoke_comes_from_marked_groups_only() {
        assert!(Submodel::new("SmokeSource_1", Kind::Group).is_smoke_source());
        assert!(!Submodel::new("smokesource", Kind::Group).is_smoke_source());
        assert!(!Submodel::new("smokesource_1", Kind::Text).is_smoke_source());
    }
}
