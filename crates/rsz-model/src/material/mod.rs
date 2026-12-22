// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/material.h, model/material.cpp
//! Materials: `.mat` files and what they come to in a season and a weather.

mod names;
mod read;

pub use names::{MaterialName, Skins, TEXTURE_EXTENSIONS, material_name, search_paths};

use rsz_core::glam::{Vec2, Vec4};
use rsz_text::RandomSource;
use serde::{Deserialize, Serialize};

/// A season of the year, for the parts of materials which are only for one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum Season {
    Winter,
    Spring,
    #[default]
    Summer,
    Autumn,
}

/// The weather, for the parts of materials which are only for one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Weather {
    /// No clouds.
    #[default]
    Clear,
    /// Some clouds.
    Scattered,
    /// Many clouds.
    Broken,
    /// Clouds all over.
    Overcast,
    /// It rains.
    Rain,
    /// It snows.
    Snow,
}

/// What a material is resolved for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Conditions {
    /// The season.
    pub season: Season,
    /// The weather.
    pub weather: Weather,
    /// Whether the parts for the snowfall are used. Without them the snow lies as the weather has it.
    pub snow_textures: bool,
}

impl Default for Conditions {
    fn default() -> Self {
        Self {
            season: Season::default(),
            weather: Weather::default(),
            snow_textures: true,
        }
    }
}

/// Which place of a shader a texture or a parameter is for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// By its number, counted from 0: `texture1` is 0.
    Number(u8),
    /// By the name the shader gives it: `texture_diffuse` is `diffuse`.
    Named(String),
}

impl Slot {
    /// The number of a texture for the shaders used by default. `None` if they don't have it.
    pub fn default_texture(&self) -> Option<u8> {
        match self {
            Slot::Number(number) => Some(*number),
            Slot::Named(name) => match name.as_str() {
                "diffuse" => Some(0),
                "normals" | "normalmap" => Some(1),
                _ => None,
            },
        }
    }
}

/// A `.mat` file as it is written, with the parts for all seasons and weathers.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialFile {
    entries: Vec<Entry>,
    /// Something was read, if only what isn't known.
    any: bool,
}

/// A line of the file, or a block.
#[derive(Clone, Debug, PartialEq)]
enum Entry {
    /// Which texture. One of the names is picked when the material is loaded.
    Texture(Slot, Vec<String>),
    /// All the names are kept, and each user of the material shows another one.
    TextureVariants(Slot, Vec<String>),
    Param(Slot, Vec4),
    /// One is picked, as of the others below.
    Shader(Vec<String>),
    Opacity(Vec<f32>),
    SelfIllumination(Vec<f32>),
    Glossiness(Vec<f32>),
    ShadowRank(Vec<f32>),
    Size(Vec2),
    /// What is only for a season or a weather.
    Block(Condition, Vec<Entry>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Condition {
    Season(Season),
    Weather(Weather),
}

/// A texture of a material.
#[derive(Clone, Debug, PartialEq)]
pub struct TextureBinding {
    /// Where the shader has it.
    pub slot: Slot,
    /// The names, never empty. If there are more, the users of the material are to show different ones: see
    /// [`Material::texture_name`].
    pub names: Vec<String>,
}

/// The shader of a material which doesn't name one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DefaultShader {
    /// `default_0`: nothing but the colour of the submodel.
    Colour,
    /// `default_1`: a texture.
    Textured,
    /// `default_2`: a texture and a normal map.
    NormalMapped,
}

/// What a material comes to under some [`Conditions`].
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// The textures, in the order of the file. Each slot is there once.
    pub textures: Vec<TextureBinding>,
    /// The parameters of the shader. The numbered ones are 0 to 2.
    pub params: Vec<(Slot, Vec4)>,
    /// The name of the shader, if the file has it: see [`Material::default_shader`].
    pub shader: Option<String>,
    /// How opaque the material is, if the file says so: see [`Material::opacity_or_guess`].
    pub opacity: Option<f32>,
    /// Takes the place of that of the submodel: see [`Submodel::self_illumination`](crate::Submodel::self_illumination).
    pub self_illumination: Option<f32>,
    /// The sharpness of the highlights.
    pub glossiness: f32,
    /// What has more of it is the sooner left out of the shadows.
    pub shadow_rank: i32,
    /// How large the texture is in the world, m, if the file says so.
    pub size: Option<Vec2>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            textures: Vec::new(),
            params: Vec::new(),
            shader: None,
            opacity: None,
            self_illumination: None,
            glossiness: 10.0,
            shadow_rank: 0,
            size: None,
        }
    }
}

impl Material {
    /// The material of a texture which has no `.mat` file: the texture alone.
    pub fn of_texture(name: impl Into<String>) -> Self {
        Self {
            textures: vec![TextureBinding {
                slot: Slot::Number(0),
                names: vec![name.into()],
            }],
            ..Self::default()
        }
    }

    /// The texture a shader has under a number, or under a name.
    pub fn texture(&self, number: u8, name: &str) -> Option<&TextureBinding> {
        self.textures.iter().find(|texture| match &texture.slot {
            Slot::Number(own) => *own == number,
            Slot::Named(own) => own == name,
        })
    }

    /// How many looks the material has. Mostly one.
    pub fn variants(&self) -> usize {
        self.textures
            .iter()
            .map(|texture| texture.names.len())
            .max()
            .unwrap_or(1)
    }

    /// The name of a texture in one of the looks of the material: any number will do as the variant, such as one of the user of
    /// the model with that of [`Model::variant_groups`](crate::Model::variant_groups) added.
    pub fn texture_name<'a>(&self, texture: &'a TextureBinding, variant: u32) -> &'a str {
        let variant = variant as usize % self.variants().max(1);
        let name = texture.names.get(variant % texture.names.len().max(1));
        name.map_or("", String::as_str)
    }

    /// The shader of a material which names none, by the textures it has. `None` if no default one takes the third texture.
    pub fn default_shader(&self) -> Option<DefaultShader> {
        let has = |number| {
            self.textures
                .iter()
                .any(|texture| texture.slot.default_texture() == Some(number))
        };
        match (has(0), has(1), has(2)) {
            (false, _, _) => Some(DefaultShader::Colour),
            (true, false, _) => Some(DefaultShader::Textured),
            (true, true, false) => Some(DefaultShader::NormalMapped),
            (true, true, true) => None,
        }
    }

    /// The opacity below which a pixel isn't drawn. If the file doesn't say, a texture with an alpha channel makes it 0, which
    /// stands for a translucent material, and any other, or none, a half.
    pub fn opacity_or_guess(&self, first_texture_has_alpha: bool) -> f32 {
        let guess = if first_texture_has_alpha { 0.0 } else { 0.5 };
        self.opacity.unwrap_or(guess)
    }
}

impl MaterialFile {
    /// There is nothing in the file, so it isn't a material.
    pub fn is_empty(&self) -> bool {
        !self.any
    }

    /// Something in the file is only for one season.
    pub fn depends_on_season(&self) -> bool {
        depends(&self.entries, &|condition| {
            matches!(condition, Condition::Season(_))
        })
    }

    /// Something in the file is only for one weather.
    pub fn depends_on_weather(&self) -> bool {
        depends(&self.entries, &|condition| {
            matches!(condition, Condition::Weather(_))
        })
    }

    /// The material under the conditions. What is for the season goes before what is for any, what is for the weather before both,
    /// and what is for both at once before all. Of two things for the same the first holds.
    ///
    /// Where the file has several names in brackets, one is picked with `random`, or the first without it.
    pub fn resolve(&self, conditions: &Conditions, random: Option<&mut dyn RandomSource>) -> Material {
        let mut resolver = Resolver {
            conditions,
            random,
            material: Material::default(),
            textures: Vec::new(),
            params: Vec::new(),
            scalars: [None; 4],
        };
        resolver.apply(&self.entries, 0);
        resolver.material
    }
}

fn depends(entries: &[Entry], on: &dyn Fn(Condition) -> bool) -> bool {
    entries.iter().any(|entry| match entry {
        Entry::Block(condition, entries) => on(*condition) || depends(entries, on),
        _ => false,
    })
}

struct Resolver<'r, 's> {
    conditions: &'r Conditions,
    random: Option<&'r mut (dyn RandomSource + 's)>,
    material: Material,
    /// The priorities of the textures and the parameters so far.
    textures: Vec<u32>,
    params: Vec<u32>,
    /// Those of the shader, the opacity, the self-illumination and the glossiness.
    scalars: [Option<u32>; 4],
}

impl Resolver<'_, '_> {
    fn apply(&mut self, entries: &[Entry], priority: u32) {
        for entry in entries {
            match entry {
                Entry::Texture(slot, names) => {
                    let names = self.pick(names).cloned().into_iter().collect();
                    self.texture(slot, names, priority);
                }
                Entry::TextureVariants(slot, names) => self.texture(slot, names.clone(), priority),
                Entry::Param(slot, value) => {
                    match self.material.params.iter().position(|(known, _)| known == slot) {
                        None => {
                            self.material.params.push((slot.clone(), *value));
                            self.params.push(priority);
                        }
                        Some(at) if priority > self.params[at] => {
                            self.material.params[at].1 = *value;
                            self.params[at] = priority;
                        }
                        Some(_) => {}
                    }
                }
                Entry::Shader(names) => {
                    if self.outranks(0, priority) {
                        self.material.shader = self.pick(names).cloned();
                    }
                }
                Entry::Opacity(values) => {
                    if self.outranks(1, priority) {
                        self.material.opacity = self.pick(values).copied();
                    }
                }
                Entry::SelfIllumination(values) => {
                    if self.outranks(2, priority) {
                        self.material.self_illumination = self.pick(values).copied();
                    }
                }
                Entry::Glossiness(values) => {
                    if self.outranks(3, priority) {
                        let glossiness = self.pick(values).copied();
                        self.material.glossiness = glossiness.unwrap_or(self.material.glossiness);
                    }
                }
                // of these the last one holds, whatever it is for
                Entry::ShadowRank(values) => {
                    self.material.shadow_rank = self.pick(values).map_or(0, |rank| *rank as i32);
                }
                Entry::Size(size) => self.material.size = Some(*size),
                Entry::Block(Condition::Season(season), entries) => {
                    if *season == self.conditions.season {
                        self.apply(entries, priority + 1);
                    }
                }
                Entry::Block(Condition::Weather(weather), entries) => {
                    let allowed = *weather != Weather::Snow || self.conditions.snow_textures;
                    if *weather == self.conditions.weather && allowed {
                        self.apply(entries, priority + 2);
                    }
                }
            }
        }
    }

    fn texture(&mut self, slot: &Slot, names: Vec<String>, priority: u32) {
        if names.is_empty() {
            return;
        }
        match self
            .material
            .textures
            .iter_mut()
            .position(|known| known.slot == *slot)
        {
            None => {
                let slot = slot.clone();
                self.material.textures.push(TextureBinding { slot, names });
                self.textures.push(priority);
            }
            Some(at) if priority > self.textures[at] => {
                self.material.textures[at].names = names;
                self.textures[at] = priority;
            }
            Some(_) => {}
        }
    }

    /// Whether this is the first or goes before the one so far, whose place it then takes.
    fn outranks(&mut self, scalar: usize, priority: u32) -> bool {
        let first = self.scalars[scalar].is_none_or(|known| priority > known);
        if first {
            self.scalars[scalar] = Some(priority);
        }
        first
    }

    fn pick<'e, T>(&mut self, all: &'e [T]) -> Option<&'e T> {
        let index = match (&mut self.random, all.len()) {
            (Some(random), 2..) => random.below(all.len()),
            _ => 0,
        };
        all.get(index)
    }
}

#[cfg(test)]
mod tests;
