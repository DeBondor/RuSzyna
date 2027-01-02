// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeskeleton.cpp, world/trees/treemesh.cpp, world/trees/treespecies.cpp and the others there, model/TreeGenXModels.cpp
//! The trees of TreeGenX: grown from the profile of a species, a seed and a height, the same on every machine.
//!
//! [`resolve_tree_model`] goes from the name a scenery uses to what is to be drawn, [`TreeLibrary`] does so for a whole scenery, and
//! [`replace_classic_model`] says which tree stands for an old flat one. The steps under them: [`species`], [`skeleton`], [`mesh`],
//! [`texture`], [`export`]. Nothing here draws.
//!
//! ```
//! use rsz_trees::{MadeAs, Season, resolve_tree_model};
//!
//! let tree = resolve_tree_model("treegenx/dab_szypulkowy_h14_o_v2", MadeAs::default(), None, None)?
//!     .expect("valid TreeGenX variant");
//! assert_eq!(tree.levels.len(), rsz_trees::LEVELS);
//! assert!(tree.sway_reach > 0.0);
//! assert!(tree.culled_bounds.max.y > tree.bounds.max.y);
//! # Ok::<(), rsz_trees::TreeError>(())
//! ```

pub mod builtin;
pub mod cache;
pub mod classic;
pub mod export;
pub mod habitat;
pub mod impostor;
pub mod math;
pub mod mesh;
pub mod pool;
pub mod resolve;
pub mod skeleton;
pub mod species;
pub mod stock;
pub mod sway;
pub mod texture;

pub use builtin::{builtin_species_ids, builtin_species_text};
pub use cache::{CacheError, DEFAULT_MAX_BYTES, TreeCache, UserDirFiles};
pub use classic::{
    ClassicReplacement, ClassicTreeOptions, classic_model_tree, classic_placement, classic_range,
    classic_species, classic_species_for_model, classic_tree_node, classic_tree_text, is_classic_include,
    replace_classic_model,
};
pub use export::{
    ExportSettings, LEAF_SHADES, SHAPED_LEAVES_END, Season, SeasonLook, bark_material_text, build_model,
    darker_shade, export_e3d, look_of, seen_from_both_sides, twig_colour, write_t3d, write_textures,
};
pub use habitat::{
    Context, Cover, ForestRecord, LeafKind, MixEntry, MixReadError, Mixes, Nearness, SETTINGS_COUNT, Setting,
    choose, choose_from, read_forest_answer, setting_name, setting_of, setting_of_name, species_of_code,
};
pub use impostor::{Impostor, ImpostorImage, build_impostor};
pub use math::{TreeRng, cosine, hash_bytes, hash_text, lerp, radians, sine, square_to, turned, unit};
pub use mesh::{LEAF_MARK, LEVELS, MeshPart, PartKind, TreeMesh, Vertex, build_mesh};
pub use pool::{
    GENERATOR_VERSION, LOD_FADE_WIDTH, LOD_REFERENCE_HEIGHT, MadeAs, OCCLUSION_LEVEL, POOL_DISTANCES,
    POOL_FOLDER, Placement, PoolSettings, SessionModels, TreeOptions, Variant, class_height, instance_of,
    is_tree, is_tree_model, level_distance, lod_fade, made_folder, parse_variant, place, season_name,
    season_named, season_of, shadow_square_distance, translucent_leaves, two_sided_submodel,
    variant_distances, variant_of, write_variant,
};
pub use resolve::{
    Prewarmed, ResolvedTree, TreeError, TreeLevel, TreeLibrary, TreeMaterial, TreeMaterialKind, TreeOrigin,
    resolve_tree_model, tree_materials,
};
pub use skeleton::{BONES_MOST, Bone, Chain, Form, Instance, Node, Skeleton, grow};
pub use species::{
    Crown, Foliage, Growth, PROFILES_FOLDER, ParsedSpecies, Species, SpeciesParseError, builtin_species,
    builtin_species_by_id, parse_species, species_named_in_dir, species_named_in_files,
};
pub use stock::{StockReport, TreeStock};
pub use sway::{
    GUST_PERIOD, SWAY_BEND_MOST, SWAY_FLUTTER_MOST, SWAY_PERIOD, branch_of, branch_sway, model_sway_reach,
    sway_of, sway_reach, sway_shift, tree_leaf, tree_tint, wind_gust, wind_gust_carried,
};
pub use texture::{
    BarkLook, Image, bark_image, bark_normals, leaf_atlas, leaf_image, look_of_bark, texture_name, write_tga,
};
