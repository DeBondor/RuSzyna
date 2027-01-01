// SPDX-License-Identifier: MPL-2.0
//! The reading of the file of a scenery. The first time everything in its texts goes into a cache of our own on the way; from then on the
//! entries come from there, and the ground stays there until somebody is near it.

use std::ops::ControlFlow;
use std::sync::{Arc, OnceLock};

use rayon::prelude::*;
use rsz_launcher_core::text::Message;
use rsz_map::PlatformSurfaces;
use rsz_scenery::cache::{Cache, StoredScenery};
use rsz_scenery::near::Square;
use rsz_scenery::{BinaryGround, Entry, Lines, Options, Sources, Triangles, Visitor};
use rsz_sim::load::ground::{GroundDetail, GroundStore as WalkGround};
use rsz_text::Diagnostics;
use rsz_vfs::{UserDir, Vfs};

use super::ground::GroundBuilder;
use super::trees::{ClassicFiles, take_classic};
use super::{LoadFailure, Stage, Watch, Wish};
use crate::text::say_with;

/// The folder for the sceneries in that of the cache.
const FOLDER: &str = "sceneries";
/// The same for those read with generated trees in the place of old flat ones.
const FOLDER_WITH_TREES: &str = "sceneries-trees";
/// The oldest caches go when all together have more bytes than this.
const MOST_KEPT: u64 = 12 << 30;
/// Bytes of the ground kept in memory before the rest goes to the disk, where there is no cache.
const GROUND_IN_MEMORY: usize = 768 << 20;

/// What was read.
pub struct Reading {
    /// The entries, in the order of the text.
    pub entries: Arc<Vec<Entry>>,
    /// The generated trees in the place of old flat ones, if the player wants them.
    pub trees: Vec<Entry>,
    /// The triangles, for whoever adds water to them.
    pub ground: GroundBuilder,
    /// Those one walks on.
    pub walked: WalkGround,
    /// Those which are platforms, for the map.
    pub platforms: Platforms,
    /// The lines.
    pub lines: Vec<Lines>,
}

/// The triangles which are platforms. Those of a cache are read when somebody asks, for the whole ground has to be looked through.
#[derive(Default)]
pub struct Platforms {
    stored: Option<Arc<StoredScenery>>,
    found: OnceLock<PlatformSurfaces>,
}

impl Platforms {
    fn found(surfaces: PlatformSurfaces) -> Self {
        Self {
            stored: None,
            found: surfaces.into(),
        }
    }

    fn stored(scenery: &Arc<StoredScenery>) -> Self {
        let mut surfaces = scenery.surfaces().iter();
        let has_any = surfaces.any(|surface| PlatformSurfaces::takes(surface.material.as_deref()));
        Self {
            stored: has_any.then(|| Arc::clone(scenery)),
            found: OnceLock::new(),
        }
    }

    /// All of them. The first call may read for some seconds, so it isn't for the thread of the game.
    pub fn surfaces(&self) -> &PlatformSurfaces {
        self.found.get_or_init(|| {
            let mut surfaces = PlatformSurfaces::default();
            let Some(stored) = &self.stored else {
                return surfaces;
            };
            let squares: Vec<Square> = stored.squares().map(|(square, _)| square).collect();
            // a part at a time, so that the ground of a large scenery doesn't lie in memory
            for part in squares.chunks(64) {
                let read: Vec<Vec<Triangles>> = part
                    .par_iter()
                    .map(|square| match stored.read_square(*square) {
                        Ok(shapes) => shapes
                            .triangles
                            .into_iter()
                            .filter(|chunk| PlatformSurfaces::takes(chunk.surface.material.as_deref()))
                            .collect(),
                        Err(error) => {
                            tracing::warn!("platforms may be missing on the map: {error}");
                            Vec::new()
                        }
                    })
                    .collect();
                read.iter().flatten().for_each(|chunk| surfaces.add(chunk));
            }
            surfaces
        })
    }
}

struct Collector<'w> {
    entries: Vec<Entry>,
    /// Without it the triangles are left out: they stay in the cache.
    ground: Option<(GroundBuilder, WalkGround)>,
    platforms: PlatformSurfaces,
    lines: Vec<Lines>,
    watch: &'w Watch,
}

impl Visitor for Collector<'_> {
    fn entry(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    fn triangles(&mut self, triangles: Triangles) {
        if let Some((ground, walked)) = &mut self.ground {
            walked.add(&triangles);
            self.platforms.add(&triangles);
            ground.add(triangles);
        }
    }

    fn lines(&mut self, lines: Lines) {
        self.lines.push(lines);
    }

    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        self.watch.at(Stage::Scenery, done);
        self.watch.check()
    }
}

fn failure(error: rsz_scenery::Error) -> LoadFailure {
    match error {
        rsz_scenery::Error::Stopped => LoadFailure::Stopped,
        error => LoadFailure::Failed(told(&error)),
    }
}

fn told(error: &dyn std::fmt::Display) -> Message {
    say_with("fault.scenery", &[("reason", &error.to_string())])
}

/// Reads a scenery. `classic`: its old flat trees become generated ones.
pub fn read(
    files: &Vfs,
    wish: &Wish,
    classic: bool,
    diagnostics: &Diagnostics,
    watch: &Watch,
) -> Result<Reading, LoadFailure> {
    let mut sources = Sources::of_vfs(files);
    let mut options = Options::default();
    let with_trees = ClassicFiles(files);
    if classic {
        sources.files = &with_trees;
        // the binary ground was made with the flat trees in it
        options.binary_ground = BinaryGround::Never;
    }
    if let Some(folder) = &wish.kept {
        let folder = folder
            .subfolder(if classic { FOLDER_WITH_TREES } else { FOLDER })
            .inspect_err(|error| tracing::warn!("sceneries aren't kept: {error}"));
        if let Ok(folder) = folder
            && let Some(reading) = from_cache(&folder, files, &sources, &options, wish, diagnostics, watch)?
        {
            return Ok(reading);
        }
    }
    let mut collector = Collector {
        entries: Vec::new(),
        ground: Some((builder(wish), WalkGround::new(GroundDetail::Walk))),
        platforms: PlatformSurfaces::default(),
        lines: Vec::new(),
        watch,
    };
    rsz_scenery::read_from(&sources, &wish.scenery, &options, diagnostics, &mut collector)
        .map_err(failure)?;
    let (ground, walked) = collector
        .ground
        .unwrap_or_else(|| (builder(wish), WalkGround::default()));
    let (entries, trees) = parted(collector.entries, classic);
    Ok(Reading {
        entries,
        trees,
        ground,
        walked,
        platforms: Platforms::found(collector.platforms),
        lines: collector.lines,
    })
}

fn parted(entries: Vec<Entry>, classic: bool) -> (Arc<Vec<Entry>>, Vec<Entry>) {
    if !classic {
        return (Arc::new(entries), Vec::new());
    }
    let (own, trees) = take_classic(entries);
    (Arc::new(own), trees)
}

fn builder(wish: &Wish) -> GroundBuilder {
    let limit = wish.ground_in_memory.unwrap_or(GROUND_IN_MEMORY);
    GroundBuilder::new(limit, wish.cache.as_deref())
}

/// Nothing when the cache can't be made or read: then the texts are read as if there were none.
fn from_cache(
    folder: &UserDir,
    files: &Vfs,
    sources: &Sources<'_>,
    options: &Options,
    wish: &Wish,
    diagnostics: &Diagnostics,
    watch: &Watch,
) -> Result<Option<Reading>, LoadFailure> {
    let cache = Cache::new(folder, files);
    let mut stored = cache.open(sources, &wish.scenery, options);
    if let Err(why) = &stored {
        tracing::info!("the texts of the scenery are read: {why}");
        // whatever can't be read of it is told by who reads the texts
        let mut nobody = Collector {
            entries: Vec::new(),
            ground: None,
            platforms: PlatformSurfaces::default(),
            lines: Vec::new(),
            watch,
        };
        match cache.read(
            sources,
            &wish.scenery,
            options,
            &Diagnostics::default(),
            &mut nobody,
        ) {
            Ok((_, used)) => tracing::debug!("the cache of the scenery: {used:?}"),
            Err(rsz_scenery::Error::Stopped) => return Err(LoadFailure::Stopped),
            Err(error) => return Err(failure(error)),
        }
        if let Err(error) = cache.tidy(MOST_KEPT) {
            tracing::warn!("old caches stay: {error}");
        }
        stored = cache.open(sources, &wish.scenery, options);
    }
    let read = stored.and_then(|stored: StoredScenery| {
        let mut entries = Vec::with_capacity(stored.summary().entries as usize);
        stored.entries(&mut |entry| entries.push(entry))?;
        Ok((entries, stored.lines()?, stored))
    });
    match read {
        Ok((entries, lines, stored)) => {
            stored.report(diagnostics);
            let stored = Arc::new(stored);
            let (entries, trees) = parted(entries, options.binary_ground == BinaryGround::Never);
            Ok(Some(Reading {
                entries,
                trees,
                ground: GroundBuilder::stored(Arc::clone(&stored)),
                platforms: Platforms::stored(&stored),
                walked: WalkGround::stored(GroundDetail::Walk, stored),
                lines,
            }))
        }
        Err(error) => {
            tracing::warn!("the scenery can't be kept: {error}");
            Ok(None)
        }
    }
}
