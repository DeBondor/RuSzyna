// SPDX-License-Identifier: MPL-2.0
//! The materials of the renderer, made of what was found on other threads. Each is made once.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::Vec4;
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::nature::Sway;
use rsz_render::{MaterialId, Resources, TextureId};

use crate::content::ground::GroundSurface;
use crate::content::materials::MaterialSpec;
use crate::content::models::LoadedModel;
use crate::content::trees::Look;
use crate::stage::effects::known::{is_wet, is_whole};

/// What a material is made for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Use {
    /// As its file says.
    Plain,
    /// A part without the holes its texture has elsewhere.
    Whole,
    /// Cut out of its texture: a wire fence, a painted figure.
    CutOut,
    /// The glass of a cab, on which rain, snow and dirt lie.
    Glass,
    /// Among the opaque things whatever its textures say, as the original draws tracks and roads.
    Opaque,
    /// Ballast. `stones`: without the sleepers painted on it. `passes`: the number of the track which passes into its neighbours.
    Ballast {
        /// Real sleepers lie on it.
        stones: bool,
        /// See [`rsz_render::nature::TrackPassing::number`].
        passes: Option<u16>,
    },
    /// On a tree. `leaves`: they flutter, too.
    Tree {
        /// Leaves and twigs, not the trunk.
        leaves: bool,
    },
    /// On a generated tree.
    Grown(Look),
}

/// The most looks of a material. A file with more names is wrong.
const MOST_LOOKS: usize = 256;

/// The materials made so far.
#[derive(Default)]
pub struct Book {
    /// By the addresses of what they were made of, which is kept for as long as they are.
    known: HashMap<(usize, Use), (Arc<MaterialSpec>, MaterialId)>,
    /// The pictures of the fields of the wipers of the materials of wet glass.
    fields: HashMap<MaterialId, TextureId>,
    /// Those which have several looks.
    varied: HashSet<MaterialId>,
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

/// What the name of a picture of stones alone begins with.
const STONES: &str = "stones|";

/// The name of a picture made of a texture by leaving out the sleepers: which stones there are is seen on the picture of the colour.
fn stones_name(texture: &str, colour: &str, role: Role) -> String {
    let kind = if role == Role::Normal { "normals" } else { "plain" };
    format!("{STONES}{kind}|{colour}|{texture}")
}

/// What [`stones_name`] put together: whether the picture has directions, the file of the colour, and that of the picture.
pub fn read_stones_name(name: &str) -> Option<(bool, &str, &str)> {
    let mut parts = name.strip_prefix(STONES)?.splitn(3, '|');
    Some((parts.next()? == "normals", parts.next()?, parts.next()?))
}

impl Book {
    /// The material for something found.
    pub fn material(&mut self, resources: &mut Resources, spec: &Arc<MaterialSpec>) -> MaterialId {
        self.make(resources, spec, Use::Plain)
    }

    /// The same for tracks and roads, which the original draws among the opaque things whatever their textures say.
    pub fn opaque(&mut self, resources: &mut Resources, spec: &Arc<MaterialSpec>) -> MaterialId {
        self.make(resources, spec, Use::Opaque)
    }

    /// The same for the glass of a cab, with whatever lies on it.
    pub fn glass(&mut self, resources: &mut Resources, spec: &Arc<MaterialSpec>) -> MaterialId {
        self.make(resources, spec, Use::Glass)
    }

    /// The picture which tells where the wipers go on a material of [`Book::glass`].
    pub fn field(&self, material: MaterialId) -> Option<TextureId> {
        self.fields.get(&material).copied()
    }

    /// The same for what it is needed for.
    pub fn make(&mut self, resources: &mut Resources, spec: &Arc<MaterialSpec>, needed: Use) -> MaterialId {
        let address = (Arc::as_ptr(spec) as usize, needed);
        if let Some((_, id)) = self.known.get(&address) {
            return *id;
        }
        // a file may have several textures for one place, for things which are not to look all alike
        let looks = spec.material.variants().clamp(1, MOST_LOOKS) as u32;
        let looks: Vec<MaterialId> = (0..looks)
            .map(|variant| self.look(resources, spec, needed, variant))
            .collect();
        let id = looks[0];
        if looks.len() > 1 {
            resources.vary(id, looks);
            self.varied.insert(id);
        }
        self.known.insert(address, (Arc::clone(spec), id));
        id
    }

    /// One of the looks of a material.
    fn look(
        &mut self,
        resources: &mut Resources,
        spec: &Arc<MaterialSpec>,
        needed: Use,
        variant: u32,
    ) -> MaterialId {
        let colour = match needed {
            Use::Ballast { stones: true, .. } => spec.colour_texture(),
            _ => None,
        };
        let mut texture = |name: &str, role: Role| {
            let file = spec.textures.get(name)?.as_ref()?;
            let name = texture_name(file, name);
            let name = colour.map_or_else(|| name.clone(), |colour| stones_name(&name, colour, role));
            Some(resources.texture(&name, role))
        };
        let mut desc =
            MaterialDesc::from_file(&spec.material, variant, &mut texture).unwrap_or_else(|error| {
                if self.unknown_shaders.insert(error.0.clone()) {
                    tracing::warn!("{}: {error}", spec.name);
                }
                // its first texture says more than nothing
                let first = spec.material.textures.first();
                let name = first.map(|binding| spec.material.texture_name(binding, variant));
                match name.and_then(|name| texture(name, Role::Diffuse)) {
                    Some(id) => MaterialDesc::of_texture(id),
                    None => plain([0.5; 3]),
                }
            });
        match needed {
            Use::Plain => {}
            Use::Whole => desc.features = desc.features | Features::WHOLE,
            Use::CutOut => desc.features = desc.features | Features::CUT_OUT,
            Use::Glass => desc = desc.with_weather(),
            Use::Tree { leaves } => {
                // the same height for all, so that a skin fits to any tree
                let sway = Sway {
                    flutter: if leaves { 0.035 } else { 0.0 },
                    ..Sway::default()
                };
                desc = desc.swaying(&sway);
                if leaves {
                    desc.features = desc.features | Features::CUT_OUT;
                }
            }
            Use::Grown(look) => {
                desc = desc.on_generated_tree(look.wind);
                // bark and leaves mirror nothing
                desc.reflection = 0.0;
                if look.translucent {
                    desc.features = desc.features | Features::LEAVES;
                }
                if look.both_sides {
                    desc.features = desc.features | Features::TWO_SIDED;
                }
            }
            Use::Opaque | Use::Ballast { .. } => desc.opacity = Some(opaque_from(desc.opacity)),
        }
        if let Use::Ballast {
            passes: Some(number), ..
        } = needed
        {
            desc = desc.passing(number);
        }
        let field = desc.textures[Role::Mask as usize].filter(|_| needed == Use::Glass);
        let id = resources.material(desc);
        self.fields.extend(field.map(|field| (id, field)));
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
        is_cut_out: bool,
    ) -> MaterialId {
        match spec {
            Some(spec) if is_cut_out => self.make(resources, spec, Use::CutOut),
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
                let grown = loaded.grown.as_ref().and_then(|looks| looks.get(name));
                let needed = match &loaded.leaves {
                    _ if grown.is_some() => grown.map_or(Use::Plain, |look| Use::Grown(*look)),
                    Some(leaves) => Use::Tree {
                        leaves: leaves.contains(name),
                    },
                    None if is_wet(name) => Use::Glass,
                    None if is_whole(name) => Use::Whole,
                    None if loaded.cut_out.contains(name) => Use::CutOut,
                    None => Use::Plain,
                };
                named.insert(name.clone(), self.make(resources, spec, needed));
            }
        }
        let varied = named.values().copied();
        let varied = varied.filter(|id| self.varied.contains(id)).collect();
        ModelMaterials { named, varied }
    }

    /// Those of a skin on a tree, with whether each is of leaves.
    pub fn on_tree(
        &mut self,
        resources: &mut Resources,
        specs: &[Option<Arc<MaterialSpec>>; 4],
        leaves: [bool; 4],
    ) -> [Option<MaterialId>; 4] {
        [0, 1, 2, 3].map(|place| {
            let spec = specs[place].as_ref()?;
            let needed = Use::Tree {
                leaves: leaves[place],
            };
            Some(self.make(resources, spec, needed))
        })
    }

    /// Those of a skin.
    pub fn skins(
        &mut self,
        resources: &mut Resources,
        specs: &[Option<Arc<MaterialSpec>>; 4],
        cut_out: [bool; 4],
    ) -> [Option<MaterialId>; 4] {
        [0, 1, 2, 3].map(|place| {
            let needed = if cut_out[place] { Use::CutOut } else { Use::Plain };
            Some(self.make(resources, specs[place].as_ref()?, needed))
        })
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
    fn the_name_of_a_picture_of_stones_is_read_back() {
        let name = stones_name("textures/b.dds:st", "textures/a.dds", Role::Normal);
        assert_eq!(
            read_stones_name(&name),
            Some((true, "textures/a.dds", "textures/b.dds:st"))
        );
        assert_eq!(read_stones_name("textures/b.dds"), None);
    }

    #[test]
    fn a_material_with_several_textures_is_made_with_each() {
        let Ok(gpu) = rsz_render::Gpu::headless(&rsz_render::GpuOptions::default()) else {
            println!("SKIPPED, there is no graphics card");
            return;
        };
        let mut renderer =
            rsz_render::Renderer::new(&gpu, rsz_render::Settings::of(rsz_render::Quality::Low));
        let spec = |names: &[&str]| {
            let mut material = rsz_model::Material::of_texture(names[0].to_owned());
            material.textures[0].names = names.iter().map(|name| (*name).to_owned()).collect();
            let textures = names
                .iter()
                .map(|name| ((*name).to_owned(), Some(format!("{name}.dds"))));
            Some(Arc::new(MaterialSpec {
                name: names[0].into(),
                material,
                textures: textures.collect(),
            }))
        };
        let mut loaded = LoadedModel::of_model(rsz_model::Model::default());
        loaded
            .materials
            .push(("box".into(), spec(&["red", "blue", "white"])));
        loaded.materials.push(("frame".into(), spec(&["rust"])));
        let mut book = Book::default();
        let made = book.of_model(&mut renderer.resources, &loaded);
        assert_eq!(made.varied, [made.named["box"]].into());
    }

    #[test]
    fn a_track_is_never_translucent() {
        assert_eq!([None, Some(0.3)].map(opaque_from), [0.5, 0.3]);
        assert!(opaque_from(Some(0.0)) > 0.0);
    }
}
