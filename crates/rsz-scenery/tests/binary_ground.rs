// SPDX-License-Identifier: MPL-2.0
//! Reads the `.btf` files of an installation, and compares its `.sbt` files with the texts they were made from:
//! `cargo test --release -p rsz-scenery --test binary_ground -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names some of the sceneries, with commas between them; `RSZ_PART` (0 to 3) takes a quarter of them.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::ground::{GroundError, Region, TerrainFile};
use rsz_scenery::{
    BinaryGround, Entry, Item, Lines, Options, Sources, Triangles, Vertex, Visitor, read_from,
};
use rsz_text::Diagnostics;
use rsz_vfs::{Layer, LayerSource, Vfs};

fn files() -> Option<Vfs> {
    let game = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&game)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

/// What stays the same however triangles are cut: the area by the material, and its middle.
#[derive(Default)]
struct Areas {
    of: BTreeMap<String, (f64, DVec3)>,
    triangles: u64,
    lines: u64,
    terrain_models: u64,
}

impl Areas {
    fn add(&mut self, material: Option<&str>, origin: DVec3, vertices: &[Vertex]) {
        // the texts name some with the extension of the file
        let material = material.unwrap_or("");
        let plain = [".dds", ".tga", ".png", ".bmp", ".mat"]
            .iter()
            .find_map(|extension| material.strip_suffix(extension));
        let sum = self.of.entry(plain.unwrap_or(material).to_owned()).or_default();
        for triangle in vertices.as_chunks::<3>().0 {
            let [a, b, c] = triangle.map(|vertex| Vec3::from(vertex.position).as_dvec3());
            let area = (b - a).cross(c - a).length() / 2.0;
            sum.0 += area;
            sum.1 += (origin + (a + b + c) / 3.0) * area;
            self.triangles += 1;
        }
    }

    fn whole(&self) -> f64 {
        self.of.values().map(|(area, _)| area).sum()
    }
}

impl Visitor for Areas {
    fn entry(&mut self, entry: Entry) {
        let terrain = matches!(&entry.item, Item::Model(model) if model.terrain);
        self.terrain_models += u64::from(terrain);
    }

    fn triangles(&mut self, triangles: Triangles) {
        let material = triangles.surface.material.as_deref();
        self.add(material, triangles.origin, &triangles.vertices);
    }

    fn lines(&mut self, lines: Lines) {
        self.lines += lines.points.len() as u64 / 2;
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn binary_files_have_the_ground_of_the_texts() {
    let Some(files) = files() else { return };
    let wanted = std::env::var("RSZ_SCENERY").ok();
    let part: Option<usize> = std::env::var("RSZ_PART").ok().and_then(|part| part.parse().ok());
    let mut names: Vec<String> = files
        .files_in("scenery")
        .expect("there are sceneries")
        .map(|file| file.path().file_name().to_owned())
        .filter(|name| name.to_lowercase().ends_with(".sbt"))
        .map(|name| name[..name.len() - 4].to_owned())
        .filter(|name| {
            let mut wanted = wanted.iter().flat_map(|names| names.split(',')).peekable();
            wanted.peek().is_none() || wanted.any(|wanted| wanted.eq_ignore_ascii_case(name))
        })
        .collect();
    names.sort();
    let names = names.into_iter().enumerate();
    for (_, name) in names.filter(|(index, _)| part.is_none_or(|part| index % 4 == part)) {
        let start = Instant::now();
        let mut binary = Areas::default();
        let mut region = match Region::open(&files, &format!("scenery/{name}.sbt")) {
            Ok(region) => region,
            Err(GroundError::Unknown) => {
                println!("{name}: of the first version, which the original refuses too");
                continue;
            }
            Err(error) => panic!("{name}: {error}"),
        };
        for square in region.squares().to_vec() {
            let shapes = region
                .read(&square)
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            for shape in shapes.triangles {
                binary.add(shape.surface.material.as_deref(), shape.origin, &shape.vertices);
            }
            binary.lines += shapes
                .lines
                .iter()
                .map(|lines| lines.points.len() as u64 / 2)
                .sum::<u64>();
        }
        let read = start.elapsed().as_secs_f64();
        let mut text = Areas::default();
        let options = Options {
            binary_ground: BinaryGround::Never,
            ..Options::default()
        };
        let diagnostics = Diagnostics::default();
        let start = Instant::now();
        read_from(
            &Sources::of_vfs(&files),
            &format!("{name}.scn"),
            &options,
            &diagnostics,
            &mut text,
        )
        .expect("the scenery is there");
        println!(
            "{name}: binary {read:.1} s, {} triangles, {:.6} km2, {} lines; text {:.1} s, {} triangles, {:.6} km2, {} lines, {} models of terrain",
            binary.triangles,
            binary.whole() / 1e6,
            binary.lines,
            start.elapsed().as_secs_f64(),
            text.triangles,
            text.whole() / 1e6,
            text.lines,
            text.terrain_models,
        );
        let mut same = 0;
        let mut others = Vec::new();
        for material in binary
            .of
            .keys()
            .chain(text.of.keys())
            .collect::<std::collections::BTreeSet<_>>()
        {
            let of = |areas: &Areas| areas.of.get(material).copied().unwrap_or_default();
            let ((a, middle_a), (b, middle_b)) = (of(&binary), of(&text));
            let apart = (middle_a - middle_b).length() / a.max(b).max(1.0);
            if (a - b).abs() <= 1e-3 * a.max(b).max(1.0) && apart < 0.5 {
                same += 1;
            } else {
                others.push(format!("{material:?}: {a:.0} m2 in the binary file, {b:.0} m2 in the text, middles {apart:.1} m apart"));
            }
        }
        println!(
            "  {same} materials with the same area and middle, {} others",
            others.len()
        );
        for other in others.iter().take(8) {
            println!("    {other}");
        }
    }
}

/// The list of squares of every `.btf` file, and the squares of the smaller ones.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_terrain_file() {
    let Some(files) = files() else { return };
    let (mut count, mut squares, mut triangles) = (0, 0, 0);
    let mut refused = Vec::new();
    for file in files.walk("scenery").into_iter().flatten() {
        if file.path().extension() != Some("btf") {
            continue;
        }
        count += 1;
        let mut opened = match TerrainFile::open(&files, file.path().as_str()) {
            Ok(opened) => opened,
            Err(error) => {
                refused.push(format!("{}: {error}", file.path()));
                continue;
            }
        };
        squares += opened.squares().len();
        for square in opened.squares().to_vec() {
            if file.indexed_size() < 50_000_000 {
                let shapes = opened
                    .read(&square)
                    .unwrap_or_else(|error| panic!("{}: {error}", file.path()));
                triangles += shapes
                    .triangles
                    .iter()
                    .map(|shape| shape.vertices.len() / 3)
                    .sum::<usize>();
            }
        }
    }
    println!("{count} files with {squares} squares, {triangles} triangles read; refused: {refused:#?}");
}

/// The one `.sbt` file which a scenery names. Its text is there too, so it is read only when asked for as the original does.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_binary_file_named_by_a_scenery() {
    let Some(files) = files() else { return };
    let name = "linia_107_poludnie.scn";
    for binary_ground in [
        BinaryGround::WhereTextIsGone,
        BinaryGround::Never,
        BinaryGround::AsTheOriginal,
    ] {
        let options = Options {
            binary_ground,
            ..Options::default()
        };
        let (diagnostics, mut areas, start) = (Diagnostics::default(), Areas::default(), Instant::now());
        read_from(&Sources::of_vfs(&files), name, &options, &diagnostics, &mut areas).expect("it is there");
        println!(
            "{binary_ground:?}: {:.1} s, {} triangles, {:.3} km2",
            start.elapsed().as_secs_f64(),
            areas.triangles,
            areas.whole() / 1e6
        );
        for fault in diagnostics.list() {
            if fault.message.contains("sbt") || fault.message.contains("the terrain") {
                println!("  {fault}");
            }
        }
    }
}
