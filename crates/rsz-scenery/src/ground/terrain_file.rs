// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/sceneterrain.cpp
//! `.btf` files: the triangles of one text of terrain (`.txtf`).

use super::region::read_vertex;
use super::{
    Bytes, GroundError, GroundShape, GroundShapes, GroundSquare, MAGIC, SQUARES, material, range, rgb,
};
use crate::Name;
use crate::geometry::Surface;
use crate::sources::{LargeFile, LargeFiles};

const VERSION: [u8; 4] = *b"BTF2";
const SQUARE: [u8; 4] = *b"BTFS";
const HEADER: usize = 60;
/// The sides of the squares and of the cells in them, and how many squares are along a side of the world.
const LAYOUT: [u32; 3] = [1000, 250, super::SIDE];
/// An entry of the list of squares.
const ENTRY: usize = 20;
const VERTEX: usize = 32;
/// The most the names of the materials may take: 65 536 names of 256 letters.
const MOST_NAMES: usize = 1 << 24;
/// The longest text of an editor a file may have.
const MOST_EXTRA: u32 = 1 << 28;

/// A `.btf` file open for reading.
pub struct TerrainFile {
    file: Box<dyn LargeFile>,
    materials: Vec<Option<Name>>,
    squares: Vec<GroundSquare>,
    source: (u64, u32),
    extra: (u64, u32),
}

impl TerrainFile {
    /// Opens the file and reads the list of its squares.
    pub fn open(files: &dyn LargeFiles, path: &str) -> Result<Self, GroundError> {
        let mut file = files.open_large(path)?;
        let header = file.read_at(0, HEADER).map_err(|_| GroundError::Unknown)?;
        let mut header = Bytes(&header);
        if header.array() != Some(MAGIC) || header.array() != Some(VERSION) {
            return Err(GroundError::Unknown);
        }
        let (whole, damaged) = (file.size(), GroundError::Damaged);
        let mut read = || {
            let source = (header.u64()?, header.u32()?);
            let layout = [header.u32()?, header.u32()?, header.u32()?];
            let counts = [header.u32()?, header.u32()?];
            header.u64()?;
            Some((source, layout, counts, (header.u64()?, header.u32()?)))
        };
        let (source, layout, [materials, squares], extra) = read().ok_or(GroundError::Unknown)?;
        if layout != LAYOUT {
            return Err(GroundError::Unknown);
        }
        if squares > SQUARES {
            return Err(damaged("it has more squares than the world"));
        }
        let left = usize::try_from(whole).unwrap_or(usize::MAX) - HEADER;
        let list = squares as usize * ENTRY;
        let start = file.read_at(HEADER as u64, left.min(MOST_NAMES + list))?;
        let mut start = Bytes(&start);
        let mut names = Vec::new();
        for _ in 0..materials {
            let name = start
                .text()
                .ok_or(damaged("the names of the materials end too early"))?;
            names.push(material(name));
        }
        let mut found = Vec::with_capacity(squares as usize);
        let mut known = vec![false; SQUARES as usize];
        let mut content = 0_u64;
        for _ in 0..squares {
            let mut entry = || Some((start.u32()?, start.u64()?, start.u32()?, start.f32()?));
            let (index, offset, size, _) =
                entry().ok_or(damaged("the list of its squares ends too early"))?;
            let end = offset.checked_add(u64::from(size));
            if index >= SQUARES || end.is_none_or(|end| end > whole) {
                return Err(damaged("a square ends outside of it"));
            }
            if std::mem::replace(&mut known[index as usize], true) {
                return Err(damaged("it has a square twice"));
            }
            content += u64::from(size);
            if content > whole {
                return Err(damaged("its squares lie over each other"));
            }
            found.push(GroundSquare { index, offset, size });
        }
        Ok(Self {
            file,
            materials: names,
            squares: found,
            source,
            extra,
        })
    }

    /// Its squares, in the order of the file.
    pub fn squares(&self) -> &[GroundSquare] {
        &self.squares
    }

    /// The length and the checksum (CRC-32) of the text it was made from.
    pub fn source(&self) -> (u64, u32) {
        self.source
    }

    /// What the text has besides triangles, for the editor of the original.
    pub fn extra(&mut self) -> Result<Vec<u8>, GroundError> {
        match self.extra {
            (_, 0) => Ok(Vec::new()),
            (_, size) if size > MOST_EXTRA => Err(GroundError::Damaged("its text is too long")),
            (offset, size) => Ok(self.file.read_at(offset, size as usize)?),
        }
    }

    /// The triangles of a square.
    pub fn read(&mut self, square: &GroundSquare) -> Result<GroundShapes, GroundError> {
        let content = self.file.read_at(square.offset, square.size as usize)?;
        let mut shapes = GroundShapes::default();
        self.read_content(&mut Bytes(&content), square, &mut shapes)
            .ok_or(GroundError::Damaged("a square isn't whole"))?;
        Ok(shapes)
    }

    fn read_content(
        &self,
        bytes: &mut Bytes<'_>,
        square: &GroundSquare,
        shapes: &mut GroundShapes,
    ) -> Option<()> {
        if bytes.array()? != SQUARE || bytes.u32()? != square.index {
            return None;
        }
        for _ in 0..bytes.u32()? {
            let material = self.materials.get(bytes.u32()? as usize)?.clone();
            // the cell it is in
            bytes.u32()?;
            let ranges = [bytes.f64()?, bytes.f64()?];
            let [diffuse, ambient, specular] = [bytes.f32s()?, bytes.f32s()?, bytes.f32s()?];
            // its middle and its radius
            bytes.take(28)?;
            let count = bytes.u32()? as usize;
            let content = bytes.take(count.checked_mul(VERTEX)?)?;
            shapes.triangles.push(GroundShape {
                surface: Surface {
                    material,
                    ambient: rgb(ambient),
                    diffuse: rgb(diffuse),
                    specular: rgb(specular),
                    range_min: range(ranges[0]).unwrap_or(0.0),
                    range_max: range(ranges[1]),
                },
                origin: square.middle(),
                vertices: content
                    .as_chunks::<VERTEX>()
                    .0
                    .iter()
                    .filter_map(|vertex| read_vertex(vertex))
                    .collect(),
            });
        }
        Some(())
    }
}
