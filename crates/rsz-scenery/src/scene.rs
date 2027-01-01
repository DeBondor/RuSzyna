// SPDX-License-Identifier: MPL-2.0
//! What a scenery is made of, and who takes it.

use std::collections::HashMap;
use std::io;
use std::ops::ControlFlow;
use std::sync::Arc;

use rsz_text::{Diagnostics, Files, Location};
use serde::{Deserialize, Serialize};

use crate::Name;
use crate::event::Event;
use crate::geometry::{Lines, TemplateShape, Triangles};
use crate::ground::BinaryGround;
use crate::includes::Includes;
use crate::load::{self, Loaded};
use crate::model::Model;
use crate::nodes::{Launcher, MemoryCell, Sound};
use crate::place::Place;
use crate::settings::{Atmosphere, Camera, Time};
use crate::signal::Signal;
use crate::sources::Sources;
use crate::track::{Section, Track};
use crate::traction::{PowerSource, Traction};
use crate::vehicle::{Trainset, Vehicle};
use crate::world::{Packages, Plan, StoredFiles};

/// The name of a node, and from where it is seen.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// It isn't seen from farther than that, metres. Negative: from any distance.
    pub range_max: f64,
    /// It isn't seen from nearer than that, metres.
    pub range_min: f64,
    /// In lower case, as names are compared. Not always unique; what a double means depends on the kind.
    pub name: Option<Name>,
}

/// An entry of a scenery.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// The file and the line it begins in.
    pub at: Location,
    /// The include directives which led to that file, the nearest first. Something wrong in a template is often to be mended
    /// where it is used.
    pub from: Includes,
    /// The use of a template (an included `.inc` file) it comes from, counted from 1. What comes from one use belongs
    /// together: a signal with its lamps, its events and its memory cell.
    pub template: Option<u32>,
    /// The `group ... endgroup` it is in, counted from 1.
    pub group: Option<u32>,
    /// What it is.
    pub item: Item,
}

/// What a scenery is made of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    /// `node ... track`.
    Track(Box<Track>),
    /// `node ... traction`.
    Traction(Box<Traction>),
    /// `node ... tractionpowersource`.
    PowerSource(PowerSource),
    /// `node ... model`.
    Model(Box<Model>),
    /// `node ... dynamic` outside of a trainset.
    Vehicle(Box<Vehicle>),
    /// `trainset ... endtrainset` with its vehicles. The place is that of `trainset`.
    Trainset(Box<Trainset>),
    /// `node ... sound`.
    Sound(Sound),
    /// `node ... memcell`.
    MemoryCell(MemoryCell),
    /// `node ... eventlauncher`.
    Launcher(Box<Launcher>),
    /// `event ... endevent`.
    Event(Box<Event>),
    /// `isolated ... endisolated`: tracks which make one section. It may be told in parts.
    Isolated(Section),
    /// `area ... endarea`: sections which make a larger one.
    Area(Section),
    /// `atmo ... endatmo`.
    Atmosphere(Atmosphere),
    /// `time ... endtime`. A later one counts.
    Time(Time),
    /// `sky ... endsky`: the model of the sky.
    Sky(Option<Name>),
    /// `camera ... endcamera`.
    Camera(Camera),
    /// `config ... endconfig`: settings of the game, word by word as in `eu07.ini`.
    Config(Vec<String>),
    /// `weather ... endweather`, word by word. Several of them add up.
    Weather(Vec<String>),
    /// `lua`: a script, its name as written.
    Lua(Name),
    /// `terrain` with an `.sbt` file, terrain in the binary format of the original.
    BinaryTerrain(Name),
    /// `heightmap_terrain`: the name of a height map in `terrain/`.
    HeightMap(Name),
    /// `catenary`: a file with an overhead line made by the editor of the original.
    Catenary {
        /// The file, as written.
        file: Name,
        /// What moves it.
        place: Place,
    },
    /// `skin`: the texture of the overhead line of the file it is in.
    CatenarySkin(Name),
    /// `FirstInit`: what comes before it exists before anything starts; trainsets come after it. Always given once, at
    /// the end if the scenery doesn't have it.
    FirstInit,
    /// A node of a kind of the newer C++ versions which isn't read further, word by word.
    Other {
        /// Its kind.
        kind: Name,
        /// Its head.
        node: Node,
        /// What moves it.
        place: Place,
        /// What it has up to its end.
        words: Vec<String>,
    },
    /// `node ... signal` of the newer MaSzyna: a signal without a template.
    Signal(Box<Signal>),
}

impl Item {
    /// Its kind as the scenery calls it.
    pub fn kind(&self) -> &str {
        match self {
            Self::Track(_) => "track",
            Self::Traction(_) => "traction",
            Self::PowerSource(_) => "tractionpowersource",
            Self::Model(_) => "model",
            Self::Vehicle(_) => "dynamic",
            Self::Trainset(_) => "trainset",
            Self::Sound(_) => "sound",
            Self::MemoryCell(_) => "memcell",
            Self::Launcher(_) => "eventlauncher",
            Self::Event(_) => "event",
            Self::Isolated(_) => "isolated",
            Self::Area(_) => "area",
            Self::Atmosphere(_) => "atmo",
            Self::Time(_) => "time",
            Self::Sky(_) => "sky",
            Self::Camera(_) => "camera",
            Self::Config(_) => "config",
            Self::Weather(_) => "weather",
            Self::Lua(_) => "lua",
            Self::BinaryTerrain(_) => "terrain",
            Self::HeightMap(_) => "heightmap_terrain",
            Self::Catenary { .. } => "catenary",
            Self::CatenarySkin(_) => "skin",
            Self::FirstInit => "firstinit",
            Self::Other { kind, .. } => kind,
            Self::Signal(_) => "signal",
        }
    }
}

/// Takes the parts of a scenery as they are read.
pub trait Visitor {
    /// An entry. They come in the order of the text.
    fn entry(&mut self, entry: Entry);

    /// Triangles of one surface which are near each other. The chunks are the same for every reading of the scenery, but
    /// when they come among the entries isn't.
    fn triangles(&mut self, triangles: Triangles);

    /// Lines of one look which are near each other.
    fn lines(&mut self, lines: Lines);

    /// A shape of a template which is used more than once, and where one use of it stands. Who can draw a shape in many places from one copy
    /// of its vertices keeps the pointer and the place and answers true: the triangles of this use don't come in [`Visitor::triangles`]
    /// then. A copy of the shape is moved by [`Place::transform`]. Whoever doesn't answer so gets everything as triangles.
    ///
    /// Not every shape comes this way: the first use of a template never does, nor does a shape whose triangles are so large that they are cut
    /// along the squares. A node with a parameter in it is another shape for each value of that. A [`cache`](crate::cache) keeps triangles only, so nothing comes this way
    /// out of one, nor while one is made.
    fn placed(&mut self, shape: &Arc<TemplateShape>, place: &Place, at: &Location) -> bool {
        let _ = (shape, place, at);
        false
    }

    /// Called now and then with how much is read, 0 to 1. The answer can stop the reading.
    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        let _ = done;
        ControlFlow::Continue(())
    }
}

/// What to read, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// The overhead line and its power sources. Without it the files of `tr/` and `tra/` aren't opened at all.
    pub overhead_line: bool,
    /// The triangles and the lines.
    pub geometry: bool,
    /// The trackbeds which the files of switches bring along. Leave them out if the program makes trackbeds itself.
    pub switch_trackbeds: bool,
    /// Texts to be read instead of trainsets, by the line of the main file they begin in: what the launcher changed.
    pub trainsets: HashMap<u32, String>,
    /// Reads large files of terrain on the threads of rayon.
    pub parallel: bool,
    /// The files with the whole ground of a scenery which it names, `.sbt`. They are read only by [`read_from`] with
    /// [`Sources::large`].
    pub binary_ground: BinaryGround,
    /// Which files the triangles and the lines are taken from.
    pub shapes: ShapesOf,
}

/// Which files of a scenery shapes are taken from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShapesOf {
    /// All.
    #[default]
    All,
    /// Those with ground, see [`is_terrain_file`](crate::heights::is_terrain_file).
    TerrainFiles,
}

impl ShapesOf {
    /// Whether those of the file are wanted.
    pub(crate) fn takes(self, file: &str) -> bool {
        self == Self::All || crate::heights::is_terrain_file(file)
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            overhead_line: true,
            geometry: true,
            switch_trackbeds: true,
            trainsets: HashMap::new(),
            parallel: true,
            binary_ground: BinaryGround::default(),
            shapes: ShapesOf::default(),
        }
    }
}

/// What was read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// How many entries were handed over.
    pub entries: u64,
    /// How many triangles.
    pub triangles: u64,
    /// How many lines.
    pub lines: u64,
}

/// Why there is no scenery.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The file can't be opened.
    #[error("can't open the scenery {file}")]
    Open {
        /// Its path.
        file: String,
        /// Why.
        #[source]
        source: io::Error,
    },
    /// The visitor stopped the reading.
    #[error("the reading of the scenery was stopped")]
    Stopped,
}

/// Reads the scenery `name` of the folder `scenery/` with all it includes, and hands it over part by part. Faults of the
/// content go to the diagnostics and never stop the reading.
///
/// The visitor gets the shapes as the reading goes on, so whoever draws them can pack them or put them away at once and never
/// has the whole scenery in memory. [`read_from`] does the same with less memory.
pub fn read(
    files: &dyn Files,
    name: &str,
    options: &Options,
    diagnostics: &Diagnostics,
    visitor: &mut dyn Visitor,
) -> Result<Summary, Error> {
    read_from(&Sources::whole(files), name, options, diagnostics, visitor)
}

/// Reads the scenery as [`read`] does, its maps from their packages where [`Packages`] says so and what isn't there from
/// what is kept of it, see [`world`](crate::world). What comes out is the same, but for the files and the lines the entries
/// say they are from. An include whose package can't be read is read as usual, and the diagnostics say why.
///
/// Without any package it costs only a look at a few folders, so it can be used for every scenery.
pub fn read_packaged(
    files: &dyn Files,
    name: &str,
    options: &Options,
    packages: &Packages<'_>,
    diagnostics: &Diagnostics,
    visitor: &mut dyn Visitor,
) -> Result<Summary, Error> {
    let sources = Sources {
        packages: Some(*packages),
        ..Sources::whole(files)
    };
    read_from(&sources, name, options, diagnostics, visitor)
}

/// Reads the scenery from all the [`Sources`] there are. A game takes [`Sources::of_vfs`]: files of terrain are read in parts of
/// 4 MB, binary ones where the text is gone, and packages where they are up to date.
pub fn read_from(
    sources: &Sources<'_>,
    name: &str,
    options: &Options,
    diagnostics: &Diagnostics,
    visitor: &mut dyn Visitor,
) -> Result<Summary, Error> {
    load_from(sources, name, options, diagnostics, visitor).map(|loaded| loaded.summary)
}

pub(crate) fn load_from(
    sources: &Sources<'_>,
    name: &str,
    options: &Options,
    diagnostics: &Diagnostics,
    visitor: &mut dyn Visitor,
) -> Result<Loaded, Error> {
    let Some(packages) = &sources.packages else {
        return load::load(sources, None, name, options, diagnostics, visitor);
    };
    let files = StoredFiles::new(sources.files);
    let plan = Plan::new(&files, name, packages, diagnostics).map_err(|source| Error::Open {
        file: format!("{}{name}", load::ROOT),
        source,
    })?;
    let sources = Sources {
        files: &plan,
        ..*sources
    };
    load::load(&sources, Some(&plan), name, options, diagnostics, visitor)
}

/// A whole scenery in memory.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scenery {
    /// Everything but the shapes, in the order of the text.
    pub entries: Vec<Entry>,
    /// By the material and the place, the same way for every reading.
    pub triangles: Vec<Triangles>,
    /// By the place.
    pub lines: Vec<Lines>,
}

impl Scenery {
    /// Reads the scenery `name` of the folder `scenery/` with all it includes. A large one takes gigabytes: use [`read`]
    /// to give the shapes away as they come.
    pub fn read(
        files: &dyn Files,
        name: &str,
        options: &Options,
        diagnostics: &Diagnostics,
    ) -> Result<Self, Error> {
        let mut scenery = Self::default();
        read(files, name, options, diagnostics, &mut scenery)?;
        scenery.sort();
        Ok(scenery)
    }

    /// Reads the scenery as [`Scenery::read`] does, by [`read_from`].
    pub fn read_from(
        sources: &Sources<'_>,
        name: &str,
        options: &Options,
        diagnostics: &Diagnostics,
    ) -> Result<Self, Error> {
        let mut scenery = Self::default();
        read_from(sources, name, options, diagnostics, &mut scenery)?;
        scenery.sort();
        Ok(scenery)
    }

    /// Reads the scenery as [`Scenery::read`] does, by [`read_packaged`].
    pub fn read_packaged(
        files: &dyn Files,
        name: &str,
        options: &Options,
        packages: &Packages<'_>,
        diagnostics: &Diagnostics,
    ) -> Result<Self, Error> {
        let mut scenery = Self::default();
        read_packaged(files, name, options, packages, diagnostics, &mut scenery)?;
        scenery.sort();
        Ok(scenery)
    }

    /// The chunks of files read by threads come at any time.
    fn sort(&mut self) {
        let place = |origin: rsz_core::glam::DVec3| (origin.x as i64, origin.z as i64);
        self.triangles.sort_by(|a, b| {
            let key = |t: &Triangles| (place(t.origin), t.at.line);
            (a.surface.material.cmp(&b.surface.material))
                .then_with(|| key(a).cmp(&key(b)))
                .then_with(|| a.at.file.cmp(&b.at.file))
        });
        self.lines.sort_by(|a, b| {
            let key = |l: &Lines| (place(l.origin), l.at.line);
            key(a).cmp(&key(b)).then_with(|| a.at.file.cmp(&b.at.file))
        });
    }

    /// The items of one kind: `scenery.items(|item| match item { Item::Track(track) => Some(track), _ => None })`.
    pub fn items<'s, T: 's>(
        &'s self,
        pick: impl Fn(&'s Item) -> Option<T> + 's,
    ) -> impl Iterator<Item = T> + 's {
        self.entries.iter().filter_map(move |entry| pick(&entry.item))
    }
}

impl Visitor for Scenery {
    fn entry(&mut self, entry: Entry) {
        self.entries.push(entry);
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.triangles.push(triangles);
    }

    fn lines(&mut self, lines: Lines) {
        self.lines.push(lines);
    }
}
