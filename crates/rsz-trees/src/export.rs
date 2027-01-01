// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeexport.h, world/trees/treeexport.cpp
//! Seasonal appearance, `.t3d` text export, `.mat` bark material export, texture writing, and direct `rsz-model` export.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;

use rsz_core::glam::{IVec3, Vec3, Vec4};
use rsz_model::{Geometry, Kind, Model, Passes, Submodel, Surface, Vertex as ModelVertex};
use serde::{Deserialize, Serialize};

use crate::math::lerp;
use crate::mesh::{MeshPart, PartKind, TreeMesh, Vertex};
use crate::species::{Species, format_cpp_f32};
use crate::sway::{branch_sway, sway_of};
use crate::texture::{bark_image, bark_normals, leaf_atlas, texture_name, write_tga};

/// Distance in metres up to which detailed species-outlined leaves (`PartKind::ShapedLeaves`) are drawn.
pub const SHAPED_LEAVES_END: f32 = 50.0;

/// Number of canopy depth shade buckets for leaves (`0` deep interior to `2` outer crown).
pub const LEAF_SHADES: usize = 3;

/// Time of the year determining foliage retention, seasonal colours, blossoms, and fruits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Season {
    /// Flowering and fresh young leaves.
    Spring,
    /// Full green canopy.
    #[default]
    Summer,
    /// Coloured and falling leaves, ripe fruits.
    Autumn,
    /// Bare deciduous trees, evergreens and persistent dry oak/beech leaves.
    Winter,
}

/// Seasonal foliage state computed for one species and season.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeasonLook {
    /// Share of leaves kept on the tree (`0..=1`).
    pub leaves: f32,
    /// RGB colour (`0..=255`) for lowest-rank leaves.
    pub first: IVec3,
    /// RGB colour (`0..=255`) for highest-rank leaves.
    pub last: IVec3,
    /// Whether blossoms are shown.
    pub flowers: bool,
    /// Whether fruits are shown.
    pub fruits: bool,
}

impl Default for SeasonLook {
    fn default() -> Self {
        Self {
            leaves: 1.0,
            first: IVec3::ZERO,
            last: IVec3::ZERO,
            flowers: false,
            fruits: false,
        }
    }
}

/// Options controlling `.t3d` / `rsz-model` export of a generated tree.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportSettings {
    /// Season to export.
    pub time: Season,
    /// Max draw distance of each LOD in metres.
    pub distances: Vec<f32>,
    /// Reference species textures (`<id>_bark`, `<id>_twig`, `<id>_leaves0..2`) rather than untextured colour.
    pub textured: bool,
    /// Use detailed seasonal phenology and colour separation (`treegenx.detail`).
    pub detailed: bool,
}

impl Default for ExportSettings {
    fn default() -> Self {
        Self {
            time: Season::Summer,
            distances: vec![150.0, 600.0],
            textured: false,
            detailed: false,
        }
    }
}

fn model_axes(point: Vec3) -> Vec3 {
    Vec3::new(-point.x, point.z, point.y)
}

fn compact(value: f32, digits: usize) -> String {
    let mut text = format!("{value:.digits$}");
    if let Some(point) = text.find('.') {
        let last = text.rfind(|c: char| c != '0').unwrap_or(point);
        let end = if last == point { point } else { last + 1 };
        text.truncate(end);
    }
    if text == "-0" {
        text = String::from("0");
    }
    text
}

pub(crate) fn mix_colour(from: IVec3, to: IVec3, share: f32) -> IVec3 {
    let f = from.as_vec3();
    let t = to.as_vec3();
    IVec3::new(
        (lerp(f.x, t.x, share) + 0.5) as i32,
        (lerp(f.y, t.y, share) + 0.5) as i32,
        (lerp(f.z, t.z, share) + 0.5) as i32,
    )
}

/// Colour of branches and twigs: the species' explicit twig colour, or a darker, greyer bark tint when unset (`0 0 0`).
#[must_use]
pub fn twig_colour(species: &Species) -> IVec3 {
    if species.twig != IVec3::ZERO {
        return species.twig;
    }
    mix_colour(species.bark, IVec3::new(78, 70, 62), 0.6)
}

pub(crate) fn shade_of(shade: f32) -> usize {
    if shade < 0.45 {
        0
    } else if shade < 0.72 {
        1
    } else {
        2
    }
}

/// Darkens a foliage colour for one of the [`LEAF_SHADES`] canopy depth buckets (`0..3`).
#[must_use]
pub fn darker_shade(colour: IVec3, shade: usize) -> IVec3 {
    const LIGHT: [f32; LEAF_SHADES] = [0.75, 0.88, 1.0];
    let factor = LIGHT[shade.min(LEAF_SHADES - 1)];
    let scaled = colour.as_vec3() * factor + Vec3::splat(0.5);
    IVec3::new(scaled.x as i32, scaled.y as i32, scaled.z as i32)
}

fn detailed_spring(look: &mut SeasonLook, species: &Species) {
    const DAY: f32 = 125.0;
    let out = ((DAY - species.bud_day) / (species.full_leaf_day - species.bud_day).max(1.0)).clamp(0.0, 1.0);
    look.leaves *= out.max(0.2);
    look.last = mix_colour(species.leaf_spring, species.leaf_summer, 0.4 * out);
}

fn detailed_autumn(look: &mut SeasonLook, species: &Species) {
    const DAY: f32 = 290.0;
    let on = ((DAY - species.colour_day) / (species.fall_day - species.colour_day).max(1.0)).clamp(0.0, 1.0);
    look.leaves = 1.0 - 0.6 * on;
    look.first = mix_colour(species.leaf_summer, species.leaf_autumn, 0.15 + 0.5 * on);
    look.last = mix_colour(species.leaf_summer, species.leaf_autumn, 0.5 + 0.5 * on);
}

fn apart(colour: IVec3) -> IVec3 {
    let common = Vec3::new(66.0, 97.0, 46.0);
    let c = colour.as_vec3();
    let spread = common + (c - common) * 1.7;
    let out = spread
        .max(c * 0.85)
        .round()
        .clamp(Vec3::splat(16.0), Vec3::splat(255.0));
    IVec3::new(out.x as i32, out.y as i32, out.z as i32)
}

fn brighten_needles(colour: IVec3) -> IVec3 {
    let c = colour.as_vec3();
    let light = c.dot(Vec3::new(0.3, 0.59, 0.11));
    let out = (c * (85.0 / light.max(1.0)).max(1.0))
        .round()
        .min(Vec3::splat(255.0));
    IVec3::new(out.x as i32, out.y as i32, out.z as i32)
}

/// Computes seasonal foliage retention, colours, and flower/fruit visibility for a species.
#[must_use]
pub fn look_of(species: &Species, season: Season, detailed: bool) -> SeasonLook {
    let mut look = SeasonLook {
        leaves: 1.0,
        first: species.leaf_summer,
        last: species.leaf_summer,
        flowers: false,
        fruits: false,
    };
    if species.evergreen {
        look.last = mix_colour(
            species.leaf_summer,
            species.leaf_spring,
            if season == Season::Spring { 0.6 } else { 0.15 },
        );
        if detailed {
            look.first = brighten_needles(apart(look.first));
            look.last = brighten_needles(apart(look.last));
        }
        return look;
    }
    match season {
        Season::Spring => {
            look.leaves = if species.flower_size > 0.0 { 0.45 } else { 0.8 };
            look.first = species.leaf_spring;
            look.last = mix_colour(species.leaf_spring, species.leaf_summer, 0.4);
            look.flowers = species.flower_size > 0.0;
            if detailed {
                detailed_spring(&mut look, species);
            }
        }
        Season::Autumn => {
            look.leaves = 0.7;
            look.first = mix_colour(species.leaf_summer, species.leaf_autumn, 0.35);
            look.last = species.leaf_autumn;
            look.fruits = species.fruit_size > 0.0;
            if detailed {
                detailed_autumn(&mut look, species);
            }
        }
        Season::Winter => {
            look.leaves = if species.keeps_dry_leaves { 0.55 } else { 0.0 };
            look.first = IVec3::new(150, 112, 72);
            look.last = IVec3::new(128, 95, 62);
        }
        Season::Summer => {
            look.last = mix_colour(species.leaf_summer, species.leaf_spring, 0.2);
            look.fruits = species.fruit_size > 0.0 && species.fruit_day > 0.0 && species.fruit_day < 220.0;
            if detailed {
                look.first = apart(look.first);
                look.last = apart(look.last);
            }
        }
    }
    look
}

/// Returns `true` if a submodel name belongs to crown-lit foliage written once and rendered two-sided.
#[must_use]
pub fn seen_from_both_sides(submodel: &str) -> bool {
    if !submodel.starts_with("lod") {
        return false;
    }
    let Some(separator) = submodel.find('_') else {
        return false;
    };
    let part = &submodel[separator + 1..];
    part.starts_with("leaves") || part == "twigs"
}

/// Returns the `.mat` file contents laying the normal map onto the bark in detailed mode.
#[must_use]
pub fn bark_material_text(species: &Species) -> String {
    format!(
        "shader: normalmap\ntexture_diffuse: {}\ntexture_normalmap: {}\nparam_reflection: 0\n",
        texture_name(species, "bark"),
        texture_name(species, "bark_normal")
    )
}

#[derive(Clone)]
struct SubmodelSpec {
    name: String,
    colour: IVec3,
    closest: f32,
    farthest: f32,
    map: String,
    height: f32,
    stiffness: f32,
}

#[derive(Clone, Copy)]
struct LevelSubmodels {
    level: i32,
    closest: f32,
    farthest: f32,
    height: f32,
    stiffness: f32,
    textured: bool,
}

impl LevelSubmodels {
    fn named(&self, name: &str, colour: IVec3) -> SubmodelSpec {
        SubmodelSpec {
            name: format!("lod{}_{name}", self.level),
            colour,
            closest: self.closest,
            farthest: self.farthest,
            map: String::from("none"),
            height: self.height,
            stiffness: self.stiffness,
        }
    }

    fn mapped(&self, species: &Species, name: &str, colour: IVec3, texture: &str) -> SubmodelSpec {
        let mut made = self.named(name, colour);
        if self.textured {
            made.map = texture_name(species, texture);
        }
        made
    }
}

fn vertex_sway(vertex: &Vertex, model: &SubmodelSpec) -> Vec4 {
    let mut sway = sway_of(
        vertex.position.y,
        vertex.flex,
        vertex.phase,
        model.height,
        model.stiffness,
    );
    sway.w += branch_sway(vertex.swing, i32::from(vertex.bone));
    sway
}

struct TakenPart {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

fn filter_part(part: &MeshPart, keep: impl Fn(&Vertex) -> bool) -> Option<TakenPart> {
    let mut indices = Vec::new();
    let mut vertices = Vec::new();
    let mut renumbered: HashMap<u32, u32> = HashMap::new();
    let mut take = |source: &[Vertex], index: u32| -> u32 {
        *renumbered.entry(index).or_insert_with(|| {
            let next = vertices.len() as u32;
            vertices.push(source[index as usize]);
            next
        })
    };
    for tri in part.indices.as_chunks::<3>().0 {
        if !keep(&part.vertices[tri[0] as usize]) {
            continue;
        }
        let a = take(&part.vertices, tri[0]);
        let b = take(&part.vertices, tri[1]);
        let c = take(&part.vertices, tri[2]);
        indices.extend_from_slice(&[a, b, c]);
    }
    if indices.is_empty() {
        return None;
    }
    if part.two_sided && !part.lit_as_crown {
        let count = vertices.len() as u32;
        for index in 0..count as usize {
            let mut back = vertices[index];
            back.normal = -back.normal;
            back.position -= vertices[index].normal * 0.0005;
            vertices.push(back);
        }
        let triangles = indices.len();
        for index in (0..triangles).step_by(3) {
            let a = indices[index] + count;
            let b = indices[index + 2] + count;
            let c = indices[index + 1] + count;
            indices.extend_from_slice(&[a, b, c]);
        }
    }
    Some(TakenPart { vertices, indices })
}

fn write_part_t3d(out: &mut String, model: &SubmodelSpec, part: &MeshPart, keep: impl Fn(&Vertex) -> bool) {
    let Some(taken) = filter_part(part, keep) else {
        return;
    };
    let c = model.colour;
    let _ = write!(
        out,
        "Parent: none\nType: Mesh\nName: {}\nAnim: false\nAmbient: {} {} {}\nDiffuse: {} {} {}\n\
         Specular: 0 0 0\nSelfIllum: false\nWire: false\nWireSize: 1\nOpacity: 1\n\
         Map: {}\nMaxDistance: {}\nMinDistance: {}\n\
         Transform:\n 1 0 0 0\n 0 1 0 0\n 0 0 1 0\n 0 0 0 1\n\n\
         UserData: true\nNumIndices: {}\n",
        model.name,
        c.x,
        c.y,
        c.z,
        c.x,
        c.y,
        c.z,
        model.map,
        format_cpp_f32(model.farthest),
        format_cpp_f32(model.closest),
        taken.indices.len()
    );
    for tri in taken.indices.as_chunks::<3>().0 {
        let _ = writeln!(out, "{} {} {}", tri[0], tri[1], tri[2]);
    }
    let _ = writeln!(out, "NumVerts: {}", taken.vertices.len());
    for point in &taken.vertices {
        let pos = model_axes(point.position);
        let norm = model_axes(point.normal);
        let tan = model_axes(point.tangent.truncate());
        let _ = writeln!(
            out,
            "{} {} {} {} {} {} {} {} {} {} {} {}",
            compact(pos.x, 3),
            compact(pos.y, 3),
            compact(pos.z, 3),
            compact(norm.x, 2),
            compact(norm.y, 2),
            compact(norm.z, 2),
            compact(point.uv.x, 3),
            compact(point.uv.y, 3),
            compact(tan.x, 2),
            compact(tan.y, 2),
            compact(tan.z, 2),
            compact(point.tangent.w, 0)
        );
    }
    for point in &taken.vertices {
        let sway = vertex_sway(point, model);
        let _ = writeln!(
            out,
            "{} {} {} {}",
            compact(sway.x, 3),
            compact(sway.y, 3),
            compact(sway.z, 2),
            compact(sway.w, 3)
        );
    }
    out.push('\n');
}

fn tallest(levels: &[TreeMesh]) -> f32 {
    let mut height = 0.0_f32;
    if let Some(first) = levels.first() {
        for part in &first.parts {
            for point in &part.vertices {
                height = height.max(point.position.y);
            }
        }
    }
    height
}

fn emit_level(
    level: &TreeMesh,
    species: &Species,
    settings: &ExportSettings,
    look: SeasonLook,
    height: f32,
    mut emit: impl FnMut(&SubmodelSpec, &MeshPart, &dyn Fn(&Vertex) -> bool),
) {
    let index = level.level.max(0) as usize;
    let closest = if index == 0 || index > settings.distances.len() {
        0.0
    } else {
        settings.distances[index - 1]
    };
    let farthest = if index < settings.distances.len() {
        settings.distances[index]
    } else {
        3000.0
    };
    let submodels = LevelSubmodels {
        level: level.level,
        closest,
        farthest,
        height,
        stiffness: species.stiffness,
        textured: settings.textured,
    };
    if let Some(bark) = level.find(PartKind::Bark) {
        let trunk_spec = submodels.mapped(species, "bark", species.bark, "bark");
        emit(&trunk_spec, bark, &|v| v.flex <= 0.0);
        let branch_spec = submodels.mapped(species, "branches", twig_colour(species), "twig");
        emit(&branch_spec, bark, &|v| v.flex > 0.0);
    }
    let shaped = level.find(PartKind::ShapedLeaves);
    let mid_leaf = mix_colour(look.first, look.last, 0.5);
    let leaves_on = look.leaves;
    if let Some(leaves) = level.find(PartKind::Leaves)
        && leaves_on > 0.0
    {
        let mut beyond = submodels;
        if shaped.is_some() {
            beyond.closest = SHAPED_LEAVES_END.min(farthest);
        }
        for shade in 0..LEAF_SHADES {
            let name = format!("leaves{shade}");
            let spec = beyond.mapped(species, &name, darker_shade(mid_leaf, shade), &name);
            emit(&spec, leaves, &|v| {
                v.rank < leaves_on && shade_of(v.shade) == shade
            });
        }
    }
    if let Some(shaped) = shaped
        && leaves_on > 0.0
    {
        let mut near_by = submodels;
        near_by.farthest = SHAPED_LEAVES_END.min(farthest);
        for shade in 0..LEAF_SHADES {
            let name = format!("leaves{shade}_near");
            let tex = format!("leaves{shade}");
            let spec = near_by.mapped(species, &name, darker_shade(mid_leaf, shade), &tex);
            emit(&spec, shaped, &|v| {
                v.rank < leaves_on && shade_of(v.shade) == shade
            });
        }
    }
    if let Some(twigs) = level.find(PartKind::Twigs) {
        let spec = submodels.mapped(species, "twigs", twig_colour(species), "twig");
        emit(&spec, twigs, &|_| true);
    }
    if let Some(flowers) = level.find(PartKind::Flowers)
        && look.flowers
    {
        let spec = submodels.named("flowers", species.flower);
        emit(&spec, flowers, &|_| true);
    }
    if let Some(fruits) = level.find(PartKind::Fruits)
        && look.fruits
    {
        let spec = submodels.named("fruits", species.fruit);
        emit(&spec, fruits, &|_| true);
    }
}

/// Writes all levels of detail of a tree in MaSzyna's `.t3d` text model format, matching `treeexport.cpp` byte for byte.
pub fn write_t3d(out: &mut String, levels: &[TreeMesh], species: &Species, settings: &ExportSettings) {
    let _ = write!(
        out,
        "// {} ({}), made by the tree generator of MaSzyna\n\n",
        species.name, species.id
    );
    let look = look_of(species, settings.time, settings.detailed);
    let height = tallest(levels);
    for level in levels {
        emit_level(level, species, settings, look, height, |spec, part, keep| {
            write_part_t3d(out, spec, part, keep);
        });
    }
}

/// Builds an [`rsz_model::Model`] directly from generated tree LOD meshes (in `y`-up coordinates, with per-vertex sway
/// `user_data`, LOD distance bounds, colours, and material references).
#[must_use]
pub fn build_model(levels: &[TreeMesh], species: &Species, settings: &ExportSettings) -> Model {
    let look = look_of(species, settings.time, settings.detailed);
    let height = tallest(levels);
    let mut submodels = Vec::new();
    for level in levels {
        emit_level(level, species, settings, look, height, |spec, part, keep| {
            let Some(taken) = filter_part(part, keep) else {
                return;
            };
            let mut vertices = Vec::with_capacity(taken.vertices.len());
            let mut user_data = Vec::with_capacity(taken.vertices.len());
            for point in &taken.vertices {
                vertices.push(ModelVertex {
                    position: point.position,
                    normal: point.normal,
                    uv: point.uv,
                    tangent: point.tangent,
                });
                user_data.push(vertex_sway(point, spec));
            }
            let Some(geometry) =
                Geometry::new(vertices, Some(taken.indices)).and_then(|g| g.with_user_data(user_data))
            else {
                return;
            };
            let mut submodel = Submodel::new(spec.name.clone(), Kind::Mesh(geometry));
            // the colour is in the picture already, as light as a leaf is; times itself, as the original has it, the crowns are black
            let colour = if spec.map == "none" {
                spec.colour.as_vec3() / 255.0
            } else {
                Vec3::ONE
            };
            submodel.ambient = colour;
            submodel.diffuse = colour;
            submodel.specular = Vec3::ZERO;
            submodel.min_distance_squared = spec.closest * spec.closest;
            submodel.max_distance_squared = spec.farthest * spec.farthest;
            if spec.map == "none" {
                submodel.surface = Surface::Colour;
                submodel.passes = Passes::Opaque;
            } else {
                submodel.surface = Surface::Material(spec.map.clone());
                submodel.passes = Passes::Opaque;
            }
            submodels.push(submodel);
        });
    }
    // Preserve `.t3d` drawing order (later submodels in `.t3d` are drawn first).
    let mut model = Model::default();
    for submodel in submodels.into_iter().rev() {
        model.add(None, submodel);
    }
    model
}

/// Exports a generated tree directly to MaSzyna's binary `.e3d` format via [`rsz_model::e3d::write`].
pub fn export_e3d(
    levels: &[TreeMesh],
    species: &Species,
    settings: &ExportSettings,
    precision: rsz_model::e3d::Precision,
) -> Result<Vec<u8>, rsz_model::e3d::WriteError> {
    let model = build_model(levels, species, settings);
    rsz_model::e3d::write(&model, precision)
}

/// Writes all procedural TGA textures (and bark `.mat` when `detailed`) of a species into `folder`, skipping files that
/// already exist.
pub fn write_textures(
    species: &Species,
    season: Season,
    folder: &Path,
    detailed: bool,
) -> Result<(), String> {
    let _ = std::fs::create_dir_all(folder);
    let missing = |part: &str| {
        !folder
            .join(format!("{}.tga", texture_name(species, part)))
            .exists()
    };
    let write = |part: &str, image: &crate::texture::Image| {
        write_tga(
            image,
            &folder.join(format!("{}.tga", texture_name(species, part))),
        )
    };
    if missing("bark") {
        write("bark", &bark_image(species, species.bark, false, 256))?;
    }
    if missing("twig") {
        write("twig", &bark_image(species, twig_colour(species), true, 256))?;
    }
    if detailed && missing("bark_normal") {
        write("bark_normal", &bark_normals(species, 256))?;
    }
    if detailed {
        let material_path = folder.join(format!("{}.mat", texture_name(species, "bark")));
        if !material_path.exists() {
            let part = Path::new(&format!("{}.part", material_path.display())).to_path_buf();
            std::fs::write(&part, bark_material_text(species).as_bytes())
                .map_err(|_| format!("can't write {}", part.display()))?;
            std::fs::rename(&part, &material_path)
                .map_err(|error| format!("can't put {} in place: {error}", material_path.display()))?;
        }
    }
    let look = look_of(species, season, detailed);
    for shade in 0..LEAF_SHADES {
        let part = format!("leaves{shade}");
        if missing(&part) {
            let atlas = leaf_atlas(
                species,
                darker_shade(look.first, shade),
                darker_shade(look.last, shade),
                128,
            );
            write(&part, &atlas)?;
        }
    }
    Ok(())
}
