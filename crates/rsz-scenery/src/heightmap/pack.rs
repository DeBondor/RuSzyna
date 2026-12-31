// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp
//! Packs, `.tch`: 16 x 16 squares in a file.
//!
//! A header, an index with an entry for each square, and tables with the parts of the squares, each packed on its own and with a
//! checksum: the head, the heights, the paint, the holes, the grass, and what only an editor needs.

use std::io::{self, Read};

use super::tile::{Tile, TileGrass, TileHoles, TilePaint};
use super::{MOST_GRASS, MOST_LAYERS, PACK_SIDE, PackKey, TILE, TileKey};
use crate::ground::Bytes;
use crate::sources::{LargeFile, LargeFiles};

const MAGIC: [u8; 4] = *b"TCH1";
const VERSION: u32 = 1;
const HEADER: usize = 64;
const INDEX_ENTRY: usize = 16;
const PART_ENTRY: usize = 32;
const TILES: usize = (PACK_SIDE * PACK_SIDE) as usize;
/// The most parts a square may have.
const MOST_PARTS: u32 = 64;
/// The most cells along the side of a square, and samples of what is on it.
const MOST_CELLS: usize = 4096;
/// The step the heights are stored in, metres.
const HEIGHT_STEP: f64 = 0.005;
/// A layer or a kind of grass which isn't used.
const NONE: u16 = 0xffff;

/// Why a pack or a square of it can't be read.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum PackError {
    /// The file can't be read.
    #[error("it can't be read: {0}")]
    Read(#[from] io::Error),
    /// It isn't a pack.
    #[error("it isn't a pack of terrain")]
    NotAPack,
    /// It was made by another version.
    #[error("it is of the version {0}, only the version 1 is known")]
    Version(u32),
    /// Its squares have another size.
    #[error("its squares have another size")]
    Layout,
    /// Something of it is broken.
    #[error("{0} is damaged")]
    Damaged(&'static str),
    /// It doesn't have the square.
    #[error("the square isn't in it")]
    Missing,
}

#[derive(Clone, Copy, Debug)]
struct Part {
    tag: [u8; 4],
    packed: bool,
    offset: u64,
    stored: usize,
    size: usize,
    checksum: u32,
}

/// A pack open for reading. Only its index is in memory.
pub struct Pack {
    file: Box<dyn LargeFile>,
    key: PackKey,
    tiles: Vec<Vec<Part>>,
}

impl Pack {
    /// Opens the file and reads its index.
    pub fn open(files: &dyn LargeFiles, path: &str) -> Result<Self, PackError> {
        let mut file = files.open_large(path)?;
        let header = file.read_at(0, HEADER).map_err(|_| PackError::NotAPack)?;
        let mut header = Bytes(&header);
        if header.array() != Some(MAGIC) {
            return Err(PackError::NotAPack);
        }
        let mut fields = || {
            let version = header.u32()?;
            let key = PackKey {
                x: header.i32()?,
                z: header.i32()?,
            };
            Some((version, key, header.u32()?, header.f32()?, header.u64()?))
        };
        let (version, key, side, tile, index) = fields().ok_or(PackError::NotAPack)?;
        if version != VERSION {
            return Err(PackError::Version(version));
        }
        if side != PACK_SIDE as u32 || (f64::from(tile) - TILE).abs() > 1e-3 {
            return Err(PackError::Layout);
        }
        let damaged = || PackError::Damaged("the index");
        let index = file.read_at(index, TILES * INDEX_ENTRY).map_err(|_| damaged())?;
        let mut index = Bytes(&index);
        let mut tiles = Vec::with_capacity(TILES);
        for _ in 0..TILES {
            let mut entry = || Some((index.u64()?, index.u32()?, index.u32()?));
            let (table, count, _) = entry().ok_or_else(damaged)?;
            if table == 0 || count == 0 {
                tiles.push(Vec::new());
                continue;
            }
            if count > MOST_PARTS {
                return Err(damaged());
            }
            let table = file
                .read_at(table, count as usize * PART_ENTRY)
                .map_err(|_| damaged())?;
            let mut table = Bytes(&table);
            let parts = (0..count).map(|_| read_part(&mut table)).collect::<Option<_>>();
            tiles.push(parts.ok_or_else(damaged)?);
        }
        Ok(Self { file, key, tiles })
    }

    /// Which pack it says it is.
    pub fn key(&self) -> PackKey {
        self.key
    }

    /// The squares it has.
    pub fn tiles(&self) -> impl Iterator<Item = TileKey> + '_ {
        let corner = (
            self.key.x.saturating_mul(PACK_SIDE),
            self.key.z.saturating_mul(PACK_SIDE),
        );
        let there = self.tiles.iter().zip(0..).filter(|(parts, _)| !parts.is_empty());
        there.map(move |(_, index): (_, i32)| TileKey {
            x: corner.0.saturating_add(index % PACK_SIDE),
            z: corner.1.saturating_add(index / PACK_SIDE),
        })
    }

    /// Reads a square, without what only an editor needs.
    pub fn read(&mut self, key: TileKey) -> Result<Tile, PackError> {
        self.read_parts(key, false)
    }

    /// Reads a square with its heights before the corridors were cut in, for [`carve`](super::carve).
    pub fn read_with_base(&mut self, key: TileKey) -> Result<Tile, PackError> {
        self.read_parts(key, true)
    }

    fn read_parts(&mut self, key: TileKey, base: bool) -> Result<Tile, PackError> {
        let parts = match self.tiles.get(key.index()) {
            Some(parts) if key.pack() == self.key && !parts.is_empty() => parts.clone(),
            _ => return Err(PackError::Missing),
        };
        let find = |tag: &[u8; 4]| parts.iter().rfind(|part| part.tag == *tag).copied();
        let head = find(b"CHNK").ok_or(PackError::Damaged("the head of a square"))?;
        let head = self
            .load(&head, 64)
            .ok_or(PackError::Damaged("the head of a square"))?;
        let mut head = Bytes(&head);
        let cells = usize::from(head.u16().unwrap_or(0));
        let paint = usize::from(head.u16().unwrap_or(0));
        let layers: [_; MOST_LAYERS] = std::array::from_fn(|_| head.u16().unwrap_or(NONE));
        if cells == 0 || cells > MOST_CELLS {
            return Err(PackError::Damaged("the head of a square"));
        }
        let mut tile = Tile {
            key,
            cells,
            layers: layers.into_iter().take_while(|layer| *layer != NONE).collect(),
            ..Tile::default()
        };
        if tile.layers.is_empty() {
            tile.layers.push(0);
        }
        let count = (cells + 1) * (cells + 1);
        let mut heights = |tag, what| match find(tag) {
            Some(part) => {
                let content = self.load(&part, 5 + count * 4);
                let heights = content.and_then(|content| decode_heights(&content, count));
                heights.ok_or(PackError::Damaged(what))
            }
            None => Ok(Vec::new()),
        };
        tile.heights = heights(b"HGHT", "the heights of a square")?;
        if tile.heights.is_empty() {
            return Err(PackError::Damaged("the heights of a square"));
        }
        if base {
            tile.base = heights(b"HBAS", "the heights of a square before its corridors")?;
            if !tile.base.is_empty() {
                tile.adjust = heights(b"HADJ", "what was changed on a square")?;
            }
        }
        // a square of one material has no use for weights
        if paint > 0 {
            let damaged = PackError::Damaged("the paint of a square");
            let side = paint + 1;
            let size = side * side * tile.layers.len();
            let part = find(b"SPLT").filter(|_| paint <= MOST_CELLS);
            let weights = part.and_then(|part| self.load(&part, size));
            let weights = weights.filter(|weights| weights.len() == size).ok_or(damaged)?;
            tile.paint = Some(TilePaint { side, weights });
        }
        if let Some(part) = find(b"HOLE") {
            tile.holes = Some(
                self.read_holes(&part)
                    .ok_or(PackError::Damaged("the holes of a square"))?,
            );
        }
        if let Some(part) = find(b"GRAS") {
            tile.grass = Some(
                self.read_grass(&part)
                    .ok_or(PackError::Damaged("the grass of a square"))?,
            );
        }
        Ok(tile)
    }

    fn read_holes(&mut self, part: &Part) -> Option<TileHoles> {
        let content = self.load(part, 2 + (MOST_CELLS + 1).pow(2))?;
        let mut content = Bytes(&content);
        let side = usize::from(content.u16()?) + 1;
        (side > 1 && content.0.len() == side * side).then(|| TileHoles {
            side,
            mask: content.0.to_vec(),
        })
    }

    fn read_grass(&mut self, part: &Part) -> Option<TileGrass> {
        let content = self.load(part, 2 + 2 * MOST_GRASS + MOST_GRASS * (MOST_CELLS + 1).pow(2))?;
        let mut content = Bytes(&content);
        let side = usize::from(content.u16()?) + 1;
        let mut kinds = Vec::with_capacity(MOST_GRASS);
        for _ in 0..MOST_GRASS {
            kinds.push(content.u16()?);
        }
        let used = kinds.iter().position(|kind| *kind == NONE);
        kinds.truncate(used.unwrap_or(MOST_GRASS));
        (side > 1 && content.0.len() == side * side * kinds.len()).then(|| TileGrass {
            side,
            density: content.0.to_vec(),
            kinds,
        })
    }

    /// The content of a part, unpacked and checked. `None` if it is larger than such a part can be, or broken.
    fn load(&mut self, part: &Part, most: usize) -> Option<Vec<u8>> {
        // what doesn't pack is stored as it is, so the packed one is never much larger
        if part.size > most || part.stored > most + 1024 {
            return None;
        }
        let stored = self.file.read_at(part.offset, part.stored).ok()?;
        let content = if part.packed {
            unpack(&stored, part.size)?
        } else {
            stored
        };
        (content.len() == part.size && crc32(&content) == part.checksum).then_some(content)
    }
}

fn read_part(table: &mut Bytes<'_>) -> Option<Part> {
    let tag = table.array()?;
    let packed = match table.u32()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let part = Part {
        tag,
        packed,
        offset: table.u64()?,
        stored: table.u32()? as usize,
        size: table.u32()? as usize,
        checksum: table.u32()?,
    };
    table.u32()?;
    Some(part)
}

/// Unpacks zstd, no more than expected.
fn unpack(stored: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(stored).ok()?;
    let mut content = Vec::with_capacity(size.min(1 << 20));
    decoder
        .by_ref()
        .take(size as u64 + 1)
        .read_to_end(&mut content)
        .ok()?;
    Some(content)
}

pub(crate) fn decode_heights(content: &[u8], count: usize) -> Option<Vec<f32>> {
    let mut content = Bytes(content);
    match content.u8()? {
        0 => {
            let base = i64::from(content.i32()?);
            if content.0.len() != count * 2 {
                return None;
            }
            let mut value = 0_u16;
            let heights = content.0.as_chunks::<2>().0.iter().map(|step| {
                value = value.wrapping_add(u16::from_le_bytes(*step));
                ((base + i64::from(value)) as f64 * HEIGHT_STEP) as f32
            });
            Some(heights.collect())
        }
        1 => {
            if content.0.len() != count * 4 {
                return None;
            }
            let heights = content.0.as_chunks::<4>().0.iter();
            let heights: Vec<f32> = heights.map(|height| f32::from_le_bytes(*height)).collect();
            heights.iter().all(|height| height.is_finite()).then_some(heights)
        }
        _ => None,
    }
}

const CRC: [u32; 256] = {
    let mut table = [0; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                0xEDB8_8320 ^ (value >> 1)
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
};

fn crc32(content: &[u8]) -> u32 {
    let step = |crc: u32, byte: &u8| CRC[((crc ^ u32::from(*byte)) & 0xff) as usize] ^ (crc >> 8);
    !content.iter().fold(!0, step)
}

#[cfg(test)]
pub(super) mod tests {
    use proptest::prelude::*;
    use rsz_core::glam::DVec2;
    use rsz_text::MemoryFiles;

    use super::*;

    fn encode_heights(heights: &[f32]) -> Vec<u8> {
        let low = heights.iter().copied().fold(f32::INFINITY, f32::min);
        let base = (f64::from(low) / HEIGHT_STEP).floor() as i64;
        let high = heights.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        if (f64::from(high) / HEIGHT_STEP).ceil() as i64 - base > 0xffff {
            let mut content = vec![1];
            content.extend(heights.iter().flat_map(|height| height.to_le_bytes()));
            return content;
        }
        let mut content = vec![0];
        content.extend((base as i32).to_le_bytes());
        let mut before = 0_u16;
        for height in heights {
            let step = ((f64::from(*height) / HEIGHT_STEP).round() as i64 - base) as u16;
            content.extend(step.wrapping_sub(before).to_le_bytes());
            before = step;
        }
        content
    }

    /// Writes the squares as the original does.
    pub fn write(key: PackKey, tiles: &[Tile], packed: bool) -> Vec<u8> {
        let mut content = Vec::new();
        let mut tables = vec![Vec::new(); TILES];
        for tile in tiles {
            let mut head = Vec::new();
            head.extend((tile.cells as u16).to_le_bytes());
            let paint = tile.paint.as_ref().map_or(0, |paint| paint.side - 1);
            head.extend((paint as u16).to_le_bytes());
            for slot in 0..MOST_LAYERS {
                head.extend(tile.layers.get(slot).unwrap_or(&NONE).to_le_bytes());
            }
            let mut parts = vec![(*b"CHNK", head), (*b"HGHT", encode_heights(&tile.heights))];
            if !tile.base.is_empty() {
                parts.push((*b"HBAS", encode_heights(&tile.base)));
            }
            if !tile.adjust.is_empty() {
                parts.push((*b"HADJ", encode_heights(&tile.adjust)));
            }
            if let Some(paint) = &tile.paint {
                parts.push((*b"SPLT", paint.weights.clone()));
            }
            if let Some(holes) = &tile.holes {
                let mut mask = ((holes.side - 1) as u16).to_le_bytes().to_vec();
                mask.extend(&holes.mask);
                parts.push((*b"HOLE", mask));
            }
            if let Some(grass) = &tile.grass {
                let mut density = ((grass.side - 1) as u16).to_le_bytes().to_vec();
                for slot in 0..MOST_GRASS {
                    density.extend(grass.kinds.get(slot).unwrap_or(&NONE).to_le_bytes());
                }
                density.extend(&grass.density);
                parts.push((*b"GRAS", density));
            }
            // a part of a later version is passed over
            parts.push((*b"NEWS", vec![1, 2, 3]));
            for (tag, part) in parts {
                let level = ruzstd::encoding::CompressionLevel::Fastest;
                let stored = match packed {
                    true => ruzstd::encoding::compress_to_vec(part.as_slice(), level),
                    false => part.clone(),
                };
                let entry = &mut tables[tile.key.index()];
                entry.extend(tag);
                entry.extend(u32::from(packed).to_le_bytes());
                entry.extend(((HEADER + content.len()) as u64).to_le_bytes());
                for number in [stored.len() as u32, part.len() as u32, crc32(&part), 0] {
                    entry.extend(number.to_le_bytes());
                }
                content.extend(stored);
            }
        }
        let mut file = Vec::new();
        file.extend(MAGIC);
        file.extend(VERSION.to_le_bytes());
        file.extend(key.x.to_le_bytes());
        file.extend(key.z.to_le_bytes());
        file.extend(PACK_SIDE.to_le_bytes());
        file.extend((TILE as f32).to_le_bytes());
        let size: usize = tables.iter().map(Vec::len).sum();
        file.extend(((HEADER + content.len() + size) as u64).to_le_bytes());
        file.resize(HEADER, 0);
        file.extend(content);
        let mut offsets = Vec::new();
        for table in &tables {
            offsets.push(if table.is_empty() { 0 } else { file.len() as u64 });
            file.extend(table);
        }
        for (table, offset) in tables.iter().zip(offsets) {
            file.extend(offset.to_le_bytes());
            file.extend(((table.len() / PART_ENTRY) as u32).to_le_bytes());
            file.extend([0; 4]);
        }
        file
    }

    fn open(content: &[u8]) -> Result<Pack, PackError> {
        let mut files = MemoryFiles::default();
        files.insert("p.tch", content);
        Pack::open(&files, "p.tch")
    }

    fn tiles() -> Vec<Tile> {
        let mut full = Tile::flat(TileKey { x: -1, z: 3 }, 5.0, -20.0);
        for (index, height) in full.heights.iter_mut().enumerate() {
            *height += (index % 100) as f32 * 0.25;
        }
        full.layers = vec![3, 0];
        let side = 6;
        full.paint = Some(TilePaint {
            side,
            weights: (0..72)
                .map(|index| if index < 36 { index } else { 255 - (index - 36) })
                .collect(),
        });
        full.holes = Some(TileHoles {
            side: 3,
            mask: vec![0, 0, 255, 0, 0, 255, 0, 0, 0],
        });
        full.grass = Some(TileGrass {
            side: 2,
            kinds: vec![1, 5],
            density: vec![1, 2, 3, 4, 5, 6, 7, 8],
        });
        full.base = full.heights.iter().map(|height| height + 1.0).collect();
        full.adjust = vec![0.0; full.heights.len()];
        let mut steep = Tile::flat(TileKey { x: -16, z: 0 }, 2.0, 0.0);
        steep.heights[7] = 900.3;
        vec![full, steep]
    }

    #[test]
    fn squares_come_back_as_they_were_written() {
        let key = PackKey { x: -1, z: 0 };
        for packed in [false, true] {
            let tiles = tiles();
            let mut pack = open(&write(key, &tiles, packed)).unwrap();
            assert_eq!(pack.key(), key);
            assert_eq!(pack.tiles().collect::<Vec<_>>(), [tiles[1].key, tiles[0].key]);
            for tile in &tiles {
                assert_eq!(&pack.read_with_base(tile.key).unwrap(), tile);
                let read = pack.read(tile.key).unwrap();
                assert!(read.base.is_empty() && read.adjust.is_empty());
                assert_eq!(read.heights, tile.heights);
            }
            for missing in [TileKey { x: -2, z: 0 }, TileKey { x: 0, z: 0 }] {
                assert!(matches!(pack.read(missing), Err(PackError::Missing)));
            }
        }
    }

    #[test]
    fn heights_are_kept_in_steps_of_5_mm() {
        let heights = [1.0, 1.0049, 0.5, 7.777];
        let decoded = decode_heights(&encode_heights(&heights), 4).unwrap();
        for (a, b) in heights.iter().zip(decoded) {
            assert!((a - b).abs() <= 0.002_51, "{a} {b}");
        }
        assert_eq!(decode_heights(&encode_heights(&heights), 5), None);
        let mut broken = vec![1];
        broken.extend(f32::NAN.to_le_bytes());
        assert_eq!(decode_heights(&broken, 1), None);
        assert_eq!(decode_heights(&[7, 0, 0], 1), None);
    }

    #[test]
    fn the_checksum_is_the_usual_one() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn broken_packs_are_refused() {
        let whole = write(PackKey { x: -1, z: 0 }, &tiles(), false);
        let changed = |at: usize, value: u8| {
            let mut content = whole.clone();
            content[at] = value;
            open(&content).and_then(|mut pack| pack.read(TileKey { x: -1, z: 3 }))
        };
        assert!(changed(63, 9).is_ok());
        assert!(matches!(changed(0, 0), Err(PackError::NotAPack)));
        assert!(matches!(changed(4, 2), Err(PackError::Version(2))));
        assert!(matches!(changed(16, 8), Err(PackError::Layout)));
        assert!(matches!(changed(31, 255), Err(PackError::Damaged("the index"))));
        // a byte of the head, which the checksum tells
        assert!(matches!(changed(HEADER, 1), Err(PackError::Damaged(_))));
        assert!(matches!(open(&whole[..40]), Err(PackError::NotAPack)));
    }

    proptest! {
        #[test]
        fn damaged_packs_do_no_harm(changes in prop::collection::vec((0_usize..1 << 16, any::<u8>()), 1..4), packed: bool) {
            let mut content = write(PackKey { x: -1, z: 0 }, &tiles(), packed);
            let size = content.len();
            for (at, value) in changes {
                // mostly at the end, where the tables are
                content[size - 1 - at % size.min(5000)] = value;
            }
            if let Ok(mut pack) = open(&content) {
                for key in pack.tiles().collect::<Vec<_>>() {
                    if let Ok(tile) = pack.read_with_base(key) {
                        tile.height(key.corner() + DVec2::splat(10.0));
                    }
                }
            }
        }
    }
}
