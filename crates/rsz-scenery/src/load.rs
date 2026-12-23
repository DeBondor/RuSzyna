// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp
//! Goes through the statements of a scenery.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::ops::ControlFlow;

use rsz_core::glam::Vec3;
use rsz_text::{Case, Diagnostics, Files, Include, IncludeAction, Location, Reader};

use crate::event::Event;
use crate::geometry::{Chunks, Collector, Lines, Triangles};
use crate::input::{Input, shown};
use crate::model::Model;
use crate::nodes::{Launcher, MemoryCell, Sound};
use crate::place::Placement;
use crate::scene::{Entry, Error, Item, Node, Options, Summary, Visitor};
use crate::settings::{Atmosphere, Camera, Time, read_sky};
use crate::terrain::{Terrain, shape};
use crate::track::{Section, Track};
use crate::traction::{PowerSource, Traction};
use crate::vehicle::{Trainset, Vehicle};
use crate::world::{Around, Plan};

/// The folder all names in a scenery start from.
pub(crate) const ROOT: &str = "scenery/";
/// Every so many statements the visitor hears how far the reading got.
const STATEMENTS_A_TIME: u32 = 1024;
/// The extension of the terrain files the `terrain` directive names.
const TERRAIN_TEXT: &str = ".txtf";

/// The kinds of nodes of the newer C++ versions: roads with their junctions and traffic, power lines. Each ends with its
/// own name after `end`. No scenery which comes with the game has them.
const OTHER_KINDS: [&str; 17] = [
    "road",
    "junction",
    "crossing",
    "spawn",
    "despawn",
    "crosswalk",
    "trackpoint",
    "sweep",
    "powerline",
    "powerpole",
    "suspension",
    "chain",
    "gantry",
    "anchor",
    "earthing",
    "disconnector",
    "roadpoint",
];

/// Hands the chunks over.
struct Give<'v, 'd>(&'v mut (dyn Visitor + 'd));

impl Chunks for Give<'_, '_> {
    fn triangles(&mut self, triangles: Triangles) {
        self.0.triangles(triangles);
    }

    fn lines(&mut self, lines: Lines) {
        self.0.lines(lines);
    }
}

/// What the reading of includes and the reading of statements both give to.
struct Output<'v, 'd> {
    visitor: &'v mut (dyn Visitor + 'd),
    /// The files other threads read, and what came from them.
    terrain: Terrain,
    collector: Collector,
}

/// Where the reading is, for the includes met on the way.
struct Position {
    /// The next word begins a statement, so a whole file of statements may come in its place.
    statement: Cell<bool>,
    around: Cell<Around>,
    /// The package read last.
    package: RefCell<Option<ReadPackage>>,
}

/// A package whose text is being read, or was.
struct ReadPackage {
    /// Its name as the reader has it.
    file: String,
    included_at: Location,
    /// Its text was looked through for shapes up to the place which has this much after it.
    left: usize,
}

/// Reads the scenery, see [`read`](crate::read). The plan, if there is one, has the files too.
pub(crate) fn load(
    files: &dyn Files,
    plan: Option<&Plan<'_>>,
    name: &str,
    options: &Options,
    diagnostics: &Diagnostics,
    visitor: &mut dyn Visitor,
) -> Result<Summary, Error> {
    let output = RefCell::new(Output {
        visitor,
        terrain: Terrain::default(),
        collector: Collector::default(),
    });
    let position = Position {
        statement: Cell::new(false),
        around: Cell::default(),
        package: RefCell::default(),
    };
    let reader = Reader::open(files, ROOT, name, diagnostics).map_err(|source| Error::Open {
        file: format!("{ROOT}{name}"),
        source,
    })?;
    let mut mixed = HashSet::new();
    let reader = reader.on_include(|include| {
        let packaged = plan.and_then(|plan| {
            let around = position.statement.get().then(|| position.around.get());
            plan.take_include(include, around.as_ref(), diagnostics)
        });
        if let Some(IncludeAction::Replace(text)) = &packaged {
            position.package.replace(Some(ReadPackage {
                file: include.path.to_owned(),
                included_at: include.at.clone(),
                left: text.len(),
            }));
        }
        packaged.unwrap_or_else(|| take_include(include, files, options, &position, &output, &mut mixed))
    });
    let mut loader = Loader {
        input: Input::new(reader),
        output: &output,
        position: &position,
        options,
        name,
        placement: Placement::default(),
        collector: Collector::default(),
        trainset: None,
        initialized: false,
        group: None,
        groups: 0,
        camera: None,
        terrain_files: HashSet::new(),
        lost: false,
        entries: 0,
        at: Location::new(name, 0),
        template: None,
    };
    loader.run()
}

/// Decides about an include directive: the overhead line may be unwanted, and files of terrain go to other threads.
fn take_include(
    include: &Include<'_>,
    files: &dyn Files,
    options: &Options,
    position: &Position,
    output: &RefCell<Output<'_, '_>>,
    mixed: &mut HashSet<String>,
) -> IncludeAction {
    if !options.overhead_line && include.is_traction() {
        return IncludeAction::Skip;
    }
    let whole = position.statement.get() && include.parameters.is_empty() && !include.name.ends_with(".inc");
    if !whole || !options.parallel || mixed.contains(include.path) {
        return IncludeAction::Read;
    }
    // the reader says what is wrong with the file when it comes to it
    let Ok(bytes) = files.open(include.path) else {
        return IncludeAction::Read;
    };
    let Ok(mut output) = output.try_borrow_mut() else {
        return IncludeAction::Read;
    };
    let output = &mut *output;
    let place = position.around.get().place;
    let taken = output.terrain.take(
        include.path,
        &bytes,
        &place,
        options.switch_trackbeds,
        include.at,
        options.geometry,
    );
    if taken {
        output
            .terrain
            .collect(false, &mut output.collector, &mut Give(output.visitor));
        IncludeAction::Skip
    } else {
        mixed.insert(include.path.to_owned());
        IncludeAction::Replace(bytes)
    }
}

/// A trainset not closed yet, and what its entry says.
struct Open {
    trainset: Trainset,
    at: Location,
    template: Option<u32>,
}

struct Loader<'a, 'o, 'v, 'd> {
    input: Input<'a>,
    output: &'o RefCell<Output<'v, 'd>>,
    position: &'o Position,
    options: &'o Options,
    name: &'o str,
    placement: Placement,
    collector: Collector,
    trainset: Option<Open>,
    initialized: bool,
    group: Option<u32>,
    groups: u32,
    camera: Option<usize>,
    terrain_files: HashSet<String>,
    /// The last word was no statement, so those after it won't be ones either.
    lost: bool,
    entries: u64,
    /// Where the statement being read begins, and the template it is in.
    at: Location,
    template: Option<u32>,
}

impl Loader<'_, '_, '_, '_> {
    fn run(&mut self) -> Result<Summary, Error> {
        let mut statements = 0_u32;
        loop {
            self.position.around.set(Around {
                place: self.placement.place,
                open: self.placement.open(),
            });
            self.position.statement.set(true);
            let found = self.input.next();
            self.position.statement.set(false);
            if !found {
                break;
            }
            let keyword = std::mem::take(&mut self.input.word);
            self.at = self.input.location();
            self.template = self.input.reader.template().map(|template| template.number);
            let known = self.statement(&keyword);
            if !known && !self.lost {
                let message = format!(
                    "unexpected \"{}\" where a statement should begin",
                    shown(&keyword)
                );
                self.input.error(message);
            }
            self.lost = !known;
            self.give_shapes_away()?;
            // the word is given back so that its memory is used again
            self.input.word = keyword;
            statements = statements.wrapping_add(1);
            if statements.is_multiple_of(STATEMENTS_A_TIME) {
                self.report_progress(self.input.reader.progress())?;
            }
        }
        self.finish()
    }

    /// Lets other threads read the shapes the text of a package goes on with.
    fn give_shapes_away(&mut self) -> Result<(), Error> {
        let mut package = self.position.package.borrow_mut();
        let Some(package) = package.as_mut().filter(|_| self.options.parallel) else {
            return Ok(());
        };
        while let Some(rest) = self.input.reader.rest()
            && *rest.file == *package.file
            && rest.bytes.len() <= package.left
        {
            let length = rest.bytes.len();
            let (taken, seen) = self.output.borrow_mut().terrain.take_stretch(
                rest,
                &self.placement.place,
                self.options.switch_trackbeds,
                &package.included_at,
                self.options.geometry,
            );
            package.left = length.saturating_sub(seen.max(1));
            if taken == 0 {
                break;
            }
            self.input.reader.skip_bytes(taken);
            self.lost = false;
            self.report_progress(self.input.reader.progress())?;
        }
        Ok(())
    }

    fn report_progress(&self, done: f64) -> Result<(), Error> {
        let output = &mut *self.output.borrow_mut();
        output
            .terrain
            .collect(false, &mut output.collector, &mut Give(output.visitor));
        match output.visitor.progress(done) {
            ControlFlow::Continue(()) => Ok(()),
            ControlFlow::Break(()) => Err(Error::Stopped),
        }
    }

    fn finish(&mut self) -> Result<Summary, Error> {
        if self.trainset.is_some() {
            self.input.warning("the last trainset has no \"endtrainset\"");
            self.close_trainset();
        }
        if self.placement.open() != (0, 0) {
            let (origins, scales) = self.placement.open();
            self.input.warning(format!(
                "at the end of the scenery {origins} \"origin\" and {scales} \"scale\" blocks are still open"
            ));
        }
        self.at = self.input.location();
        self.template = None;
        self.first_init();
        let output = &mut *self.output.borrow_mut();
        let mut give = Give(output.visitor);
        output.terrain.collect(true, &mut output.collector, &mut give);
        output.collector.finish(&mut give);
        self.collector.finish(&mut give);
        output.terrain.report(self.input.reader.diagnostics());
        // nothing is left to be stopped
        let _ = output.visitor.progress(1.0);
        Ok(Summary {
            entries: self.entries,
            triangles: output.collector.counts.0 + self.collector.counts.0,
            lines: output.collector.counts.1 + self.collector.counts.1,
        })
    }

    fn give(&mut self, item: Item) {
        let entry = Entry {
            at: self.at.clone(),
            template: self.template,
            group: self.group,
            item,
        };
        self.entries += 1;
        self.output.borrow_mut().visitor.entry(entry);
    }

    fn first_init(&mut self) {
        if !std::mem::replace(&mut self.initialized, true) {
            self.give(Item::FirstInit);
        }
    }

    /// Reads the statement; false if there is none of this name.
    fn statement(&mut self, keyword: &str) -> bool {
        let input = &mut self.input;
        let item = match keyword {
            "node" => return self.node(),
            "event" => match Event::read(&self.placement.place, input) {
                Some(event) => Item::Event(Box::new(event)),
                None => return true,
            },
            "origin" => {
                let offset = input.point("an origin");
                if !self.placement.open_origin(offset) {
                    self.input
                        .error("too many \"origin\" blocks inside of each other");
                }
                return true;
            }
            "endorigin" => {
                if !self.placement.close_origin() {
                    self.input.error("\"endorigin\" without an \"origin\"");
                }
                return true;
            }
            "scale" => {
                self.scale();
                return true;
            }
            "endscale" => {
                if !self.placement.close_scale() {
                    self.input.error("\"endscale\" without a \"scale\"");
                }
                return true;
            }
            "rotate" => {
                let angles = Vec3::from(input.floats("a rotation"));
                self.placement.place.rotate(angles);
                return true;
            }
            "trainset" | "endtrainset" | "reversed" | "assignment" => {
                self.trainset_statement(keyword);
                return true;
            }
            "firstinit" => {
                self.first_init();
                return true;
            }
            "group" => {
                self.groups += 1;
                self.group = Some(self.groups);
                return true;
            }
            "endgroup" => {
                self.group = None;
                return true;
            }
            "isolated" => Item::Isolated(Section::read("endisolated", self.at.clone(), input)),
            "area" => Item::Area(Section::read("endarea", self.at.clone(), input)),
            "atmo" => Item::Atmosphere(Atmosphere::read(input)),
            "time" => match Time::read(input) {
                Some(time) => Item::Time(time),
                None => return true,
            },
            "sky" => Item::Sky(read_sky(input)),
            "camera" => match Camera::read(&mut self.camera, input) {
                Some(camera) => Item::Camera(camera),
                None => return true,
            },
            "config" => Item::Config(input.words_until("endconfig", Case::Kept)),
            "weather" => Item::Weather(input.words_until("endweather", Case::Kept)),
            "lua" => Item::Lua(input.file_name("the name of a script", Case::Kept)),
            "skin" => Item::CatenarySkin(input.file_name("the texture of the overhead line", Case::Kept)),
            "catenary" => match self.catenary() {
                Some(item) => item,
                None => return true,
            },
            "terrain" => {
                self.terrain();
                return true;
            }
            "heightmap_terrain" => self.height_map(),
            // these have no meaning any more
            "description" | "light" | "test" | "editorterrain" => {
                input.skip_past(&format!("end{keyword}"));
                return true;
            }
            _ => return false,
        };
        self.give(item);
        true
    }

    fn scale(&mut self) {
        let mut factor = Vec3::from(self.input.floats("a scale"));
        let usable = factor.min_element() > 0.0 && factor.is_finite();
        if !usable {
            self.input
                .error(format!("a scale has to be above 0, {factor} is taken for 1"));
            factor = Vec3::ONE;
        }
        if !self.placement.open_scale(factor) {
            self.input.error("too many \"scale\" blocks inside of each other");
        }
    }

    fn trainset_statement(&mut self, keyword: &str) {
        match keyword {
            "trainset" => {
                let line = self.at.line;
                if self.input.reader.depth() == 0
                    && let Some(text) = self.options.trainsets.get(&line)
                {
                    self.input.skip_past("endtrainset");
                    let name = format!("{ROOT}{} (the trainset of line {line})", self.name);
                    self.input.reader.insert_text(ROOT, &name, text);
                    return;
                }
                if self.trainset.is_some() {
                    self.input.error("a trainset begins before the previous one ends");
                    self.close_trainset();
                }
                self.trainset = Some(Open {
                    trainset: Trainset::read(&mut self.input),
                    at: self.at.clone(),
                    template: self.template,
                });
            }
            "assignment" => {
                let assignments = Trainset::read_assignment(&mut self.input);
                match &mut self.trainset {
                    Some(open) => open.trainset.add_assignments(assignments),
                    None => self.input.error("\"assignment\" outside of a trainset"),
                }
            }
            "reversed" => match &mut self.trainset {
                Some(open) if open.trainset.vehicles.is_empty() => open.trainset.reversed = true,
                _ => self
                    .input
                    .error("\"reversed\" belongs after the head of a trainset, before its vehicles"),
            },
            _ => {
                if self.trainset.is_none() {
                    self.input.error("\"endtrainset\" without a \"trainset\"");
                }
                self.close_trainset();
            }
        }
    }

    fn close_trainset(&mut self) {
        let Some(Open {
            mut trainset,
            at,
            template,
        }) = self.trainset.take()
        else {
            return;
        };
        if trainset.vehicles.is_empty() {
            self.input.error("a trainset without vehicles");
            return;
        }
        trainset.lines.1 = self.input.location().line;
        let here = std::mem::replace(&mut self.at, at);
        let inside = std::mem::replace(&mut self.template, template);
        self.give(Item::Trainset(Box::new(trainset)));
        (self.at, self.template) = (here, inside);
    }

    fn node(&mut self) -> bool {
        let input = &mut self.input;
        let place = self.placement.place;
        let node = Node::read(input, Case::Lower);
        let item = match input.word.as_str() {
            "track" => match Track::read(node, &place, input) {
                Some(track) => Item::Track(Box::new(track)),
                None => return true,
            },
            "traction" if !self.options.overhead_line => {
                input.skip_past("endtraction");
                return true;
            }
            "tractionpowersource" if !self.options.overhead_line => {
                input.skip_past("end");
                return true;
            }
            "traction" => Item::Traction(Box::new(Traction::read(node, &place, input))),
            "tractionpowersource" => Item::PowerSource(PowerSource::read(node, &place, input)),
            "model" => Item::Model(Box::new(Model::read(node, &place, input))),
            "dynamic" => {
                let vehicle = Vehicle::read(node, self.trainset.is_none(), &self.at, Case::Lower, input);
                match &mut self.trainset {
                    Some(open) => {
                        open.trainset.vehicles.push(vehicle);
                        return true;
                    }
                    None => Item::Vehicle(Box::new(vehicle)),
                }
            }
            "sound" => Item::Sound(Sound::read(node, &place, input)),
            "memcell" => Item::MemoryCell(MemoryCell::read(node, &place, input)),
            "eventlauncher" => Item::Launcher(Box::new(Launcher::read(node, &place, input))),
            kind => {
                if let Some((primitive, end, of_triangles)) = shape(kind) {
                    let output = &mut *self.output.borrow_mut();
                    let mut give = Give(output.visitor);
                    if !self.options.geometry {
                        input.skip_past(end);
                    } else if of_triangles {
                        let trackbeds = self.options.switch_trackbeds;
                        self.collector
                            .read_triangles(&node, primitive, &place, trackbeds, input, &mut give);
                    } else {
                        self.collector
                            .read_lines(&node, primitive, &place, input, &mut give);
                    }
                    return true;
                }
                let kind = input.name_of_word("the type of a node");
                if !OTHER_KINDS.contains(&&*kind) {
                    let message = format!("unknown type \"{}\" of a node", shown(&kind));
                    input.error(message);
                    // what follows isn't a statement, and saying so once is enough
                    return !kind.is_empty() && {
                        self.lost = true;
                        false
                    };
                }
                Item::Other {
                    words: input.words_until(&format!("end{kind}"), Case::Kept),
                    kind,
                    node,
                    place,
                }
            }
        };
        self.give(item);
        true
    }

    fn catenary(&mut self) -> Option<Item> {
        let file = self.input.file_name("the file of an overhead line", Case::Kept);
        if file.eq_ignore_ascii_case("endcatenary") {
            self.input.error("\"catenary\" without a file");
            return None;
        }
        self.input.skip_past("endcatenary");
        self.options.overhead_line.then_some(Item::Catenary {
            file,
            place: self.placement.place,
        })
    }

    /// The text files the directive names are read right after it, each of them once.
    fn terrain(&mut self) {
        let mut includes = String::new();
        for file in self.input.words_until("endterrain", Case::Lower) {
            let file = file.replace('\\', "/");
            let stem = |extension: &str| file.strip_suffix(extension).map(str::to_owned);
            if let Some(stem) = stem(TERRAIN_TEXT).or_else(|| stem(".btf")) {
                if self.terrain_files.insert(stem.clone()) {
                    // the binary one is made by the original from the text
                    includes += &format!("include \"{stem}{TERRAIN_TEXT}\" end ");
                } else {
                    self.input
                        .warning(format!("the terrain {} is there already", shown(&stem)));
                }
            } else if file.ends_with(".sbt") {
                self.give(Item::BinaryTerrain(file.into()));
            } else {
                self.input
                    .error(format!("unknown kind of a terrain file: {}", shown(&file)));
            }
        }
        if !includes.is_empty() {
            let name = format!("{} (a \"terrain\" directive)", self.at.file);
            self.input.reader.insert_text(ROOT, &name, &includes);
        }
    }

    fn height_map(&mut self) -> Item {
        let words = self.input.words_until("endheightmap_terrain", Case::Kept);
        let name = words.into_iter().next().unwrap_or_else(|| {
            let file = self.name.rsplit(['/', '\\']).next().unwrap_or_default();
            file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_owned()
        });
        Item::HeightMap(name.into())
    }
}
