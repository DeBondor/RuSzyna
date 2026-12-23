// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/fieldinsects.cpp
//! What the names of materials and models of sceneries say of grass and water. The names are in Polish and English, in letters of
//! any size, and may be anything.

/// What the insects find at a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Growth {
    Grass,
    /// Water, or the reeds by it.
    Water,
}

/// What the ground painted with a material is, by the name of its file. Not the snow, nor names which only have the words in them
/// (nastawnia, przewody, driver); the banks of the water are grass, the plowed fields nothing.
pub fn of_material(name: &str) -> Option<Growth> {
    const NOT: [&str; 9] = [
        "snow", "snieg", "zima", "winter", "nastaw", "przewod", "driver", "topol", "tower",
    ];
    const WATER: [&str; 11] = [
        "water", "woda", "wody", "rzek", "river", "staw", "jezior", "lake", "pond", "bagn", "swamp",
    ];
    const BANKS: [&str; 2] = ["bank", "brzeg"];
    const GRASS: [&str; 6] = ["grass", "traw", "laka", "meadow", "field", "pole"];
    const PLOWED: [&str; 2] = ["plowed", "orane"];
    // the name of the file only
    let name = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(name)
        .to_ascii_lowercase();
    if contains_any(&name, &NOT) {
        None
    } else if in_a_word(&name, &WATER) {
        let bank = contains_any(&name, &BANKS);
        Some(if bank { Growth::Grass } else { Growth::Water })
    } else {
        (in_a_word(&name, &GRASS) && !contains_any(&name, &PLOWED)).then_some(Growth::Grass)
    }
}

/// What a model is, by its name (with its folder): grass, or reeds by water.
pub fn of_model(name: &str) -> Option<Growth> {
    const WINTER: [&str; 4] = ["snow", "snieg", "zima", "winter"];
    const REEDS: [&str; 4] = ["sitow", "trzcin", "reed", "palka"];
    const GRASS: [&str; 9] = [
        "grass", "traw", "turzyc", "laka", "meadow", "chwast", "zboz", "kwiat", "flower",
    ];
    let name = name.to_ascii_lowercase();
    if contains_any(&name, &WINTER) {
        None
    } else if in_a_word(&name, &REEDS) {
        Some(Growth::Water)
    } else {
        in_a_word(&name, &GRASS).then_some(Growth::Grass)
    }
}

/// Any of the parts anywhere in the name: one which matches too much costs nothing, one which matches too little puts insects on the
/// snow.
fn contains_any(name: &str, parts: &[&str]) -> bool {
    parts.iter().any(|part| name.contains(part))
}

/// Any of the parts in a word of the name. Words are what is between the characters which aren't letters.
fn in_a_word(name: &str, parts: &[&str]) -> bool {
    let not_a_letter = |c: char| c.is_ascii() && !c.is_ascii_alphabetic();
    name.split(not_a_letter)
        .filter(|word| !word.is_empty())
        .any(|word| parts.iter().any(|part| part_of(word, part)))
}

/// A long part anywhere in the word (kostkagrass); a short one, a Polish stem, at its start only (not podstawa, przekaznik), and some
/// of them going on by an ending at most, not into another word (polerowany).
fn part_of(word: &str, part: &str) -> bool {
    const SHORT: usize = 4;
    const ENDING: usize = 4;
    const STEMS: [&str; 4] = ["pole", "staw", "rzek", "laka"];
    if part.len() > SHORT {
        return word.contains(part);
    }
    word.starts_with(part) && (!STEMS.contains(&part) || word.len() <= part.len() + ENDING)
}
