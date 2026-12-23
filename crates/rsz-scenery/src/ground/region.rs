// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/scene.cpp, scene/scenenode.cpp, scene/regionfile.cpp, scene/sn_utils.cpp
//! `.sbt` files: the shapes of a whole scenery.
//!
//! The header, the number of squares, and for each square its index, its size and its content: the shapes of the square, then
//! those of its 16 cells of 250 m, opaque ones, translucent ones and lines.

use super::{
    Bytes, GroundError, GroundLines, GroundShape, GroundShapes, GroundSquare, MAGIC, SQUARES, material,
    range, rgb,
};
use crate::geometry::{LineLook, Surface, Vertex, WIDEST_LINE};
use crate::sources::{LargeFile, LargeFiles};

const VERSION: [u8; 4] = *b"SBT2";
/// The header with the number of the squares.
const HEADER: usize = 12;
/// The index and the size of a square, which its size counts too.
const SQUARE_HEADER: u32 = 8;
const CELLS: usize = 16;
/// The place and the radius of an area.
const AREA: usize = 28;
/// The bytes of a vertex: eight numbers.
const VERTEX: usize = 32;
/// The bytes of what the shaders of some materials get with a vertex.
const EXTRA: usize = 16;

/// An `.sbt` file open for reading. Only the list of its squares is in memory.
pub struct Region {
    file: Box<dyn LargeFile>,
    squares: Vec<GroundSquare>,
}

impl Region {
    /// Opens the file and looks through it, square by square: they have to make up the whole file.
    pub fn open(files: &dyn LargeFiles, path: &str) -> Result<Self, GroundError> {
        let mut file = files.open_large(path)?;
        let size = file.size();
        let header = file.read_at(0, HEADER).map_err(|_| GroundError::Unknown)?;
        let mut header = Bytes(&header);
        if header.array() != Some(MAGIC) || header.array() != Some(VERSION) {
            return Err(GroundError::Unknown);
        }
        let count = header.u32().unwrap_or(0);
        if count > SQUARES {
            return Err(GroundError::Damaged("it has more squares than the world"));
        }
        let mut squares = Vec::with_capacity(count as usize);
        let mut known = vec![false; SQUARES as usize];
        let mut offset = HEADER as u64;
        for _ in 0..count {
            let header = file
                .read_at(offset, SQUARE_HEADER as usize)
                .map_err(|_| GroundError::Damaged("it ends before its last square"))?;
            let mut header = Bytes(&header);
            let (index, length) = (header.u32().unwrap_or(0), header.u32().unwrap_or(0));
            match known.get_mut(index as usize) {
                Some(known) if !*known => *known = true,
                Some(_) => return Err(GroundError::Damaged("it has a square twice")),
                None => return Err(GroundError::Damaged("it has a square outside of the world")),
            }
            if length < SQUARE_HEADER || size - offset < u64::from(length) {
                return Err(GroundError::Damaged("a square ends outside of it"));
            }
            squares.push(GroundSquare {
                index,
                offset: offset + u64::from(SQUARE_HEADER),
                size: length - SQUARE_HEADER,
            });
            offset += u64::from(length);
        }
        if offset != size {
            return Err(GroundError::Damaged("it goes on after its last square"));
        }
        Ok(Self { file, squares })
    }

    /// Its squares, in the order of the file.
    pub fn squares(&self) -> &[GroundSquare] {
        &self.squares
    }

    /// The shapes of a square.
    pub fn read(&mut self, square: &GroundSquare) -> Result<GroundShapes, GroundError> {
        read_square(&self.read_bytes(square)?)
    }

    /// Its content as it is in the file, to be read by another thread.
    pub(crate) fn read_bytes(&mut self, square: &GroundSquare) -> Result<Vec<u8>, GroundError> {
        Ok(self.file.read_at(square.offset, square.size as usize)?)
    }
}

/// Reads the content of a square.
pub(crate) fn read_square(content: &[u8]) -> Result<GroundShapes, GroundError> {
    let mut bytes = Bytes(content);
    let mut shapes = GroundShapes::default();
    let whole = read_content(&mut bytes, &mut shapes).is_some() && bytes.0.is_empty();
    whole
        .then_some(shapes)
        .ok_or(GroundError::Damaged("a square isn't whole"))
}

fn read_content(bytes: &mut Bytes<'_>, shapes: &mut GroundShapes) -> Option<()> {
    bytes.take(AREA)?;
    read_shapes(bytes, shapes)?;
    for _ in 0..CELLS {
        bytes.take(AREA)?;
        // the opaque ones and the translucent ones
        read_shapes(bytes, shapes)?;
        read_shapes(bytes, shapes)?;
        for _ in 0..bytes.u32()? {
            let lines = read_lines(bytes)?;
            shapes.lines.extend(lines);
        }
    }
    Some(())
}

fn read_shapes(bytes: &mut Bytes<'_>, shapes: &mut GroundShapes) -> Option<()> {
    for _ in 0..bytes.u32()? {
        let shape = read_shape(bytes)?;
        shapes.triangles.extend(shape);
    }
    Some(())
}

/// Tells whether a flag is set, as the original writes it.
fn flag(bytes: &mut Bytes<'_>) -> Option<bool> {
    Some(bytes.u16()? == 1)
}

/// `Some(None)` for a shape which isn't to be seen.
fn read_shape(bytes: &mut Bytes<'_>) -> Option<Option<GroundShape>> {
    bytes.text()?;
    bytes.take(AREA)?;
    let ranges = [bytes.f64()?, bytes.f64()?];
    let visible = flag(bytes)?;
    // whether it is translucent follows from the material
    flag(bytes)?;
    let extra = flag(bytes)?;
    let material = material(bytes.text()?);
    let [diffuse, ambient, specular] = [bytes.f32s()?, bytes.f32s()?, bytes.f32s()?];
    let origin = bytes.point()?;
    let count = bytes.u32()? as usize;
    let size = VERTEX + if extra { EXTRA } else { 0 };
    let content = bytes.take(count.checked_mul(size)?)?;
    if !visible {
        return Some(None);
    }
    let vertices = content
        .chunks_exact(size)
        .filter_map(read_vertex);
    Some(Some(GroundShape {
        surface: Surface {
            material,
            ambient: rgb(ambient),
            diffuse: rgb(diffuse),
            specular: rgb(specular),
            range_min: range(ranges[0]).unwrap_or(0.0),
            range_max: range(ranges[1]),
        },
        origin,
        vertices: vertices.collect(),
    }))
}

/// A vertex of eight numbers.
pub(super) fn read_vertex(bytes: &[u8]) -> Option<Vertex> {
    let mut bytes = Bytes(bytes);
    Some(Vertex {
        position: bytes.f32s()?,
        normal: bytes.f32s()?,
        uv: bytes.f32s()?,
    })
}

fn read_lines(bytes: &mut Bytes<'_>) -> Option<Option<GroundLines>> {
    bytes.text()?;
    bytes.take(AREA)?;
    let ranges = [bytes.f64()?, bytes.f64()?];
    let visible = flag(bytes)?;
    let width = bytes.f32()?;
    // the colour of lines is the diffuse one
    let [diffuse, _, _]: [[f32; 4]; 3] = [bytes.f32s()?, bytes.f32s()?, bytes.f32s()?];
    let origin = bytes.point()?;
    let count = bytes.u32()? as usize;
    let content = bytes.take(count.checked_mul(VERTEX)?)?;
    if !visible {
        return Some(None);
    }
    let points = content
        .as_chunks::<VERTEX>()
        .0
        .iter()
        .filter_map(|point| Bytes(point).f32s());
    Some(Some(GroundLines {
        look: LineLook {
            colour: rgb(diffuse),
            width: width.min(WIDEST_LINE),
            range_min: range(ranges[0]).unwrap_or(0.0),
            range_max: range(ranges[1]),
        },
        origin,
        points: points.collect(),
    }))
}
