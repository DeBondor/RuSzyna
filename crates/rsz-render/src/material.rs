// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/material.cpp, rendering/opengl46/opengl46renderer.cpp,
// and the parameters and textures declared in shaders/ogl46/mat_*.frag
//! What the shaders and the parameters of a `.mat` file mean.

use glam::{Vec3, Vec4};
use rsz_model::Slot;

use crate::ids::{MaterialId, TextureId};

/// Textures of a material, in the order the shader takes them.
pub const TEXTURES: usize = 6;

/// What a texture is for. It is also its place in [`MaterialDesc::textures`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(usize)]
pub enum Role {
    /// Colour of the surface, with the opacity.
    Diffuse = 0,
    /// Red and green: the normal. Blue: the height. Alpha: how much is reflected.
    Normal = 1,
    /// Red: reflectance, green: gloss, blue: metal. With [`Features::PBR`] occlusion, roughness and metal.
    Gloss = 2,
    /// The normals of a small pattern laid many times over the surface. With [`Features::PBR`] and [`Features::PARALLAX`] red: the height
    /// of the surface, white the highest.
    Detail = 3,
    /// Alpha: how much is reflected. With [`Features::PBR`] the light the surface gives, with [`Features::WATER`] the ripples,
    /// with [`Features::WIPED`] the drops.
    Extra = 4,
    /// With [`Features::PBR`] the varnish, with [`Features::WIPED`] the field of the wipers.
    Mask = 5,
}

impl Role {
    /// All of them, in order.
    pub const ALL: [Role; TEXTURES] = [
        Role::Diffuse,
        Role::Normal,
        Role::Gloss,
        Role::Detail,
        Role::Extra,
        Role::Mask,
    ];

    /// Whether the numbers in the texture are colours to be seen, and not numbers.
    pub fn is_colour(self) -> bool {
        self == Role::Diffuse
    }
}

/// What the shader does for a material. Several at a time. The bits from 24 on are those of `Known` in batches.rs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Features(pub u32);

impl Features {
    /// Nothing special.
    pub const NONE: Self = Self(0);
    /// It reflects nothing, not even the sun.
    pub const MATTE: Self = Self(1);
    /// There is no texture, only the colour.
    pub const COLOURED: Self = Self(1 << 1);
    /// Its normals are in a texture.
    pub const NORMAL: Self = Self(1 << 2);
    /// Its gloss is in a texture.
    pub const GLOSS: Self = Self(1 << 3);
    /// A small pattern is laid over the normals.
    pub const DETAIL: Self = Self(1 << 4);
    /// The height in the normal map shifts the texture.
    pub const PARALLAX: Self = Self(1 << 5);
    /// The sun does not light it: the inside of a cab. It gets lighter where the sun falls.
    pub const SUNLESS: Self = Self(1 << 6);
    /// No shadows fall on it.
    pub const SHADOWLESS: Self = Self(1 << 7);
    /// Water with waves.
    pub const WATER: Self = Self(1 << 8);
    /// Described by roughness, metal and occlusion.
    pub const PBR: Self = Self(1 << 9);
    /// Leaves, which let the sun through.
    pub const LEAVES: Self = Self(1 << 10);
    /// How much is reflected is in the alpha of a texture of its own.
    pub const REFLECTION: Self = Self(1 << 11);
    /// The glass of a cab, with drops the wipers take away.
    pub const WIPED: Self = Self(1 << 12);
    /// The vertices move along a path kept in textures.
    pub const VERTEX_ANIMATION: Self = Self(1 << 13);
    /// Both sides are seen.
    pub const TWO_SIDED: Self = Self(1 << 14);
    /// On a tree, which sways in the wind: [`MaterialDesc::swaying`].
    pub const SWAYS: Self = Self(1 << 15);
    /// On a track which passes into its neighbours: [`MaterialDesc::passing`].
    pub const PASSES: Self = Self(1 << 16);
    /// Its colours are at the corners: [`PreparedModel::add_coloured`](crate::PreparedModel::add_coloured).
    pub const CORNER_COLOURS: Self = Self(1 << 17);
    /// The part of the texture which is seen has no holes, though there are some elsewhere in it: a roof whose texture has a window in
    /// another corner. So it is drawn as something solid, and keeps snow, rain and the light of the sky off what is below it.
    pub const WHOLE: Self = Self(1 << 18);
    /// Cut out of its texture: leaves, a wire fence. What one can't see through goes among the solid things too, so that nothing behind it
    /// is drawn over it; the translucent things alone go by how far their middles are. Not for glass.
    pub const CUT_OUT: Self = Self(1 << 19);
    /// A part of an overhead line, on which dust and snow lie ([`dust`](crate::dust)). In the place of `u` is its height over the rails if
    /// it is [`COLOURED`](Self::COLOURED); else the height is that of its [`Instance::rail`](crate::Instance::rail).
    pub const LINE_PART: Self = Self(1 << 20);
    /// A plane of a clump of grass, which gives way to blades near the camera: [`MaterialDesc::beyond_blades`].
    pub const BEYOND_BLADES: Self = Self(1 << 21);

    /// Whether all of `other` are here.
    pub fn has(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl std::ops::BitOr for Features {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// A material as the renderer takes it. The textures may come later.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialDesc {
    /// What the shader does.
    pub features: Features,
    /// The textures by their [`Role`].
    pub textures: [Option<TextureId>; TEXTURES],
    /// The colour the texture is multiplied by, as authored (sRGB). `None`: the diffuse colour of the submodel.
    pub colour: Option<Vec4>,
    /// Brightness of the colour. `None`: that of the diffuse colour of the submodel.
    pub diffuse: Option<f32>,
    /// Strength of the highlights. `None`: that of the specular colour of the submodel.
    pub specular: Option<f32>,
    /// How much of the surroundings is reflected.
    pub reflection: f32,
    /// Sharpness of the highlights, as the exponent of Blinn and Phong; with [`Features::GLOSS`] the texture is multiplied by it.
    pub glossiness: f32,
    /// Repeats of the pattern of [`Role::Detail`], its height; scale and offset of the height of [`Features::PARALLAX`].
    pub relief: Vec4,
    /// Strength and speed of the waves of [`Features::WATER`]; roughness, emission, varnish and its roughness of [`Features::PBR`];
    /// the cells of the drops of [`Features::WIPED`]; the speed and the phase of [`Features::VERTEX_ANIMATION`].
    pub special: Vec4,
    /// Three more numbers for the effects, `material.effect_a` to `effect_c` in the shaders: how a tree sways, or the number of a
    /// track which passes into others, or how murky water is, or how much dust and snow lie on a part of a line (second; 0: all, less: none).
    pub effects: Vec3,
    /// Pixels below this opacity are left out. `None`: by the texture.
    pub opacity: Option<f32>,
    /// The surface shines when the light around is below this. `None`: by the submodel.
    pub self_illumination: Option<f32>,
    /// It casts no shadow of a lamp or the sun when this is over [`Settings::shadow_rank`](crate::Settings::shadow_rank).
    pub shadow_rank: i32,
}

impl Default for MaterialDesc {
    fn default() -> Self {
        Self {
            features: Features::NONE,
            textures: [None; TEXTURES],
            colour: None,
            diffuse: None,
            specular: None,
            reflection: 0.0,
            glossiness: 10.0,
            relief: Vec4::new(1.0, 1.0, 0.0, 0.0),
            special: Vec4::new(1.0, 1.0, 0.0, 0.0),
            effects: Vec3::ZERO,
            opacity: None,
            self_illumination: None,
            shadow_rank: 0,
        }
    }
}

/// What a named shader is made of: its features, how much it reflects when the file does not say, its textures by number and name.
struct Shader {
    features: Features,
    reflection: f32,
    textures: &'static [(u8, &'static str, Role)],
}

const DIFFUSE: (u8, &str, Role) = (0, "diffuse", Role::Diffuse);
const NORMAL: (u8, &str, Role) = (1, "normalmap", Role::Normal);
const GLOSS: (u8, &str, Role) = (2, "specgloss", Role::Gloss);

impl Shader {
    fn named(name: &str) -> Option<Self> {
        use Features as F;
        let plain: &[_] = &[DIFFUSE];
        let normal: &[_] = &[DIFFUSE, NORMAL];
        let gloss: &[_] = &[DIFFUSE, NORMAL, GLOSS];
        let detail: &[_] = &[DIFFUSE, NORMAL, (2, "detailnormalmap", Role::Detail)];
        let detail_gloss: &[_] = &[DIFFUSE, NORMAL, GLOSS, (3, "detailnormalmap", Role::Detail)];
        const ORM: (u8, &str, Role) = (2, "orm", Role::Gloss);
        const SHINE: (u8, &str, Role) = (3, "emissive", Role::Extra);
        let pbr: &[_] = &[DIFFUSE, NORMAL, ORM, SHINE];
        let pbr_coat: &[_] = &[DIFFUSE, NORMAL, ORM, SHINE, (4, "coatmap", Role::Mask)];
        let pbr_detail: &[_] = &[DIFFUSE, NORMAL, ORM, SHINE, (4, "detailnormalmap", Role::Detail)];
        let pbr_parallax: &[_] = &[DIFFUSE, NORMAL, ORM, SHINE, (4, "heightmap", Role::Detail)];
        let glass: &[_] = &[
            DIFFUSE,
            (1, "raindropsatlas", Role::Extra),
            (2, "wipermask", Role::Mask),
            (3, "normalmap", Role::Normal),
        ];
        let water: &[_] = &[
            (0, "normalmap", Role::Normal),
            (1, "dudvmap", Role::Extra),
            (2, "diffuse", Role::Diffuse),
            (3, "specgloss", Role::Gloss),
        ];
        let track: &[_] = &[DIFFUSE, (4, "normalmap", Role::Normal)];
        let (features, reflection, textures) = match name {
            "colored" | "default_0" => (F::COLOURED, 0.0, plain),
            "default" | "default_1" => (F::MATTE, 0.0, plain),
            "default_2" | "reflmap" | "reflectionmap" => (
                F::REFLECTION,
                1.0,
                &[DIFFUSE, (1, "reflmap", Role::Extra)] as &[_],
            ),
            "reflmap_specgloss" => (
                F::REFLECTION | F::GLOSS,
                1.0,
                &[DIFFUSE, (1, "reflmap", Role::Extra), GLOSS] as &[_],
            ),
            "default_specgloss" => (F::GLOSS, 0.0, &[DIFFUSE, (1, "specgloss", Role::Gloss)] as &[_]),
            "default_detail" => (
                F::DETAIL,
                0.0,
                &[DIFFUSE, (1, "detailnormalmap", Role::Detail)] as &[_],
            ),
            "leaves" => (F::LEAVES | F::MATTE, 0.0, plain),
            "normalmap" | "default_3" => (F::NORMAL, 1.0, normal),
            "normalmap_specgloss" => (F::NORMAL | F::GLOSS, 1.0, gloss),
            "detail_normalmap" => (F::NORMAL | F::DETAIL, 1.0, detail),
            "detail_normalmap_specgloss" => (
                F::NORMAL | F::DETAIL | F::GLOSS,
                1.0,
                &[
                    DIFFUSE,
                    NORMAL,
                    (2, "detailnormalmap", Role::Detail),
                    (3, "specgloss", Role::Gloss),
                ] as &[_],
            ),
            "parallax" => (F::NORMAL | F::PARALLAX, 1.0, normal),
            "parallax_specgloss" => (F::NORMAL | F::PARALLAX | F::GLOSS, 1.0, gloss),
            "detail_parallax" => (F::NORMAL | F::PARALLAX | F::DETAIL, 1.0, detail),
            "detail_parallax_specgloss" => {
                (F::NORMAL | F::PARALLAX | F::DETAIL | F::GLOSS, 1.0, detail_gloss)
            }
            "sunlessnormalmap" => (F::NORMAL | F::SUNLESS, 0.0, normal),
            "sunlessnormalmap_specgloss" => (F::NORMAL | F::SUNLESS | F::GLOSS, 0.0, gloss),
            "shadowlessnormalmap" => (F::NORMAL | F::SHADOWLESS, 0.0, normal),
            "shadowlessnormalmap_specgloss" => (F::NORMAL | F::SHADOWLESS | F::GLOSS, 0.0, gloss),
            "normalmap_phys" | "pbr" => (F::NORMAL | F::PBR, 1.0, pbr),
            "pbr_detail" => (F::NORMAL | F::PBR | F::DETAIL, 1.0, pbr_detail),
            "pbr_coat" => (F::NORMAL | F::PBR, 1.0, pbr_coat),
            "pbr_parallax" => (F::NORMAL | F::PBR | F::PARALLAX, 1.0, pbr_parallax),
            "water" => (F::NORMAL | F::WATER, 1.0, &water[..3]),
            "water_specgloss" => (F::NORMAL | F::WATER | F::GLOSS, 1.0, water),
            // the neighbours of a track are told otherwise here (`MaterialDesc::passing`), so these show its own textures
            "trackblend" => (F::MATTE, 0.0, plain),
            "trackblend_normalmap" => (F::NORMAL, 0.0, track),
            "trackblend_parallax" => (F::NORMAL | F::PARALLAX, 0.0, track),
            "trackblend_specgloss" => (
                F::NORMAL | F::GLOSS,
                0.0,
                &[
                    DIFFUSE,
                    (3, "normalmap", Role::Normal),
                    (6, "specgloss", Role::Gloss),
                ] as &[_],
            ),
            "rain_windscreen" | "snow_windscreen" | "bugs_windscreen" => (F::WIPED, 1.0, glass),
            "vat" => (
                F::VERTEX_ANIMATION,
                0.0,
                &[
                    DIFFUSE,
                    (1, "vatpos_hi", Role::Normal),
                    (2, "vatpos_lo", Role::Gloss),
                    (3, "vatnormal", Role::Detail),
                ] as &[_],
            ),
            _ => return None,
        };
        Some(Self {
            features,
            reflection,
            textures,
        })
    }
}

/// A material could not be made out.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("there is no shader of the name {0:?}")]
pub struct UnknownShader(pub String);

impl MaterialDesc {
    /// A plain texture.
    pub fn of_texture(texture: TextureId) -> Self {
        Self {
            features: Features::MATTE,
            ..Self::default()
        }
        .with(Role::Diffuse, texture)
    }

    /// The same with another texture.
    pub fn with(mut self, role: Role, texture: TextureId) -> Self {
        self.textures[role as usize] = Some(texture);
        self
    }

    /// The material of a `.mat` file, or of a bare texture. `texture` gives the texture of a name: the same one each time it is
    /// asked, so that materials share them.
    pub fn from_file(
        material: &rsz_model::Material,
        variant: u32,
        mut texture: impl FnMut(&str, Role) -> Option<TextureId>,
    ) -> Result<Self, UnknownShader> {
        use rsz_model::DefaultShader;
        let name = match (&material.shader, material.default_shader()) {
            (Some(name), _) => name.strip_prefix("shader:").unwrap_or(name).to_ascii_lowercase(),
            (None, Some(DefaultShader::Colour)) => "colored".into(),
            (None, Some(DefaultShader::Textured)) => "default_1".into(),
            (None, Some(DefaultShader::NormalMapped)) => "reflmap".into(),
            // three textures without a word about the shader: what the third is can't be told, the first two can
            (None, None) => "reflmap".into(),
        };
        let shader = Shader::named(&name).ok_or_else(|| UnknownShader(name.clone()))?;
        let mut desc = Self {
            features: shader.features,
            reflection: shader.reflection,
            glossiness: material.glossiness,
            opacity: material.opacity,
            self_illumination: material.self_illumination,
            shadow_rank: material.shadow_rank,
            ..Self::default()
        };
        let coated = name == "pbr_coat";
        if coated {
            // varnish all over unless the file says otherwise
            desc.special.z = 1.0;
        }
        for binding in &material.textures {
            let role = shader
                .textures
                .iter()
                .find(|(number, slot, _)| match &binding.slot {
                    Slot::Number(given) => given == number,
                    Slot::Named(given) => {
                        given.eq_ignore_ascii_case(slot) || (given == "normals" && *slot == "normalmap")
                    }
                });
            if let Some(&(_, _, role)) = role {
                desc.textures[role as usize] = texture(material.texture_name(binding, variant), role);
            }
        }
        for (slot, value) in &material.params {
            desc.set(slot, *value, coated);
        }
        if name.starts_with("trackblend_") {
            // how it is lit: as `normalmap`, `sunlessnormalmap` or `shadowlessnormalmap`
            let lighting = material.params.iter().find_map(|(slot, value)| match slot {
                Slot::Number(2) => Some(value.x),
                Slot::Named(name) if name.eq_ignore_ascii_case("blendlighting") => Some(value.x),
                _ => None,
            });
            desc.features = desc.features
                | match lighting.unwrap_or(0.0).round() {
                    2.0 => Features::SUNLESS,
                    3.0 => Features::SHADOWLESS,
                    _ => Features::NONE,
                };
        }
        if name == "normalmap_specgloss" {
            // `param_dust`: of other things than parts of a line only those which have it get dusty
            let share = material.params.iter().find_map(|(slot, value)| match slot {
                Slot::Number(2) => Some(value.x),
                Slot::Named(name) if name.eq_ignore_ascii_case("dust") => Some(value.x),
                _ => None,
            });
            desc.effects.y = share.unwrap_or(0.0);
            if desc.effects.y > 0.0 {
                desc.features = desc.features | Features::LINE_PART;
            }
        }
        if name == "default_detail" {
            // a scale is all its shader knows of the pattern
            desc.relief.y = 1.0;
        }
        if let Some(colour) = desc.colour.filter(|_| desc.features.has(Features::WATER)) {
            // 1 and how murky the water is, for the lakes
            desc.effects.x = 1.0 + colour.w.clamp(0.0, 1.0);
        }
        // a texture the shader can't do without
        for (feature, role) in [
            (Features::NORMAL, Role::Normal),
            (Features::DETAIL, Role::Detail),
            (Features::GLOSS, Role::Gloss),
            (Features::REFLECTION, Role::Extra),
        ] {
            if desc.features.has(feature) && desc.textures[role as usize].is_none() {
                desc.features.0 &= !feature.0;
            }
        }
        // the height is in the texture of the normals, but for the physical ones, which have it in one of its own
        let height = if desc.features.has(Features::PBR) {
            Role::Detail
        } else {
            Role::Normal
        };
        if desc.textures[height as usize].is_none() {
            desc.features.0 &= !Features::PARALLAX.0;
        }
        Ok(desc)
    }

    fn set(&mut self, slot: &Slot, value: Vec4, coated: bool) {
        let brightest = value.truncate().max_element();
        let detail = self.features.has(Features::DETAIL);
        let pbr = self.features.has(Features::PBR);
        match slot {
            Slot::Number(0) => self.colour = Some(value),
            Slot::Number(1) => {
                self.diffuse = Some(value.x);
                self.specular = Some(value.y);
                self.reflection = value.z;
                if pbr {
                    // the strength of the light it gives
                    self.special.y = value.w;
                } else {
                    self.glossiness = value.w;
                }
            }
            Slot::Number(2) => {
                // the third vector is laid out as each shader likes
                let parallax = self.features.has(Features::PARALLAX);
                if pbr {
                    self.special.x = value.x;
                    if coated {
                        (self.special.z, self.special.w) = (value.y, value.w);
                    } else if detail {
                        (self.relief.x, self.relief.y) = (value.y, value.z);
                    } else if parallax {
                        self.relief.z = value.y;
                    }
                } else if detail && parallax {
                    self.relief = value;
                } else if parallax {
                    self.relief = Vec4::new(1.0, 1.0, value.y, value.z);
                } else if detail {
                    self.relief = Vec4::new(value.x, value.y, 0.0, 0.0);
                } else if self.features.has(Features::WATER) {
                    self.special = Vec4::new(value.y, value.z, 0.0, 0.0);
                } else {
                    self.special = value;
                }
            }
            Slot::Number(_) => {}
            Slot::Named(name) => match name.to_ascii_lowercase().as_str() {
                "color" => self.colour = Some(value),
                "diffuse" => self.diffuse = Some(brightest),
                "specular" => self.specular = Some(brightest),
                "reflection" => self.reflection = value.x,
                "glossiness" => self.glossiness = value.x,
                "detail_scale" => self.relief.x = value.x,
                "detail_height_scale" => self.relief.y = value.x,
                "height_scale" => self.relief.z = value.x,
                "height_offset" => self.relief.w = value.x,
                "wave_strength" | "raindrop_grid_size" | "vat_speed" | "roughness" => {
                    self.special.x = value.x
                }
                "wave_speed" | "emission" | "emissive" | "vat_random" => self.special.y = value.x,
                "coat" => self.special.z = value.x,
                "coat_roughness" => self.special.w = value.x,
                _ => {}
            },
        }
    }
}

/// The materials of a model: what each name in it stands for.
#[derive(Clone, Debug, Default)]
pub struct ModelMaterials {
    /// By the name in [`rsz_model::Surface::Material`].
    pub named: std::collections::HashMap<String, MaterialId>,
    /// Those of them which have several looks ([`Resources::vary`](crate::Resources::vary)).
    pub varied: std::collections::HashSet<MaterialId>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_model::{Material, TextureBinding};

    fn material(shader: Option<&str>, textures: &[&str], params: &[(&str, Vec4)]) -> Material {
        Material {
            textures: textures
                .iter()
                .enumerate()
                .map(|(index, name)| TextureBinding {
                    slot: Slot::Number(index as u8),
                    names: vec![(*name).to_owned()],
                })
                .collect(),
            params: params
                .iter()
                .map(|(name, value)| (Slot::Named((*name).to_owned()), *value))
                .collect(),
            shader: shader.map(str::to_owned),
            ..Material::default()
        }
    }

    fn read(material: &Material) -> (MaterialDesc, Vec<(String, Role)>) {
        let mut asked = Vec::new();
        let desc = MaterialDesc::from_file(material, 0, |name, role| {
            asked.push((name.to_owned(), role));
            Some(TextureId(asked.len() as u32))
        });
        (desc.expect("a known shader"), asked)
    }

    #[test]
    fn a_bare_texture_is_matte() {
        let (desc, asked) = read(&material(None, &["wall"], &[]));
        assert_eq!(desc.features, Features::MATTE);
        assert_eq!(asked, [("wall".to_owned(), Role::Diffuse)]);
        assert_eq!(desc.reflection, 0.0);
    }

    #[test]
    fn numbered_textures_go_where_the_shader_has_them() {
        let (_, asked) = read(&material(
            Some("detail_parallax_specgloss"),
            &["d", "n", "s", "dn"],
            &[],
        ));
        let roles: Vec<_> = asked.iter().map(|(_, role)| *role).collect();
        assert_eq!(roles, [Role::Diffuse, Role::Normal, Role::Gloss, Role::Detail]);
        let (_, asked) = read(&material(Some("detail_parallax"), &["d", "n", "dn"], &[]));
        assert_eq!(asked[2].1, Role::Detail);
        let (_, asked) = read(&material(Some("water"), &["n", "dudv", "d"], &[]));
        assert_eq!(asked[2].1, Role::Diffuse);
    }

    #[test]
    fn named_parameters_are_read() {
        let (desc, _) = read(&material(
            Some("parallax"),
            &["d", "n"],
            &[
                ("height_scale", Vec4::splat(0.05)),
                ("height_offset", Vec4::splat(0.01)),
                ("specular", Vec4::new(0.2, 0.6, 0.1, 9.0)),
                ("glossiness", Vec4::splat(100.0)),
                ("reflection", Vec4::splat(0.3)),
            ],
        ));
        assert_eq!((desc.relief.z, desc.relief.w), (0.05, 0.01));
        assert_eq!(
            desc.specular,
            Some(0.6),
            "a colour is as strong as its brightest channel"
        );
        assert_eq!((desc.glossiness, desc.reflection), (100.0, 0.3));
        assert_eq!(desc.diffuse, None, "left to the submodel");
    }

    #[test]
    fn a_missing_normal_map_switches_its_features_off() {
        let (desc, _) = read(&material(Some("parallax_specgloss"), &["d"], &[]));
        assert_eq!(desc.features, Features::NONE);
    }

    #[test]
    fn the_first_default_shader_is_that_of_a_colour() {
        let (desc, _) = read(&material(Some("default_0"), &["d"], &[]));
        assert_eq!(desc.features, Features::COLOURED);
        let (desc, _) = read(&material(Some("default_1"), &["d"], &[]));
        assert_eq!(desc.features, Features::MATTE);
    }

    #[test]
    fn a_pattern_without_normals_has_a_scale_alone() {
        let mut file = material(Some("default_detail"), &["d", "dn"], &[]);
        file.params = vec![(Slot::Number(2), Vec4::new(8.0, 0.0, 0.0, 0.0))];
        let (desc, _) = read(&file);
        assert_eq!(desc.relief.truncate().truncate().to_array(), [8.0, 1.0]);
        file.params = vec![(Slot::Named("detail_height_scale".into()), Vec4::splat(5.0))];
        assert_eq!(read(&file).0.relief.y, 1.0, "the shader has no such parameter");
    }

    #[test]
    fn the_gloss_of_water_is_in_its_fourth_texture() {
        let (desc, asked) = read(&material(Some("water_specgloss"), &["n", "dudv", "d", "s"], &[]));
        assert_eq!(asked[3], ("s".to_owned(), Role::Gloss));
        assert!(
            desc.features
                .has(Features::WATER | Features::GLOSS | Features::NORMAL)
        );
        let (desc, asked) = read(&material(Some("water"), &["n", "dudv", "d", "s"], &[]));
        assert_eq!(asked.len(), 3);
        assert!(!desc.features.has(Features::GLOSS));
    }

    #[test]
    fn the_shaders_of_passing_tracks_show_the_track_itself() {
        let textures = ["d", "d1", "d2", "d3", "n", "n1", "n2", "n3"];
        let (desc, asked) = read(&material(Some("trackblend"), &textures, &[]));
        assert_eq!(desc.features, Features::MATTE);
        assert_eq!(asked, [("d".to_owned(), Role::Diffuse)]);
        for (lighting, more) in [
            (1.0, Features::NONE),
            (2.0, Features::SUNLESS),
            (3.0, Features::SHADOWLESS),
        ] {
            let params = [("blendlighting", Vec4::splat(lighting))];
            let (desc, asked) = read(&material(Some("trackblend_normalmap"), &textures, &params));
            assert_eq!(desc.features, Features::NORMAL | more);
            assert_eq!(asked[1], ("n".to_owned(), Role::Normal));
        }
        let gloss = ["d", "d1", "d2", "n", "n1", "n2", "s"];
        let (desc, asked) = read(&material(Some("trackblend_specgloss"), &gloss, &[]));
        assert_eq!(desc.features, Features::NORMAL | Features::GLOSS);
        assert_eq!(
            asked[1..],
            [("n".to_owned(), Role::Normal), ("s".to_owned(), Role::Gloss)]
        );
        let mut file = material(Some("trackblend_parallax"), &textures, &[]);
        file.params = vec![(Slot::Number(2), Vec4::new(3.0, 0.05, 0.01, 0.0))];
        let (desc, _) = read(&file);
        assert_eq!(
            desc.features,
            Features::NORMAL | Features::PARALLAX | Features::SHADOWLESS
        );
        assert_eq!((desc.relief.z, desc.relief.w), (0.05, 0.01));
    }

    #[test]
    fn the_rank_of_the_shadow_comes_along() {
        let mut file = material(None, &["wall"], &[]);
        file.shadow_rank = 4;
        assert_eq!(read(&file).0.shadow_rank, 4);
    }

    #[test]
    fn a_share_of_dust_makes_any_model_dusty() {
        let read = |shader, share: f32| {
            let share = Vec4::new(share, 0.0, 0.0, 0.0);
            let file = material(Some(shader), &["d", "n", "s"], &[("dust", share)]);
            let desc = read(&file).0;
            (desc.effects.y, desc.features.has(Features::LINE_PART))
        };
        assert_eq!(read("normalmap_specgloss", 0.5), (0.5, true));
        assert_eq!(read("normalmap_specgloss", 0.0), (0.0, false));
        assert_eq!(read("normalmap_specgloss", -1.0), (-1.0, false));
        assert_eq!(
            read("parallax_specgloss", 0.5),
            (0.0, false),
            "only one shader has it"
        );
    }

    #[test]
    fn an_unknown_shader_is_an_error() {
        let result = MaterialDesc::from_file(&material(Some("nonsense"), &["d"], &[]), 0, |_, _| None);
        assert_eq!(result, Err(UnknownShader("nonsense".into())));
    }
}
