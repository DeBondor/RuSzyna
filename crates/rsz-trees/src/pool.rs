// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treepool.h, world/trees/treepool.cpp,
// world/trees/treemodels.h, world/trees/treemodels.cpp
//! Tree variant pool, height classes, LOD distances, crossfading, naming predicates, and per-session variant resolution.

use std::collections::HashMap;
use std::path::Path;

use rsz_core::glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::export::{ExportSettings, Season, look_of, seen_from_both_sides, write_t3d, write_textures};
use crate::math::{TreeRng, hash_text};
use crate::mesh::{LEVELS, build_mesh};
use crate::skeleton::{Form, Instance, grow};
use crate::species::species_named_in_dir;

/// Virtual folder prefix for generated tree models as named in sceneries (`treegenx/`).
pub const POOL_FOLDER: &str = "treegenx/";

/// Version stamped into generated variant cache folders (`g16`).
pub const GENERATOR_VERSION: i32 = 16;

/// Reference draw distances for the 4 LODs of a 20 m+ tree, metres.
pub const POOL_DISTANCES: [f32; LEVELS] = [300.0, 700.0, 1500.0, 3000.0];

/// Tree height that keeps the full [`POOL_DISTANCES`], metres.
pub const LOD_REFERENCE_HEIGHT: f32 = 20.0;

/// Fraction of distance before an LOD boundary over which levels crossfade (`treegenx.lodfade`).
pub const LOD_FADE_WIDTH: f32 = 0.1;

/// LOD index used by sky occlusion so dense woods stay fast on the CPU.
pub const OCCLUSION_LEVEL: usize = 2;

const LOWEST_CLASS: f32 = 2.0;
const TALLEST_CLASS: f32 = 45.0;

/// Pool sizing and leaf-budget parameters for instanced forest trees.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoolSettings {
    /// Distinct variants generated per `(species, height class, form)`.
    pub variants: i32,
    /// Geometric height-class step (`0.3` gives ~30% steps from 2 m to 45 m).
    pub step: f32,
    /// Fraction of the full leaf budget kept on pool variants (`0.05..=1.0`).
    pub share: f32,
}

impl Default for PoolSettings {
    fn default() -> Self {
        Self {
            variants: 3,
            step: 0.3,
            share: 0.4,
        }
    }
}

/// Identifies one pooled tree variant (e.g. `dab_szypulkowy_h14_o_v2`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Variant {
    /// Species identifier.
    pub species: String,
    /// Height class in metres (`1..=80`).
    pub height: i32,
    /// Growing environment (`open`, `edge`, or `forest`).
    pub grown: Form,
    /// 1-based variant index (`1..=variants`).
    pub index: i32,
}

impl Variant {
    /// Variant stem without folder or extension, e.g. `dab_szypulkowy_h14_o_v2`.
    #[must_use]
    pub fn name(&self) -> String {
        format!(
            "{}_h{}_{}_v{}",
            self.species,
            self.height,
            form_letter(self.grown),
            self.index
        )
    }

    /// Scenery model path, e.g. `treegenx/dab_szypulkowy_h14_o_v2`.
    #[must_use]
    pub fn model(&self) -> String {
        format!("{POOL_FOLDER}{}", self.name())
    }
}

/// How an individual scenery tree instantiates a pooled [`Variant`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// Pooled variant model to draw.
    pub model: Variant,
    /// Non-uniform `(width, height, width)` scale applied to the variant.
    pub scale: Vec3,
    /// Heading rotation around `+Y` in degrees.
    pub yaw: f32,
}

/// Generation settings shared by all variants made for a session.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MadeAs {
    /// Season of the scenery.
    pub time: Season,
    /// Leaf budget share (`0.05..=1.0`).
    pub share: f32,
    /// Enables detailed near-field foliage outlines, bark normal maps, and branch sway (`treegenx.detail`).
    pub detailed: bool,
}

impl Default for MadeAs {
    fn default() -> Self {
        Self {
            time: Season::Summer,
            share: 1.0,
            detailed: false,
        }
    }
}

/// The settings of the player for the trees, with the values the original begins with (`treegenx.*` of `eu07.ini`).
///
/// `treegenx.generate` is missing: whoever wants nothing written gives no [`TreeCache`](crate::TreeCache).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TreeOptions {
    /// The part of its leaves a tree has, 0.05 to 1 (`treegenx.share`).
    pub share: f32,
    /// The time of the year, `None` for that of the date of the scenery (`treegenx.season`).
    pub season: Option<Season>,
    /// Trees near by in more detail (`treegenx.detail`).
    pub detailed: bool,
    /// They sway in the wind (`treegenx.wind`).
    pub wind: bool,
    /// The sun shines through their leaves (`treegenx.translucency`).
    pub translucency: bool,
    /// Old flat trees are drawn as generated ones (`treegenx.classic`).
    pub classic: bool,
    /// And so are those placed as models (`treegenx.classicmodels`).
    pub classic_models: bool,
    /// Trees near by cast the shadow of their second level (`treegenx.shadowlod`, [`shadow_square_distance`]).
    pub shadow_lod: bool,
    /// The levels change by a dithered fade (`treegenx.lodfade`, [`lod_fade`]).
    pub lod_fade: bool,
}

impl Default for TreeOptions {
    fn default() -> Self {
        Self {
            share: 1.0,
            season: None,
            detailed: false,
            wind: true,
            translucency: false,
            classic: false,
            classic_models: false,
            shadow_lod: false,
            lod_fade: false,
        }
    }
}

impl TreeOptions {
    /// What the trees of a scenery which begins on this day of the year, 1 to 366, are made as.
    #[must_use]
    pub fn made_as(&self, year_day: i32) -> MadeAs {
        MadeAs {
            time: self.season.unwrap_or_else(|| season_of(year_day)),
            // a share which isn't a number is the full tree
            share: if self.share.is_finite() {
                self.share.clamp(0.05, 1.0)
            } else {
                1.0
            },
            detailed: self.detailed,
        }
    }
}

fn form_letter(grown: Form) -> char {
    match grown {
        Form::Forest => 'f',
        Form::Edge => 'e',
        Form::Open => 'o',
    }
}

fn form_of_letter(letter: char) -> Option<Form> {
    match letter {
        'f' => Some(Form::Forest),
        'e' => Some(Form::Edge),
        'o' => Some(Form::Open),
        _ => None,
    }
}

fn parse_positive_i32(text: &str) -> Option<i32> {
    if text.is_empty() || text.starts_with('+') || text.bytes().any(|b| !b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn share_of(seed: u32, salt: u32) -> f32 {
    let mut rng = TreeRng::with_stream(u64::from(seed), 0x7265_6573_0000_0000 + u64::from(salt));
    rng.unit()
}

/// Returns `true` if `filename` lies in the TreeGenX pool folder (`treegenx/...` or `models/treegenx/...`).
#[must_use]
pub fn is_tree_model(filename: &str) -> bool {
    let normalized: String = filename
        .chars()
        .map(|c| if c == '\\' { '/' } else { c.to_ascii_lowercase() })
        .collect();
    normalized.starts_with("models/treegenx/") || normalized.starts_with(POOL_FOLDER)
}

/// Returns `true` if a submodel of a TreeGenX model is rendered two-sided (leaves and bare-crown twigs).
#[must_use]
pub fn two_sided_submodel(filename: &str, submodel: &str) -> bool {
    is_tree_model(filename) && seen_from_both_sides(submodel)
}

/// Returns `true` if a texture path belongs to TreeGenX leaves (`<species>_leaves0..2`), which transmit sunlight.
#[must_use]
pub fn translucent_leaves(texture: &str) -> bool {
    if !is_tree_model(texture) {
        return false;
    }
    let name = match texture.rfind(['/', '\\']) {
        Some(pos) => &texture[pos + 1..],
        None => texture,
    };
    let stem = match name.find('.') {
        Some(pos) => &name[..pos],
        None => name,
    };
    let Some(at) = stem.rfind("_leaves") else {
        return false;
    };
    let tail = &stem[at + "_leaves".len()..];
    tail.len() == 1 && matches!(tail.as_bytes()[0], b'0'..=b'2')
}

/// Parses a [`Variant`] from a model stem, scenery path, or file path (with or without folder and extension).
#[must_use]
pub fn parse_variant(mut name: &str) -> Option<Variant> {
    if let Some(slash) = name.rfind(['/', '\\']) {
        name = &name[slash + 1..];
    }
    if let Some(dot) = name.rfind('.') {
        name = &name[..dot];
    }
    let v = name.rfind("_v")?;
    if v < 4 {
        return None;
    }
    let index = parse_positive_i32(&name[v + 2..])?;
    if index < 1 {
        return None;
    }
    let rest = &name[..v];
    if rest.len() < 3 || rest.as_bytes()[rest.len() - 2] != b'_' {
        return None;
    }
    let grown = form_of_letter(rest.as_bytes()[rest.len() - 1] as char)?;
    let before = &rest[..rest.len() - 2];
    let h = before.rfind("_h")?;
    if h == 0 {
        return None;
    }
    let height = parse_positive_i32(&before[h + 2..])?;
    if !(1..=80).contains(&height) {
        return None;
    }
    Some(Variant {
        species: before[..h].to_owned(),
        height,
        grown,
        index,
    })
}

/// Maps an arbitrary tree height in metres to its nearest geometric pool height class.
#[must_use]
pub fn class_height(height: f32, settings: &PoolSettings) -> i32 {
    let step = 1.0 + settings.step.max(0.05);
    let mut current = LOWEST_CLASS;
    while current * step.sqrt() < height && current < TALLEST_CLASS {
        current *= step;
    }
    ((current + 0.5) as i32).max(1)
}

/// Picks a deterministic variant, width/height scale, and yaw for one tree in a scenery.
#[must_use]
pub fn place(species: &str, height: f32, grown: Form, seed: u32, settings: &PoolSettings) -> Placement {
    let class_h = class_height(height, settings);
    let variants = settings.variants.max(1);
    let index = 1 + ((share_of(seed, 1) * variants as f32) as i32).min(variants - 1);
    let tall = height.max(0.3) / class_h as f32;
    let wide = tall * (0.88 + 0.24 * share_of(seed, 2));
    Placement {
        model: Variant {
            species: species.to_owned(),
            height: class_h,
            grown,
            index,
        },
        scale: Vec3::new(wide, tall, wide),
        yaw: 360.0 * share_of(seed, 3),
    }
}

/// Builds the canonical [`Instance`] grown for a pooled [`Variant`].
#[must_use]
pub fn instance_of(variant: &Variant) -> Instance {
    Instance {
        seed: hash_text(&variant.name()) as u32,
        height: variant.height as f32,
        grown: variant.grown,
        ..Instance::default()
    }
}

/// Maps a 1-based day of the year (`1..=366`) to a [`Season`], matching MaSzyna's texture season boundaries.
#[must_use]
pub const fn season_of(year_day: i32) -> Season {
    if year_day > 65 && year_day <= 158 {
        Season::Spring
    } else if year_day > 158 && year_day <= 252 {
        Season::Summer
    } else if year_day > 252 && year_day <= 341 {
        Season::Autumn
    } else {
        Season::Winter
    }
}

/// Canonical lowercase season folder name (`spring`, `summer`, `autumn`, `winter`).
#[must_use]
pub const fn season_name(season: Season) -> &'static str {
    match season {
        Season::Spring => "spring",
        Season::Summer => "summer",
        Season::Autumn => "autumn",
        Season::Winter => "winter",
    }
}

/// The season of its name in any case of the letters; none for any other word, `auto` among them.
#[must_use]
pub fn season_named(name: &str) -> Option<Season> {
    [Season::Spring, Season::Summer, Season::Autumn, Season::Winter]
        .into_iter()
        .find(|season| season_name(*season).eq_ignore_ascii_case(name))
}

/// Returns the versioned folder path for generated models, e.g. `treegenx/summer_40_g16/` or `treegenx/summer_40_g16d/`.
#[must_use]
pub fn made_folder(season: Season, share: f32, detailed: bool) -> String {
    let pct = (share.clamp(0.05, 1.0) * 100.0 + 0.5) as i32;
    let suffix = if detailed { "d" } else { "" };
    format!(
        "{POOL_FOLDER}{}_{pct}_g{GENERATOR_VERSION}{suffix}/",
        season_name(season)
    )
}

/// Representative distance at the middle of an LOD's range, metres.
#[must_use]
pub fn level_distance(level: usize) -> f32 {
    let clamped = level.min(LEVELS - 1);
    let low = if clamped == 0 {
        0.0
    } else {
        POOL_DISTANCES[clamped - 1]
    };
    0.5 * (low + POOL_DISTANCES[clamped])
}

/// Returns the 4 LOD max distances for a variant of `height` metres.
///
/// Shorter trees pull LOD 0 and LOD 1 closer (down to 25% of [`POOL_DISTANCES`]); LOD 2 and LOD 3 stay fixed so sky
/// occlusion always finds [`OCCLUSION_LEVEL`] at [`level_distance`].
#[must_use]
pub fn variant_distances(height: i32) -> [f32; LEVELS] {
    let scale = (height as f32 / LOD_REFERENCE_HEIGHT).clamp(0.25, 1.0);
    let mut result = POOL_DISTANCES;
    result[0] *= scale;
    result[1] *= scale;
    result
}

/// Squared distance used when picking a tree's shadow LOD (`treegenx.shadowlod`): never closer than `nearest_end`.
#[must_use]
pub const fn shadow_square_distance(square_distance: f32, nearest_end: f32) -> f32 {
    if square_distance > nearest_end {
        square_distance
    } else {
        nearest_end
    }
}

/// Crossfade progress in `0..1` over the last [`LOD_FADE_WIDTH`] fraction before an LOD boundary (`bound` squared).
#[must_use]
pub fn lod_fade(square_distance: f32, bound: f32) -> f32 {
    let distance = square_distance.sqrt();
    let bound_dist = bound.sqrt();
    let start = bound_dist * (1.0 - LOD_FADE_WIDTH);
    if distance <= start || distance >= bound_dist {
        return 0.0;
    }
    (distance - start) / (bound_dist * LOD_FADE_WIDTH)
}

/// Canonical pool variant path (`treegenx/<variant>`) extracted from a scenery or generated model name (lowercase,
/// without extension), or empty string if the name is not a TreeGenX pool variant.
#[must_use]
pub fn variant_of(name: &str, models_prefix: &str) -> String {
    let mut rest = name;
    if !models_prefix.is_empty()
        && let Some(stripped) = rest.strip_prefix(models_prefix)
    {
        rest = stripped;
    }
    let Some(mut rest) = rest.strip_prefix(POOL_FOLDER) else {
        return String::new();
    };
    if let Some(slash) = rest.find('/') {
        let folder = &rest[..slash];
        let is_season_folder = [Season::Spring, Season::Summer, Season::Autumn, Season::Winter]
            .into_iter()
            .any(|season| {
                let sname = season_name(season);
                folder.len() > sname.len()
                    && folder.starts_with(sname)
                    && folder.as_bytes()[sname.len()] == b'_'
            });
        if !is_season_folder {
            return String::new();
        }
        rest = &rest[slash + 1..];
    }
    if rest.contains('/') || parse_variant(rest).is_none() {
        return String::new();
    }
    format!("{POOL_FOLDER}{rest}")
}

/// Returns `true` if `name` names a valid TreeGenX pool variant (in any case, with either slash, optional extension).
#[must_use]
pub fn is_tree(name: &str) -> bool {
    let mut normalized: String = name
        .chars()
        .map(|c| if c == '\\' { '/' } else { c.to_ascii_lowercase() })
        .collect();
    if let Some(dot) = normalized.rfind('.')
        && !normalized[dot..].contains('/')
    {
        normalized.truncate(dot);
    }
    !variant_of(&normalized, "models/").is_empty()
}

/// Grows `variant` and writes its `.t3d` model and species textures atomically to `path`.
pub fn write_variant(
    variant: &Variant,
    made_as: MadeAs,
    profiles_dir: Option<&Path>,
    path: &Path,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    let Some(profile) = species_named_in_dir(&variant.species, profiles_dir, warnings) else {
        return Err(format!("no species {}", variant.species));
    };
    let tree = instance_of(variant);
    let skeleton = grow(&profile, &tree);
    let bare = look_of(&profile, made_as.time, made_as.detailed).leaves <= 0.0;
    let mut meshes = Vec::with_capacity(LEVELS);
    for level in 0..LEVELS {
        meshes.push(build_mesh(
            &skeleton,
            &profile,
            &tree,
            level as i32,
            if bare { 1.0 } else { made_as.share },
            bare,
            made_as.detailed,
        ));
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let _ = std::fs::create_dir_all(parent);
    write_textures(&profile, made_as.time, parent, made_as.detailed)?;

    let mut out = String::new();
    let settings = ExportSettings {
        time: made_as.time,
        distances: variant_distances(variant.height).to_vec(),
        textured: true,
        detailed: made_as.detailed,
    };
    write_t3d(&mut out, &meshes, &profile, &settings);

    let part = Path::new(&format!("{}.part", path.display())).to_path_buf();
    std::fs::write(&part, out.as_bytes()).map_err(|_| format!("can't write {}", part.display()))?;
    std::fs::rename(&part, path).map_err(|error| format!("can't put {} in place: {error}", path.display()))
}

#[derive(Clone, Debug)]
struct KnownModel {
    made: bool,
    name: String,
}

/// Per-session variant cache matching `trees::session_models` in `world/trees/treemodels.{h,cpp}`.
///
/// Each pool variant is looked up or generated once per scenery; repeated requests (whether by canonical pool name or
/// by a dated seasonal folder) return the resolved model name from memory, and variants that failed to generate are
/// reported once and pass through unchanged.
#[derive(Clone, Debug)]
pub struct SessionModels {
    begun: bool,
    time: Season,
    share: f32,
    detailed: bool,
    made: usize,
    known: HashMap<String, KnownModel>,
}

impl Default for SessionModels {
    fn default() -> Self {
        Self {
            begun: false,
            time: Season::Summer,
            share: 1.0,
            detailed: false,
            made: 0,
            known: HashMap::new(),
        }
    }
}

impl SessionModels {
    /// Sets the season, leaf share, and detail flag for the current scenery until [`Self::reset`].
    pub fn begin(&mut self, time: Season, share: f32, detailed: bool) {
        self.begun = true;
        self.time = time;
        self.detailed = detailed;
        // a share which isn't a number (treegenx.share nan) is the full tree
        self.share = if share.is_finite() {
            share.clamp(0.05, 1.0)
        } else {
            1.0
        };
    }

    /// Whether [`Self::begin`] has been called since construction or the last [`Self::reset`].
    #[must_use]
    pub fn begun(&self) -> bool {
        self.begun
    }

    /// Season active for this session.
    #[must_use]
    pub fn time(&self) -> Season {
        self.time
    }

    /// Clamped leaf share active for this session.
    #[must_use]
    pub fn share(&self) -> f32 {
        self.share
    }

    /// Generation parameters active for this session.
    #[must_use]
    pub fn made_as(&self) -> MadeAs {
        MadeAs {
            time: self.time,
            share: self.share,
            detailed: self.detailed,
        }
    }

    /// Resolves a model name (lowercase, without extension) for the active session.
    ///
    /// For a TreeGenX pool variant, calls `make` once and returns its seasonal model path; for any other model or a
    /// variant whose `make` returned `Err`, returns `name` unchanged (calling `failed` at most once per failed variant).
    pub fn resolve<M, R>(&mut self, name: &str, mut make: M, failed: Option<R>) -> String
    where
        M: FnMut(&Variant, &str) -> Result<(), String>,
        R: FnMut(&Variant, &str),
    {
        let named = variant_of(name, "models/");
        if named.is_empty() {
            return name.to_owned();
        }
        if let Some(known) = self.known.get(&named) {
            return if known.made {
                known.name.clone()
            } else {
                name.to_owned()
            };
        }
        let Some(variant) = parse_variant(&named[POOL_FOLDER.len()..]) else {
            return name.to_owned();
        };
        let made = format!(
            "{}{}",
            made_folder(self.time, self.share, self.detailed),
            variant.name()
        );
        match make(&variant, &made) {
            Ok(()) => {
                self.made += 1;
                self.known.insert(
                    named,
                    KnownModel {
                        made: true,
                        name: made.clone(),
                    },
                );
                made
            }
            Err(error) => {
                if let Some(mut report) = failed {
                    report(&variant, &error);
                }
                self.known.insert(
                    named,
                    KnownModel {
                        made: false,
                        name: String::new(),
                    },
                );
                name.to_owned()
            }
        }
    }

    /// Forgets all cached variants and resets the session for a newly loaded scenery.
    pub fn reset(&mut self) {
        self.begun = false;
        self.made = 0;
        self.known.clear();
    }

    /// Number of distinct variants resolved successfully in this session.
    #[must_use]
    pub fn made(&self) -> usize {
        self.made
    }

    /// Number of distinct variants whose maker failed in this session.
    #[must_use]
    pub fn failed(&self) -> usize {
        self.known.len() - self.made
    }
}
