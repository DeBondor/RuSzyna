// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp (heightLayerTerrain, storeShapeCache), scene/scene.cpp (StoreHeights), scene/sharedcache.cpp in what it is for
//! Heights of sceneries kept in a folder of the player.
//!
//! Many scenarios play on one map, and would make the same heights. So there are two kinds of files: a small one for each scenario, `.far`,
//! with the list of all files it was read from, as the caches of sceneries have it, and the heights, `.heights`, named by a hash
//! of the ground they were made of, which the scenarios share.

use std::collections::{HashMap, HashSet};
use std::io;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::time::Duration;

use rsz_core::glam::DVec3;
use rsz_text::Diagnostics;
use rsz_vfs::{UserDir, UserEntry};
use serde::{Deserialize, Serialize};
use twox_hash::XxHash3_64;

use crate::cache::record::{Recorder, Source, check};
use crate::cache::{CacheError, hash, stem_of};
use crate::ground::Bytes;
use crate::heightmap::{Heightmap, Tile, TileKey};
use crate::heights::{HEIGHTS_VERSION, HeightSource, HeightsFile, Surface, write_heights};
use crate::world::Listing;
use crate::{
    BinaryGround, Entry, Error, Item, Lines, Name, Options, ShapesOf, Sources, Triangles, Visitor, read_from,
};

const MAGIC: [u8; 4] = *b"RSZF";
/// To be raised with every change of what is in the small file, and of which ground is taken.
const VERSION: u32 = 1;
const SCENARIO: &str = ".far";
const HEIGHTS: &str = ".heights";
/// The list of the files of a scenery has some hundred bytes for each of them.
const MOST_LIST: u64 = 64 << 20;
/// The heights of all sceneries of a full installation take about 300 MB, each map once.
const USUAL_MOST: u64 = 512 << 20;
/// Nobody makes one file for so long: what is unfinished or belongs to nobody after that is left over.
const LONGEST_MAKING: Duration = Duration::from_secs(60 * 60);

/// What the player wants of far terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FarSettings {
    /// Whether there is any. No, unless the player says so.
    pub enabled: bool,
    /// How much the heights of all sceneries may take on the disk \[bytes\]. Those made last always stay.
    pub most_kept: u64,
}

impl Default for FarSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            most_kept: USUAL_MOST,
        }
    }
}

/// What is kept for a scenario.
#[derive(Debug, Serialize, Deserialize)]
struct Kept {
    sources: Vec<Source>,
    folders: Vec<(String, u64)>,
    /// The file with its heights; `None` for a scenery without ground they are made of.
    heights: Option<String>,
}

/// Heights in a folder of the program's own.
#[derive(Clone, Copy)]
pub struct FarCache<'a> {
    folder: &'a UserDir,
    listing: &'a dyn Listing,
    settings: FarSettings,
}

/// Where a surface is in the texts: its square, then its file and line.
type Order = (i64, i64, Arc<str>, u32);

/// Takes the ground out of a scenery as it is read.
struct Ground<'p> {
    materials: Vec<String>,
    known: HashMap<Option<Name>, u32>,
    /// With what tells their order in the texts.
    surfaces: Vec<(Order, Surface)>,
    maps: Vec<Name>,
    progress: &'p mut dyn FnMut(f64) -> ControlFlow<()>,
}

impl Visitor for Ground<'_> {
    fn entry(&mut self, entry: Entry) {
        if let Item::HeightMap(name) = entry.item {
            self.maps.push(name);
        }
    }

    fn triangles(&mut self, triangles: Triangles) {
        let next = self.materials.len() as u32;
        let material = triangles.surface.material;
        let number = *self.known.entry(material.clone()).or_insert_with(|| {
            self.materials
                .push(material.as_deref().unwrap_or_default().to_owned());
            next
        });
        let place = |along: f64| along.floor() as i64;
        let order = (
            place(triangles.origin.x),
            place(triangles.origin.z),
            triangles.at.file,
            triangles.at.line,
        );
        let surface = Surface {
            material: number,
            origin: triangles.origin,
            corners: triangles.vertices.iter().map(|vertex| vertex.position).collect(),
        };
        self.surfaces.push((order, surface));
    }

    fn lines(&mut self, _: Lines) {}

    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        (self.progress)(done)
    }
}

/// The terrains of heights of a scenery as one: a square is that of the first which has it.
pub(super) struct Maps {
    maps: Vec<Heightmap>,
    pub(super) squares: Vec<TileKey>,
    /// Which map a square is of.
    owners: HashMap<TileKey, usize>,
    pub(super) layers: Vec<String>,
    /// The number of the first layer of each map among all.
    first: Vec<u16>,
}

impl Maps {
    pub(super) fn new(maps: Vec<Heightmap>) -> Self {
        let (mut owners, mut layers, mut first) = (HashMap::new(), Vec::new(), Vec::new());
        for (number, map) in maps.iter().enumerate() {
            for key in map.tiles() {
                owners.entry(*key).or_insert(number);
            }
            first.push(u16::try_from(layers.len()).unwrap_or(u16::MAX));
            layers.extend(map.manifest().layers.iter().map(|layer| layer.material.clone()));
        }
        let mut squares: Vec<TileKey> = owners.keys().copied().collect();
        squares.sort_unstable();
        Self {
            maps,
            squares,
            owners,
            layers,
            first,
        }
    }

    pub(super) fn read(&self, key: TileKey) -> Option<Arc<Tile>> {
        let owner = *self.owners.get(&key)?;
        let mut tile = self.maps.get(owner)?.read(key).ok()?;
        let (first, own) = (
            *self.first.get(owner)?,
            self.maps.get(owner)?.manifest().layers.len(),
        );
        for layer in &mut tile.layers {
            // one its own palette doesn't have is its first
            *layer = first.saturating_add(if usize::from(*layer) < own { *layer } else { 0 });
        }
        Some(Arc::new(tile))
    }
}

/// The name of the heights made of this ground.
fn heights_name(surfaces: &[Surface], materials: &[String], maps: &Maps, listing: &dyn Listing) -> String {
    use std::hash::Hasher;
    let mut hasher = XxHash3_64::new();
    hasher.write_u32(HEIGHTS_VERSION);
    let mut text = |text: &str| {
        hasher.write_u64(text.len() as u64);
        hasher.write(text.as_bytes());
    };
    materials.iter().chain(&maps.layers).for_each(|name| text(name));
    for map in &maps.maps {
        text(map.name());
        let folder = format!("terrain/{}/", map.name().replace('\\', "/").trim_matches('/'));
        let mut files = listing.files(&folder);
        files.sort_unstable();
        for file in files {
            let state = listing.state(&format!("{folder}{file}"));
            text(&format!("{file} {state:?}"));
        }
    }
    for surface in surfaces {
        hasher.write_u32(surface.material);
        let DVec3 { x, y, z } = surface.origin;
        [x, y, z]
            .iter()
            .for_each(|along| hasher.write_u64(along.to_bits()));
        hasher.write_u64(surface.corners.len() as u64);
        hasher.write(bytemuck::cast_slice(&surface.corners));
    }
    format!("{:016x}{HEIGHTS}", hasher.finish())
}

/// The name of a file the heights of a scenario may be in: a hash and the extension, so that no file leads elsewhere.
fn is_heights_name(name: &str) -> bool {
    name.strip_suffix(HEIGHTS)
        .is_some_and(|hash| hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Whether nobody has written to it for longer than a file takes.
fn is_left_over(entry: &UserEntry) -> bool {
    let age = entry.modified.and_then(|modified| modified.elapsed().ok());
    age.is_some_and(|age| age > LONGEST_MAKING)
}

impl<'a> FarCache<'a> {
    /// In this folder, by these settings. The listing tells the sizes and the times of the files of the sceneries: the
    /// [`Vfs`](rsz_vfs::Vfs) they are read from.
    pub fn new(folder: &'a UserDir, listing: &'a dyn Listing, settings: FarSettings) -> Self {
        Self {
            folder,
            listing,
            settings,
        }
    }

    fn file_name(sources: &Sources<'_>, scenery: &str) -> String {
        let key = format!(
            "{VERSION} {HEIGHTS_VERSION} {scenery} {}",
            sources.large.is_some()
        );
        let key = hash(key.to_lowercase().as_bytes());
        format!("{}-{key:016x}{SCENARIO}", stem_of(scenery))
    }

    fn read_kept(&self, file: &str) -> Result<Kept, CacheError> {
        if !self.folder.exists(file) {
            return Err(CacheError::None);
        }
        let bytes = self.folder.read(file, MOST_LIST).map_err(io::Error::other)?;
        let mut rest = Bytes(&bytes);
        let head = (rest.array::<4>(), rest.u32(), rest.u64());
        if head != (Some(MAGIC), Some(VERSION), Some(hash(rest.0))) {
            return Err(CacheError::Damaged("it isn't one of far terrain"));
        }
        let kept: Kept =
            postcard::from_bytes(rest.0).map_err(|_| CacheError::Damaged("the list of its files"))?;
        match &kept.heights {
            Some(name) if !is_heights_name(name) => Err(CacheError::Damaged("the name of its heights")),
            _ => Ok(kept),
        }
    }

    /// The heights of a scenery, if they were made and its files are what they were. `None` if it has no ground they are made of.
    pub fn open(&self, sources: &Sources<'_>, scenery: &str) -> Result<Option<Arc<HeightsFile>>, CacheError> {
        let kept = self.read_kept(&Self::file_name(sources, scenery))?;
        check(&kept.sources, &kept.folders, sources, self.listing)?;
        let heights = kept.heights.map(|name| self.open_heights(&name));
        Ok(heights.transpose()?.map(Arc::new))
    }

    fn open_heights(&self, name: &str) -> Result<HeightsFile, CacheError> {
        if !self.folder.exists(name) {
            return Err(CacheError::None);
        }
        let file = self.folder.open_file(name).map_err(io::Error::other)?;
        HeightsFile::open(Box::new(file))
    }

    /// The heights of a scenery for [`FarTerrain`](super::FarTerrain). They are made first if there are none, or older ones: that reads the ground of
    /// the scenery and takes as long as that, with 36 bytes of memory for each of its triangles. Call it on a thread of its own; it
    /// uses those of rayon. `progress` hears how much of the ground is read, 0 to 1, and can stop it.
    ///
    /// `None` when the player doesn't want far terrain, and for a scenery without any ground in files of terrain, see
    /// [`is_terrain_file`](crate::heights::is_terrain_file), or as heights. What is wrong with the scenery isn't told again here.
    pub fn prepare(
        &self,
        sources: &Sources<'_>,
        scenery: &str,
        progress: &mut dyn FnMut(f64) -> ControlFlow<()>,
    ) -> Result<Option<Arc<HeightsFile>>, CacheError> {
        if !self.settings.enabled {
            return Ok(None);
        }
        // whatever is wrong with what is there, it can be made again
        if let Ok(heights) = self.open(sources, scenery) {
            return Ok(heights);
        }
        self.make(sources, scenery, progress)?;
        // what is too much goes, but never what was just made; one which can't be removed now is tried again next time
        let _ = self.tidy(self.settings.most_kept);
        self.open(sources, scenery)
    }

    fn make(
        &self,
        sources: &Sources<'_>,
        scenery: &str,
        progress: &mut dyn FnMut(f64) -> ControlFlow<()>,
    ) -> Result<(), CacheError> {
        // a package doesn't say which file its shapes were in
        let texts = Sources {
            packages: None,
            ..*sources
        };
        let recorder = Recorder::new(&texts, self.listing);
        let options = Options {
            overhead_line: false,
            shapes: ShapesOf::TerrainFiles,
            binary_ground: BinaryGround::Never,
            ..Options::default()
        };
        let mut ground = Ground {
            materials: Vec::new(),
            known: HashMap::new(),
            surfaces: Vec::new(),
            maps: Vec::new(),
            progress,
        };
        let told_already = Diagnostics::default();
        read_from(&recorder.sources(), scenery, &options, &told_already, &mut ground)?;
        let Ground {
            mut materials,
            mut surfaces,
            maps,
            progress,
            ..
        } = ground;
        // a small scenery is read before anybody is asked, and what follows takes a while as well
        if progress(1.0).is_break() {
            return Err(CacheError::Scenery(Error::Stopped));
        }
        sort_materials(&mut materials, &mut surfaces);
        let surfaces: Vec<Surface> = surfaces.into_iter().map(|(_, surface)| surface).collect();
        let maps = maps.iter().filter_map(|name| {
            let noted = recorder.sources();
            let large = noted.large?;
            let map = Heightmap::open(noted.files, large, recorder.listing(), name, &told_already);
            Some(map)
        });
        let maps = Maps::new(maps.collect());
        let heights = if surfaces.is_empty() && maps.squares.is_empty() {
            None
        } else {
            let name = heights_name(&surfaces, &materials, &maps, self.listing);
            // another scenario of the map may have made them
            if self.open_heights(&name).is_err() {
                self.write_heights(&name, &surfaces, &maps, materials)?;
            }
            Some(name)
        };
        drop((surfaces, maps));
        let (sources_read, folders) = recorder.take();
        let kept = Kept {
            sources: sources_read,
            folders,
            heights,
        };
        let content = postcard::to_stdvec(&kept).map_err(|error| CacheError::Write(error.to_string()))?;
        let mut bytes = Vec::with_capacity(content.len() + 16);
        bytes.extend(MAGIC);
        bytes.extend(VERSION.to_le_bytes());
        bytes.extend(hash(&content).to_le_bytes());
        bytes.extend(content);
        self.folder
            .write(&Self::file_name(sources, scenery), &bytes)
            .map_err(|error| CacheError::Write(error.to_string()))
    }

    fn write_heights(
        &self,
        name: &str,
        surfaces: &[Surface],
        maps: &Maps,
        materials: Vec<String>,
    ) -> Result<(), CacheError> {
        let fault = |error: &dyn std::fmt::Display| CacheError::Write(error.to_string());
        let mut file = self.folder.create(name).map_err(|error| fault(&error))?;
        let read = |key| maps.read(key);
        let terrain = HeightSource {
            squares: &maps.squares,
            read: &read,
            layers: &maps.layers,
        };
        let terrain = Some(terrain).filter(|terrain| !terrain.squares.is_empty());
        write_heights(&mut file, surfaces, terrain, materials).map_err(|error| fault(&error))?;
        file.commit().map_err(|error| fault(&error))
    }

    /// Removes the oldest heights until those left have no more bytes than that, and what is left of those which were never finished.
    /// Those made last always stay. Returns how many files were removed. [`prepare`](Self::prepare) does it whenever it makes some.
    pub fn tidy(&self, most: u64) -> Result<usize, rsz_vfs::Error> {
        let mut files = self.folder.list("")?;
        files.retain(|file| !file.is_folder);
        files.sort_by_key(|file| std::cmp::Reverse(file.modified));
        let sizes: HashMap<&str, u64> = files
            .iter()
            .filter(|file| is_heights_name(&file.name))
            .map(|file| (file.name.as_str(), file.size))
            .collect();
        let (mut stay, mut go, mut size): (HashSet<String>, Vec<String>, u64) =
            (HashSet::new(), Vec::new(), 0);
        let scenarios = files.iter().filter(|file| file.name.ends_with(SCENARIO));
        for file in scenarios {
            let heights = match self.read_kept(&file.name) {
                Ok(kept) => kept.heights,
                // of another version, or damaged
                Err(_) => {
                    go.push(file.name.clone());
                    continue;
                }
            };
            let Some(heights) = heights.filter(|name| !stay.contains(name)) else {
                continue;
            };
            let own = sizes.get(heights.as_str()).copied().unwrap_or(0);
            if !stay.is_empty() && size.saturating_add(own) > most {
                go.extend([file.name.clone(), heights]);
            } else {
                size = size.saturating_add(own);
                stay.insert(heights);
            }
        }
        // another program may be making some now, so what is new stays
        let is_unfinished = |name: &str| {
            let number = name.strip_suffix(".tmp").and_then(|name| name.rsplit_once('.'));
            number.is_some_and(|(name, _)| name.ends_with(SCENARIO) || name.ends_with(HEIGHTS))
        };
        let left_over = files
            .iter()
            .filter(|file| is_left_over(file) && (is_heights_name(&file.name) || is_unfinished(&file.name)));
        go.extend(left_over.map(|file| file.name.clone()));
        go.sort_unstable();
        go.dedup();
        // one which is open can't be removed, and is no reason to keep the others
        let removed = go
            .iter()
            .filter(|name| !stay.contains(*name))
            .filter(|name| self.folder.remove_file(name).is_ok());
        Ok(removed.count())
    }
}

/// Puts the surfaces in the order of the texts and numbers the materials by their names, so that nothing depends on which thread was first.
fn sort_materials(materials: &mut [String], surfaces: &mut [(Order, Surface)]) {
    let mut order: Vec<usize> = (0..materials.len()).collect();
    order.sort_by(|a, b| materials.get(*a).cmp(&materials.get(*b)));
    let mut numbers = vec![0_u32; materials.len()];
    for (new, old) in order.iter().enumerate() {
        if let Some(number) = numbers.get_mut(*old) {
            *number = new as u32;
        }
    }
    materials.sort();
    for (_, surface) in surfaces.iter_mut() {
        surface.material = numbers.get(surface.material as usize).copied().unwrap_or(0);
    }
    surfaces.sort_by(|(a, one), (b, other)| a.cmp(b).then(one.material.cmp(&other.material)));
}
