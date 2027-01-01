// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treeclassic.h, world/trees/treeclassic.cpp
//! Recognition of classic flat/crossed-quad scenery trees and optional replacement with generated TreeGenX variants.

use serde::{Deserialize, Serialize};

use crate::pool::{Placement, PoolSettings, place};
use crate::skeleton::Form;

/// Exact 81-entry classic texture table matching `world/trees/treeclassic.cpp`.
const CLASSIC_TEXTURES: [(&str, &str); 81] = [
    ("l61_plants/drzewo1024a", "brzoza_brodawkowata"),
    ("l61_plants/drzewo1024b", "klon_zwyczajny"),
    ("l61_plants/drzewo1024c", "buk_zwyczajny"),
    ("l61_plants/drzewo1024d", "lipa_drobnolistna"),
    ("l61_plants/drzewo1024e", "grab_pospolity"),
    ("l61_plants/drzewo1024f", "topola_czarna"),
    ("l61_plants/drzewo1024g", "dab_szypulkowy"),
    ("l61_plants/drzewo1024h", "robinia_akacjowa"),
    ("l61_plants/drzewo1024i", "olsza_czarna"),
    ("l61_plants/drzewo1024j", "sosna_zwyczajna"),
    ("l61_plants/drzewo1024k", "sosna_zwyczajna"),
    ("l61_plants/drzewo1024l", "topola_czarna"),
    ("l61_plants/drzewo1024m", "lipa_drobnolistna"),
    ("l61_plants/drzewo1024n", "sosna_zwyczajna"),
    ("l61_plants/drzewo1024o", "swierk_pospolity"),
    ("l61_plants/drzewo1024p", "swierk_pospolity"),
    ("l61_plants/drzewo1024q", "brzoza_brodawkowata"),
    ("l61_plants/drzewo1024r", "wierzba_placzaca"),
    ("l61_plants/drzewo1024s", "grab_pospolity"),
    ("l61_plants/drzewo1024t", "brzoza_brodawkowata"),
    ("l61_plants/drzewo1024u", "brzoza_brodawkowata"),
    ("l61_plants/drzewo1024v", "olsza_czarna"),
    ("l61_plants/drzewo1024w", "sosna_zwyczajna"),
    ("l61_plants/drzewo1024x", "klon_zwyczajny"),
    ("l61_plants/drzewo1024y", "swierk_pospolity"),
    ("l61_plants/drzewo5", "brzoza_brodawkowata"),
    ("l61_plants/drzewo512a", "topola_wloska"),
    ("l61_plants/drzewo512b", "swierk_pospolity"),
    ("l61_plants/drzewo512c", "swierk_pospolity"),
    ("l61_plants/drzewo512d", "swierk_pospolity"),
    ("l61_plants/drzewo512e", "swierk_pospolity"),
    ("l61_plants/drzewo512f", "wierzba_placzaca"),
    ("l61_plants/drzewo512g", "olsza_czarna"),
    ("l61_plants/drzewo512h", "sosna_zwyczajna"),
    ("l61_plants/drzewo512i", "sosna_zwyczajna"),
    ("l61_plants/drzewo512j", "sosna_zwyczajna"),
    ("l61_plants/drzewo512k", "dab_szypulkowy"),
    ("l61_plants/drzewo512l", "olsza_czarna"),
    ("l61_plants/drzewo512m", "brzoza_brodawkowata"),
    ("l61_plants/drzewo512n", "sosna_zwyczajna"),
    ("l61_plants/drzewo512o", "sosna_zwyczajna"),
    ("l61_plants/drzewo512p", "sosna_zwyczajna"),
    ("l61_plants/drzewo512q", "sosna_zwyczajna"),
    ("l61_plants/drzewo512r", "topola_wloska"),
    ("l61_plants/krzak3", "tarnina"),
    ("l61_plants/krzak4", "mirabelka"),
    ("l61_plants/krzak512a", "tarnina"),
    ("l61_plants/krzak512b", "tarnina"),
    ("l61_plants/sosna4", "sosna_zwyczajna"),
    ("l61_plants/sosna5", "sosna_zwyczajna"),
    ("l61_plants/sosna7", "sosna_zwyczajna"),
    ("l61_plants/sosna8", "sosna_zwyczajna"),
    ("plants/krzak1", "mirabelka"),
    ("plants/krzak_1", "tarnina"),
    ("plants/rozi_krzew_1", "tarnina"),
    ("plants/rozi_krzew_11", "mirabelka"),
    ("plants/rozi_krzew_3", "tarnina"),
    ("plants/rozi_krzew_4", "mirabelka"),
    ("plants/rozi_krzew_5", "tarnina"),
    ("plants/rozi_krzew_6", "mirabelka"),
    ("plants/rozi_krzew_7", "tarnina"),
    ("plants/rozi_krzew_9", "mirabelka"),
    ("plants/tree2", "klon_zwyczajny"),
    ("plants/tree4", "grab_pospolity"),
    ("zima/plants/buk1", "buk_zwyczajny"),
    ("zima/plants/dab1", "dab_szypulkowy"),
    ("zima/plants/drzewo1", "swierk_pospolity"),
    ("zima/plants/drzewo5", "buk_zwyczajny"),
    ("zima/plants/drzewo_2", "lipa_drobnolistna"),
    ("zima/plants/drzewo_9", "swierk_pospolity"),
    ("zima/plants/jesion1", "klon_zwyczajny"),
    ("zima/plants/krzaczekleszcz1", "tarnina"),
    ("trees/pine_m_01", "sosna_zwyczajna"),
    ("trees/rose_s_01", "tarnina"),
    ("trees/spruce_s_01", "swierk_pospolity"),
    // Dead trunks, forest strips, grass, reeds, and crops remain unchanged.
    ("l61_plants/drzewo512dead1", ""),
    ("l61_plants/drzewo512dead2", ""),
    ("drzewa-las2_v2", ""),
    ("plants/trava3", ""),
    ("plants/nawloc", ""),
    ("rzepak", ""),
];

const CLASSIC_WORDS: [(&str, &str); 16] = [
    ("sosn", "sosna_zwyczajna"),
    ("swierk", "swierk_pospolity"),
    ("jodl", "swierk_pospolity"),
    ("brzoz", "brzoza_brodawkowata"),
    ("dab", "dab_szypulkowy"),
    ("buk", "buk_zwyczajny"),
    ("jesion", "klon_zwyczajny"),
    ("klon", "klon_zwyczajny"),
    ("lip", "lipa_drobnolistna"),
    ("topol", "topola_czarna"),
    ("wierzb", "wierzba_placzaca"),
    ("olsz", "olsza_czarna"),
    ("grab", "grab_pospolity"),
    ("spruce", "swierk_pospolity"),
    ("pine", "sosna_zwyczajna"),
    ("birch", "brzoza_brodawkowata"),
];

const BROADLEAVED: [&str; 7] = [
    "dab_szypulkowy",
    "klon_zwyczajny",
    "lipa_drobnolistna",
    "grab_pospolity",
    "buk_zwyczajny",
    "olsza_czarna",
    "brzoza_brodawkowata",
];

const SHRUBS: [&str; 2] = ["tarnina", "mirabelka"];

/// Options controlling automatic replacement of classic flat trees with generated trees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ClassicTreeOptions {
    /// Whether classic tree replacement is enabled (`false` by default, matching `treegenx.classic`).
    pub enabled: bool,
    /// Pool settings used when selecting a replacement variant.
    pub pool: PoolSettings,
}

/// Generated TreeGenX tree standing in for a classic flat scenery tree model.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClassicReplacement {
    /// Species chosen for the classic tree.
    pub species: &'static str,
    /// Pool placement (variant, scale, yaw).
    pub placement: Placement,
}

fn text_hash(text: &str, mut hash: u32) -> u32 {
    for byte in text.bytes() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(16_777_619);
    }
    hash
}

fn lowered(name: &str) -> String {
    name.chars()
        .map(|c| if c == '\\' { '/' } else { c.to_ascii_lowercase() })
        .collect()
}

fn texture_key(texture: &str) -> String {
    let mut key = lowered(texture);
    if let Some(dot) = key.rfind('.')
        && !key[dot..].contains('/')
    {
        key.truncate(dot);
    }
    key
}

fn file_key(file: &str) -> String {
    let key = lowered(file);
    match key.rfind('/') {
        Some(slash) => key[slash + 1..].to_owned(),
        None => key,
    }
}

fn parse_number(text: &str) -> Option<f32> {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    // Match C++ std::istringstream::operator>>(float): reads the leading float token if present.
    let mut end = 0;
    let bytes = trimmed.as_bytes();
    if end < bytes.len() && matches!(bytes[end], b'+' | b'-') {
        end += 1;
    }
    let mut digits = false;
    while end < bytes.len() && bytes[end].is_ascii_digit() {
        end += 1;
        digits = true;
    }
    if end < bytes.len() && bytes[end] == b'.' {
        end += 1;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
            digits = true;
        }
    }
    if !digits {
        return None;
    }
    if end < bytes.len() && matches!(bytes[end], b'e' | b'E') {
        let save = end;
        end += 1;
        if end < bytes.len() && matches!(bytes[end], b'+' | b'-') {
            end += 1;
        }
        let exp_start = end;
        while end < bytes.len() && bytes[end].is_ascii_digit() {
            end += 1;
        }
        if end == exp_start {
            end = save;
        }
    }
    trimmed[..end]
        .parse()
        .ok()
        .filter(|value: &f32| value.is_finite())
}

/// Identifies the TreeGenX species standing for a classic tree texture, or `None` for non-trees (grass, reeds, dead
/// trunks, forest strips).
#[must_use]
pub fn classic_species(texture: &str) -> Option<&'static str> {
    let key = texture_key(texture);
    if let Some(&(_, species)) = CLASSIC_TEXTURES.iter().find(|&&(k, _)| k == key) {
        return (!species.is_empty()).then_some(species);
    }
    let name = match key.rfind('/') {
        Some(slash) => &key[slash + 1..],
        None => &key,
    };
    if let Some(&(_, species)) = CLASSIC_WORDS.iter().find(|&&(word, _)| name.contains(word)) {
        return Some(species);
    }
    let hash = text_hash(&key, 2_166_136_261) as usize;
    if name.contains("krza") || name.contains("krzew") || name.contains("bush") || name.contains("rose") {
        return Some(SHRUBS[hash % SHRUBS.len()]);
    }
    if name.contains("drzew") || name.contains("tree") {
        return Some(BROADLEAVED[hash % BROADLEAVED.len()]);
    }
    None
}

/// The tree standing for a `tree.inc` / `treesmall.inc` / `treebig.inc` include, with its turn about the vertical in degrees, 0 to 360;
/// `None` for any other include, a texture which shows no tree, and a height or a turn which can't be read.
///
/// The parameters are those of the include: the texture, x, y, z, the turn and the height.
#[must_use]
pub fn classic_placement(
    file: &str,
    parameters: &[String],
    settings: &PoolSettings,
) -> Option<(Placement, f32)> {
    let [texture, x, _, z, turn, height, ..] = parameters else {
        return None;
    };
    if !is_classic_include(file) {
        return None;
    }
    let species = classic_species(texture)?;
    let turn = parse_number(turn)?;
    let height = parse_number(height).filter(|height| *height > 0.0)?;
    let seed = text_hash(z, text_hash(" ", text_hash(x, 2_166_136_261)));
    let placed = place(species, height, Form::Open, seed, settings);
    let turn = (turn + placed.yaw) % 360.0;
    Some((placed, turn))
}

/// Whether a file is one of the three the old flat trees are included with, in whatever folder.
#[must_use]
pub fn is_classic_include(file: &str) -> bool {
    matches!(
        file_key(file).as_str(),
        "tree.inc" | "treesmall.inc" | "treebig.inc"
    )
}

/// How far the trees of such a file are seen, metres, as a scenery writes it: -1 is any distance.
#[must_use]
pub fn classic_range(file: &str) -> &'static str {
    if file_key(file) == "treesmall.inc" {
        "300"
    } else {
        "-1"
    }
}

/// Returns the `node ... endmodel` text replacing a `tree.inc` / `treesmall.inc` / `treebig.inc` include, or `None`
/// for any other include or non-tree texture.
#[must_use]
pub fn classic_tree_node(file: &str, parameters: &[String], settings: &PoolSettings) -> Option<String> {
    let (placed, yaw) = classic_placement(file, parameters, settings)?;
    let range = classic_range(file);
    Some(format!(
        "node {range} 0 none model 0 0 0 {yaw:.1} {} none scale {:.3} {:.3} {:.3} endmodel",
        placed.model.model(),
        placed.scale.x,
        placed.scale.y,
        placed.scale.z
    ))
}

/// Returns the full `origin ... endorigin` scenery text replacing a classic tree include, preserving scenery state.
#[must_use]
pub fn classic_tree_text(file: &str, parameters: &[String], settings: &PoolSettings) -> Option<String> {
    let node = classic_tree_node(file, parameters, settings)?;
    Some(format!(
        "origin {} {} {}\nrotate 0 0 0\n{node}\nrotate 0 0 0\nendorigin\n",
        parameters[1], parameters[2], parameters[3]
    ))
}

/// The generated tree drawn in place of an old flat one placed as a model: `tree.t3d` or `tree_small.t3d`, which are crossed pictures too.
/// `texture` is the skin of the node, `height_scale` the vertical scale in effect for it; its place `x`, `z` picks the variant. The turn of the
/// placement goes on top of that of the node. `None` for another model and for a texture which shows no tree.
#[must_use]
pub fn classic_model_tree(
    model: &str,
    texture: &str,
    height_scale: f32,
    [x, z]: [f64; 2],
    settings: &PoolSettings,
) -> Option<Placement> {
    let key = texture_key(model);
    // the heights of the pictures of the two models, metres
    let pictures = match key.strip_prefix("models/").unwrap_or(&key) {
        "tree" => 14.9054_f32,
        "tree_small" => 5.04492,
        _ => return None,
    };
    let height = pictures * height_scale;
    if !height.is_finite() || height <= 0.0 {
        return None;
    }
    let species = classic_species(texture)?;
    // to a centimetre: the same tree gets the same variant however its place was read
    let seed = text_hash(&format!("{x:.2} {z:.2}"), 2_166_136_261);
    Some(place(species, height, Form::Open, seed, settings))
}

/// The species a model of a scenery shows on flat pictures, by its name and materials; `None` for a model which isn't such a tree.
///
/// The original replaces only the three includes ([`classic_tree_node`]), where everything is a plant and a word in the name of the
/// texture is enough. A model can be anything, as the station of Dąbrowa on its own texture, so here every material has to be one of the
/// known pictures of trees.
#[must_use]
pub fn classic_species_for_model(model_name: &str, materials: &[&str]) -> Option<&'static str> {
    if crate::pool::is_tree_model(model_name) {
        return None;
    }
    let known = |material: &&str| {
        let key = texture_key(material);
        let key = key.strip_prefix("textures/").unwrap_or(&key);
        let (_, species) = CLASSIC_TEXTURES.iter().find(|(texture, _)| *texture == key)?;
        (!species.is_empty()).then_some(*species)
    };
    let species: Option<Vec<_>> = materials.iter().map(known).collect();
    species?.first().copied()
}

/// Decides which generated TreeGenX tree replaces a classic scenery model and its materials.
///
/// Off by default (`options.enabled == false` always returns `None`), matching MaSzyna's `treegenx.classic`.
#[must_use]
pub fn replace_classic_model(
    model_name: &str,
    materials: &[&str],
    height: f32,
    seed: u32,
    options: &ClassicTreeOptions,
) -> Option<ClassicReplacement> {
    if !options.enabled || !height.is_finite() || height <= 0.0 {
        return None;
    }
    let species = classic_species_for_model(model_name, materials)?;
    let placement = place(species, height, Form::Open, seed, &options.pool);
    Some(ClassicReplacement { species, placement })
}
