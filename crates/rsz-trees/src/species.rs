// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treespecies.h, world/trees/treespecies.cpp,
// world/trees/treepool.cpp
//! Tree and shrub species profiles: parameters, text parser, built-ins, and folder lookup.

use std::path::Path;

use rsz_core::glam::IVec3;
use rsz_text::Files;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::builtin::{builtin_species_ids, builtin_species_text};

/// Folder inside game data where custom species profiles live (`data/treegenx/<id>.txt`).
pub const PROFILES_FOLDER: &str = "data/treegenx/";

/// Maximum profile file size read from external sources, bytes.
const MAX_PROFILE_BYTES: usize = 256 * 1024;

/// How the branches of a species are generated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Growth {
    /// Branches grow towards free crown space (broadleaved trees, pine, shrubs).
    #[default]
    Colonisation = 0,
    /// Tiers of branches arranged around a straight trunk (spruce, fir, larch).
    Whorls = 1,
}

/// Overall silhouette of the space a crown fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Crown {
    /// Oval ellipsoid.
    #[default]
    Ellipsoid = 0,
    /// Broad rounded crown.
    Round = 1,
    /// Conical conifer crown.
    Cone = 2,
    /// Narrow column (Lombardy poplar).
    Column = 3,
    /// Flat-topped umbrella (mature Scots pine).
    Umbrella = 4,
    /// Low-reaching weeping crown.
    Weeping = 5,
}

/// Shape of leaves or needle sprays grown on the twigs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Foliage {
    /// Simple oval leaf (birch, beech, plum).
    #[default]
    Oval = 0,
    /// Lobed leaf (oak).
    Lobed = 1,
    /// Palmate leaf (maple, sycamore).
    Palmate = 2,
    /// Heart-shaped leaf (lime, poplar).
    Heart = 3,
    /// Pinnate compound leaf (robinia, ash).
    Pinnate = 4,
    /// Narrow lanceolate leaf (willow).
    Narrow = 5,
    /// Long needles in tufts at shoot ends (pine).
    NeedleTuft = 6,
    /// Short needles all around the shoot (spruce).
    NeedleBrush = 7,
    /// Flat spray of short needles (fir, yew).
    NeedleFlat = 8,
}

impl Foliage {
    /// Whether this foliage consists of needles rather than broad leaves.
    #[must_use]
    pub const fn is_needles(self) -> bool {
        matches!(self, Self::NeedleTuft | Self::NeedleBrush | Self::NeedleFlat)
    }
}

/// Growth, foliage, colour, and seasonal profile of a tree or shrub species.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Species {
    /// Identifier of the species as used in scenery model names.
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Branching strategy.
    pub kind: Growth,
    /// Crown envelope shape.
    pub shape: Crown,
    /// Leaf or needle shape.
    pub leaves: Foliage,

    /// Minimum mature height, metres.
    pub height_min: f32,
    /// Maximum mature height, metres.
    pub height_max: f32,
    /// Minimum number of stems from the ground.
    pub stems_min: i32,
    /// Maximum number of stems from the ground.
    pub stems_max: i32,
    /// Outward lean of multi-stem trunks, `0..=1`.
    pub stem_spread: f32,
    /// Fraction of height below the crown for an open-grown tree.
    pub crown_base: f32,
    /// Crown width relative to tree height.
    pub crown_width: f32,
    /// Trunk base radius relative to tree height.
    pub trunk_radius: f32,
    /// Random trunk wander relative to height.
    pub trunk_wobble: f32,
    /// Overall trunk lean.
    pub trunk_lean: f32,

    /// Attractor count for space colonisation at `height_max`.
    pub attractors: f32,
    /// Attractor influence radius in growth segments.
    pub influence: f32,
    /// Attractor kill radius in growth segments.
    pub kill: f32,
    /// Upward tropism bias.
    pub tropism_up: f32,
    /// Downward droop of outer branches.
    pub droop: f32,
    /// Random directional wander.
    pub wander: f32,
    /// Separate foliage clumps in the crown (`0` for a single mass).
    pub clumps: f32,
    /// Short twigs sprouted at branch tips.
    pub twigs: f32,
    /// Twig length, metres.
    pub twig_length: f32,
    /// Length of hanging shoots at branch ends, metres.
    pub hang: f32,

    /// Vertical spacing between whorl tiers, metres.
    pub whorl_step: f32,
    /// Average branch count per whorl.
    pub whorl_branches: f32,
    /// Branch exit angle from the trunk, degrees.
    pub branch_angle: f32,
    /// Branch sag factor.
    pub branch_droop: f32,
    /// Upward turn at branch tips.
    pub branch_upturn: f32,
    /// Side branches along each tier branch.
    pub side_branches: f32,

    /// Leaf or needle length, metres.
    pub leaf_size: f32,
    /// Leaves per metre of leafy twig.
    pub leaf_density: f32,
    /// Maximum leaf count for the nearest LOD.
    pub leaf_budget: f32,
    /// Maximum branch radius that carries leaves, metres.
    pub twig_radius: f32,

    /// Trunk bark colour, 0..=255 RGB.
    pub bark: IVec3,
    /// Branch and twig colour, 0..=255 RGB (`0 0 0` derives a darker bark colour).
    pub twig: IVec3,
    /// Summer foliage colour, 0..=255 RGB.
    pub leaf_summer: IVec3,
    /// Spring foliage colour, 0..=255 RGB.
    pub leaf_spring: IVec3,
    /// Autumn foliage colour, 0..=255 RGB.
    pub leaf_autumn: IVec3,
    /// Blossom colour, 0..=255 RGB.
    pub flower: IVec3,
    /// Fruit colour, 0..=255 RGB.
    pub fruit: IVec3,
    /// Blossom diameter, metres (`0` disables flowers).
    pub flower_size: f32,
    /// Fruit radius, metres (`0` disables fruits).
    pub fruit_size: f32,

    /// Whether the species keeps green foliage year-round.
    pub evergreen: bool,
    /// Whether dry brown leaves persist through winter (oak, beech, hornbeam).
    pub keeps_dry_leaves: bool,
    /// Day of the year when buds break.
    pub bud_day: f32,
    /// Day of the year when flowering peaks (`0` if none).
    pub flower_day: f32,
    /// Day of the year when full leaf is reached.
    pub full_leaf_day: f32,
    /// Day of the year when fruit ripens (`0` if none).
    pub fruit_day: f32,
    /// Day of the year when autumn colouring begins.
    pub colour_day: f32,
    /// Day of the year when leaf fall finishes.
    pub fall_day: f32,

    /// Relative stiffness against wind (`1.0` nominal).
    pub stiffness: f32,
}

impl Default for Species {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            kind: Growth::Colonisation,
            shape: Crown::Ellipsoid,
            leaves: Foliage::Oval,
            height_min: 10.0,
            height_max: 20.0,
            stems_min: 1,
            stems_max: 1,
            stem_spread: 0.0,
            crown_base: 0.3,
            crown_width: 0.6,
            trunk_radius: 0.02,
            trunk_wobble: 0.03,
            trunk_lean: 0.02,
            attractors: 2500.0,
            influence: 9.0,
            kill: 1.7,
            tropism_up: 0.12,
            droop: 0.0,
            wander: 0.15,
            clumps: 0.0,
            twigs: 2.0,
            twig_length: 0.25,
            hang: 0.0,
            whorl_step: 0.5,
            whorl_branches: 5.0,
            branch_angle: 75.0,
            branch_droop: 0.25,
            branch_upturn: 0.3,
            side_branches: 6.0,
            leaf_size: 0.08,
            leaf_density: 25.0,
            leaf_budget: 14000.0,
            twig_radius: 0.012,
            bark: IVec3::new(95, 85, 75),
            twig: IVec3::ZERO,
            leaf_summer: IVec3::new(70, 100, 45),
            leaf_spring: IVec3::new(110, 150, 60),
            leaf_autumn: IVec3::new(170, 120, 40),
            flower: IVec3::new(240, 240, 235),
            fruit: IVec3::new(160, 40, 40),
            flower_size: 0.0,
            fruit_size: 0.0,
            evergreen: false,
            keeps_dry_leaves: false,
            bud_day: 110.0,
            flower_day: 0.0,
            full_leaf_day: 140.0,
            fruit_day: 0.0,
            colour_day: 275.0,
            fall_day: 300.0,
            stiffness: 1.0,
        }
    }
}

/// A profile without an `id`, the one thing it can't do without.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("the profile has no id")]
pub struct SpeciesParseError {
    /// The faults of its lines, as in [`ParsedSpecies::warnings`].
    pub warnings: Vec<String>,
}

/// Result of parsing a species profile with any non-fatal line warnings.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedSpecies {
    /// The parsed species profile.
    pub species: Species,
    /// Non-fatal warnings reported while parsing (skipped lines, clamped numbers, reordered days).
    pub warnings: Vec<String>,
}

const HEIGHT_LEAST: f32 = 0.3;
const HEIGHT_MOST: f32 = 80.0;
const STEMS_MOST: i32 = 12;

fn words_of(line: &str) -> Vec<&str> {
    let bytes = line.as_bytes();
    let mut words = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let ch = bytes[pos];
        if ch == b' ' || ch == b'\t' || ch == b'\r' {
            pos += 1;
            continue;
        }
        if ch == b'#' {
            break;
        }
        if ch == b'"' {
            let start = pos + 1;
            let stop = bytes[start..]
                .iter()
                .position(|&b| b == b'"')
                .map_or(bytes.len(), |off| start + off);
            words.push(&line[start..stop]);
            pos = if stop < bytes.len() { stop + 1 } else { bytes.len() };
            continue;
        }
        let stop = bytes[pos..]
            .iter()
            .position(|&b| matches!(b, b' ' | b'\t' | b'\r' | b'#'))
            .map_or(bytes.len(), |off| pos + off);
        words.push(&line[pos..stop]);
        pos = stop;
    }
    words
}

/// Parses a finite `f32` matching `std::from_chars` (no leading/trailing whitespace or `+` sign).
fn parse_f32(word: &str) -> Option<f32> {
    if word.is_empty() || word.starts_with('+') || word.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let value: f32 = word.parse().ok()?;
    value.is_finite().then_some(value)
}

/// Parses an `i32` matching `std::from_chars` (no leading `+` or whitespace).
fn parse_i32(word: &str) -> Option<i32> {
    if word.is_empty() || word.starts_with('+') || word.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    word.parse().ok()
}

/// A number as `std::format("{}")` of C++ writes it: the shortest digits which read back the same, in the shorter of the
/// plain and the scientific form, plain when both are as long.
pub(crate) fn format_cpp_f32(value: f32) -> String {
    let plain = format!("{value}");
    let short = format!("{value:e}");
    let Some((digits, exponent)) = short.split_once('e') else {
        return plain;
    };
    let power: i32 = exponent.parse().unwrap_or(0);
    let sign = if power < 0 { '-' } else { '+' };
    let scientific = format!("{digits}e{sign}{:02}", power.unsigned_abs());
    if scientific.len() < plain.len() {
        scientific
    } else {
        plain
    }
}

struct LineResult {
    fault: Option<String>,
    brought: Vec<String>,
}

impl LineResult {
    fn ok() -> Self {
        Self {
            fault: None,
            brought: Vec::new(),
        }
    }

    fn fault(msg: impl Into<String>) -> Self {
        Self {
            fault: Some(msg.into()),
            brought: Vec::new(),
        }
    }
}

fn within_f32(key: &str, value: f32, least: f32, most: f32, brought: &mut Vec<String>) -> f32 {
    let kept = value.clamp(least, most);
    if kept != value {
        brought.push(format!(
            "{key} {} is out of {}..{}, taken as {}",
            format_cpp_f32(value),
            format_cpp_f32(least),
            format_cpp_f32(most),
            format_cpp_f32(kept),
        ));
    }
    kept
}

fn within_i32(key: &str, value: i32, least: i32, most: i32, brought: &mut Vec<String>) -> i32 {
    let kept = value.clamp(least, most);
    if kept != value {
        brought.push(format!(
            "{key} {value} is out of {least}..{most}, taken as {kept}"
        ));
    }
    kept
}

fn number_field<'a>(species: &'a mut Species, key: &str) -> Option<(&'a mut f32, f32, f32)> {
    Some(match key {
        "stem_spread" => (&mut species.stem_spread, 0.0, 1.0),
        "crown_base" => (&mut species.crown_base, 0.0, 0.95),
        "crown_width" => (&mut species.crown_width, 0.05, 3.0),
        "trunk_radius" => (&mut species.trunk_radius, 0.002, 0.2),
        "trunk_wobble" => (&mut species.trunk_wobble, 0.0, 0.5),
        "trunk_lean" => (&mut species.trunk_lean, 0.0, 0.5),
        "attractors" => (&mut species.attractors, 50.0, 20000.0),
        "influence" => (&mut species.influence, 1.0, 40.0),
        "kill" => (&mut species.kill, 0.2, 20.0),
        "tropism_up" => (&mut species.tropism_up, -1.0, 1.0),
        "droop" => (&mut species.droop, 0.0, 2.0),
        "wander" => (&mut species.wander, 0.0, 1.0),
        "clumps" => (&mut species.clumps, 0.0, 12.0),
        "twigs" => (&mut species.twigs, 0.0, 12.0),
        "twig_length" => (&mut species.twig_length, 0.02, 3.0),
        "hang" => (&mut species.hang, 0.0, 10.0),
        "whorl_step" => (&mut species.whorl_step, 0.05, 5.0),
        "whorl_branches" => (&mut species.whorl_branches, 1.0, 16.0),
        "branch_angle" => (&mut species.branch_angle, 5.0, 175.0),
        "branch_droop" => (&mut species.branch_droop, -1.0, 2.0),
        "branch_upturn" => (&mut species.branch_upturn, -1.0, 2.0),
        "side_branches" => (&mut species.side_branches, 0.0, 40.0),
        "leaf_size" => (&mut species.leaf_size, 0.005, 1.0),
        "leaf_density" => (&mut species.leaf_density, 0.1, 400.0),
        "leaf_budget" => (&mut species.leaf_budget, 100.0, 60000.0),
        "twig_radius" => (&mut species.twig_radius, 0.001, 0.2),
        "flower_size" => (&mut species.flower_size, 0.0, 0.5),
        "fruit_size" => (&mut species.fruit_size, 0.0, 0.5),
        "bud_day" => (&mut species.bud_day, 1.0, 366.0),
        "flower_day" => (&mut species.flower_day, 0.0, 366.0),
        "full_leaf_day" => (&mut species.full_leaf_day, 1.0, 366.0),
        "fruit_day" => (&mut species.fruit_day, 0.0, 366.0),
        "colour_day" => (&mut species.colour_day, 1.0, 366.0),
        "fall_day" => (&mut species.fall_day, 1.0, 366.0),
        "stiffness" => (&mut species.stiffness, 0.2, 5.0),
        _ => return None,
    })
}

fn colour_field<'a>(species: &'a mut Species, key: &str) -> Option<&'a mut IVec3> {
    Some(match key {
        "bark" => &mut species.bark,
        "twig" => &mut species.twig,
        "leaf_summer" => &mut species.leaf_summer,
        "leaf_spring" => &mut species.leaf_spring,
        "leaf_autumn" => &mut species.leaf_autumn,
        "flower" => &mut species.flower,
        "fruit" => &mut species.fruit,
        _ => return None,
    })
}

fn flag_field<'a>(species: &'a mut Species, key: &str) -> Option<&'a mut bool> {
    Some(match key {
        "evergreen" => &mut species.evergreen,
        "keeps_dry_leaves" => &mut species.keeps_dry_leaves,
        _ => return None,
    })
}

fn read_line(words: &[&str], species: &mut Species) -> LineResult {
    let key = words[0];
    let count = words.len() - 1;
    match key {
        "id" | "name" => {
            if count != 1 {
                return LineResult::fault(format!("{key} takes one word"));
            }
            if key == "id" {
                species.id = words[1].to_owned();
            } else {
                species.name = words[1].to_owned();
            }
            LineResult::ok()
        }
        "growth" => {
            if count != 1 {
                return LineResult::fault("growth is colonisation or whorls");
            }
            species.kind = match words[1] {
                "colonisation" => Growth::Colonisation,
                "whorls" => Growth::Whorls,
                _ => return LineResult::fault("growth is colonisation or whorls"),
            };
            LineResult::ok()
        }
        "crown" => {
            if count != 1 {
                return LineResult::fault("unknown crown");
            }
            species.shape = match words[1] {
                "ellipsoid" => Crown::Ellipsoid,
                "round" => Crown::Round,
                "cone" => Crown::Cone,
                "column" => Crown::Column,
                "umbrella" => Crown::Umbrella,
                "weeping" => Crown::Weeping,
                _ => return LineResult::fault("unknown crown"),
            };
            LineResult::ok()
        }
        "leaves" => {
            if count != 1 {
                return LineResult::fault("unknown leaves");
            }
            species.leaves = match words[1] {
                "oval" => Foliage::Oval,
                "lobed" => Foliage::Lobed,
                "palmate" => Foliage::Palmate,
                "heart" => Foliage::Heart,
                "pinnate" => Foliage::Pinnate,
                "narrow" => Foliage::Narrow,
                "needle_tuft" => Foliage::NeedleTuft,
                "needle_brush" => Foliage::NeedleBrush,
                "needle_flat" => Foliage::NeedleFlat,
                _ => return LineResult::fault("unknown leaves"),
            };
            LineResult::ok()
        }
        "height" => {
            let (Some(mut least), Some(mut most)) = (
                (count == 2).then(|| parse_f32(words[1])).flatten(),
                (count == 2).then(|| parse_f32(words[2])).flatten(),
            ) else {
                return LineResult::fault("height takes the least and the most, metres");
            };
            let mut result = LineResult::ok();
            if least > most {
                result.brought.push(format!(
                    "height {} {} has the most first, taken as {} {}",
                    format_cpp_f32(least),
                    format_cpp_f32(most),
                    format_cpp_f32(most),
                    format_cpp_f32(least),
                ));
                std::mem::swap(&mut least, &mut most);
            }
            species.height_min = within_f32("height", least, HEIGHT_LEAST, HEIGHT_MOST, &mut result.brought);
            species.height_max = within_f32("height", most, HEIGHT_LEAST, HEIGHT_MOST, &mut result.brought);
            result
        }
        "stems" => {
            let (Some(least), Some(most)) = (
                (count == 2).then(|| parse_i32(words[1])).flatten(),
                (count == 2).then(|| parse_i32(words[2])).flatten(),
            ) else {
                return LineResult::fault("stems takes the least and the most, 1..12");
            };
            let mut result = LineResult::ok();
            species.stems_min = within_i32("stems", least, 1, STEMS_MOST, &mut result.brought);
            species.stems_max = within_i32("stems", most, 1, STEMS_MOST, &mut result.brought);
            if species.stems_min > species.stems_max {
                result.brought.push(format!(
                    "stems {} {} has the most first, taken as {} {}",
                    species.stems_min, species.stems_max, species.stems_max, species.stems_max
                ));
                species.stems_min = species.stems_max;
            }
            result
        }
        _ => {
            if let Some((field, least, most)) = number_field(species, key) {
                let Some(value) = (count == 1).then(|| parse_f32(words[1])).flatten() else {
                    return LineResult::fault(format!("{key} takes one number"));
                };
                let mut result = LineResult::ok();
                *field = within_f32(key, value, least, most, &mut result.brought);
                return result;
            }
            if let Some(field) = colour_field(species, key) {
                let (Some(r), Some(g), Some(b)) = (
                    (count == 3).then(|| parse_i32(words[1])).flatten(),
                    (count == 3).then(|| parse_i32(words[2])).flatten(),
                    (count == 3).then(|| parse_i32(words[3])).flatten(),
                ) else {
                    return LineResult::fault(format!("{key} takes red, green and blue"));
                };
                let mut result = LineResult::ok();
                let r = within_i32(key, r, 0, 255, &mut result.brought);
                let g = within_i32(key, g, 0, 255, &mut result.brought);
                let b = within_i32(key, b, 0, 255, &mut result.brought);
                *field = IVec3::new(r, g, b);
                return result;
            }
            if let Some(field) = flag_field(species, key) {
                let Some(value) = (count == 1).then(|| parse_i32(words[1])).flatten() else {
                    return LineResult::fault(format!("{key} takes 0 or 1"));
                };
                *field = value != 0;
                return LineResult::ok();
            }
            LineResult::fault(format!("unknown key {key}"))
        }
    }
}

fn order_days(species: &mut Species, warnings: &mut Vec<String>) {
    let mut follow = |key: &str, day: &mut f32, after: &str, least: f32| {
        if *day >= least {
            return;
        }
        warnings.push(format!(
            "{key} {} is before {after} {}, taken as {}",
            format_cpp_f32(*day),
            format_cpp_f32(least),
            format_cpp_f32(least),
        ));
        *day = least;
    };
    let bud = species.bud_day;
    follow("full_leaf_day", &mut species.full_leaf_day, "bud_day", bud);
    let full = species.full_leaf_day;
    follow("colour_day", &mut species.colour_day, "full_leaf_day", full);
    let colour = species.colour_day;
    follow("fall_day", &mut species.fall_day, "colour_day", colour);
}

/// Parses a species profile from text.
///
/// Faulty lines are skipped and out-of-range numbers are clamped to safe bounds, with each adjustment recorded in
/// [`ParsedSpecies::warnings`]. Only a profile without an `id` fails.
pub fn parse_species(text: &str) -> Result<ParsedSpecies, SpeciesParseError> {
    let mut species = Species::default();
    let mut warnings = Vec::new();
    let mut rest = text;
    let mut line_number = 0_usize;
    while !rest.is_empty() {
        line_number += 1;
        let (line, next) = match rest.find('\n') {
            Some(end) => (&rest[..end], &rest[end + 1..]),
            None => (rest, ""),
        };
        rest = next;
        let words = words_of(line);
        if words.is_empty() {
            continue;
        }
        let read = read_line(&words, &mut species);
        if let Some(fault) = read.fault {
            warnings.push(format!("line {line_number}: {fault}, the line is left out"));
        }
        for brought in read.brought {
            warnings.push(format!("line {line_number}: {brought}"));
        }
    }
    if species.id.is_empty() {
        return Err(SpeciesParseError { warnings });
    }
    if species.name.is_empty() {
        species.name = species.id.clone();
    }
    order_days(&mut species, &mut warnings);
    Ok(ParsedSpecies { species, warnings })
}

/// Returns the ids of all built-in species.
#[must_use]
pub fn builtin_species() -> Vec<&'static str> {
    builtin_species_ids()
}

/// Parses and returns a built-in species by id, or `None` if unknown.
#[must_use]
pub fn builtin_species_by_id(id: &str) -> Option<Species> {
    let text = builtin_species_text(id)?;
    parse_species(text).ok().map(|parsed| parsed.species)
}

/// Looks up a species by id, trying `<profiles>/<id>.txt` on disk first and falling back to built-ins.
///
/// Any warnings from reading a profile file (including a file missing an `id`) are appended to `warnings`.
#[must_use]
pub fn species_named_in_dir(
    id: &str,
    profiles_dir: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Option<Species> {
    if let Some(dir) = profiles_dir
        && !dir.as_os_str().is_empty()
        && is_safe_species_id(id)
    {
        let path = dir.join(format!("{id}.txt"));
        if let Ok(bytes) = read_limited_file(&path, MAX_PROFILE_BYTES) {
            let text = String::from_utf8_lossy(&bytes);
            let display = path.to_string_lossy().replace('\\', "/");
            if let Some(species) = read_profile_text(id, &display, &text, warnings) {
                return Some(species);
            }
        }
    }
    builtin_species_by_id(id)
}

/// Looks up a species by id through [`rsz_text::Files`] (`data/treegenx/<id>.txt`), falling back to built-ins.
#[must_use]
pub fn species_named_in_files(
    id: &str,
    files: Option<&dyn Files>,
    warnings: &mut Vec<String>,
) -> Option<Species> {
    if let Some(files) = files
        && is_safe_species_id(id)
    {
        let path = format!("{PROFILES_FOLDER}{id}.txt");
        if let Ok(bytes) = files.open(&path) {
            let slice = bytes.as_slice();
            let capped = &slice[..slice.len().min(MAX_PROFILE_BYTES)];
            let text = String::from_utf8_lossy(capped);
            if let Some(species) = read_profile_text(id, &path, &text, warnings) {
                return Some(species);
            }
        }
    }
    builtin_species_by_id(id)
}

fn read_profile_text(
    id: &str,
    display_path: &str,
    text: &str,
    warnings: &mut Vec<String>,
) -> Option<Species> {
    match parse_species(text) {
        Ok(mut parsed) => {
            for warning in parsed.warnings {
                warnings.push(format!("{display_path}: {warning}"));
            }
            // The file defines the species it is named after, whatever id line it wrote.
            parsed.species.id = id.to_owned();
            Some(parsed.species)
        }
        Err(error) => {
            for warning in &error.warnings {
                warnings.push(format!("{display_path}: {warning}"));
            }
            warnings.push(format!(
                "{display_path}: {error}, the species is taken as the game knows it"
            ));
            None
        }
    }
}

fn is_safe_species_id(id: &str) -> bool {
    // a colon would name another drive, or a stream of a file
    !id.is_empty() && !id.contains(['/', '\\', ':', '\0']) && !id.contains("..")
}

fn read_limited_file(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    file.take(limit as u64).read_to_end(&mut bytes)?;
    Ok(bytes)
}
