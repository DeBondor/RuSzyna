// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treehabitat.h, world/trees/treehabitat.cpp
//! Habitat classification and species mixes for placing trees from forest/land-cover records (BDOT10k, Forest Data Bank).

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::math::TreeRng;
use crate::species::format_cpp_f32 as number;

/// Number of habitat settings in [`Mixes`].
pub const SETTINGS_COUNT: usize = 9;

/// Foliage type reported by forest inventory data.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LeafKind {
    /// Not specified.
    #[default]
    Unknown,
    /// Coniferous stand.
    Conifer,
    /// Broadleaved stand.
    Broadleaf,
    /// Mixed stand.
    Mixed,
}

/// Land cover class reported for a tree location.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Cover {
    /// No forest inventory cover recorded.
    #[default]
    None,
    /// Mature forest.
    Forest,
    /// Young forest or plantation.
    Young,
    /// Trees outside a forest (rows, groups, parks).
    Trees,
    /// Bushes or scrub.
    Bushes,
}

/// Forest inventory record parsed for a point.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForestRecord {
    /// Land cover class.
    pub kind: Cover,
    /// Conifer, broadleaf, or mixed.
    pub leaves: LeafKind,
    /// Dominant species identifier, or empty if unknown.
    pub species: String,
    /// Forest habitat code (e.g. `BMśw`, `Ol`), or empty if unknown.
    pub habitat: String,
}

/// Landscape setting with its own species mix.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum Setting {
    /// Coniferous forest.
    ForestConifer = 0,
    /// Broadleaved forest.
    ForestBroadleaf = 1,
    /// Mixed forest.
    ForestMixed = 2,
    /// Wet forest (alder carr, riverside forest).
    ForestWet = 3,
    /// Thicket, trees outside forest, bushes.
    Thicket = 4,
    /// Near water.
    Waterside = 5,
    /// Near railway track.
    Trackside = 6,
    /// Near road.
    Roadside = 7,
    /// Open landscape.
    Open = 8,
}

/// Location context used to choose a tree species.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Context {
    /// Forest inventory record for this point.
    pub forest: ForestRecord,
    /// Distance to nearest water, metres.
    pub water: f32,
    /// Distance to nearest rail track axis, metres.
    pub track: f32,
    /// Distance to nearest road edge, metres.
    pub road: f32,
    /// Height of the tree, metres.
    pub height: f32,
}

impl Default for Context {
    fn default() -> Self {
        Self {
            forest: ForestRecord::default(),
            water: 1e9,
            track: 1e9,
            road: 1e9,
            height: 10.0,
        }
    }
}

/// Distance thresholds deciding when a tree counts as waterside, trackside, or roadside.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Nearness {
    /// Maximum distance to water, metres.
    pub water: f32,
    /// Maximum distance to rail track, metres.
    pub track: f32,
    /// Maximum distance to road, metres.
    pub road: f32,
}

impl Default for Nearness {
    fn default() -> Self {
        Self {
            water: 25.0,
            track: 30.0,
            road: 15.0,
        }
    }
}

/// One weighted species entry inside a habitat mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MixEntry {
    /// Species identifier.
    pub species: String,
    /// Relative selection weight.
    pub weight: f32,
    /// Minimum tree height for which this entry applies, metres.
    pub lowest: f32,
    /// Maximum tree height for which this entry applies, metres.
    pub tallest: f32,
}

impl MixEntry {
    /// Creates an entry valid for heights `0..=100` metres.
    #[must_use]
    pub fn new(species: impl Into<String>, weight: f32) -> Self {
        Self {
            species: species.into(),
            weight,
            lowest: 0.0,
            tallest: 100.0,
        }
    }

    /// Creates an entry valid for heights `lowest..=tallest` metres.
    #[must_use]
    pub fn bounded(species: impl Into<String>, weight: f32, lowest: f32, tallest: f32) -> Self {
        Self {
            species: species.into(),
            weight,
            lowest,
            tallest,
        }
    }
}

/// Error returned when reading a species mix configuration file fails.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
#[error("{0}")]
pub struct MixReadError(pub String);

/// Species mixes for all [`SETTINGS_COUNT`] landscape settings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Mixes {
    /// Species entries per [`Setting`].
    pub entries: [Vec<MixEntry>; SETTINGS_COUNT],
    /// Distance thresholds for water, tracks, and roads.
    pub reach: Nearness,
    /// Probability of picking the stand's dominant species when known (`0..=1`).
    pub dominant: f32,
}

impl Default for Mixes {
    fn default() -> Self {
        Self::defaults()
    }
}

const SPECIES_CODES: [(&str, &str); 26] = [
    ("SO", "sosna_zwyczajna"),
    ("SOW", "sosna_zwyczajna"),
    ("ŚW", "swierk_pospolity"),
    ("SW", "swierk_pospolity"),
    ("JD", "swierk_pospolity"),
    ("MD", "swierk_pospolity"),
    ("DB", "dab_szypulkowy"),
    ("DBS", "dab_szypulkowy"),
    ("DBB", "dab_szypulkowy"),
    ("DBC", "dab_szypulkowy"),
    ("BK", "buk_zwyczajny"),
    ("BRZ", "brzoza_brodawkowata"),
    ("OL", "olsza_czarna"),
    ("OLS", "olsza_czarna"),
    ("OLSZ", "olsza_czarna"),
    ("GB", "grab_pospolity"),
    ("JS", "klon_zwyczajny"),
    ("WZ", "klon_zwyczajny"),
    ("KL", "klon_zwyczajny"),
    ("JW", "klon_zwyczajny"),
    ("LP", "lipa_drobnolistna"),
    ("TP", "topola_czarna"),
    ("OS", "topola_czarna"),
    ("WB", "wierzba_placzaca"),
    ("AK", "robinia_akacjowa"),
    ("CZR", "mirabelka"),
];

const HABITAT_CODES: [&str; 28] = [
    "BMwyż", "LMwyż", "OlJwyż", "Lłwyż", "Lwyż", "BMśw", "LMśw", "Bśw", "Lśw", "BMw", "LMw", "BMb", "LMb",
    "BMG", "LMG", "BWG", "BbG", "OlJG", "LłG", "OlJ", "Bw", "Bs", "Bb", "BG", "LG", "Lł", "Lw", "Ol",
];

const SETTING_NAMES: [&str; SETTINGS_COUNT] = [
    "forest_conifer",
    "forest_broadleaf",
    "forest_mixed",
    "forest_wet",
    "thicket",
    "waterside",
    "trackside",
    "roadside",
    "open",
];

fn lowered_ascii(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_ascii_uppercase() {
                c.to_ascii_lowercase()
            } else {
                c
            }
        })
        .collect()
}

fn code_byte(byte: u8) -> bool {
    byte.is_ascii_alphabetic() || byte >= 0x80
}

fn words_of(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut words = Vec::new();
    let mut start = 0;
    while start < bytes.len() {
        while start < bytes.len() && !code_byte(bytes[start]) {
            start += 1;
        }
        let mut end = start;
        while end < bytes.len() && code_byte(bytes[end]) {
            end += 1;
        }
        if end > start
            && let Some(slice) = text.get(start..end)
        {
            words.push(slice);
        }
        start = end;
    }
    words
}

fn cover_of(lower: &str) -> Cover {
    if lower.contains("zagajnik") {
        return Cover::Young;
    }
    if lower.contains("zadrzewien") {
        return Cover::Trees;
    }
    if lower.contains("krzew") || lower.contains("zarośl") || lower.contains("zarosl") {
        return Cover::Bushes;
    }
    if lower.contains("las")
        || lower.contains("leśn")
        || lower.contains("lesn")
        || lower.contains("drzewost")
        || lower.contains("wydziel")
    {
        return Cover::Forest;
    }
    Cover::None
}

fn leaves_of(lower: &str) -> LeafKind {
    let conifer = lower.contains("iglast");
    let broadleaf = lower.contains("liściast") || lower.contains("lisciast");
    if lower.contains("mieszan") || (conifer && broadleaf) {
        return LeafKind::Mixed;
    }
    if conifer {
        return LeafKind::Conifer;
    }
    if broadleaf {
        return LeafKind::Broadleaf;
    }
    LeafKind::Unknown
}

fn forest_setting(forest: &ForestRecord) -> Setting {
    let habitat = forest.habitat.as_str();
    if habitat.starts_with("Ol") || habitat.starts_with("Lł") {
        return Setting::ForestWet;
    }
    if habitat.starts_with("BM") || habitat.starts_with("LM") {
        return Setting::ForestMixed;
    }
    if habitat.starts_with('B') {
        return Setting::ForestConifer;
    }
    if habitat.starts_with('L') {
        return Setting::ForestBroadleaf;
    }
    match forest.leaves {
        LeafKind::Conifer => Setting::ForestConifer,
        LeafKind::Broadleaf => Setting::ForestBroadleaf,
        LeafKind::Unknown | LeafKind::Mixed => Setting::ForestMixed,
    }
}

fn parse_finite_f32(word: &str) -> Option<f32> {
    if word.is_empty() || word.starts_with('+') || word.bytes().any(|b| b.is_ascii_whitespace()) {
        return None;
    }
    let value: f32 = word.parse().ok()?;
    value.is_finite().then_some(value)
}

fn read_entry(words: &[&str]) -> Option<MixEntry> {
    if words.len() != 2 && words.len() != 4 {
        return None;
    }
    let weight = parse_finite_f32(words[1])?;
    if weight < 0.0 {
        return None;
    }
    if words.len() == 4 {
        let lowest = parse_finite_f32(words[2])?;
        let tallest = parse_finite_f32(words[3])?;
        if lowest > tallest {
            return None;
        }
        return Some(MixEntry::bounded(words[0], weight, lowest, tallest));
    }
    Some(MixEntry::new(words[0], weight))
}

fn line_words(mut line: &str) -> Vec<&str> {
    if let Some(comment) = line.find('#') {
        line = &line[..comment];
    }
    line.split([' ', '\t', '\r'])
        .filter(|word| !word.is_empty())
        .collect()
}

fn read_mix_line(words: &[&str], mixes: &mut Mixes, current: &mut Option<Setting>) -> Option<&'static str> {
    let key = words[0];
    if key == "mix" {
        *current = (words.len() == 2).then(|| setting_of_name(words[1])).flatten();
        let Some(setting) = *current else {
            return Some("mix takes the name of a kind of place");
        };
        mixes.of_mut(setting).clear();
        return None;
    }
    if key == "near" {
        if words.len() == 4
            && let (Some(water), Some(track), Some(road)) = (
                parse_finite_f32(words[1]),
                parse_finite_f32(words[2]),
                parse_finite_f32(words[3]),
            )
        {
            mixes.reach = Nearness { water, track, road };
            return None;
        }
        return Some("near takes the metres of the water, the tracks and a road");
    }
    if key == "dominant" {
        let Some(value) = (words.len() == 2).then(|| parse_finite_f32(words[1])).flatten() else {
            return Some("dominant takes a share 0..1");
        };
        mixes.dominant = value.clamp(0.0, 1.0);
        return None;
    }
    let Some(setting) = *current else {
        return Some("a species before any mix");
    };
    let Some(entry) = read_entry(words) else {
        return Some("a species takes its weight, and the lowest and the tallest tree it's for");
    };
    mixes.of_mut(setting).push(entry);
    None
}

fn draw(entries: &[MixEntry], height: f32, share: f32) -> String {
    let mut total = 0.0_f32;
    for entry in entries {
        if height >= entry.lowest && height <= entry.tallest {
            total += entry.weight;
        }
    }
    if total <= 0.0 {
        return String::new();
    }
    let mut left = share * total;
    for entry in entries {
        if height < entry.lowest || height > entry.tallest {
            continue;
        }
        left -= entry.weight;
        if left < 0.0 {
            return entry.species.clone();
        }
    }
    entries
        .iter()
        .rev()
        .find(|entry| height >= entry.lowest && height <= entry.tallest)
        .map(|entry| entry.species.clone())
        .unwrap_or_default()
}

/// Maps a Polish Forest Data Bank species code (`SO`, `ŚW`, `DB`, ...) to a generator species id, or empty string if unknown.
#[must_use]
pub fn species_of_code(code: &str) -> &'static str {
    SPECIES_CODES
        .iter()
        .find(|&&(key, _)| key == code)
        .map_or("", |&(_, species)| species)
}

/// Parses a BDOT10k / Forest Data Bank `GetFeatureInfo` text or HTML response into a [`ForestRecord`].
#[must_use]
pub fn read_forest_answer(answer: &str) -> ForestRecord {
    let lower = lowered_ascii(answer);
    let mut result = ForestRecord {
        kind: cover_of(&lower),
        leaves: leaves_of(&lower),
        species: String::new(),
        habitat: String::new(),
    };
    for word in words_of(answer) {
        if result.species.is_empty() {
            let mapped = species_of_code(word);
            if !mapped.is_empty() {
                result.species = mapped.to_owned();
            }
        }
        if result.habitat.is_empty() && HABITAT_CODES.contains(&word) {
            result.habitat = word.to_owned();
        }
    }
    if result.kind == Cover::None && (!result.species.is_empty() || !result.habitat.is_empty()) {
        result.kind = Cover::Forest;
    }
    result
}

/// Returns the canonical text name of a [`Setting`].
#[must_use]
pub const fn setting_name(setting: Setting) -> &'static str {
    SETTING_NAMES[setting as usize]
}

/// Parses a [`Setting`] from its canonical text name.
#[must_use]
pub fn setting_of_name(name: &str) -> Option<Setting> {
    match name {
        "forest_conifer" => Some(Setting::ForestConifer),
        "forest_broadleaf" => Some(Setting::ForestBroadleaf),
        "forest_mixed" => Some(Setting::ForestMixed),
        "forest_wet" => Some(Setting::ForestWet),
        "thicket" => Some(Setting::Thicket),
        "waterside" => Some(Setting::Waterside),
        "trackside" => Some(Setting::Trackside),
        "roadside" => Some(Setting::Roadside),
        "open" => Some(Setting::Open),
        _ => None,
    }
}

/// Determines the landscape [`Setting`] for a location context and nearness thresholds.
#[must_use]
pub fn setting_of(place: &Context, near: Nearness) -> Setting {
    match place.forest.kind {
        Cover::Forest | Cover::Young => return forest_setting(&place.forest),
        Cover::Trees | Cover::Bushes => {
            return if place.water <= near.water {
                Setting::Waterside
            } else {
                Setting::Thicket
            };
        }
        Cover::None => {}
    }
    if place.water <= near.water {
        return Setting::Waterside;
    }
    if place.track <= near.track {
        return Setting::Trackside;
    }
    if place.road <= near.road {
        return Setting::Roadside;
    }
    Setting::Open
}

impl Mixes {
    /// Returns the entries for `setting`.
    #[must_use]
    pub fn of(&self, setting: Setting) -> &[MixEntry] {
        &self.entries[setting as usize]
    }

    /// Returns a mutable reference to the entries for `setting`.
    pub fn of_mut(&mut self, setting: Setting) -> &mut Vec<MixEntry> {
        &mut self.entries[setting as usize]
    }

    /// Returns the built-in default mixes tuned for Polish railways and forests.
    #[must_use]
    pub fn defaults() -> Self {
        let mut result = Self {
            entries: std::array::from_fn(|_| Vec::new()),
            reach: Nearness::default(),
            dominant: 0.65,
        };
        *result.of_mut(Setting::ForestConifer) = vec![
            MixEntry::new("sosna_zwyczajna", 70.0),
            MixEntry::new("swierk_pospolity", 15.0),
            MixEntry::new("brzoza_brodawkowata", 10.0),
            MixEntry::new("dab_szypulkowy", 5.0),
        ];
        *result.of_mut(Setting::ForestBroadleaf) = vec![
            MixEntry::new("dab_szypulkowy", 25.0),
            MixEntry::new("buk_zwyczajny", 20.0),
            MixEntry::new("grab_pospolity", 20.0),
            MixEntry::new("lipa_drobnolistna", 10.0),
            MixEntry::new("klon_zwyczajny", 10.0),
            MixEntry::new("brzoza_brodawkowata", 10.0),
            MixEntry::new("sosna_zwyczajna", 5.0),
        ];
        *result.of_mut(Setting::ForestMixed) = vec![
            MixEntry::new("sosna_zwyczajna", 35.0),
            MixEntry::new("dab_szypulkowy", 20.0),
            MixEntry::new("brzoza_brodawkowata", 15.0),
            MixEntry::new("swierk_pospolity", 10.0),
            MixEntry::new("grab_pospolity", 10.0),
            MixEntry::new("buk_zwyczajny", 10.0),
        ];
        *result.of_mut(Setting::ForestWet) = vec![
            MixEntry::new("olsza_czarna", 60.0),
            MixEntry::new("brzoza_brodawkowata", 15.0),
            MixEntry::new("topola_czarna", 10.0),
            MixEntry::new("dab_szypulkowy", 10.0),
            MixEntry::new("swierk_pospolity", 5.0),
        ];
        *result.of_mut(Setting::Thicket) = vec![
            MixEntry::bounded("mirabelka", 25.0, 0.0, 8.0),
            MixEntry::bounded("tarnina", 20.0, 0.0, 5.0),
            MixEntry::new("brzoza_brodawkowata", 15.0),
            MixEntry::new("robinia_akacjowa", 15.0),
            MixEntry::new("dab_szypulkowy", 10.0),
            MixEntry::new("klon_zwyczajny", 10.0),
            MixEntry::new("topola_czarna", 5.0),
        ];
        *result.of_mut(Setting::Waterside) = vec![
            MixEntry::new("olsza_czarna", 35.0),
            MixEntry::new("topola_czarna", 25.0),
            MixEntry::new("wierzba_placzaca", 10.0),
            MixEntry::new("brzoza_brodawkowata", 10.0),
            MixEntry::new("klon_zwyczajny", 10.0),
            MixEntry::bounded("mirabelka", 10.0, 0.0, 8.0),
        ];
        *result.of_mut(Setting::Trackside) = vec![
            MixEntry::new("brzoza_brodawkowata", 25.0),
            MixEntry::new("robinia_akacjowa", 25.0),
            MixEntry::new("sosna_zwyczajna", 15.0),
            MixEntry::bounded("mirabelka", 15.0, 0.0, 8.0),
            MixEntry::bounded("tarnina", 10.0, 0.0, 5.0),
            MixEntry::new("topola_czarna", 10.0),
        ];
        *result.of_mut(Setting::Roadside) = vec![
            MixEntry::new("lipa_drobnolistna", 25.0),
            MixEntry::new("klon_zwyczajny", 20.0),
            MixEntry::new("topola_czarna", 15.0),
            MixEntry::new("dab_szypulkowy", 15.0),
            MixEntry::new("brzoza_brodawkowata", 15.0),
            MixEntry::new("robinia_akacjowa", 10.0),
        ];
        *result.of_mut(Setting::Open) = vec![
            MixEntry::new("dab_szypulkowy", 25.0),
            MixEntry::new("brzoza_brodawkowata", 20.0),
            MixEntry::bounded("mirabelka", 15.0, 0.0, 8.0),
            MixEntry::new("klon_zwyczajny", 10.0),
            MixEntry::new("lipa_drobnolistna", 10.0),
            MixEntry::new("topola_czarna", 10.0),
            MixEntry::new("sosna_zwyczajna", 10.0),
        ];
        result
    }

    /// Serialises the mixes into the text format accepted by [`Mixes::read`].
    #[must_use]
    pub fn write(&self) -> String {
        let mut text = String::from("# TreeGenX: the mixes of species, a mix for each kind of place\n");
        let _ = writeln!(
            text,
            "near {} {} {}\ndominant {}",
            number(self.reach.water),
            number(self.reach.track),
            number(self.reach.road),
            number(self.dominant)
        );
        for index in 0..SETTINGS_COUNT {
            let _ = writeln!(text, "\nmix {}", SETTING_NAMES[index]);
            for entry in &self.entries[index] {
                if entry.lowest > 0.0 || entry.tallest < 100.0 {
                    let _ = writeln!(
                        text,
                        "{} {} {} {}",
                        entry.species,
                        number(entry.weight),
                        number(entry.lowest),
                        number(entry.tallest)
                    );
                } else {
                    let _ = writeln!(text, "{} {}", entry.species, number(entry.weight));
                }
            }
        }
        text
    }

    /// Parses mixes from text, starting from [`Mixes::defaults`].
    pub fn read(text: &str) -> Result<Self, MixReadError> {
        let mut result = Self::defaults();
        let mut current = None;
        let mut rest = text;
        let mut line_number = 0_usize;
        while !rest.is_empty() {
            line_number += 1;
            let (line, next) = match rest.find('\n') {
                Some(end) => (&rest[..end], &rest[end + 1..]),
                None => (rest, ""),
            };
            rest = next;
            let words = line_words(line);
            if words.is_empty() {
                continue;
            }
            if let Some(fault) = read_mix_line(&words, &mut result, &mut current) {
                return Err(MixReadError(format!("line {line_number}: {fault}")));
            }
        }
        Ok(result)
    }
}

/// Deterministically chooses a species id for a tree given its context, mixes, and seed.
#[must_use]
pub fn choose(place: &Context, mixes: &Mixes, seed: u32) -> String {
    let mut draw_of = TreeRng::with_stream(u64::from(seed), 0x7370_6563);
    let first = draw_of.unit();
    let second = draw_of.unit();
    if !place.forest.species.is_empty() && first < mixes.dominant {
        return place.forest.species.clone();
    }
    let chosen = draw(mixes.of(setting_of(place, mixes.reach)), place.height, second);
    if !chosen.is_empty() {
        return chosen;
    }
    draw(mixes.of(Setting::Open), place.height, second)
}

/// Deterministically chooses a species id from the mix of a specific landscape setting and height.
#[must_use]
pub fn choose_from(setting: Setting, mixes: &Mixes, height: f32, seed: u32) -> String {
    let mut draw_of = TreeRng::with_stream(u64::from(seed), 0x6272_7368);
    draw(mixes.of(setting), height, draw_of.unit())
}
