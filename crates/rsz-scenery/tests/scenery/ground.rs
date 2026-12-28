// SPDX-License-Identifier: MPL-2.0
//! Ground in the binary formats of the original. The files are written here as the original writes them.

use proptest::prelude::*;
use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::ground::{GroundError, GroundShapes, Region, TerrainFile};
use rsz_scenery::{BinaryGround, Item, LargeFile, LargeFiles, Options, Scenery, Sources};
use rsz_text::{Diagnostics, MemoryFiles, Severity};

const TRIANGLES: &str =
    "node -1 0 none triangles sand 0 0 0 0 1 0 0 0 end 0 0 1 0 1 0 0 1 end 1 0 0 0 1 0 1 0 endtri ";
const UP: [f32; 3] = [0.0, 1.0, 0.0];

/// Writes numbers as the original does.
#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn u16(&mut self, value: u16) -> &mut Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn u32(&mut self, value: u32) -> &mut Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn u64(&mut self, value: u64) -> &mut Self {
        self.0.extend(value.to_le_bytes());
        self
    }
    fn f32s(&mut self, values: &[f32]) -> &mut Self {
        self.0.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        self
    }
    fn f64s(&mut self, values: &[f64]) -> &mut Self {
        self.0.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        self
    }
    fn text(&mut self, text: &str) -> &mut Self {
        self.0.extend(text.as_bytes());
        self.0.push(0);
        self
    }
    fn area(&mut self) -> &mut Self {
        self.f64s(&[0.0; 3]).f32s(&[700.0])
    }
    /// Diffuse, ambient and specular.
    fn light(&mut self, diffuse: [f32; 3]) -> &mut Self {
        let [red, green, blue] = diffuse;
        self.f32s(&[red, green, blue, 1.0])
            .f32s(&[0.2, 0.2, 0.2, 1.0])
            .f32s(&[0.0, 0.0, 0.0, 1.0])
    }
    fn triangle(&mut self, extra: bool) -> &mut Self {
        for [x, z] in [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0]] {
            self.f32s(&[x, 2.0, z]).f32s(&UP).f32s(&[x, z]);
            if extra {
                self.f32s(&[9.0; 4]);
            }
        }
        self
    }
    fn shape(&mut self, material: &str, visible: bool, extra: bool) -> &mut Self {
        self.text("a name").area().f64s(&[0.0, f64::MAX]);
        self.u16(u16::from(visible)).u16(0).u16(u16::from(extra));
        self.text(material).light([0.8; 3]).f64s(&[10.0, 0.0, -20.0]);
        self.u32(3).triangle(extra)
    }
}

/// An `.sbt` file with one square: three shapes, one of them not to be seen, and a line.
fn region() -> Vec<u8> {
    let mut square = Bytes::default();
    square.area().u32(2);
    square
        .shape("textures/Grass", true, false)
        .shape("hidden", false, false);
    for cell in 0..16 {
        square.area();
        if cell != 3 {
            square.u32(0).u32(0).u32(0);
            continue;
        }
        square.u32(0).u32(1).shape("dir\\glass@", true, true).u32(1);
        square.text("").area().f64s(&[4.0, 250_000.0]).u16(1).f32s(&[1.5]);
        square.light([1.0, 0.0, 0.5]).f64s(&[1.0, 2.0, 3.0]).u32(2);
        for x in [0.0, 5.0] {
            square.f32s(&[x, 0.0, 0.0]).f32s(&[0.0; 5]);
        }
    }
    let mut file = Bytes::default();
    file.0.extend(b"EU07SBT2");
    // the square from 0 to 1000 to both sides
    file.u32(1).u32(250 * 500 + 250).u32(square.0.len() as u32 + 8);
    file.0.extend(square.0);
    file.0
}

/// A `.btf` file with one square of one shape, and a text besides.
fn terrain_file() -> Vec<u8> {
    let extra = "node -1 0 swept memcell 1 2 3 x 0 0 none endmemcell";
    let mut square = Bytes::default();
    square.0.extend(b"BTFS");
    square.u32(250 * 500 + 250).u32(1);
    square.u32(1).u32(5).f64s(&[0.0, 10_000.0]).light([0.5; 3]);
    square.area().u32(3).triangle(false);
    let names = "first\0textures/sand\0";
    let start = 60 + names.len() as u64 + 20;
    let mut file = Bytes::default();
    file.0.extend(b"EU07BTF2");
    file.u64(1234).u32(99).u32(1000).u32(250).u32(500);
    file.u32(2)
        .u32(1)
        .u64(3)
        .u64(start + square.0.len() as u64)
        .u32(extra.len() as u32);
    file.0.extend(names.as_bytes());
    file.u32(250 * 500 + 250)
        .u64(start)
        .u32(square.0.len() as u32)
        .f32s(&[700.0]);
    file.0.extend(square.0);
    file.0.extend(extra.as_bytes());
    file.0
}

fn files(files: &[(&str, &[u8])]) -> MemoryFiles {
    let mut memory = MemoryFiles::default();
    for (path, content) in files {
        memory.insert(&format!("scenery/{path}"), content);
    }
    memory
}

fn read(files: &MemoryFiles, binary_ground: BinaryGround) -> (Scenery, Vec<String>) {
    let sources = Sources {
        large: Some(files),
        ..Sources::whole(files)
    };
    let options = Options {
        binary_ground,
        ..Options::default()
    };
    let diagnostics = Diagnostics::default();
    let scenery = Scenery::read_from(&sources, "test.scn", &options, &diagnostics).unwrap();
    let faults = diagnostics.list().iter().map(ToString::to_string).collect();
    (scenery, faults)
}

fn materials(scenery: &Scenery) -> Vec<&str> {
    let chunks = scenery.triangles.iter();
    chunks
        .map(|chunk| chunk.surface.material.as_deref().unwrap_or(""))
        .collect()
}

#[test]
fn a_region_file_has_its_shapes_by_squares() {
    let files = files(&[("a.sbt", &region())]);
    let mut file = Region::open(&files, "scenery/a.sbt").unwrap();
    let square = file.squares()[0];
    assert_eq!(square.middle(), DVec3::new(500.0, 0.0, 500.0));
    let GroundShapes { triangles, lines } = file.read(&square).unwrap();
    assert_eq!(triangles.len(), 2);
    let [grass, glass] = [&triangles[0], &triangles[1]];
    assert_eq!(grass.surface.material.as_deref(), Some("grass"));
    assert_eq!((grass.surface.range_min, grass.surface.range_max), (0.0, None));
    assert_eq!(
        (grass.surface.diffuse, grass.surface.ambient),
        ([0.8; 3], [0.2; 3])
    );
    assert_eq!(grass.origin, DVec3::new(10.0, 0.0, -20.0));
    assert_eq!(glass.surface.material.as_deref(), Some("dir/glass@"));
    // what the shaders get with a vertex is passed over
    assert_eq!(glass.vertices, grass.vertices);
    assert_eq!(glass.vertices[1].position, [0.0, 2.0, 1.0]);
    assert_eq!((glass.vertices[1].normal, glass.vertices[2].uv), (UP, [1.0, 0.0]));
    let line = &lines[0];
    assert_eq!((line.look.colour, line.look.width), ([1.0, 0.0, 0.5], 1.5));
    assert_eq!((line.look.range_min, line.look.range_max), (2.0, Some(500.0)));
    assert_eq!(line.points, [[0.0; 3], [5.0, 0.0, 0.0]]);
}

#[test]
fn a_damaged_region_file_is_refused() {
    let whole = region();
    let open = |content: &[u8]| {
        let files = files(&[("a.sbt", content)]);
        let mut file = Region::open(&files, "scenery/a.sbt")?;
        let square = file.squares()[0];
        file.read(&square)
    };
    assert!(open(&whole).is_ok());
    let damaged = |change: &dyn Fn(&mut Vec<u8>)| {
        let mut content = whole.clone();
        change(&mut content);
        open(&content)
    };
    // the first version is refused by the original too
    let older = damaged(&|file| file[7] = 1);
    assert!(matches!(older, Err(GroundError::Unknown)));
    for change in [
        &(|file: &mut Vec<u8>| file.push(0)) as &dyn Fn(&mut Vec<u8>),
        &|file| file.truncate(file.len() - 1),
        &|file| file[8] = 2,
        &|file| file[8..12].fill(255),
        &|file| file[12..16].fill(255),
        &|file| file[16] = 3,
        // the count of the shapes
        &|file| file[48] = 9,
    ] {
        assert!(matches!(damaged(change), Err(GroundError::Damaged(_))));
    }
    let missing = Region::open(&MemoryFiles::default(), "a.sbt");
    assert!(matches!(missing, Err(GroundError::Read(_))));
}

#[test]
fn a_region_file_stands_in_for_a_text_which_is_gone() {
    let main =
        format!("terrain land.sbt endterrain include land_ter.scm end {TRIANGLES} FirstInit {TRIANGLES}");
    let binary = region();
    let gone = files(&[("test.scn", main.as_bytes()), ("land.sbt", &binary)]);
    let there = files(&[
        ("test.scn", main.as_bytes()),
        ("land.sbt", &binary),
        ("land_ter.scm", TRIANGLES.as_bytes()),
    ]);
    for (files, how, expected) in [
        (&gone, BinaryGround::WhereTextIsGone, vec!["dir/glass@", "grass"]),
        (&gone, BinaryGround::Never, vec!["sand"]),
        (&there, BinaryGround::WhereTextIsGone, vec!["sand"]),
        (&there, BinaryGround::AsTheOriginal, vec!["dir/glass@", "grass"]),
    ] {
        let (scenery, faults) = read(files, how);
        assert_eq!(materials(&scenery), expected, "{how:?} {faults:?}");
        assert_eq!(scenery.lines.len(), usize::from(expected.len() == 2));
        assert!(matches!(&scenery.entries[0].item, Item::BinaryTerrain(name) if &**name == "land.sbt"));
    }
    let (scenery, _) = read(&gone, BinaryGround::WhereTextIsGone);
    let grass = &scenery.triangles[1];
    let place = grass.origin + Vec3::from(grass.vertices[2].position).as_dvec3();
    assert_eq!(
        (place, &*grass.at.file),
        (DVec3::new(11.0, 2.0, -20.0), "scenery/land.sbt")
    );
}

#[test]
fn a_region_file_and_the_text_never_mix() {
    let binary = region();
    let of = |main: &str| {
        let main = files(&[
            ("test.scn", main.as_bytes()),
            ("land.sbt", &binary),
            ("broken.sbt", b"nothing"),
            ("more.txtf", TRIANGLES.as_bytes()),
        ]);
        let (scenery, faults) = read(&main, BinaryGround::AsTheOriginal);
        let materials: Vec<String> = materials(&scenery).into_iter().map(str::to_owned).collect();
        (materials.join(" "), faults.join("\n"))
    };
    let (found, faults) = of(&format!("{TRIANGLES} terrain land.sbt endterrain"));
    assert_eq!(found, "sand");
    assert!(
        faults.contains("shapes were read from the text before it"),
        "{faults}"
    );
    // one which can't be used takes the others along, as long as nothing was passed over for them
    let (found, faults) = of(&format!("terrain land.sbt broken.sbt endterrain {TRIANGLES}"));
    assert_eq!(found, "sand");
    assert!(faults.contains("unknown type or version"), "{faults}");
    let (found, faults) = of(&format!(
        "terrain land.sbt endterrain {TRIANGLES} terrain broken.sbt endterrain"
    ));
    assert_eq!(found, "dir/glass@ grass");
    assert!(faults.contains("will be missing"), "{faults}");
    // a file of the newer kind comes before one of the older
    let (found, _) = of("terrain land.sbt more.txtf endterrain");
    assert_eq!(found, "sand");
    let (found, faults) = of("terrain land.sbt endterrain FirstInit terrain more.txtf endterrain");
    assert_eq!(found, "dir/glass@ grass");
    assert!(faults.contains("comes from an .sbt file already"), "{faults}");
    let (found, faults) = of("terrain land.sbt endterrain terrain land.sbt endterrain");
    assert_eq!(found, "dir/glass@ grass");
    assert!(faults.contains("in use already"), "{faults}");
}

#[test]
fn a_terrain_file_stands_in_for_its_text() {
    let binary = terrain_file();
    let mut opened = TerrainFile::open(&files(&[("a.btf", &binary)]), "scenery/a.btf").unwrap();
    assert_eq!(opened.source(), (1234, 99));
    let square = opened.squares()[0];
    let shapes = opened.read(&square).unwrap();
    assert_eq!(shapes.triangles[0].surface.material.as_deref(), Some("sand"));
    assert_eq!(shapes.triangles[0].surface.range_max, Some(100.0));
    assert_eq!(shapes.triangles[0].origin, DVec3::new(500.0, 0.0, 500.0));

    let of = |main: &str| {
        read(
            &files(&[("test.scn", main.as_bytes()), ("a.btf", &binary)]),
            BinaryGround::Never,
        )
    };
    let (scenery, faults) = of("terrain a.txtf endterrain");
    assert_eq!(faults, [""; 0]);
    assert_eq!(materials(&scenery), ["sand"]);
    // its text comes along
    assert_eq!(scenery.entries[0].item.kind(), "memcell");
    let (scenery, faults) = of("origin 1 0 0 terrain a.btf endterrain endorigin");
    assert!(
        scenery.triangles.is_empty() && faults[0].contains("can't be moved"),
        "{faults:?}"
    );
    let (_, faults) = of("terrain b.btf endterrain");
    assert!(faults[0].contains("b.txtf"), "{faults:?}");
}

#[test]
fn the_squares_of_a_terrain_file_are_each_there_once() {
    let whole = terrain_file();
    let refusal = |file: &[u8]| {
        let files = files(&[("a.btf", file)]);
        TerrainFile::open(&files, "scenery/a.btf")
            .err()
            .map(|error| error.to_string())
    };
    assert_eq!(refusal(&whole), None);
    let (squares, entry) = (36, 60 + "first\0textures/sand\0".len());
    // the same entry of the list once more, or that of another square with the same content
    for (index, expected) in [(0, "a square twice"), (1, "lie over each other")] {
        let mut file = whole.clone();
        let mut again = whole[entry..entry + 20].to_vec();
        again[0] += index;
        // its content is most of the file
        let most = u32::try_from(whole.len() - 10).unwrap().to_le_bytes();
        for at in [entry, entry + 20] {
            if at > entry {
                file.splice(at..at, again.iter().copied());
            }
            file[at + 4..at + 12].copy_from_slice(&0_u64.to_le_bytes());
            file[at + 12..at + 16].copy_from_slice(&most);
        }
        file[squares..squares + 4].copy_from_slice(&2_u32.to_le_bytes());
        let refusal = refusal(&file).expect("it is refused");
        assert!(refusal.contains(expected), "{refusal}");
    }
}

/// Files which say they are large, and can't be read.
struct Claiming(MemoryFiles, u64);

impl LargeFiles for Claiming {
    fn open_large(&self, path: &str) -> std::io::Result<Box<dyn LargeFile>> {
        match path.ends_with("land.scm") {
            true => Ok(Box::new(Claimed(self.1))),
            false => self.0.open_large(path),
        }
    }
}

struct Claimed(u64);

impl LargeFile for Claimed {
    fn size(&self) -> u64 {
        self.0
    }

    fn read_at(&mut self, _: u64, _: usize) -> std::io::Result<Vec<u8>> {
        Err(std::io::ErrorKind::UnexpectedEof.into())
    }
}

#[test]
fn files_of_terrain_have_a_limit_together() {
    let main = "include land.scm end include land.scm end include land.scm end";
    let files = Claiming(
        files(&[("test.scn", main.as_bytes())]),
        rsz_text::MAX_INCLUDED_BYTES / 2,
    );
    let sources = Sources {
        large: Some(&files),
        ..Sources::whole(&files.0)
    };
    let diagnostics = Diagnostics::default();
    Scenery::read_from(&sources, "test.scn", &Options::default(), &diagnostics).unwrap();
    let faults: Vec<String> = diagnostics.list().iter().map(ToString::to_string).collect();
    let of = |part: &str| faults.iter().filter(|fault| fault.contains(part)).count();
    // two are begun, the third would be too much
    assert_eq!(
        (of("can't be read to its end"), of("is left out")),
        (1, 1),
        "{faults:?}"
    );
}

#[test]
fn faults_of_large_files_tell_the_whole_way() {
    let mut land = TRIANGLES
        .replace(' ', "\n")
        .repeat(5 * 1024 * 1024 / TRIANGLES.len());
    land += "node -1 0 none triangles grass 0 0 0 0 1 0 0 0 end 0 0 1 0 1 0 0 0 end 0 0 0 0 1 0 0 0 endtri\n";
    let main = files(&[
        ("test.scn", b"\ninclude map.scm end"),
        ("map.scm", b"include land.scm end"),
        ("land.scm", land.as_bytes()),
    ]);
    for large in [true, false] {
        let sources = Sources {
            large: large.then_some(&main),
            ..Sources::whole(&main)
        };
        let diagnostics = Diagnostics::default();
        let scenery = Scenery::read_from(&sources, "test.scn", &Options::default(), &diagnostics).unwrap();
        assert_eq!(materials(&scenery).last(), Some(&"sand"));
        let faults = diagnostics.list();
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert_eq!(faults[0].severity, Severity::Warning);
        assert_eq!(faults[0].at.line as usize, land.lines().count());
        let way: Vec<String> = faults[0].included_from.iter().map(ToString::to_string).collect();
        assert_eq!(way, ["scenery/map.scm:1", "scenery/test.scn:2"]);
    }
}

proptest! {
    #[test]
    fn damaged_files_do_no_harm(at in 0_usize..1500, value: u8, length in 0_usize..1500, terrain: bool) {
        let mut content = if terrain { terrain_file() } else { region() };
        if let Some(byte) = content.get_mut(at) {
            *byte = value;
        }
        content.truncate(length.max(100));
        let files = files(&[("a", &content)]);
        if terrain {
            if let Ok(mut file) = TerrainFile::open(&files, "scenery/a") {
                for square in file.squares().to_vec() {
                    let _ = file.read(&square);
                }
                let _ = file.extra();
            }
        } else if let Ok(mut file) = Region::open(&files, "scenery/a") {
            for square in file.squares().to_vec() {
                let _ = file.read(&square);
            }
        }
    }
}
