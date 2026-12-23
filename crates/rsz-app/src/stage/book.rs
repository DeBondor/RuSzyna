// SPDX-License-Identifier: MPL-2.0
//! The materials of the renderer, made of what was found on other threads. Each is made once.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::Vec4;
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::{MaterialId, Resources};

use crate::content::ground::GroundSurface;
use crate::content::materials::MaterialSpec;
use crate::content::models::LoadedModel;

/// The materials made so far.
#[derive(Default)]
pub struct Book {
    /// By the addresses of what they were made of, which is kept for as long as they are.
    known: HashMap<(usize, bool), (Arc<MaterialSpec>, MaterialId)>,
    colours: HashMap<[u32; 3], MaterialId>,
    unknown_shaders: HashSet<String>,
}

/// The name a texture is asked for by: its file, and the letters after the colon, which say whether it repeats.
fn texture_name(file: &str, name: &str) -> String {
    match name.rsplit_once(':') {
        Some((_, traits)) if !traits.contains(['/', '\\']) => format!("{file}:{traits}"),
        _ => file.to_owned(),
    }
}

impl Book {
    /// The material for something found.
    pub fn material(&mut self, resources: &mut Resources, spec: &Arc<MaterialSpec>) -> MaterialId {
        self.make(resources, spec, false)
    }

    /// The same for tracks and roads, which the original draws among the opaque things whatever their textures say.
    pub fn opaque(&mut self, resources: &mut Resources, spec: &Arc<MaterialSpec>) -> MaterialId {
        self.make(resources, spec, true)
    }

    fn make(&mut self, resources: &mut Resources, spec: &Arc<MaterialSpec>, opaque: bool) -> MaterialId {
        let address = (Arc::as_ptr(spec) as usize, opaque);
        if let Some((_, id)) = self.known.get(&address) {
            return *id;
        }
        let mut texture = |name: &str, role: Role| {
            let file = spec.textures.get(name)?.as_ref()?;
            Some(resources.texture(&texture_name(file, name), role))
        };
        let mut desc = MaterialDesc::from_file(&spec.material, 0, &mut texture).unwrap_or_else(|error| {
            if self.unknown_shaders.insert(error.0.clone()) {
                tracing::warn!("{}: {error}", spec.name);
            }
            // its first texture says more than nothing
            let first = spec.material.textures.first();
            let name = first.map(|binding| spec.material.texture_name(binding, 0));
            match name.and_then(|name| texture(name, Role::Diffuse)) {
                Some(id) => MaterialDesc::of_texture(id),
                None => plain([0.5; 3]),
            }
        });
        if opaque {
            desc.opacity = Some(opaque_from(desc.opacity));
        }
        let id = resources.material(desc);
        self.known.insert(address, (Arc::clone(spec), id));
        id
    }

    /// A material of one colour, 0 to 1 as authored.
    pub fn colour(&mut self, resources: &mut Resources, colour: [f32; 3]) -> MaterialId {
        *self
            .colours
            .entry(colour.map(f32::to_bits))
            .or_insert_with(|| resources.material(plain(colour)))
    }

    /// The material of a surface of the ground.
    pub fn ground(
        &mut self,
        resources: &mut Resources,
        surface: &GroundSurface,
        spec: Option<&Arc<MaterialSpec>>,
    ) -> MaterialId {
        match spec {
            Some(spec) => self.material(resources, spec),
            // one whose file isn't there is grey, not the white its colour would make it
            None if surface.material.is_some() => self.colour(resources, [0.45; 3]),
            None => self.colour(resources, surface.colour),
        }
    }

    /// Those of a model, by the names in it.
    pub fn of_model(&mut self, resources: &mut Resources, loaded: &LoadedModel) -> ModelMaterials {
        let mut named = HashMap::new();
        for (name, spec) in &loaded.materials {
            if let Some(spec) = spec {
                named.insert(name.clone(), self.material(resources, spec));
            }
        }
        ModelMaterials { named }
    }

    /// Those of a skin.
    pub fn skins(
        &mut self,
        resources: &mut Resources,
        specs: &[Option<Arc<MaterialSpec>>; 4],
    ) -> [Option<MaterialId>; 4] {
        specs
            .each_ref()
            .map(|spec| spec.as_ref().map(|spec| self.material(resources, spec)))
    }
}

/// The opacity below which nothing is drawn of something opaque. Above nothing at all, which would make it translucent.
fn opaque_from(given: Option<f32>) -> f32 {
    given.unwrap_or(0.5).max(0.004)
}

fn plain(colour: [f32; 3]) -> MaterialDesc {
    let [r, g, b] = colour;
    MaterialDesc {
        features: Features::COLOURED | Features::MATTE,
        colour: Some(Vec4::new(r, g, b, 1.0)),
        ..MaterialDesc::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_letters_after_a_name_go_along() {
        assert_eq!(texture_name("textures/a.dds", "a.dds:st"), "textures/a.dds:st");
        assert_eq!(texture_name("textures/a.dds", "a"), "textures/a.dds");
    }

    #[test]
    fn a_track_is_never_translucent() {
        assert_eq!([None, Some(0.3)].map(opaque_from), [0.5, 0.3]);
        assert!(opaque_from(Some(0.0)) > 0.0);
    }
}
