// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Model3d.cpp (TSubModel::Load)
//! One submodel of a text model.

use rsz_core::glam::{Mat4, Vec3};
use rsz_text::{FromToken, Parsed, Severity};

use super::{Broken, Words, mesh};
use crate::animation::Animation;
use crate::e3d::{affine, light_cones, scale_of};
use crate::load::{LoadOptions, Role};
use crate::model::{Kind, Light, Passes, Skin, Star, Submodel, Surface};

/// The kinds, by the words of the file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Type {
    Mesh,
    /// Read as a mesh, but there is nothing to show points with.
    Point,
    Light,
    Text,
    Stars,
    Group,
}

/// Reads what follows the name of the parent. `scale` is that of the transforms down to the parent; the scale down to this submodel
/// is given back. A submodel which breaks off is a group with what was read of it, so that those which hang on it
/// find it.
pub(super) fn read(words: &mut Words<'_>, scale: f32, options: &LoadOptions<'_>) -> (Submodel, f32) {
    let mut submodel = Submodel::new("", Kind::Group);
    let mut scale = scale;
    // that it broke off was reported
    let _broken = fill(words, &mut submodel, &mut scale, options);
    (submodel, scale)
}

fn fill(
    words: &mut Words<'_>,
    submodel: &mut Submodel,
    scale: &mut f32,
    options: &LoadOptions<'_>,
) -> Result<(), Broken> {
    words.key("type:")?;
    let kind = match words.word("the type of the submodel")?.as_str() {
        "mesh" => Type::Mesh,
        "point" => Type::Point,
        "freespotlight" => Type::Light,
        "text" => Type::Text,
        "stars" => Type::Stars,
        _ => Type::Group,
    };
    let is_mesh = matches!(kind, Type::Mesh | Type::Point);
    words.key("name:")?;
    submodel.name = match words.reader.token_cased().map(|token| token.text.to_owned()) {
        Some(name) => name,
        None => return Err(words.broken("the name of the submodel")),
    };
    let lit = match options.role {
        Role::Vehicle => submodel.name.ends_with("_on"),
        Role::Scenery => submodel.name.starts_with("Light_On"),
    };
    submodel.visible = !lit;
    words.key("anim:")?;
    submodel.animation = Animation::from_word(&words.word("the animation")?);
    submodel.animated = submodel.animation != Animation::None;

    if is_mesh {
        submodel.ambient = colour(words, "ambient:")?;
    }
    submodel.diffuse = colour(words, "diffuse:")?;
    if is_mesh {
        submodel.specular = colour(words, "specular:")?;
        if submodel.name == "cien" {
            // the flat shadows of old models must not shine
            submodel.specular = Vec3::ZERO;
        }
    }
    words.key("selfillum:")?;
    let SelfIllumination(brightness) = words.value("when the submodel shines")?.unwrap_or_default();
    submodel.self_illumination = brightness;

    let mut light = None;
    let mut passes = Passes::None;
    match kind {
        Type::Light => {
            light = Some(read_light(words)?);
            passes = Passes::Both;
            submodel.animated = true;
        }
        Type::Mesh | Type::Point => (submodel.surface, passes) = read_surface(words)?,
        Type::Stars => {
            submodel.surface = Surface::Material("stars".into());
            passes = Passes::Opaque;
        }
        Type::Text | Type::Group => {}
    }

    words.key("maxdistance:")?;
    let far = words.number("the distance the submodel is seen from")?;
    let far = if far <= 0.0 { 15_000.0 } else { far };
    submodel.max_distance_squared = far * far;
    words.key("mindistance:")?;
    submodel.min_distance_squared = words.number("the distance the submodel vanishes at")?.powi(2);
    words.key("transform:")?;
    read_transform(words, submodel, scale)?;

    let kind = match kind {
        Type::Mesh | Type::Point => match mesh::read(words, &submodel.name, *scale)? {
            Some(_) if kind == Type::Point => {
                let message = format!(
                    "submodel \"{}\" is made of points, which can't be shown",
                    submodel.name
                );
                words.report(Severity::Warning, message);
                Kind::Group
            }
            Some(geometry) => Kind::Mesh(geometry),
            None => Kind::Group,
        },
        Type::Light => Kind::Light(light.unwrap_or_default()),
        Type::Stars => Kind::Stars(read_stars(words)?),
        Type::Text => Kind::Text,
        Type::Group => Kind::Group,
    };
    let shown = match &kind {
        Kind::Mesh(_) | Kind::Light(_) => true,
        Kind::Stars(stars) => !stars.is_empty(),
        Kind::Group | Kind::Text => false,
    };
    submodel.passes = if shown { passes } else { Passes::None };
    submodel.kind = kind;
    Ok(())
}

/// When a submodel shines: always, never, or below that light.
struct SelfIllumination(f32);

impl Default for SelfIllumination {
    fn default() -> Self {
        Self(-1.0)
    }
}

impl FromToken for SelfIllumination {
    const EXPECTED: &'static str = "\"true\", \"false\" or a number";

    fn from_token(text: &str) -> Parsed<Self> {
        match text {
            "true" => Parsed::Exact(Self(2.0)),
            "false" => Parsed::Exact(Self(-1.0)),
            _ => match f32::from_token(text) {
                Parsed::Exact(value) => Parsed::Exact(Self(value)),
                Parsed::Loose(value) => Parsed::Loose(Self(value)),
                Parsed::Bad => Parsed::Bad,
            },
        }
    }
}

/// A key and a colour, whose parts go up to 255 in the file.
fn colour(words: &mut Words<'_>, key: &str) -> Result<Vec3, Broken> {
    words.key(key)?;
    Ok(words.vec3("a part of a colour")? / 255.0)
}

fn read_light(words: &mut Words<'_>) -> Result<Light, Broken> {
    let mut light = Light::default();
    let mut number = |key: &str| {
        words.key(key)?;
        words.number(key)
    };
    let near_start = number("nearattenstart:")?;
    let near_end = number("nearattenend:")?;
    words.key("usenearatten:")?;
    if words
        .value("whether the light begins at a distance")?
        .unwrap_or(false)
    {
        light.near_fade = Some((near_start, near_end));
    }
    words.key("farattendecaytype:")?;
    light.decay = words.value("how the light gets weaker")?.unwrap_or_default();
    words.key("fardecayradius:")?;
    light.decay_radius = words.number("the distance the light gets weaker from")?;
    words.key("falloffangle:")?;
    let falloff = words.number("the cone of the light")?;
    words.key("hotspotangle:")?;
    let hotspot = words.number("the brightest cone of the light")?;
    (light.cos_falloff, light.cos_hotspot) = light_cones(falloff, hotspot);

    // what may follow, in any order
    while let Some(key) = words.reader.peek().map(|token| token.text.to_owned()) {
        let flag = match key.as_str() {
            "hotspotpower:" | "radius:" => {
                words.key(&key)?;
                let value = words.number(&key)?;
                match key.as_str() {
                    "radius:" if value >= 0.0 => light.radius = value,
                    // in percent
                    "hotspotpower:" if value > 0.0 => light.power = value * 0.01,
                    _ => words.report(Severity::Error, format!("\"{key}\" can't be {value}, left out")),
                }
                continue;
            }
            "shadeself:" => &mut light.shades_own_model,
            "castshadows:" => &mut light.casts_shadows,
            "softfalloff:" => &mut light.soft_falloff,
            "lightonly:" => &mut light.unseen,
            _ => break,
        };
        words.key(&key)?;
        *flag = words.value(&key)?.unwrap_or(false);
    }
    Ok(light)
}

fn read_surface(words: &mut Words<'_>) -> Result<(Surface, Passes), Broken> {
    words.key("wire:")?;
    words.word("whether the submodel is a wire")?;
    words.key("wiresize:")?;
    words.word("the width of the wire")?;
    words.key("opacity:")?;
    // 0 is for panes of glass; what is above 1 is in percent
    let opacity = words.number("the opacity")?;
    let opacity = if opacity > 1.0 { opacity * 0.01 } else { opacity };
    let opaque = opacity >= 0.999;
    words.key("map:")?;
    let map = words.word("the material")?.replace('\\', "/");
    let skin = match map.as_str() {
        "none" => return Ok((Surface::Colour, Passes::Opaque)),
        "-1" => Skin::numbered(1),
        "-2" => Skin::numbered(2),
        "-3" => Skin::numbered(3),
        "-4" => Skin::numbered(4),
        name if name.contains("replacableskin") => Skin::numbered(1),
        _ => None,
    };
    Ok(match (skin, opaque) {
        (Some(skin), true) => (Surface::Skin(skin), Passes::Opaque),
        (Some(skin), false) => (Surface::Skin(skin), Passes::BySkin(skin)),
        (None, true) => (Surface::Material(map), Passes::Opaque),
        (None, false) => (Surface::Material(map), Passes::Translucent),
    })
}

fn read_transform(words: &mut Words<'_>, submodel: &mut Submodel, scale: &mut f32) -> Result<(), Broken> {
    let mut values = [0.0; 16];
    for value in &mut values {
        *value = words.number("a number of the transform")?;
    }
    let matrix = Mat4::from_cols_array(&values);
    if matrix == Mat4::IDENTITY {
        return Ok(());
    }
    let Some(matrix) = affine(matrix) else {
        let message = format!(
            "the transform of submodel \"{}\" makes no sense, left out",
            submodel.name
        );
        words.report(Severity::Error, message);
        return Ok(());
    };
    submodel.transform = matrix;
    submodel.normals = scale_of(&matrix);
    let lengths = [matrix.x_axis, matrix.y_axis, matrix.z_axis].map(|axis| axis.truncate().length());
    *scale *= lengths.iter().sum::<f32>() / 3.0;
    Ok(())
}

fn read_stars(words: &mut Words<'_>) -> Result<Vec<Star>, Broken> {
    words.key("numverts:")?;
    let count = words.value::<i32>("the number of stars")?.unwrap_or_default();
    let mut stars = Vec::new();
    for index in 0..count.max(0) {
        if index % 3 == 0 {
            // stands where a triangle has the mask of its surface
            words.word("a number before every third star")?;
        }
        let position = words.vec3("a coordinate of a star")?;
        let packed = words.value::<i64>("the colour of a star")?.unwrap_or_default();
        let part = |shift: u32| (packed >> shift & 0xFF) as f32 / 255.0;
        stars.push(Star {
            position,
            colour: Vec3::new(part(0), part(8), part(16)),
        });
        words.word("the last number of a star")?;
    }
    Ok(stars)
}
