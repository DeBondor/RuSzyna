// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp
//! The description of a terrain, `terrain.yaml`.

use rsz_core::glam::DVec2;
use rsz_text::{Diagnostics, Files, decode};

use super::corridor::{Corridor, CorridorPoint, NaturalShape};
use super::patch::{Patch, read_patch, read_patches_file};
use super::yaml::{Node, Teller, parse};
use super::{USUAL_SPACING, valid_spacing};

/// A larger description is refused.
const MOST_BYTES: usize = 1 << 28;
/// The file the patches are in where the name given isn't a plain one.
const USUAL_PATCHES: &str = "patches.txt";
/// The material of the ground where the description has none.
const USUAL_LAYER: &str = "grass";

/// A material of the ground. The same one can be there more than once, turned another way.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layer {
    /// Its name.
    pub material: String,
    /// The size its textures repeat at, metres. `None`: the one the material has, or 8 m.
    pub size: Option<f32>,
    /// How far its textures are turned, degrees, counterclockwise as seen from above.
    pub rotation: f32,
}

/// Water: a level surface, or that of a stream, which goes down.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WaterBody {
    /// Its name.
    pub name: String,
    /// The height of its surface.
    pub level: f64,
    /// Its material. `None`: that of [`Manifest::water_material`].
    pub material: Option<String>,
    /// The size its texture repeats at, metres. `None`: the one the material has, or 8 m.
    pub size: Option<f32>,
    /// Its shore (x, z), three points at least.
    pub outline: Vec<DVec2>,
    /// Of a stream (MaSzyna #1476): its outline is one bank and then the other the way back, and these are the heights of the pairs of
    /// its points across the stream: of the first and the last, of the second and the last but one and so on. Empty: level all over.
    pub levels: Vec<f64>,
}

impl WaterBody {
    /// The height of the surface at a point of the outline.
    pub fn level_at(&self, index: usize) -> f64 {
        let across = self.outline.len().saturating_sub(1).saturating_sub(index);
        let level = self.levels.get(index.min(across));
        level.copied().unwrap_or(self.level)
    }
}

/// The shape of the plants of a kind of grass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Plant {
    /// A blade which narrows to its tip.
    #[default]
    Blade,
    /// A stalk with an ear on top, as wheat.
    Cereal,
    /// An ear with awns, as barley and rye.
    Awned,
    /// A stalk with loose spikelets around its top, as oats.
    Panicle,
    /// A stalk with flowers or pods on top.
    Rape,
    /// A stalk cut flat.
    Stubble,
    /// A stalk lying on the ground.
    Straw,
}

impl Plant {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "blade" => Self::Blade,
            "cereal" => Self::Cereal,
            "awned" => Self::Awned,
            "panicle" => Self::Panicle,
            "rape" => Self::Rape,
            "stubble" => Self::Stubble,
            "straw" => Self::Straw,
            _ => return None,
        })
    }
}

/// A kind of grass or of a crop. Colours are as seen (sRGB), 0 to 1; sizes in metres.
#[derive(Clone, Debug, PartialEq)]
pub struct GrassKind {
    /// Its name.
    pub name: String,
    /// The colour at the root.
    pub base: [f32; 3],
    /// The colour at the tip.
    pub tip: [f32; 3],
    /// The colour of the tips in autumn and winter.
    pub dry: [f32; 3],
    /// The height of a usual plant.
    pub height: f32,
    /// How much the heights differ, either way, as a part of the height.
    pub variation: f32,
    /// The width at the root.
    pub width: f32,
    /// Plants on a square metre where it is as dense as it gets.
    pub density: f32,
    /// How far the tips lean over, as a part of the height.
    pub bend: f32,
    /// How much it follows the seasons: 0 not at all, 1 fully.
    pub seasonal: f32,
    /// The shape of the plant.
    pub plant: Plant,
    /// The colour of the ear, of the flowers or of the cut end.
    pub head: [f32; 3],
    /// The length of the ear.
    pub head_length: f32,
    /// The width of the ear.
    pub head_width: f32,
    /// How the ear bows: 0 upright, 1 hanging down.
    pub head_droop: f32,
    /// The length of the awns.
    pub awns: f32,
    /// How much of the sun comes through the leaves, 0 to 1.
    pub translucency: f32,
    /// How the leaves shine when the light falls along them, 0 to 1.
    pub sheen: f32,
    /// How far it is drawn, metres. `None`: as far as grass is.
    pub reach: Option<f32>,
}

impl Default for GrassKind {
    fn default() -> Self {
        Self {
            name: String::new(),
            base: [0.22, 0.33, 0.09],
            tip: [0.58, 0.68, 0.27],
            dry: [0.74, 0.66, 0.40],
            height: 0.25,
            variation: 0.45,
            width: 0.02,
            density: 90.0,
            bend: 0.3,
            seasonal: 1.0,
            plant: Plant::Blade,
            head: [0.0; 3],
            head_length: 0.0,
            head_width: 0.0,
            head_droop: 0.0,
            awns: 0.0,
            translucency: 0.0,
            sheen: 0.0,
            reach: None,
        }
    }
}

/// The description of a terrain.
#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    /// The materials of the ground, one at least. The first is on what isn't painted.
    pub layers: Vec<Layer>,
    /// The material of water which has none of its own.
    pub water_material: String,
    /// The spacing of new squares.
    pub spacing: f32,
    /// Waters.
    pub water: Vec<WaterBody>,
    /// Pieces of the ground with a surface of their own.
    pub patches: Vec<Patch>,
    /// The tracks and the roads cut into the ground. The heights in the packs have them already.
    pub corridors: Vec<Corridor>,
    /// The kinds of grass.
    pub grass: Vec<GrassKind>,
}

impl Default for Manifest {
    fn default() -> Self {
        Self {
            layers: vec![Layer {
                material: USUAL_LAYER.to_owned(),
                ..Layer::default()
            }],
            water_material: "water".to_owned(),
            spacing: USUAL_SPACING,
            water: Vec::new(),
            patches: Vec::new(),
            corridors: Vec::new(),
            grass: Vec::new(),
        }
    }
}

impl Manifest {
    /// Reads `terrain.yaml` of the folder, which ends with `/`, and the file with the patches it may name. Without the file, or with
    /// a broken one, the terrain has one material; what is wrong goes to the diagnostics.
    pub fn read(files: &dyn Files, folder: &str, diagnostics: &Diagnostics) -> Self {
        let path = format!("{folder}terrain.yaml");
        let teller = Teller {
            file: &path,
            diagnostics,
        };
        let bytes = match files.open(&path) {
            Ok(bytes) if bytes.len() <= MOST_BYTES => bytes,
            Ok(_) => {
                teller.warn(0, "the description of the terrain is too large".to_owned());
                return Self::default();
            }
            Err(error) => {
                teller.warn(0, format!("there is no description of the terrain: {error}"));
                return Self::default();
            }
        };
        let text = decode(bytes.as_slice());
        let Some(document) = parse(&text, &teller) else {
            return Self::default();
        };
        let mut manifest = Self::of(&document, &teller);
        if let Some(name) = document.get("patches_file") {
            let given = name.text().unwrap_or_default();
            // it comes from who knows whom, so it isn't let out of its folder
            let plain = !given.is_empty() && !given.starts_with('.') && !given.contains(['/', '\\', ':']);
            let file = if plain { given } else { USUAL_PATCHES };
            if !plain {
                let message =
                    format!("\"patches_file\" isn't a plain name of a file, {USUAL_PATCHES} is read");
                teller.warn(name.line, message);
            }
            match files.open(&format!("{folder}{file}")) {
                Ok(bytes) => read_patches_file(&decode(bytes.as_slice()), &mut manifest.patches),
                Err(error) => teller.warn(name.line, format!("{folder}{file} can't be opened: {error}")),
            }
        }
        manifest
    }

    fn of(document: &Node, teller: &Teller<'_>) -> Self {
        let mut manifest = Self::default();
        let layers = document.list_of("layers").iter();
        let layers: Vec<Layer> = layers.filter_map(|layer| read_layer(layer, teller)).collect();
        if !layers.is_empty() {
            manifest.layers = layers;
        }
        if let Some(material) = document.text_of("water_material") {
            manifest.water_material = material;
        }
        if let Some(spacing) = document.number_of("spacing", teller) {
            manifest.spacing = valid_spacing(spacing as f32);
        }
        let water = document.list_of("water").iter();
        manifest.water = water.filter_map(|water| read_water(water, teller)).collect();
        let patches = document.list_of("patches").iter();
        manifest.patches = patches.filter_map(|patch| read_patch(patch, teller)).collect();
        let corridors = document.list_of("modifiers").iter();
        manifest.corridors = corridors
            .filter_map(|corridor| read_corridor(corridor, teller))
            .collect();
        let grass = document.list_of("grass").iter();
        manifest.grass = grass.map(|kind| read_grass(kind, teller)).collect();
        manifest
    }
}

/// A size in metres; 0 stands for none given.
pub(super) fn size(entry: &Node, teller: &Teller<'_>) -> Option<f32> {
    let size = entry.number_of("size", teller)? as f32;
    (size > 0.0).then_some(size)
}

pub(super) fn outline(entry: &Node, teller: &Teller<'_>) -> Vec<DVec2> {
    let points = entry.list_of("outline").iter();
    points
        .filter_map(|point| point.numbers(teller).map(DVec2::from_array))
        .collect()
}

fn read_layer(entry: &Node, teller: &Teller<'_>) -> Option<Layer> {
    let material = match entry.text() {
        Some(name) => name.to_owned(),
        None => entry.text_of("material").unwrap_or_default(),
    };
    (!material.is_empty()).then(|| Layer {
        material,
        size: size(entry, teller),
        rotation: entry.number_of("rotation", teller).unwrap_or(0.0) as f32,
    })
}

fn read_water(entry: &Node, teller: &Teller<'_>) -> Option<WaterBody> {
    let outline = outline(entry, teller);
    let water = WaterBody {
        name: entry.text_of("name").unwrap_or_default(),
        level: entry.number_of("level", teller).unwrap_or(0.0),
        material: entry.text_of("material"),
        size: size(entry, teller),
        levels: read_levels(entry, outline.len(), teller),
        outline,
    };
    (water.outline.len() >= 3).then_some(water)
}

/// The heights of a stream, one for each pair of the points of its outline. None at all if they don't fit: it is level then.
fn read_levels(entry: &Node, points: usize, teller: &Teller<'_>) -> Vec<f64> {
    let Some(node) = entry.get("levels") else {
        return Vec::new();
    };
    let levels: Vec<f64> = node
        .list()
        .iter()
        .filter_map(|level| level.number(teller))
        .collect();
    if 2 * levels.len() != points || levels.len() != node.list().len() {
        let message = format!("a water with {points} points needs half as many \"levels\", it is level");
        teller.warn(node.line, message);
        return Vec::new();
    }
    levels
}

fn read_corridor(entry: &Node, teller: &Teller<'_>) -> Option<Corridor> {
    let usual = Corridor::default();
    let number = |key, usual| entry.number_of(key, teller).unwrap_or(usual);
    let mut natural = NaturalShape::default();
    if let Some(shape) = entry.get("natural") {
        for (key, value) in [
            ("wander", &mut natural.wander),
            ("scale", &mut natural.scale),
            ("gentler", &mut natural.gentler),
            ("soften", &mut natural.soften),
            ("roughness", &mut natural.roughness),
        ] {
            *value = shape.number_of(key, teller).unwrap_or(*value).max(0.0);
        }
        natural.scale = natural.scale.max(0.5);
    }
    let points = entry.list_of("points").iter().filter_map(|point| {
        let [x, z, height, half_width] = point.numbers(teller)?;
        Some(CorridorPoint {
            position: DVec2::new(x, z),
            height,
            half_width,
        })
    });
    let corridor = Corridor {
        name: entry.text_of("name").unwrap_or_default(),
        slope: number("slope", usual.slope),
        reach: number("reach", usual.reach),
        rounding: number("rounding", usual.rounding),
        open_start: entry.flag_of("open_start", teller).unwrap_or(false),
        open_end: entry.flag_of("open_end", teller).unwrap_or(false),
        natural,
        points: points.collect(),
    };
    (corridor.points.len() >= 2).then_some(corridor)
}

fn read_grass(entry: &Node, teller: &Teller<'_>) -> GrassKind {
    let mut kind = GrassKind {
        name: entry.text_of("name").unwrap_or_default(),
        ..GrassKind::default()
    };
    for (key, colour) in [
        ("base", &mut kind.base),
        ("tip", &mut kind.tip),
        ("dry", &mut kind.dry),
        ("head", &mut kind.head),
    ] {
        let given = entry.get(key).and_then(|colour| colour.numbers::<3>(teller));
        if let Some(given) = given {
            *colour = given.map(|part| part.clamp(0.0, 1.0) as f32);
        }
    }
    const ANY: f64 = 1e6;
    for (key, value, least, most) in [
        ("height", &mut kind.height, 0.01, ANY),
        ("variation", &mut kind.variation, 0.0, 1.0),
        ("width", &mut kind.width, 0.001, ANY),
        ("density", &mut kind.density, 0.0, ANY),
        ("bend", &mut kind.bend, 0.0, 1.0),
        ("seasonal", &mut kind.seasonal, 0.0, 1.0),
        ("head_length", &mut kind.head_length, 0.0, 1.0),
        ("head_width", &mut kind.head_width, 0.0, 0.2),
        ("head_droop", &mut kind.head_droop, 0.0, 1.0),
        ("awns", &mut kind.awns, 0.0, 0.5),
        ("translucency", &mut kind.translucency, 0.0, 1.0),
        ("sheen", &mut kind.sheen, 0.0, 1.0),
    ] {
        if let Some(given) = entry.number_of(key, teller) {
            *value = given.clamp(least, most) as f32;
        }
    }
    let reach = entry.number_of("reach", teller);
    kind.reach = reach
        .map(|reach| reach.min(1000.0) as f32)
        .filter(|reach| *reach > 0.0);
    if let Some(name) = entry.get("archetype") {
        let known = name.text().and_then(Plant::from_name);
        if known.is_none() {
            teller.warn(
                name.line,
                "unknown shape of a plant, a blade of grass is taken".to_owned(),
            );
        }
        kind.plant = known.unwrap_or_default();
    }
    kind
}

#[cfg(test)]
mod tests {
    use rsz_text::MemoryFiles;

    use super::*;
    use crate::heightmap::{PatchGrass, PatchGround};

    const TEXT: &str = r#"
version: 1
compress: true
spacing: 1.2
water_material: lake
layers:
  - grass
  - {material: field, size: 12, rotation: 30}
  - {size: 3}
water:
  - name: pond
    level: 4.5
    outline: [[0, 0], [10, 0], [10, 10]]
  - name: a line
    outline: [[0, 0], [1, 1]]
  - name: stream
    level: 8
    outline: [[0, 3], [50, 3], [100, 3], [100, -3], [50, -3], [0, -3]]
    levels: [10, 9, 8]
patches_file: more.txt
patches:
  - {name: yard, material: gravel, lift: 0.1, outline: [[0, 0], [4, 0], [4, 4]], grid: [0, 0, 2, 3, 2], heights: [1, 2, 3, 4, 5, 6]}
  - {name: short, outline: [[0, 0], [4, 0], [4, 4]], grid: [0, 0, 2, 3, 2], heights: [1, 2]}
  - {name: painted, outline: [[0, 0], [4, 0], [4, 4]], paint: yes, feather: 2, noise_scale: 0.1, grass: -1}
modifiers:
  - name: track
    slope: 2
    natural: {wander: 1, scale: 0, soften: -3}
    open_end: true
    points: [[0, 0, 5, 3], [10, 0, 6, 3]]
  - points: [[0, 0, 5, 3]]
grass:
  - {name: rye, archetype: awned, base: [2, 0.5, -1], height: 1.4, awns: 3, reach: 5000}
"#;

    #[test]
    fn a_description_is_read() {
        let mut files = MemoryFiles::default();
        files.insert("terrain/t/terrain.yaml", TEXT);
        files.insert(
            "terrain/t/more.txt",
            "# comment\nlane\tasphalt\t4\t0\t0.02\t1\tsurface\t0\t0\t4\t0 0 5 0 5 5\t\t3\nold\t\t0\t0\t0\t2\t0 0 5 0 5 5\nbad\tx\n",
        );
        let diagnostics = Diagnostics::default();
        let manifest = Manifest::read(&files, "terrain/t/", &diagnostics);
        let faults = diagnostics.list();
        assert!(
            faults
                .iter()
                .all(|fault| fault.severity == rsz_text::Severity::Info)
        );
        assert_eq!(faults.len(), 1);
        assert_eq!(
            (manifest.spacing, manifest.water_material.as_str()),
            (1.0, "lake")
        );
        assert_eq!(manifest.layers.len(), 2);
        assert_eq!(
            manifest.layers[1],
            Layer {
                material: "field".into(),
                size: Some(12.0),
                rotation: 30.0
            }
        );
        let [pond, stream] = manifest.water.as_slice() else {
            panic!()
        };
        assert_eq!((pond.level, pond.level_at(1), pond.levels.len()), (4.5, 4.5, 0));
        assert_eq!(
            (stream.level, stream.levels.as_slice()),
            (8.0, [10.0, 9.0, 8.0].as_slice())
        );
        assert_eq!(
            [0, 5, 1, 4, 3].map(|index| stream.level_at(index)),
            [10.0, 10.0, 9.0, 9.0, 8.0]
        );
        let names: Vec<_> = manifest.patches.iter().map(|patch| patch.name.as_str()).collect();
        assert_eq!(names, ["yard", "painted", "lane", "old"]);
        let [yard, painted, lane, old] = manifest.patches.as_slice() else {
            panic!()
        };
        assert!(
            matches!(&yard.ground, PatchGround::Own { columns: 3, rows: 2, heights, .. } if heights.len() == 6)
        );
        let expected = PatchGround::Painted {
            feather: 2.0,
            noise: 0.0,
            noise_scale: 0.5,
        };
        assert_eq!((&painted.ground, painted.grass), (&expected, PatchGrass::Taken));
        assert_eq!(lane.ground, PatchGround::Follows { spacing: 1.0 });
        assert_eq!(
            (lane.material.as_deref(), lane.grass),
            (Some("asphalt"), PatchGrass::Kind(3))
        );
        assert_eq!((old.material.as_deref(), old.outline.len()), (None, 3));
        let [track] = manifest.corridors.as_slice() else {
            panic!()
        };
        assert_eq!((track.slope, track.reach, track.open_end), (2.0, 60.0, true));
        assert_eq!((track.natural.scale, track.natural.soften), (0.5, 0.0));
        let rye = &manifest.grass[0];
        assert_eq!(
            (rye.plant, rye.base, rye.awns),
            (Plant::Awned, [1.0, 0.5, 0.0], 0.5)
        );
        assert_eq!((rye.reach, rye.width), (Some(1000.0), 0.02));
    }

    #[test]
    fn a_stream_without_a_level_for_each_pair_of_its_points_is_level() {
        for levels in ["[10, 9]", "[10, 9, 8, 7]", "[10, high, 8]", "10"] {
            let text = format!(
                "water:\n  - level: 8\n    outline: [[0, 3], [50, 3], [100, 3], [100, -3], [50, -3], [0, -3]]\n    levels: {levels}\n"
            );
            let mut files = MemoryFiles::default();
            files.insert("t/terrain.yaml", &text);
            let diagnostics = Diagnostics::default();
            let manifest = Manifest::read(&files, "t/", &diagnostics);
            assert_eq!(
                (manifest.water.len(), manifest.water[0].levels.len()),
                (1, 0),
                "{levels}"
            );
            assert_eq!(manifest.water[0].level_at(0), 8.0);
            assert!(!diagnostics.list().is_empty(), "{levels}");
        }
    }

    #[test]
    fn a_broken_description_leaves_one_material() {
        for (text, faults) in [
            ("layers: [a, b", 1),
            ("spacing: wide\npatches_file: ../../secret.txt", 3),
            ("- 1", 0),
        ] {
            let mut files = MemoryFiles::default();
            files.insert("t/terrain.yaml", text);
            let diagnostics = Diagnostics::default();
            assert_eq!(Manifest::read(&files, "t/", &diagnostics), Manifest::default());
            assert_eq!(diagnostics.len(), faults, "{text}");
        }
        let diagnostics = Diagnostics::default();
        let missing = Manifest::read(&MemoryFiles::default(), "t/", &diagnostics);
        assert_eq!((missing, diagnostics.len()), (Manifest::default(), 1));
    }
}
