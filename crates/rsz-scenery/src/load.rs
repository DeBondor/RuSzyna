// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp
//! Goes through the statements of a scenery.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::Arc;

use rsz_core::glam::Vec3;
use rsz_text::{Case, Diagnostics, IncludeAction, Location, MAX_INCLUDED_BYTES, Reader};
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::event::Event;
use crate::geometry::{Chunks, Collector, Lines, Primitive, TemplateShape, Triangles};
use crate::includes::{Includes, Ways};
use crate::input::{Input, shown};
use crate::model::Model;
use crate::nodes::{Launcher, MemoryCell, Sound};
use crate::place::{Place, Placement};
use crate::scene::{Entry, Error, Item, Node, Options, Summary, Visitor};
use crate::settings::{Atmosphere, Camera, Time, read_sky};
use crate::signal::Signal;
use crate::sources::Sources;
use crate::terrain::{Terrain, Wish, shape};
use crate::track::{Section, Track};
use crate::traction::{PowerSource, Traction};
use crate::vehicle::{Trainset, Vehicle};
use crate::world::{Around, Plan};

mod ground;
mod include;
mod lost;
mod templates;

use ground::Named;
use include::{Includer, Position};
use lost::LostNodes;
use templates::{MARK, Templates};

/// The folder all names in a scenery start from.
pub(crate) const ROOT: &str = "scenery/";
/// Every so many statements the visitor hears how far the reading got.
const STATEMENTS_A_TIME: u32 = 1024;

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

/// Inline nodes of the newer overhead line whose names keep their case, as references to them are case-sensitive.
const CASED_NODE_KINDS: [&str; 6] = [
    "suspension",
    "chain",
    "gantry",
    "anchor",
    "earthing",
    "disconnector",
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

    fn placed(&mut self, shape: &Arc<TemplateShape>, place: &Place, at: &Location) -> bool {
        self.0.placed(shape, place, at)
    }
}

/// What the reading of includes and the reading of statements both give to.
struct Output<'v, 'd> {
    visitor: &'v mut (dyn Visitor + 'd),
    /// The files other threads read, and what came from them.
    terrain: Terrain,
    collector: Collector,
    /// The shapes which are read once for all uses of the files they are in.
    templates: Templates,
}

/// A package whose text is being read, or was.
struct ReadPackage {
    /// Its name as the reader has it.
    file: String,
    included_from: Arc<[Location]>,
    /// Its text was looked through for shapes up to the place which has this much after it.
    left: usize,
}

/// What was read, and what a cache has to know of it.
pub(crate) struct Loaded {
    pub summary: Summary,
    pub trainsets: Vec<TrainsetPlace>,
}

/// Where a trainset of the main file is, for a text to be read in its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TrainsetPlace {
    /// The lines it begins and ends in.
    pub lines: (u32, u32),
    /// The number of its first entry, and of the first one after it. There is none between them if it has no vehicles.
    pub entries: (u64, u64),
}

/// What is read.
enum Start<'t> {
    /// The scenery.
    Scenery,
    /// A text in the place of a trainset.
    Trainset { label: String, text: &'t str },
}

/// What stands for a file in the messages about a changed trainset.
fn label_of(name: &str, line: u32) -> String {
    format!("{ROOT}{name} (the trainset of line {line})")
}

/// Reads the text which stands in the place of a trainset, as it is read in the course of the scenery.
pub(crate) fn load_trainset(
    sources: &Sources<'_>,
    name: &str,
    lines: (u32, u32),
    text: &str,
    options: &Options,
    diagnostics: &Diagnostics,
) -> Result<Vec<Entry>, Error> {
    /// Keeps the entries. A trainset has no shapes.
    struct Entries(Vec<Entry>);
    impl Visitor for Entries {
        fn entry(&mut self, entry: Entry) {
            self.0.push(entry);
        }
        fn triangles(&mut self, _: Triangles) {}
        fn lines(&mut self, _: Lines) {}
    }
    let (mut entries, own) = (Entries(Vec::new()), Diagnostics::default());
    let label = label_of(name, lines.0);
    let start = Start::Trainset { label, text };
    start_loading(sources, None, start, name, options, &own, &mut entries)?;
    let at = Location::new(format!("{ROOT}{name}"), lines.1);
    for mut fault in own.take() {
        fault.included_from.push(at.clone());
        diagnostics.push(fault);
    }
    let mut entries = entries.0;
    // the one which every scenery has
    entries.pop();
    for entry in &mut entries {
        let steps: Vec<Location> = entry.from.iter().cloned().collect();
        let first = Includes::default().then(at.clone());
        entry.from = steps.into_iter().rev().fold(first, |from, at| from.then(at));
    }
    Ok(entries)
}

/// Reads the scenery, see [`read`](crate::read). The plan, if there is one, is the files of the sources too.
pub(crate) fn load(
    sources: &Sources<'_>,
    plan: Option<&Plan<'_>>,
    name: &str,
    options: &Options,
    diagnostics: &Diagnostics,
    visitor: &mut dyn Visitor,
) -> Result<Loaded, Error> {
    start_loading(sources, plan, Start::Scenery, name, options, diagnostics, visitor)
}

fn start_loading(
    sources: &Sources<'_>,
    plan: Option<&Plan<'_>>,
    start: Start<'_>,
    name: &str,
    options: &Options,
    diagnostics: &Diagnostics,
    visitor: &mut dyn Visitor,
) -> Result<Loaded, Error> {
    let output = RefCell::new(Output {
        visitor,
        terrain: Terrain::default(),
        collector: Collector::default(),
        templates: Templates::default(),
    });
    let position = Position::default();
    let reader = match start {
        Start::Scenery => {
            Reader::open(sources.files, ROOT, name, diagnostics).map_err(|source| Error::Open {
                file: format!("{ROOT}{name}"),
                source,
            })?
        }
        Start::Trainset { label, text } => Reader::from_text(sources.files, ROOT, &label, text, diagnostics),
    };
    let mut includer = Includer {
        sources,
        options,
        diagnostics,
        position: &position,
        output: &output,
        mixed: HashSet::new(),
        bytes_left: MAX_INCLUDED_BYTES,
    };
    let reader = reader.on_include(|include| {
        let packaged = plan.and_then(|plan| {
            let around = position.statement.get().then(|| position.around.get());
            plan.take_include(include, around.as_ref(), diagnostics)
        });
        if let Some(IncludeAction::Replace(text)) = &packaged {
            position.package.replace(Some(ReadPackage {
                file: include.path.to_owned(),
                included_from: position.way_to(include),
                left: text.len(),
            }));
        }
        packaged.unwrap_or_else(|| includer.take(include))
    });
    let mut loader = Loader {
        input: Input::new(reader),
        output: &output,
        position: &position,
        sources,
        options,
        name,
        placement: Placement::default(),
        collector: Collector::default(),
        trainset: None,
        initialized: false,
        group: None,
        groups: 0,
        camera: None,
        ground: Named::default(),
        lost: false,
        entries: 0,
        at: Location::new(name, 0),
        from: Includes::default(),
        ways: Ways::default(),
        template: None,
        trainsets: Vec::new(),
        lost_nodes: LostNodes::default(),
    };
    loader.run()
}

/// A trainset not closed yet, and what its entry says.
struct Open {
    trainset: Trainset,
    at: Location,
    from: Includes,
    template: Option<u32>,
}

struct Loader<'a, 'o, 'v, 'd> {
    input: Input<'a>,
    output: &'o RefCell<Output<'v, 'd>>,
    position: &'o Position,
    sources: &'o Sources<'o>,
    options: &'o Options,
    name: &'o str,
    placement: Placement,
    collector: Collector,
    trainset: Option<Open>,
    initialized: bool,
    group: Option<u32>,
    groups: u32,
    camera: Option<usize>,
    ground: Named,
    /// The last word was no statement, so those after it won't be ones either.
    lost: bool,
    entries: u64,
    /// Where the statement being read begins, how the reading came there, and the template it is in.
    at: Location,
    from: Includes,
    ways: Ways,
    template: Option<u32>,
    trainsets: Vec<TrainsetPlace>,
    lost_nodes: LostNodes,
}

impl Loader<'_, '_, '_, '_> {
    fn run(&mut self) -> Result<Loaded, Error> {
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
            let wish = Wish {
                place: self.placement.place,
                trackbeds: self.options.switch_trackbeds,
                included_from: Arc::clone(&package.included_from),
                wanted: self.options.geometry && self.options.shapes.takes(&package.file),
            };
            let (taken, seen) = self.output.borrow_mut().terrain.take_stretch(rest, &wish);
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

    fn finish(&mut self) -> Result<Loaded, Error> {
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
        self.input.report_origins_again();
        self.at = self.input.location();
        self.template = None;
        self.note_way();
        self.first_init();
        let output = &mut *self.output.borrow_mut();
        let mut give = Give(output.visitor);
        output.terrain.collect(true, &mut output.collector, &mut give);
        output.collector.finish(&mut give);
        self.collector.finish(&mut give);
        output.terrain.report(self.input.reader.diagnostics());
        // nothing is left to be stopped
        let _ = output.visitor.progress(1.0);
        Ok(Loaded {
            summary: Summary {
                entries: self.entries,
                triangles: output.collector.counts.0 + self.collector.counts.0,
                lines: output.collector.counts.1 + self.collector.counts.1,
            },
            trainsets: std::mem::take(&mut self.trainsets),
        })
    }

    /// Remembers how the reading came to the statement being read.
    fn note_way(&mut self) {
        self.from = self.ways.of(&self.input.reader.place().included_from);
    }

    fn give(&mut self, item: Item) {
        let entry = Entry {
            at: self.at.clone(),
            from: self.from.clone(),
            template: self.template,
            group: self.group,
            item,
        };
        self.entries += 1;
        self.output.borrow_mut().visitor.entry(entry);
    }

    fn first_init(&mut self) {
        if !std::mem::replace(&mut self.initialized, true) {
            self.load_binary_ground();
            self.give(Item::FirstInit);
        }
    }

    /// Reads the statement; false if there is none of this name.
    fn statement(&mut self, keyword: &str) -> bool {
        match keyword {
            // these are the most, and make no entry, or tell the way later
            "node" => return self.node(),
            MARK => {
                self.placed_shape();
                return true;
            }
            "origin" | "endorigin" | "scale" | "endscale" | "rotate" | "group" | "endgroup" => {}
            _ => self.note_way(),
        }
        let input = &mut self.input;
        let item = match keyword {
            "event" => match Event::read(&self.placement, input) {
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
            "config" => {
                let words = input.words_until("endconfig", Case::Kept);
                Config::read(&words).report(input);
                Item::Config(words)
            }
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
                let in_main = self.input.reader.depth() == 0;
                if in_main {
                    self.trainsets.push(TrainsetPlace {
                        lines: (line, line),
                        entries: (self.entries, self.entries),
                    });
                }
                if in_main && let Some(text) = self.options.trainsets.get(&line) {
                    self.input.skip_past("endtrainset");
                    let name = label_of(self.name, line);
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
                    from: self.from.clone(),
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
            from,
            template,
        }) = self.trainset.take()
        else {
            return;
        };
        let end = self.input.location().line;
        let given = u64::from(!trainset.vehicles.is_empty());
        if from.is_empty()
            && let Some(place) = self.trainsets.last_mut()
        {
            place.lines.1 = end;
            place.entries.1 = self.entries + given;
        }
        if trainset.vehicles.is_empty() {
            // the original says so in its log, and nothing is lost
            self.input.warning("a trainset without vehicles");
            return;
        }
        trainset.lines.1 = end;
        let here = std::mem::replace(&mut self.at, at);
        let way = std::mem::replace(&mut self.from, from);
        let inside = std::mem::replace(&mut self.template, template);
        self.give(Item::Trainset(Box::new(trainset)));
        (self.at, self.from, self.template) = (here, way, inside);
    }

    fn node(&mut self) -> bool {
        let place = self.placement.place;
        let mut node = Node::read(&mut self.input, Case::Kept);
        if let Some((primitive, end, of_triangles)) = shape(&self.input.word) {
            self.shape(&node, primitive, end, of_triangles);
            return true;
        }
        if !CASED_NODE_KINDS.contains(&self.input.word.as_str())
            && let Some(name) = &mut node.name
            // of A to Z alone, as the reader does it with the words which refer to them
            && name.bytes().any(|letter| letter.is_ascii_uppercase())
        {
            *name = name.to_ascii_lowercase().into();
        }
        self.note_way();
        let input = &mut self.input;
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
            // a model of terrain is a part of the ground
            "model" if node.range_min < 0.0 && self.position.pass_over_shape() => {
                input.skip_past("endmodel");
                return true;
            }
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
            "signal" => {
                let name = node.name.clone().unwrap_or_default();
                let words = input.words_until("endsignal", Case::Kept);
                // one which isn't closed has been told of
                if input.at_end() {
                    return true;
                }
                match Signal::read(node, &place, &words) {
                    Ok(signal) => Item::Signal(Box::new(signal)),
                    Err(fault) => {
                        input.error(format!("signal \"{}\": {fault}", shown(&name)));
                        return true;
                    }
                }
            }
            _ => {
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
        self.lost_nodes.look_at(&item, &self.input);
        self.give(item);
        true
    }

    /// Reads the triangles or the lines after the head of a node.
    fn shape(&mut self, node: &Node, primitive: Primitive, end: &str, of_triangles: bool) {
        let passed = self.position.pass_over_shape();
        let is_wanted = self.options.geometry && self.options.shapes.takes(&self.input.location().file);
        if passed || !is_wanted {
            self.input.skip_past(end);
            return;
        }
        let output = &mut *self.output.borrow_mut();
        let mut give = Give(output.visitor);
        let (place, input) = (&self.placement.place, &mut self.input);
        if of_triangles {
            let trackbeds = self.options.switch_trackbeds;
            self.collector
                .read_triangles(node, primitive, place, trackbeds, input, &mut give);
        } else {
            self.collector
                .read_lines(node, primitive, place, input, &mut give);
        }
    }

    /// Puts a shape of a template which was read before in its place.
    fn placed_shape(&mut self) {
        self.input.next();
        let output = &mut *self.output.borrow_mut();
        let Some(shape) = output.templates.shape(&self.input.word) else {
            return;
        };
        let is_wanted = self.options.geometry && self.options.shapes.takes(&self.input.location().file);
        if self.position.pass_over_shape() || !is_wanted {
            return;
        }
        let trackbeds = self.options.switch_trackbeds;
        let (place, mut give) = (&self.placement.place, Give(output.visitor));
        self.collector
            .add_template_shape(&shape, place, trackbeds, &self.input, &mut give);
    }

    fn catenary(&mut self) -> Option<Item> {
        let file = self.input.file_name("the file of an overhead line", Case::Kept);
        if file.is_empty() {
            return None;
        }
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

    fn height_map(&mut self) -> Item {
        let words = self.input.words_until("endheightmap_terrain", Case::Kept);
        let name = words.into_iter().next().unwrap_or_else(|| {
            let file = self.name.rsplit(['/', '\\']).next().unwrap_or_default();
            file.rsplit_once('.').map_or(file, |(stem, _)| stem).to_owned()
        });
        Item::HeightMap(name.into())
    }
}
