// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): the settings gfx.lights.stars, .hideglow, .freespot.mincone and
// .lamps.gain of rendering/common/locallights.cpp and rendering/common/scenewalk.cpp
//! The lamps of old sceneries.
//!
//! Many street lamps are only glowing points with a painted pool of light on the ground, and the cones of others are those of their glare,
//! far narrower than what they would light. The rules make lamps of them while a model is loaded, so nothing is asked of the renderer: a
//! copy of the model is changed before [`PreparedModel::new`](crate::PreparedModel::new). They are for things of a scenery, not for vehicles.

use glam::{Mat3, Mat4, Quat, Vec3};
use rsz_model::{Kind, Light, Model, Passes, Submodel, SubmodelId, Surface};

/// Cosine of the angle from straight down up to which a light is a lamp over the ground; others are signals and headlights and
/// stay as they are.
const DOWN: f32 = 0.7;
/// The cone of a glowing point which becomes a lamp: half of the angle it ends at and of the one it is at its full in, degrees.
const STAR_CONE: (f32, f32) = (80.0, 55.0);
/// And the radius of the ball it shines from, metres.
const STAR_RADIUS: f32 = 0.2;

/// Which parts of the models of a scenery are lamps, and how they shine.
#[derive(Clone, Debug, PartialEq)]
pub struct LampRules {
    /// Submodels made of glowing points whose points light the ground, by their names in small letters.
    pub stars: Vec<String>,
    /// Materials and textures of painted light, in small letters, without the folder `textures` and the ending. What is covered with them is
    /// not drawn in a model that has a lamp over the ground. Most models with painted light have none, and would be dark without it.
    pub painted: Vec<String>,
    /// Half of the angle the cone of a lamp over the ground has at least, degrees; 0 leaves all as they are.
    pub least_cone: f32,
    /// Lamps over the ground are so many times brighter than their models say.
    pub gain: f32,
}

/// What the rules did to a model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LampChanges {
    /// Glowing points which light the ground now.
    pub lamps: u32,
    /// Lights which got a wider cone or more light.
    pub widened: u32,
    /// Submodels with painted light which are gone.
    pub painted: u32,
}

impl Default for LampRules {
    /// The rules tried on the content of an installation of MaSzyna, see the README of the folder.
    fn default() -> Self {
        let list = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
        Self {
            stars: list(STARS),
            painted: list(PAINTED),
            least_cone: 60.0,
            gain: 1.0,
        }
    }
}

const STARS: &[&str] = &["lamp"];
const PAINTED: &[&str] = &[
    "elektryczne/light1",
    "elektryczne/light2",
    "elektryczne/poswiata",
    "isdr/light53",
    "lampa_parkowa01_poswiata",
    "peronowe/lampa_parkowa01_poswiata",
];

/// The name of a material as the list has it.
fn plain_name(name: &str) -> String {
    let name = name.to_ascii_lowercase().replace('\\', "/");
    let name = name.strip_prefix("textures/").unwrap_or(&name);
    let end = name.rfind('/').map_or(0, |slash| slash + 1);
    match name[end..].rfind('.') {
        Some(dot) => name[..end + dot].to_owned(),
        None => name.to_owned(),
    }
}

/// The turn of a frame without its scale; nothing for one that is flat.
fn turn_of(transform: &Mat4) -> Option<Quat> {
    let axes =
        [transform.x_axis, transform.y_axis, transform.z_axis].map(|axis| axis.truncate().try_normalize());
    let [Some(x), Some(y), Some(z)] = axes else {
        return None;
    };
    let turn = Mat3::from_cols(x, y, z);
    (turn.determinant() > 0.5).then(|| Quat::from_mat3(&turn))
}

impl LampRules {
    /// Changes nothing.
    pub fn none() -> Self {
        Self {
            stars: Vec::new(),
            painted: Vec::new(),
            least_cone: 0.0,
            gain: 1.0,
        }
    }

    /// Changes a model of a scenery. The numbers of its submodels stay as they were; new ones come after them.
    pub fn apply(&self, model: &mut Model) -> LampChanges {
        let mut changes = LampChanges::default();
        let gain = if self.gain.is_finite() {
            self.gain.clamp(0.1, 10.0)
        } else {
            1.0
        };
        let least_cone = if self.least_cone.is_finite() {
            self.least_cone.clamp(0.0, 89.0)
        } else {
            0.0
        };
        let mut places: Vec<Mat4> = Vec::with_capacity(model.len());
        let mut added: Vec<(SubmodelId, Submodel)> = Vec::new();
        let mut lights_ground = false;
        for (id, submodel) in model.iter() {
            let above = submodel
                .parent()
                .and_then(|parent| places.get(parent.index()).copied())
                .unwrap_or(Mat4::IDENTITY);
            let place = above * submodel.transform;
            places.push(place);
            let Some(turn) = turn_of(&place) else { continue };
            match &submodel.kind {
                Kind::Stars(stars) if self.is_lamp(&submodel.name) => {
                    lights_ground |= !stars.is_empty();
                    // the way down of the model in the frame of the points
                    let down = Quat::from_rotation_arc(Vec3::NEG_Z, turn.inverse() * Vec3::NEG_Y);
                    for star in stars {
                        let colour = if star.colour.max_element() > 0.0 {
                            star.colour
                        } else {
                            submodel.diffuse
                        };
                        let light = Light {
                            power: gain,
                            radius: STAR_RADIUS,
                            cos_falloff: STAR_CONE.0.max(least_cone).to_radians().cos(),
                            cos_hotspot: STAR_CONE.1.to_radians().cos(),
                            soft_falloff: true,
                            unseen: true,
                            ..Light::default()
                        };
                        let lamp = lamp_like(
                            submodel,
                            light,
                            colour,
                            Mat4::from_rotation_translation(down, star.position),
                        );
                        added.push((id, lamp));
                        changes.lamps += 1;
                    }
                }
                Kind::Light(light) if (turn * Vec3::NEG_Z).y <= -DOWN && !light.unseen => {
                    let outer = least_cone.to_radians().cos();
                    let widens = least_cone > 0.0 && outer < light.cos_falloff;
                    lights_ground = true;
                    if !widens && gain == 1.0 {
                        continue;
                    }
                    let mut wide = Light {
                        power: light.power * gain,
                        unseen: true,
                        ..light.clone()
                    };
                    if widens {
                        wide.cos_falloff = outer;
                        wide.cos_hotspot = light.cos_hotspot.min((least_cone * 0.6).to_radians().cos());
                    }
                    // the glare keeps the cone the author gave it, so the light on the ground gets a lamp of its own
                    added.push((id, lamp_like(submodel, wide, submodel.diffuse, Mat4::IDENTITY)));
                    changes.widened += 1;
                }
                _ => {}
            }
        }
        for (id, lamp) in added {
            if let Kind::Light(light) = &mut model[id].kind {
                light.power = 0.0;
            }
            if model.len() < Model::MAX_SUBMODELS {
                model.add(Some(id), lamp);
            }
        }
        let painted: Vec<SubmodelId> = model
            .iter()
            .filter(|_| lights_ground)
            .filter(|(_, submodel)| match &submodel.surface {
                Surface::Material(name) => {
                    let name = plain_name(name);
                    self.painted.iter().any(|other| *other == name)
                }
                _ => false,
            })
            .map(|(id, _)| id)
            .collect();
        for id in painted {
            model[id].passes = Passes::None;
            changes.painted += 1;
        }
        changes
    }

    fn is_lamp(&self, name: &str) -> bool {
        self.stars.iter().any(|star| name.eq_ignore_ascii_case(star))
    }
}

/// A light which is on when `like` is.
fn lamp_like(like: &Submodel, light: Light, colour: Vec3, transform: Mat4) -> Submodel {
    let mut lamp = Submodel::new(format!("{} light", like.name), Kind::Light(light));
    lamp.diffuse = colour;
    lamp.transform = transform;
    lamp.self_illumination = like.self_illumination;
    lamp.light_level = like.light_level;
    lamp.max_distance_squared = like.max_distance_squared;
    lamp
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_model::Star;

    fn street_lamp() -> Model {
        let mut model = Model::default();
        // the arm lies on its side, as exports from old programs have it
        let mut arm = Submodel::new("arm", Kind::Group);
        arm.transform = Mat4::from_translation(Vec3::Y * 6.0) * Mat4::from_rotation_x(-1.570_796_4);
        let arm = model.add(None, arm);
        let mut points = Submodel::new(
            "Lamp",
            Kind::Stars(vec![Star {
                position: Vec3::new(0.5, 0.0, 0.0),
                colour: Vec3::new(1.0, 0.8, 0.4),
            }]),
        );
        points.self_illumination = 0.4;
        model.add(Some(arm), points);
        let mut pool = Submodel::new("pool", Kind::Group);
        pool.surface = Surface::Material("Textures\\Light\\Pool.dds".into());
        pool.passes = Passes::Translucent;
        model.add(None, pool);
        model
    }

    fn rules() -> LampRules {
        LampRules {
            stars: vec!["lamp".into()],
            painted: vec!["light/pool".into()],
            ..LampRules::default()
        }
    }

    #[test]
    fn glowing_points_light_the_ground() {
        let mut model = street_lamp();
        let changes = rules().apply(&mut model);
        assert_eq!(
            changes,
            LampChanges {
                lamps: 1,
                widened: 0,
                painted: 1
            }
        );
        let (id, lamp) = model.iter().last().expect("a new submodel");
        assert_eq!(
            lamp.parent().map(SubmodelId::index),
            Some(1),
            "it goes out with the points"
        );
        let Kind::Light(light) = &lamp.kind else {
            panic!("it is a light");
        };
        assert!(light.unseen && light.soft_falloff);
        assert_eq!(lamp.self_illumination, 0.4);
        let mut place = Mat4::IDENTITY;
        let mut above = Some(id);
        while let Some(id) = above {
            place = model[id].transform * place;
            above = model[id].parent();
        }
        let down = place.transform_vector3(Vec3::NEG_Z);
        assert!((down - Vec3::NEG_Y).length() < 1e-5, "{down}");
        assert!((place.transform_point3(Vec3::ZERO) - Vec3::new(0.5, 6.0, 0.0)).length() < 1e-5);
        assert_eq!(
            model.iter().nth(2).map(|(_, pool)| pool.passes),
            Some(Passes::None)
        );
    }

    #[test]
    fn painted_light_stays_where_there_is_no_other() {
        let mut model = street_lamp();
        let rules = LampRules {
            stars: Vec::new(),
            ..rules()
        };
        assert_eq!(rules.apply(&mut model), LampChanges::default());
        assert_eq!(model, street_lamp());
    }

    #[test]
    fn a_narrow_lamp_gets_wider_but_keeps_its_glare() {
        let light = |turn: f32| {
            let mut model = Model::default();
            let mut lamp = Submodel::new(
                "bulb",
                Kind::Light(Light {
                    cos_falloff: 0.9,
                    cos_hotspot: 0.95,
                    ..Light::default()
                }),
            );
            lamp.transform = Mat4::from_rotation_x(turn);
            model.add(None, lamp);
            model
        };
        let mut lamp = light(-1.570_796_4);
        assert_eq!(rules().apply(&mut lamp).widened, 1);
        let kinds: Vec<_> = lamp.iter().map(|(_, submodel)| submodel.kind.clone()).collect();
        let [Kind::Light(glare), Kind::Light(wide)] = &kinds[..] else {
            panic!("{kinds:?}");
        };
        assert_eq!((glare.cos_falloff, glare.power, glare.unseen), (0.9, 0.0, false));
        assert!((wide.cos_falloff - 0.5).abs() < 1e-6 && wide.power == 1.0 && wide.unseen);
        // a signal looks along the track
        let mut signal = light(0.0);
        assert_eq!(rules().apply(&mut signal), LampChanges::default());
        assert_eq!(signal, light(0.0));
    }

    #[test]
    fn without_rules_nothing_changes() {
        let mut model = street_lamp();
        assert_eq!(LampRules::none().apply(&mut model), LampChanges::default());
        assert_eq!(model, street_lamp());
        assert_eq!(plain_name("a.b/c"), "a.b/c");
        assert_eq!(plain_name("X\\Y.tga"), "x/y");
    }
}
