// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightlayer.cpp (Write, TilePacker)
//! Heights in a file, read tile by tile.
//!
//! The bytes of a tile are those of the original; what they are packed with and the list of the tiles are those of the caches of this
//! crate.

use std::io::{self, Seek, SeekFrom, Write};
use std::sync::{Mutex, PoisonError};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use super::build::{HeightSource, Surface, build};
use super::{COARSEST_LEVEL, FINEST_LEVEL, HeightTile, LEVELS, side_of};
use crate::cache::{CacheError, Part, hash, pack, unpack};
use crate::ground::Bytes;
use crate::planet::TileId;
use crate::sources::LargeFile;

const MAGIC: [u8; 4] = *b"RSZH";
/// To be raised with every change of what is in the file, and of how the heights are made.
pub(crate) const VERSION: u32 = 1;
/// The magic, the version, where the list of the tiles is, and the hash of all this.
const HEADER: usize = 40;
/// How many tiles each thread packs at a time.
const TILES_PER_THREAD: usize = 4;

/// What the tiles of a level come to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelSummary {
    /// How many there are.
    pub tiles: u32,
    /// What they take in the file.
    pub bytes: u64,
}

/// What a file of heights comes to.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    /// By the level, the finest first.
    pub levels: Vec<LevelSummary>,
    /// How many of the finest tiles have holes.
    pub with_holes: u32,
    /// What the heights of the finest tiles stand for \[km2\].
    pub area: f64,
}

/// A tile in the list.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct Listed {
    id: u64,
    has_holes: bool,
    low: f32,
    high: f32,
    part: Part,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Directory {
    materials: Vec<String>,
    tiles: Vec<Listed>,
    summary: Summary,
}

/// The number of a level counted from the finest one.
fn number_of(tile: TileId) -> usize {
    usize::from(FINEST_LEVEL.saturating_sub(tile.level()))
}

/// Writes tiles as they come, packed on all threads a few at a time.
struct Writer<'w, W> {
    file: &'w mut W,
    offset: u64,
    waiting: Vec<HeightTile>,
    directory: Directory,
    fault: Option<io::Error>,
}

impl<W: Write + Seek> Writer<'_, W> {
    fn write(&mut self, packed: &[u8], unpacked: usize) -> io::Result<Part> {
        let sizes = u32::try_from(packed.len()).ok().zip(u32::try_from(unpacked).ok());
        let (size, unpacked) = sizes.ok_or_else(|| io::Error::other("a part of it is too large"))?;
        self.file.write_all(packed)?;
        let part = Part {
            offset: self.offset,
            size,
            unpacked,
            hash: hash(packed),
        };
        self.offset += u64::from(size);
        Ok(part)
    }

    fn add(&mut self, tile: HeightTile) {
        self.waiting.push(tile);
        if self.waiting.len() >= rayon::current_num_threads() * TILES_PER_THREAD {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let tiles = std::mem::take(&mut self.waiting);
        if self.fault.is_some() {
            return;
        }
        let packed: Vec<_> = tiles
            .par_iter()
            .map(|tile| {
                let (bytes, has_holes) = tile.to_bytes();
                (pack(&bytes), bytes.len(), has_holes)
            })
            .collect();
        for (tile, (packed, unpacked, has_holes)) in tiles.iter().zip(packed) {
            match self.write(&packed, unpacked) {
                Ok(part) => self.note(tile, has_holes, part),
                Err(error) => {
                    self.fault = Some(error);
                    return;
                }
            }
        }
    }

    fn note(&mut self, tile: &HeightTile, has_holes: bool, part: Part) {
        let summary = &mut self.directory.summary;
        if let Some(level) = summary.levels.get_mut(number_of(tile.id)) {
            level.tiles += 1;
            level.bytes += u64::from(part.size);
        }
        if tile.id.level() == FINEST_LEVEL {
            let covered = (0..tile.heights.len()).filter(|index| !tile.is_hole(*index));
            let spacing = f64::from(tile.spacing);
            summary.area += covered.count() as f64 * spacing * spacing / 1e6;
            summary.with_holes += u32::from(has_holes);
        }
        self.directory.tiles.push(Listed {
            id: tile.id.raw(),
            has_holes,
            low: tile.low,
            high: tile.high,
            part,
        });
    }
}

/// Makes the heights as [`build`] does and writes them. Only a few tiles are in memory at any time, besides the ground they are made of.
/// The file is the same on any number of threads.
pub fn write_heights<W: Write + Seek>(
    file: &mut W,
    surfaces: &[Surface],
    terrain: Option<HeightSource<'_>>,
    mut materials: Vec<String>,
) -> io::Result<Summary> {
    // the header comes last, so a file cut short is none
    file.write_all(&[0; HEADER])?;
    let mut writer = Writer {
        file,
        offset: HEADER as u64,
        waiting: Vec::new(),
        directory: Directory::default(),
        fault: None,
    };
    writer.directory.summary.levels = vec![LevelSummary::default(); LEVELS.into()];
    build(surfaces, terrain, &mut materials, &mut |tile| writer.add(tile));
    writer.flush();
    if let Some(fault) = writer.fault.take() {
        return Err(fault);
    }
    let mut directory = std::mem::take(&mut writer.directory);
    directory.materials = materials;
    directory.tiles.sort_by_key(|tile| tile.id);
    let content = postcard::to_stdvec(&directory).map_err(io::Error::other)?;
    let part = writer.write(&pack(&content), content.len())?;
    let mut header = Vec::with_capacity(HEADER);
    header.extend(MAGIC);
    header.extend(VERSION.to_le_bytes());
    header.extend(part.offset.to_le_bytes());
    header.extend(part.size.to_le_bytes());
    header.extend(part.unpacked.to_le_bytes());
    header.extend(part.hash.to_le_bytes());
    header.extend(hash(&header).to_le_bytes());
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&header)?;
    Ok(directory.summary)
}

/// The heights of a scenery in a file. Only the list of the tiles is in memory; many threads can read from it.
pub struct HeightsFile {
    file: Mutex<Box<dyn LargeFile>>,
    size: u64,
    directory: Directory,
}

impl std::fmt::Debug for HeightsFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeightsFile")
            .field("size", &self.size)
            .field("summary", &self.directory.summary)
            .finish_non_exhaustive()
    }
}

fn read_part(file: &mut dyn LargeFile, size: u64, part: &Part) -> Result<Vec<u8>, CacheError> {
    let end = part.offset.checked_add(part.size.into());
    if end.is_none_or(|end| end > size) {
        return Err(CacheError::Damaged("a part of it lies past its end"));
    }
    let packed = file.read_at(part.offset, part.size as usize)?;
    unpack(&packed, part).ok_or(CacheError::Damaged("a part of it isn't whole"))
}

impl HeightsFile {
    /// Opens a file and reads its list.
    pub fn open(mut file: Box<dyn LargeFile>) -> Result<Self, CacheError> {
        let size = file.size();
        let header = file
            .read_at(0, HEADER)
            .map_err(|_| CacheError::Damaged("it ends in its header"))?;
        let mut fields = Bytes(&header);
        let mut read = || {
            let head = (fields.array::<4>()?, fields.u32()?);
            let part = Part {
                offset: fields.u64()?,
                size: fields.u32()?,
                unpacked: fields.u32()?,
                hash: fields.u64()?,
            };
            Some((head, part, fields.u64()?))
        };
        let (head, part, checksum) = read().ok_or(CacheError::Damaged("its header"))?;
        if head != (MAGIC, VERSION) || header.get(..HEADER - 8).map(hash) != Some(checksum) {
            return Err(CacheError::Damaged("its header isn't one of heights"));
        }
        let content = read_part(&mut *file, size, &part)?;
        let directory: Directory =
            postcard::from_bytes(&content).map_err(|_| CacheError::Damaged("its list of tiles"))?;
        let sound = |tile: &Listed| {
            let id = TileId::from_raw(tile.id).filter(|id| id.is_of_plane());
            id.is_some_and(|id| (COARSEST_LEVEL..=FINEST_LEVEL).contains(&id.level()))
                && tile.low.is_finite()
                && tile.high.is_finite()
        };
        let is_sorted = directory.tiles.is_sorted_by(|a, b| a.id < b.id);
        if !is_sorted || !directory.tiles.iter().all(sound) {
            return Err(CacheError::Damaged("its list of tiles"));
        }
        Ok(Self {
            file: Mutex::new(file),
            size,
            directory,
        })
    }

    /// The materials the palettes of the tiles count theirs in, as the scenery names them; one without a name is a surface without a material.
    pub fn materials(&self) -> &[String] {
        &self.directory.materials
    }

    /// What it comes to.
    pub fn summary(&self) -> &Summary {
        &self.directory.summary
    }

    /// Its size \[bytes\].
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The tiles there are, of all levels.
    pub fn tiles(&self) -> impl Iterator<Item = TileId> + '_ {
        self.directory
            .tiles
            .iter()
            .filter_map(|tile| TileId::from_raw(tile.id))
    }

    fn find(&self, id: TileId) -> Option<&Listed> {
        let tiles = &self.directory.tiles;
        let index = tiles.binary_search_by_key(&id.raw(), |tile| tile.id).ok()?;
        tiles.get(index)
    }

    /// The lowest and the highest height of a tile. `None` if there is no such tile.
    pub fn range(&self, id: TileId) -> Option<(f32, f32)> {
        self.find(id).map(|tile| (tile.low, tile.high))
    }

    /// Reads a tile.
    pub fn read(&self, id: TileId) -> Result<HeightTile, CacheError> {
        let listed = self.find(id).ok_or(CacheError::Damaged("it has no such tile"))?;
        let packed = {
            let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
            read_part(&mut **file, self.size, &listed.part)?
        };
        let tile = HeightTile::from_bytes(id, &packed, listed.has_holes);
        let fits = |tile: &HeightTile| {
            let wide = tile.cells() as f64 * f64::from(tile.spacing);
            let known = self.directory.materials.len();
            (wide - side_of(id.level())).abs() < 1e-3
                && tile.palette.iter().all(|material| (*material as usize) < known)
        };
        tile.filter(fits).ok_or(CacheError::Damaged("a tile of it"))
    }
}
