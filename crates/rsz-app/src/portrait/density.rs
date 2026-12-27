// SPDX-License-Identifier: MPL-2.0
//! How large the textures of a vehicle have to be, so that a picture of it is as sharp as it can be and no more is read than that.

use std::collections::HashMap;

use rsz_core::glam::{Vec2, Vec3};
use rsz_model::Surface;

use crate::content::materials::MaterialSpec;
use crate::content::models::LoadedModel;

/// Texels for each pixel of the picture. Two would be enough for what is laid straight on; most is not.
const TEXELS: f32 = 3.0;
/// The part of a surface whose texture may be less sharp than that: a few stretched triangles don't make a texture large.
const STRETCHED: f32 = 0.04;
/// The sides textures are read with.
const SIDES: std::ops::RangeInclusive<u32> = 128..=4096;

/// What is known of the surface under one texture: how many metres go over the whole of the texture, and how many square metres are
/// covered like that.
#[derive(Default)]
struct Laid(Vec<(f32, f32)>);

impl Laid {
    fn add(&mut self, places: [Vec3; 3], uv: [Vec2; 3]) {
        let area = (places[1] - places[0]).cross(places[2] - places[0]).length() * 0.5;
        let on_texture = (uv[1] - uv[0]).perp_dot(uv[2] - uv[0]).abs() * 0.5;
        let metres = (area / on_texture).sqrt();
        if area > 0.0 && metres.is_finite() {
            self.0.push((metres, area));
        }
    }

    /// The side of the texture which is sharp enough at so many pixels per metre.
    fn side(mut self, scale: f32) -> u32 {
        self.0.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let whole: f32 = self.0.iter().map(|(_, area)| area).sum();
        let mut passed = 0.0;
        let found = self.0.iter().find(|(_, area)| {
            passed += area;
            passed > whole * STRETCHED
        });
        let metres = found.map_or(0.0, |(metres, _)| *metres);
        let texels = (metres * scale * TEXELS).min(*SIDES.end() as f32);
        (texels.ceil() as u32)
            .next_power_of_two()
            .clamp(*SIDES.start(), *SIDES.end())
    }
}

/// The sides the textures of some models need at a scale, by their files. `skins`: the materials of the places for skins.
pub fn sides<'m>(
    models: impl Iterator<Item = &'m LoadedModel>,
    skins: &[Option<std::sync::Arc<MaterialSpec>>],
    scale: f32,
) -> HashMap<String, u32> {
    let mut found: HashMap<String, u32> = HashMap::new();
    for loaded in models {
        let mut laid: HashMap<&Surface, Laid> = HashMap::new();
        for part in loaded.model.parts(|submodel| submodel.drawn_at(0.0)) {
            let own = laid.entry(part.surface()).or_default();
            let (vertices, places) = (part.geometry.vertices(), part.positions());
            for corners in part.geometry.indices().as_chunks::<3>().0 {
                let corner = |index: u32| {
                    let index = index as usize;
                    Some((*places.get(index)?, vertices.get(index)?.uv))
                };
                if let [Some(a), Some(b), Some(c)] = corners.map(corner) {
                    own.add([a.0, b.0, c.0], [a.1, b.1, c.1]);
                }
            }
        }
        for (surface, laid) in laid {
            let spec = match surface {
                Surface::Colour => None,
                Surface::Material(name) => loaded
                    .materials
                    .iter()
                    .find(|(own, _)| own == name)
                    .and_then(|(_, spec)| spec.as_ref()),
                Surface::Skin(skin) => skins.get(skin.index()).and_then(Option::as_ref),
            };
            let Some(spec) = spec else { continue };
            let side = laid.side(scale);
            for file in spec.textures.values().flatten() {
                let own = found.entry(file.clone()).or_insert(side);
                *own = side.max(*own);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn laid(metres: f32, area: f32) -> (f32, f32) {
        (metres, area)
    }

    #[test]
    fn a_wall_needs_its_length_in_pixels() {
        // twenty metres over the whole texture at 40 pixels a metre
        assert_eq!(Laid(vec![laid(20.0, 60.0)]).side(40.0), 4096);
        assert_eq!(Laid(vec![laid(8.0, 60.0)]).side(40.0), 1024);
        assert_eq!(Laid(vec![laid(0.1, 60.0)]).side(40.0), 128);
        assert_eq!(Laid(vec![laid(1e30, 60.0)]).side(128.0), 4096);
        assert_eq!(Laid::default().side(40.0), 128);
    }

    #[test]
    fn a_few_stretched_triangles_do_not_count() {
        assert_eq!(Laid(vec![laid(2.0, 60.0), laid(500.0, 0.1)]).side(40.0), 256);
        assert_eq!(Laid(vec![laid(2.0, 60.0), laid(500.0, 30.0)]).side(40.0), 4096);
    }

    #[test]
    fn triangles_tell_how_a_texture_lies() {
        let mut own = Laid::default();
        let places = [Vec3::ZERO, Vec3::Z * 10.0, Vec3::Y * 10.0];
        own.add(places, [Vec2::ZERO, Vec2::X, Vec2::Y]);
        assert!((own.0[0].0 - 10.0).abs() < 1e-4 && (own.0[0].1 - 50.0).abs() < 1e-3);
        // one point of the texture over all of it
        own.add(places, [Vec2::ONE; 3]);
        own.add([Vec3::ZERO; 3], [Vec2::ZERO, Vec2::X, Vec2::Y]);
        assert_eq!(own.0.len(), 1);
    }
}
