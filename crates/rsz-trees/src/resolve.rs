// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/TreeGenXModels.h, model/TreeGenXModels.cpp
//! The trees a scenery names, from the name to the model, its materials, its levels of detail and its bounds.

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;
use rsz_core::glam::Vec3;
use rsz_model::{Aabb, Model, SubmodelId};
use rsz_text::Files;
use thiserror::Error;

use crate::cache::TreeCache;
use crate::export::{
    ExportSettings, LEAF_SHADES, bark_material_text, build_model, darker_shade, look_of, mix_colour,
    twig_colour,
};
use crate::mesh::{LEVELS, build_mesh};
use crate::pool::{MadeAs, POOL_FOLDER, Variant, instance_of, parse_variant, variant_distances, variant_of};
use crate::skeleton::grow;
use crate::species::{Species, species_named_in_files};
use crate::sway::model_sway_reach;
use crate::texture::{Image, bark_image, bark_normals, leaf_atlas, texture_name};

/// Why a tree a scenery names can't be made.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum TreeError {
    /// It names a species which neither the game nor a profile knows.
    #[error("no species {0}")]
    UnknownSpecies(String),
}

/// Where a tree comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreeOrigin {
    /// Its model was in the cache.
    Cached,
    /// It was grown, and kept if there is a cache.
    Grown,
    /// It was grown, and the cache couldn't take it, for this reason.
    NotKept(String),
}

/// One level of detail of a tree.
#[derive(Clone, Debug, PartialEq)]
pub struct TreeLevel {
    /// 0 is the nearest.
    pub level: usize,
    /// Drawn from so many metres on.
    pub min_distance: f32,
    /// Drawn up to so many metres.
    pub max_distance: f32,
    /// Its submodels in [`ResolvedTree::model`]. Those of the leaves near by end or begin at
    /// [`SHAPED_LEAVES_END`](crate::SHAPED_LEAVES_END) within the level, as their own distances say.
    pub submodels: Vec<SubmodelId>,
}

/// Semantic kind of a generated tree material.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TreeMaterialKind {
    /// Trunk bark.
    Bark,
    /// Branches and distant twig haze.
    Twig,
    /// Canopy leaves at shade bucket `0..3` (deep interior to outer crown).
    Leaves(u8),
    /// Untextured blossoms.
    Flowers,
    /// Untextured fruits.
    Fruits,
}

/// Procedural material and textures associated with a resolved tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeMaterial {
    /// Texture/material stem referenced by submodels (e.g. `dab_szypulkowy_leaves0`).
    pub name: String,
    /// Semantic kind.
    pub kind: TreeMaterialKind,
    /// Whether faces are drawn without backface culling (`seen_from_both_sides`).
    pub two_sided: bool,
    /// Whether sunlight transmits through leaves (`translucent_leaves` / `mat_leaves.frag`).
    pub translucent_leaves: bool,
    /// Flat fallback RGB colour (`0..=255`).
    pub diffuse_colour: [u8; 3],
    /// Generated diffuse texture (`None` for untextured flowers/fruits).
    pub diffuse_texture: Option<Image>,
    /// Generated tangent-space normal map (`Some` for bark when `detailed` is enabled).
    pub normal_texture: Option<Image>,
    /// `.mat` source text when the material requires a shader definition (bark normalmap in detailed mode).
    pub material_text: Option<String>,
}

/// A tree a scenery names, ready to be drawn.
#[derive(Clone, Debug)]
pub struct ResolvedTree {
    /// Which tree of the pool it is.
    pub variant: Variant,
    /// The species it was grown from.
    pub species: Species,
    /// The time of the year and the detail it was made for.
    pub made_as: MadeAs,
    /// Its triangles, all levels in one model, with how each corner goes in the wind in the `user_data`
    /// ([`sway_of`](crate::sway_of)).
    pub model: Model,
    /// Its levels of detail, the nearest first.
    pub levels: Vec<TreeLevel>,
    /// What its submodels are drawn with; shared by all trees of the species in a [`TreeLibrary`].
    pub materials: Arc<Vec<TreeMaterial>>,
    /// The box round it at rest, metres.
    pub bounds: Aabb,
    /// The farthest any wind takes a corner of it, metres.
    pub sway_reach: f32,
    /// The box it is to be culled with: [`ResolvedTree::bounds`], wider by [`ResolvedTree::sway_reach`] on every side.
    pub culled_bounds: Aabb,
    /// Where it comes from.
    pub origin: TreeOrigin,
    /// The slips in the profile of its species.
    pub warnings: Vec<String>,
}

/// The tree a scenery names as a model (`treegenx/dab_szypulkowy_h14_o_v2`): its triangles, materials, levels of detail and
/// bounds. `None` for the name of any other model.
///
/// Profiles of species in `profiles` (`data/treegenx/<id>.txt`) go before those the game knows. With a cache the tree is read from
/// it, or grown and kept in it; who makes many trees takes a [`TreeLibrary`].
pub fn resolve_tree_model(
    name: &str,
    made_as: MadeAs,
    profiles: Option<&dyn Files>,
    cache: Option<&TreeCache>,
) -> Result<Option<ResolvedTree>, TreeError> {
    let Some((_, variant)) = variant_named(name) else {
        return Ok(None);
    };
    let (species, warnings) = species_of(&variant, profiles)?;
    let materials = Arc::new(tree_materials(&species, made_as));
    let tree = make_tree(variant, species, warnings, made_as, materials, cache);
    if let (Some(cache), TreeOrigin::Grown) = (cache, &tree.origin) {
        // a file which can't be removed is no reason to keep the tree back
        let _ = cache.tidy();
    }
    Ok(Some(tree))
}

/// The name of the variant as a scenery has it, and the variant; none for any other model.
pub(crate) fn variant_named(name: &str) -> Option<(String, Variant)> {
    let canonical = variant_of(&normalize_model_name(name), "models/");
    let variant = parse_variant(canonical.strip_prefix(POOL_FOLDER)?)?;
    Some((canonical, variant))
}

pub(crate) fn species_of(
    variant: &Variant,
    profiles: Option<&dyn Files>,
) -> Result<(Species, Vec<String>), TreeError> {
    let mut warnings = Vec::new();
    species_named_in_files(&variant.species, profiles, &mut warnings)
        .map(|species| (species, warnings))
        .ok_or_else(|| TreeError::UnknownSpecies(variant.species.clone()))
}

fn normalize_model_name(name: &str) -> String {
    let mut normalized: String = name
        .chars()
        .map(|c| if c == '\\' { '/' } else { c.to_ascii_lowercase() })
        .collect();
    if let Some(dot) = normalized.rfind('.')
        && !normalized[dot..].contains('/')
    {
        normalized.truncate(dot);
    }
    normalized
}

/// The model of a variant with all its levels, as `write_variant()` of the original makes it.
fn grow_model(variant: &Variant, species: &Species, made_as: MadeAs) -> Model {
    let tree = instance_of(variant);
    let skeleton = grow(species, &tree);
    // a bare tree shows its twigs: the triangles the leaves don't take go to them
    let bare = look_of(species, made_as.time, made_as.detailed).leaves <= 0.0;
    let share = if bare { 1.0 } else { made_as.share };
    let meshes: Vec<_> = (0..LEVELS as i32)
        .map(|level| build_mesh(&skeleton, species, &tree, level, share, bare, made_as.detailed))
        .collect();
    let settings = ExportSettings {
        time: made_as.time,
        distances: variant_distances(variant.height).to_vec(),
        textured: true,
        detailed: made_as.detailed,
    };
    build_model(&meshes, species, &settings)
}

pub(crate) fn make_tree(
    variant: Variant,
    species: Species,
    warnings: Vec<String>,
    made_as: MadeAs,
    materials: Arc<Vec<TreeMaterial>>,
    cache: Option<&TreeCache>,
) -> ResolvedTree {
    let (model, origin) = match cache.and_then(|cache| cache.model(&species, &variant, made_as)) {
        Some(model) => (model, TreeOrigin::Cached),
        None => {
            let model = grow_model(&variant, &species, made_as);
            let kept = cache.map(|cache| cache.keep(&species, &variant, made_as, &model, &materials));
            let origin = match kept {
                Some(Err(why)) => TreeOrigin::NotKept(why.to_string()),
                _ => TreeOrigin::Grown,
            };
            (model, origin)
        }
    };
    let distances = variant_distances(variant.height);
    let levels = (0..LEVELS)
        .map(|level| {
            let mark = format!("lod{level}_");
            TreeLevel {
                level,
                min_distance: if level == 0 { 0.0 } else { distances[level - 1] },
                max_distance: distances[level],
                submodels: model
                    .iter()
                    .filter(|(_, submodel)| submodel.name.starts_with(&mark))
                    .map(|(id, _)| id)
                    .collect(),
            }
        })
        .collect();
    let bounds = model.bounds().unwrap_or(Aabb {
        min: Vec3::ZERO,
        max: Vec3::ZERO,
    });
    let sway_reach = model_sway_reach(&model);
    let culled_bounds = Aabb {
        min: bounds.min - Vec3::splat(sway_reach),
        max: bounds.max + Vec3::splat(sway_reach),
    };
    ResolvedTree {
        variant,
        species,
        made_as,
        model,
        levels,
        materials,
        bounds,
        sway_reach,
        culled_bounds,
        origin,
        warnings,
    }
}

/// What the trees of a species are drawn with at a time of the year.
#[must_use]
pub fn tree_materials(species: &Species, made_as: MadeAs) -> Vec<TreeMaterial> {
    let look = look_of(species, made_as.time, made_as.detailed);
    let twig = twig_colour(species);
    let mut materials = Vec::with_capacity(2 + LEAF_SHADES + 2);

    materials.push(TreeMaterial {
        name: texture_name(species, "bark"),
        kind: TreeMaterialKind::Bark,
        two_sided: false,
        translucent_leaves: false,
        diffuse_colour: [species.bark.x as u8, species.bark.y as u8, species.bark.z as u8],
        diffuse_texture: Some(bark_image(species, species.bark, false, 256)),
        normal_texture: made_as.detailed.then(|| bark_normals(species, 256)),
        material_text: made_as.detailed.then(|| bark_material_text(species)),
    });

    materials.push(TreeMaterial {
        name: texture_name(species, "twig"),
        kind: TreeMaterialKind::Twig,
        two_sided: look.leaves <= 0.0,
        translucent_leaves: false,
        diffuse_colour: [twig.x as u8, twig.y as u8, twig.z as u8],
        diffuse_texture: Some(bark_image(species, twig, true, 256)),
        normal_texture: None,
        material_text: None,
    });

    if look.leaves > 0.0 {
        for shade in 0..LEAF_SHADES {
            let first = darker_shade(look.first, shade);
            let last = darker_shade(look.last, shade);
            let mid = darker_shade(mix_colour(look.first, look.last, 0.5), shade);
            materials.push(TreeMaterial {
                name: texture_name(species, &format!("leaves{shade}")),
                kind: TreeMaterialKind::Leaves(shade as u8),
                two_sided: true,
                translucent_leaves: true,
                diffuse_colour: [mid.x as u8, mid.y as u8, mid.z as u8],
                diffuse_texture: Some(leaf_atlas(species, first, last, 128)),
                normal_texture: None,
                material_text: None,
            });
        }
    }

    if look.flowers {
        materials.push(TreeMaterial {
            name: String::from("flowers"),
            kind: TreeMaterialKind::Flowers,
            two_sided: true,
            translucent_leaves: false,
            diffuse_colour: [
                species.flower.x as u8,
                species.flower.y as u8,
                species.flower.z as u8,
            ],
            diffuse_texture: None,
            normal_texture: None,
            material_text: None,
        });
    }

    if look.fruits {
        materials.push(TreeMaterial {
            name: String::from("fruits"),
            kind: TreeMaterialKind::Fruits,
            two_sided: false,
            translucent_leaves: false,
            diffuse_colour: [
                species.fruit.x as u8,
                species.fruit.y as u8,
                species.fruit.z as u8,
            ],
            diffuse_texture: None,
            normal_texture: None,
            material_text: None,
        });
    }

    materials
}

/// What [`TreeLibrary::prewarm`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prewarmed {
    /// How many trees are there now which weren't.
    pub made: usize,
    /// The names which gave none, and why.
    pub failed: Vec<(String, TreeError)>,
}

/// The trees of one scenery. Each variant is looked for and made once, whatever the number of its trees, and all trees of a species
/// share their materials. The time of the year is that of the day the scenery begins on, and stays.
#[derive(Debug)]
pub struct TreeLibrary {
    made_as: MadeAs,
    cache: Option<TreeCache>,
    trees: HashMap<String, Option<Arc<ResolvedTree>>>,
    materials: HashMap<String, Arc<Vec<TreeMaterial>>>,
}

impl TreeLibrary {
    /// None yet, for a scenery of this time of the year.
    #[must_use]
    pub fn new(made_as: MadeAs, cache: Option<TreeCache>) -> Self {
        Self {
            made_as,
            cache,
            trees: HashMap::new(),
            materials: HashMap::new(),
        }
    }

    /// The tree of this name, made the first time it is asked for. `None` for the name of any other model, and for a tree which
    /// couldn't be made before: why is told once.
    pub fn resolve(
        &mut self,
        name: &str,
        profiles: Option<&(dyn Files + Sync)>,
    ) -> Result<Option<Arc<ResolvedTree>>, TreeError> {
        let Some((name, _)) = variant_named(name) else {
            return Ok(None);
        };
        if !self.trees.contains_key(&name)
            && let Some((_, error)) = self.prewarm(&[&name], profiles).failed.pop()
        {
            return Err(error);
        }
        Ok(self.trees.get(&name).cloned().flatten())
    }

    /// Makes all trees of these names which aren't there yet, on all processors: a scenery names some hundreds of them. Names of other
    /// models are passed over.
    pub fn prewarm(&mut self, names: &[&str], profiles: Option<&(dyn Files + Sync)>) -> Prewarmed {
        let mut done = Prewarmed::default();
        let mut jobs = Vec::new();
        for name in names {
            let Some((name, variant)) = variant_named(name) else {
                continue;
            };
            if self.trees.contains_key(&name) {
                continue;
            }
            // its place is taken, so the name isn't tried again, whatever comes of it
            self.trees.insert(name.clone(), None);
            match species_of(&variant, profiles.map(|files| files as &dyn Files)) {
                Ok((species, warnings)) => jobs.push((name, variant, species, warnings)),
                Err(error) => done.failed.push((name, error)),
            }
        }
        let made_as = self.made_as;
        let mut new_species: Vec<&Species> = Vec::new();
        for (_, _, species, _) in &jobs {
            if !self.materials.contains_key(&species.id)
                && new_species.iter().all(|known| known.id != species.id)
            {
                new_species.push(species);
            }
        }
        let materials: Vec<_> = new_species
            .into_par_iter()
            .map(|species| (species.id.clone(), Arc::new(tree_materials(species, made_as))))
            .collect();
        self.materials.extend(materials);
        let (cache, materials) = (self.cache.as_ref(), &self.materials);
        let trees: Vec<_> = jobs
            .into_par_iter()
            .map(|(name, variant, species, warnings)| {
                let look = Arc::clone(&materials[&species.id]);
                let tree = make_tree(variant, species, warnings, made_as, look, cache);
                (name, Arc::new(tree))
            })
            .collect();
        if let Some(cache) = cache
            && trees.iter().any(|(_, tree)| tree.origin == TreeOrigin::Grown)
        {
            // a file which can't be removed is no reason to keep the trees back
            let _ = cache.tidy();
        }
        done.made = trees.len();
        for (name, tree) in trees {
            self.trees.insert(name, Some(tree));
        }
        done
    }

    /// The trees there are.
    pub fn trees(&self) -> impl Iterator<Item = &Arc<ResolvedTree>> {
        self.trees.values().flatten()
    }

    /// Number of resolved trees currently held in this library.
    #[must_use]
    pub fn len(&self) -> usize {
        self.trees.values().flatten().count()
    }

    /// Whether no resolved trees are currently held in this library.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Forgets everything: another scenery is loaded, maybe at another time of the year.
    pub fn reset(&mut self, made_as: MadeAs) {
        self.made_as = made_as;
        self.trees.clear();
        self.materials.clear();
    }
}
