// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldsource.cpp, world/worldsourcebinary.cpp, world/worldsourceprefab.cpp, world/scenarioindex.cpp
//! Writes packages and what goes with them, for these tests only.

use std::fmt::Write as _;

use rsz_scenery::world::{Header, Region, Stamp, StatementKind, Template};
use ruzstd::encoding::{CompressionLevel, compress_to_vec};

/// Fields of the binary form.
#[derive(Clone, Default)]
pub struct Fields(pub Vec<u8>);

impl Fields {
    pub fn u8(mut self, value: u8) -> Self {
        self.0.push(value);
        self
    }

    pub fn u32(mut self, value: u32) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    pub fn u64(mut self, value: u64) -> Self {
        self.0.extend(value.to_le_bytes());
        self
    }

    pub fn floats(mut self, values: [f32; 3]) -> Self {
        self.0.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        self
    }

    pub fn doubles(mut self, values: [f64; 3]) -> Self {
        self.0.extend(values.iter().flat_map(|value| value.to_le_bytes()));
        self
    }

    pub fn text(mut self, text: impl AsRef<[u8]>) -> Self {
        let text = text.as_ref();
        self = self.u64(text.len() as u64);
        self.0.extend(text);
        self
    }

    pub fn list<T>(self, items: &[T], write: impl Fn(Self, &T) -> Self) -> Self {
        items.iter().fold(self.u32(items.len() as u32), write)
    }

    /// The file: the head and the packed fields, some of them in each frame.
    pub fn pack(&self, kind: &[u8; 4], version: u32) -> Vec<u8> {
        self.pack_by(kind, version, 1 << 20)
    }

    pub fn pack_by(&self, kind: &[u8; 4], version: u32, frame: usize) -> Vec<u8> {
        let mut file = b"EU07".to_vec();
        file.extend(kind);
        file.extend(version.to_le_bytes());
        file.extend(0_u32.to_le_bytes());
        file.extend((self.0.len() as u64).to_le_bytes());
        let whole = [&self.0[..]];
        let parts: Vec<&[u8]> = match self.0.is_empty() {
            true => whole.to_vec(),
            false => self.0.chunks(frame).collect(),
        };
        for part in parts {
            file.extend(zstd_frame(part));
        }
        file
    }
}

/// A frame which says how much it has, as the original writes them. The encoder leaves that out, so it is put in.
fn zstd_frame(data: &[u8]) -> Vec<u8> {
    let mut frame = compress_to_vec(data, CompressionLevel::Fastest);
    assert_eq!(frame[4] & 0xE0, 0, "the head has a window and no size");
    frame[4] |= 0xC0;
    frame.splice(6..6, (data.len() as u64).to_le_bytes());
    frame
}

/// A use of a template.
#[derive(Clone, Debug)]
pub struct Use {
    pub definition: u64,
    pub file: &'static str,
    pub parameters: Vec<&'static str>,
    pub marks: &'static str,
    pub separators: Vec<&'static str>,
}

#[derive(Clone, Debug)]
pub enum Piece {
    Text(Vec<u8>),
    Use(Use),
}

impl Use {
    fn directive(&self) -> String {
        let mut words = vec!["include", self.file];
        words.extend(&self.parameters);
        words.push("end");
        let mut text = self.marks.to_owned();
        for (at, word) in words.iter().enumerate() {
            if at > 0 {
                text += self.separators.get(at - 1).unwrap_or(&" ");
            }
            text += word;
        }
        text
    }

    fn write(&self, fields: Fields) -> Fields {
        let mut fields = fields
            .u64(self.definition)
            .text(self.file)
            .list(&self.parameters, |fields, parameter| fields.text(parameter))
            .text(self.marks)
            .u8(u8::from(!self.separators.is_empty()));
        for separator in &self.separators {
            fields = fields.text(separator);
        }
        fields
    }
}

pub struct Run {
    pub region: Region,
    pub layer: &'static str,
    pub pieces: Vec<Piece>,
}

/// A package to be written. The regions of the header are those of the runs.
pub struct Package {
    pub header: Header,
    pub runs: Vec<Run>,
}

impl Package {
    /// The files of the package, by their paths in its folder. Versions 3 and 4 are of the text form.
    pub fn write(&self, version: u32) -> Vec<(String, Vec<u8>)> {
        let binary = version >= 5;
        let mut regions: Vec<Region> = self.runs.iter().map(|run| run.region).collect();
        regions.sort();
        regions.dedup();
        let header = Header {
            version,
            runs: self.runs.len() as u64,
            regions: regions.clone(),
            ..self.header.clone()
        };
        let mut files = Vec::new();
        if binary {
            files.push((
                "package.eu07".to_owned(),
                package_fields(&header).pack(b"ESPK", version),
            ));
        } else {
            files.push(("package.eu07".to_owned(), package_lines(&header).into_bytes()));
            files.push(("stands_for.scm".to_owned(), header.stands_for.clone()));
        }
        for region in regions {
            let runs = self
                .runs
                .iter()
                .enumerate()
                .filter(|(_, run)| run.region == region);
            let bytes = if binary {
                region_fields(region, version, runs.collect()).pack(b"ESRG", version)
            } else {
                let mut text = b"// a region\n".to_vec();
                for (number, run) in runs {
                    text.extend(format!("//$x {number} {}\n", run.layer).as_bytes());
                    text.extend(text_of(&run.pieces));
                }
                text
            };
            files.push((region.path(binary), bytes));
        }
        files
    }
}

pub fn text_of(pieces: &[Piece]) -> Vec<u8> {
    let mut text = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Text(part) => text.extend(part),
            Piece::Use(part) => text.extend(part.directive().as_bytes()),
        }
    }
    text
}

fn region_fields(region: Region, version: u32, runs: Vec<(usize, &Run)>) -> Fields {
    let mut fields = Fields::default()
        .u8(region.surroundings.into())
        .u64(region.number)
        .u64(runs.len() as u64);
    for (number, run) in runs {
        fields = fields.u64(number as u64).text(run.layer);
        if version < 6 {
            fields = fields.text(text_of(&run.pieces));
            continue;
        }
        fields = fields.u64(run.pieces.len() as u64);
        for piece in &run.pieces {
            fields = match piece {
                Piece::Text(text) => fields.u8(0).text(text),
                Piece::Use(part) => part.write(fields.u8(1)),
            };
        }
    }
    fields
}

pub fn package_fields(header: &Header) -> Fields {
    Fields::default()
        .u8(0)
        .u64(header.source)
        .u64(header.runs)
        .floats(header.rotation)
        .u8(header.origin.is_some().into())
        .doubles(header.origin.unwrap_or_default())
        .u8(header.scale.is_some().into())
        .floats(header.scale.unwrap_or_default())
        .u64(0)
        .text(&header.stands_for)
        .list(&header.files, |fields, file| fields.text(file))
        .list(&header.layers, |fields, file| fields.text(file))
        .list(&header.regions, |fields, region| {
            fields.u8(region.surroundings.into()).u64(region.number)
        })
        .list(&header.stamps, |fields, stamp| {
            fields.u64(stamp.size).u64(stamp.time).u64(stamp.content)
        })
}

pub fn package_lines(header: &Header) -> String {
    let mut text = format!(
        "// a package\nversion {}\nsource {:016x}\nruns {}\n",
        header.version, header.source, header.runs
    );
    let [x, y, z] = header.rotation;
    writeln!(text, "rotation {x} {y} {z}").unwrap();
    if let Some([x, y, z]) = header.origin {
        writeln!(text, "origin {x} {y} {z}").unwrap();
    }
    if let Some([x, y, z]) = header.scale {
        writeln!(text, "scale {x} {y} {z}").unwrap();
    }
    for file in &header.files {
        writeln!(text, "file {file}").unwrap();
    }
    for stamp in &header.stamps {
        writeln!(
            text,
            "stamp {:x} {:x} {:x}",
            stamp.size, stamp.time, stamp.content
        )
        .unwrap();
    }
    for layer in &header.layers {
        writeln!(text, "layer {layer}").unwrap();
    }
    for region in &header.regions {
        writeln!(text, "region {}", region.path(false)).unwrap();
    }
    text
}

fn fnv(hash: u64, bytes: &[u8]) -> u64 {
    let step = |hash: u64, byte: &u8| (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01B3);
    bytes.iter().fold(hash, step)
}

/// The hash of the files a package is made of, and of the settings it is always made with.
pub fn source_hash(files: &[String], stamps: &[Stamp]) -> u64 {
    let sized = |hash, text: &str| fnv(fnv(hash, text.as_bytes()), &(text.len() as u64).to_le_bytes());
    let mut hash = fnv(0xCBF2_9CE4_8422_2325, b"eu07 logic cache 2");
    for (name, stamp) in files.iter().zip(stamps) {
        hash = sized(hash, name);
        hash = fnv(fnv(hash, &stamp.size.to_le_bytes()), &stamp.content.to_le_bytes());
    }
    for setting in [1_u64, 0, 0, 0] {
        hash = fnv(hash, &setting.to_le_bytes());
    }
    sized(sized(hash, ""), "")
}

/// The definition of a template, as the file of its number.
pub fn template(template: &Template) -> Vec<u8> {
    Fields::default()
        .u32(template.parameters)
        .list(&template.places, |fields, (offset, number)| {
            fields.u64(*offset).u32(*number)
        })
        .list(&template.statements, |fields, statement| {
            let kind = match statement.kind {
                StatementKind::Geometry => 0,
                StatementKind::Logic => 1,
                StatementKind::Transformation => 2,
                StatementKind::Include => 3,
            };
            fields.u8(kind).text(&statement.keyword).text(&statement.name)
        })
        .list(&template.nested, |fields, (file, definition)| {
            fields.text(file).u64(*definition)
        })
        .u8(template.leaves_rotation.into())
        .text(&template.text)
        .pack(b"ESPF", 5)
}

pub fn stored_file(name: &str, bytes: &[u8]) -> Vec<u8> {
    Fields::default().text(name).text(bytes).pack(b"ESFL", 5)
}

/// Parts of a scenario: text, or the folder of a package from `scenery/`.
pub fn stored_scenario(name: &str, parts: &[Result<&str, &str>]) -> Vec<u8> {
    let fields = Fields::default().text(name).u64(parts.len() as u64);
    let add = |fields: Fields, part: &Result<&str, &str>| match part {
        Ok(text) => fields.u8(0).text(text),
        Err(folder) => fields.u8(1).text(folder),
    };
    parts.iter().fold(fields, add).pack(b"ESSC", 5)
}
