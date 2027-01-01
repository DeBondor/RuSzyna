// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp, world/Event.cpp,
// world/Track.cpp, world/Traction.cpp
//! Looks at the entries of one scenery as they are read, and at the names they call each other by when all are there.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;

use rsz_events::{Fault as LinkFault, Linker, Options as LinkOptions, Problem, Subject, Wanted};
use rsz_scenery::{Action, Animation, Includes, Item, Model, Name, Sleepers, Track, Trainset, Vehicle};
use rsz_text::{Location, Severity};

use crate::fault::{By, Fault, Kind};
use crate::find::{ModelPlace, TEXTURES, texture_folder};
use crate::hints::Names;
use crate::work::Work;

/// A place in the text, to tell of the same thing only once.
type Place = (Arc<str>, u32);

/// A vehicle as it is placed: its folder, definition, skin and load.
type Placed = (Name, Name, Option<Name>, Option<Name>, Place);

/// Names of one kind: those there are and those which are asked for.
#[derive(Default)]
struct Named {
    known: HashSet<Name>,
    asked: Vec<(Name, Location, Includes, String)>,
}

impl Named {
    fn know(&mut self, name: &Option<Name>) {
        if let Some(name) = name {
            self.known.insert(name.clone());
        }
    }

    fn ask(&mut self, name: &Name, at: &Location, from: &Includes, detail: impl Into<String>) {
        if !name.is_empty() && !matches!(&**name, "none" | "*") {
            self.asked
                .push((name.clone(), at.clone(), from.clone(), detail.into()));
        }
    }
}

/// The kinds of things which are found by their names, each kind apart.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Sort {
    Track,
    MemoryCell,
    PowerSource,
    Model,
    Sound,
    Vehicle,
}

impl Sort {
    fn text(self) -> &'static str {
        match self {
            Self::Track => "a track",
            Self::MemoryCell => "a memory cell",
            Self::PowerSource => "a power source",
            Self::Model => "a model",
            Self::Sound => "a sound",
            Self::Vehicle => "a vehicle",
        }
    }
}

/// What is known of a scenery so far.
pub(crate) struct Look<'l, 'w> {
    work: &'l Work<'w>,
    user: &'l str,
    /// The includes which led to the entry which is looked at.
    from: Includes,
    /// Those of what the events may turn out to lack something in. A line of a template is met with many of them.
    ways: HashMap<(Place, Name), Includes>,
    linker: Linker,
    /// The names of the models of all the placed models, in the order they came.
    models: Vec<Name>,
    tracks: Named,
    sources: Named,
    wires: Named,
    cells: Named,
    events: HashSet<Name>,
    /// Where the names were met first.
    first: HashMap<(Sort, Name), Place>,
    model_nodes: HashSet<Name>,
    sound_nodes: HashSet<Name>,
    seen_models: HashSet<(Name, Option<Name>, Place)>,
    seen_materials: HashSet<(Name, Place)>,
    seen_vehicles: HashSet<Placed>,
    seen_sounds: HashSet<(Name, Place)>,
}

fn place(at: &Location) -> Place {
    (at.file.clone(), at.line)
}

fn is_new<T: Eq + Hash>(seen: &mut HashSet<T>, item: T) -> bool {
    seen.insert(item)
}

impl<'l, 'w> Look<'l, 'w> {
    pub fn new(work: &'l Work<'w>, user: &'l str) -> Self {
        Self {
            work,
            user,
            from: Includes::default(),
            ways: HashMap::new(),
            linker: Linker::new(LinkOptions::default()),
            models: Vec::new(),
            tracks: Named::default(),
            sources: Named::default(),
            wires: Named::default(),
            cells: Named::default(),
            events: HashSet::new(),
            first: HashMap::new(),
            model_nodes: HashSet::new(),
            sound_nodes: HashSet::new(),
            seen_models: HashSet::new(),
            seen_materials: HashSet::new(),
            seen_vehicles: HashSet::new(),
            seen_sounds: HashSet::new(),
        }
    }

    /// Who asks, and how the reading came there.
    fn by(&self) -> By<'_> {
        By {
            name: self.user,
            from: Some(&self.from),
        }
    }

    /// Tells of a name which was there already.
    fn name(&mut self, sort: Sort, name: &Option<Name>, at: &Location) {
        let Some(name) = name.as_ref().filter(|name| !matches!(&***name, "" | "none")) else {
            return;
        };
        match self.first.entry((sort, name.clone())) {
            Entry::Vacant(first) => {
                first.insert(place(at));
            }
            Entry::Occupied(first) => {
                let (file, line) = first.get();
                let detail = format!("{}, first in {file}:{line}", sort.text());
                let mut fault = Fault::new(Kind::RepeatedName, at.clone(), &**name).detail(detail);
                // nothing in a scenery asks for these so often that it matters
                if matches!(sort, Sort::Model | Sort::Sound | Sort::Vehicle) {
                    fault.severity = Severity::Info;
                }
                self.work.faults.add(fault.by(self.by()));
            }
        }
    }

    pub fn entry(&mut self, entry: &rsz_scenery::Entry) {
        self.linker.add(entry);
        let at = &entry.at;
        self.from = entry.from.clone();
        if !entry.from.is_empty()
            && let Some(name) = own_name(&entry.item)
        {
            self.ways
                .entry((place(at), name.clone()))
                .or_insert_with(|| entry.from.clone());
        }
        match &entry.item {
            Item::Track(track) => self.track(track, at),
            Item::Traction(wire) => {
                self.wires.know(&wire.node.name);
                self.sources.ask(&wire.supply, at, &entry.from, "");
                if let Some(parallel) = &wire.parallel {
                    self.wires.ask(parallel, at, &entry.from, "");
                }
            }
            Item::PowerSource(source) => {
                self.name(Sort::PowerSource, &source.node.name, at);
                self.sources.know(&source.node.name);
            }
            Item::Model(model) => self.model(model, at),
            Item::Vehicle(vehicle) => self.vehicle(vehicle),
            Item::Trainset(trainset) => self.trainset(trainset, at),
            Item::Sound(sound) => {
                self.name(Sort::Sound, &sound.node.name, at);
                self.sound_nodes.extend(sound.node.name.clone());
                for file in &sound.files {
                    if is_new(&mut self.seen_sounds, (file.clone(), place(at))) {
                        self.work.check_sound(file, None, || at.clone(), self.by());
                    }
                }
            }
            Item::MemoryCell(cell) => {
                self.name(Sort::MemoryCell, &cell.node.name, at);
                self.cells.know(&cell.node.name);
            }
            Item::Event(event) => {
                self.events.insert(event.name.clone());
                self.action(&event.action, at);
            }
            Item::Lua(file) => self.work.check_script_of_scenery(file, at, self.by()),
            Item::BinaryTerrain(file) | Item::Catenary { file, .. } => {
                self.work.check_file_of_scenery(file, at, self.by());
            }
            Item::HeightMap(name) => {
                if !self.work.finder.vfs.is_folder(&format!("terrain/{name}")) {
                    let fault = Fault::new(Kind::MissingTerrain, at.clone(), format!("terrain/{name}"));
                    self.work.faults.add(fault.by(self.by()));
                }
            }
            Item::CatenarySkin(name) => self.material(name, at),
            _ => {}
        }
    }

    fn material(&mut self, name: &Name, at: &Location) {
        if is_new(&mut self.seen_materials, (name.clone(), place(at))) {
            let kind = Kind::MissingTexture;
            self.work
                .check_material(name, TEXTURES, at.clone(), self.by(), kind);
        }
    }

    /// A model the scenery places, and its skin.
    fn scene_model(&mut self, name: &Name, skin: Option<&Name>, at: &Location) {
        let key = (name.clone(), skin.cloned(), place(at));
        if !is_new(&mut self.seen_models, key) {
            return;
        }
        if !matches!(&**name, "" | "none" | "notload") {
            match self.work.finder.model("", name) {
                ModelPlace::File(path) => {
                    let folder = texture_folder(name);
                    self.work.check_model(&path, &folder, self.user);
                }
                ModelPlace::Made => {}
                ModelPlace::Missing => {
                    let fault = Fault::new(Kind::MissingModel, at.clone(), &**name);
                    self.work.faults.add(fault.by(self.by()));
                }
            }
        }
        if let Some(missing) = skin.and_then(|skin| self.work.missing_skin(TEXTURES, skin, self.user)) {
            let fault = Fault::new(Kind::MissingTexture, at.clone(), missing);
            self.work.faults.add(fault.detail(TEXTURES).by(self.by()));
        }
    }

    fn model(&mut self, model: &Model, at: &Location) {
        self.name(Sort::Model, &model.node.name, at);
        self.model_nodes.extend(model.node.name.clone());
        self.models.push(model.model.clone());
        self.scene_model(&model.model, model.skin.as_ref(), at);
    }

    fn track(&mut self, track: &Track, at: &Location) {
        self.name(Sort::Track, &track.node.name, at);
        self.tracks.know(&track.node.name);
        let look = track
            .look
            .iter()
            .flat_map(|look| [&look.texture, &look.side_texture]);
        for name in look.flatten().chain(&track.switch.trackbed) {
            self.material(name, at);
        }
        if let Some(Sleepers { model, skin, .. }) = &track.sleepers {
            self.scene_model(model, skin.as_ref(), at);
        }
        if let Some((model, skin)) = &track.timbers {
            self.scene_model(model, skin.as_ref(), at);
        }
        if let Some(profile) = &track.rail_profile {
            let file = format!("models/tory/railprofile_{profile}.txt");
            if !matches!(&**profile, "none" | "default") && self.work.finder.file(&file).is_none() {
                let fault = Fault::new(Kind::MissingProfile, at.clone(), &**profile);
                self.work.faults.add(fault.by(self.by()));
            }
        }
        if let Some(cell) = &track.friction_cell {
            let detail = track.node.name.as_deref().unwrap_or_default();
            self.cells
                .ask(cell, at, &self.from, format!("the track \"{detail}\""));
        }
    }

    fn trainset(&mut self, trainset: &Trainset, at: &Location) {
        self.work.check_timetable(&trainset.name, at, self.by());
        let detail = format!("the trainset \"{}\"", trainset.name);
        self.tracks.ask(&trainset.track, at, &self.from, detail);
        for vehicle in &trainset.vehicles {
            self.vehicle(vehicle);
        }
    }

    fn vehicle(&mut self, vehicle: &Vehicle) {
        let at = Location::new(vehicle.at.0.clone(), vehicle.at.1);
        if let Some(own) = &vehicle.own_track {
            let name = vehicle.node.name.as_deref().unwrap_or_default();
            self.tracks
                .ask(&own.track, &at, &self.from, format!("the vehicle \"{name}\""));
        }
        self.name(Sort::Vehicle, &vehicle.node.name, &at);
        let kind = vehicle.load.as_ref().map(|load| load.kind.clone());
        let key = (
            vehicle.folder.clone(),
            vehicle.definition.clone(),
            vehicle.skin.clone(),
            kind.clone(),
            place(&at),
        );
        if !is_new(&mut self.seen_vehicles, key) {
            return;
        }
        let path = format!("{}/{}", vehicle.folder, vehicle.definition);
        let Some(loads) = self.work.loads(&path) else {
            let fault = Fault::new(Kind::MissingVehicle, at, path);
            return self.work.faults.add(fault.by(self.by()));
        };
        let appearance = format!("dynamic/{path}.mmd");
        if self.work.finder.file(&appearance).is_none() {
            let fault = Fault::new(Kind::MissingAppearance, at.clone(), path.as_str());
            self.work.faults.add(fault.by(self.by()));
        }
        // the pantographs are raised by a load of this name
        if let Some(kind) = kind
            && !matches!(&*kind, "pantstate" | "none" | "")
            && !loads.iter().any(|load| **load == *kind)
        {
            let taken = loads.join(", ");
            let fault = Fault::new(Kind::LoadNotTaken, at.clone(), &*kind);
            self.work
                .faults
                .add(fault.detail(format!("{path}: {taken}")).by(self.by()));
        }
        if let Some(skin) = &vehicle.skin {
            let folder = format!("dynamic/{}/", vehicle.folder);
            if let Some(missing) = self.work.missing_skin(&folder, skin, self.user) {
                let fault = Fault::new(Kind::MissingSkin, at, missing);
                self.work.faults.add(fault.detail(folder).by(self.by()));
            }
        }
    }

    fn action(&mut self, action: &Action, at: &Location) {
        match action {
            Action::PutValues { text, .. } => self.command(text, at),
            Action::UpdateValues { values, .. } => {
                if let Some(text) = &values.text {
                    self.command(text, at);
                }
            }
            // with a memory cell the name is an expression
            Action::Texture { skin, cell: None, .. } => self.material(skin, at),
            Action::Animation(Animation::File { file, .. })
                if self.work.finder.file(&format!("models/{file}")).is_none() =>
            {
                let fault = Fault::new(Kind::MissingAnimation, at.clone(), &**file);
                self.work.faults.add(fault.by(self.by()));
            }
            _ => {}
        }
    }

    fn command(&self, text: &str, at: &Location) {
        if let Some(timetable) = text.strip_prefix("Timetable:") {
            self.work.check_timetable(timetable, at, self.by());
        }
    }

    /// Everything is there: looks for the names.
    pub fn finish(self) {
        let work = self.work;
        // a digit of a panel stands for the panel, and a model which isn't there was told of
        let has_submodel = |model: rsz_core::InstanceId, submodel: &str| {
            let Some(name) = self.models.get(model.index()) else {
                return true;
            };
            let ModelPlace::File(path) = work.finder.model("", name) else {
                return true;
            };
            let loaded = work.finder.load(&path);
            loaded.info.as_ref().is_none_or(|info| info.has(submodel))
        };
        let program = self.linker.finish(&has_submodel);
        let model_of = |name: &Name| self.model_nodes.contains(name).then_some(());
        let texts = |names: &'_ HashSet<Name>| names.iter().cloned().collect::<Vec<Name>>();
        let lists = [
            (Wanted::Track, texts(&self.tracks.known)),
            (Wanted::Event, texts(&self.events)),
            (Wanted::MemoryCell, texts(&self.cells.known)),
            (Wanted::Model, texts(&self.model_nodes)),
            (Wanted::Sound, texts(&self.sound_nodes)),
            (Wanted::PowerSource, texts(&self.sources.known)),
            (Wanted::Node, {
                let nodes = self.model_nodes.iter().chain(&self.tracks.known);
                nodes.chain(&self.wires.known).cloned().collect()
            }),
        ];
        let mut hints: Vec<(Wanted, Names<'_>)> = lists
            .iter()
            .map(|(wanted, names)| (*wanted, Names::new(names.iter().map(|name| &**name))))
            .collect();
        let mut hint = |wanted: Wanted, name: &str| {
            let names = hints.iter_mut().find(|(known, _)| *known == wanted);
            names.and_then(|(_, names)| names.hint(name))
        };
        for found in program.faults() {
            let mut fault = told(found);
            if let Problem::Missing { wanted, name } = &found.problem {
                fault.hint = hint(*wanted, name);
                // a model of the name is there, but the original looks for something else
                if *wanted == Wanted::MemoryCell && model_of(name).is_some() {
                    fault.detail.push_str("; a model has this name");
                }
            }
            let from =
                name_of(&found.subject).and_then(|name| self.ways.get(&(place(&found.at), name.clone())));
            work.faults.add(fault.by(By {
                name: self.user,
                from,
            }));
        }
        let lists = [
            (Kind::MissingTrack, Wanted::Track, &self.tracks),
            (Kind::MissingCell, Wanted::MemoryCell, &self.cells),
            (Kind::MissingPowerSource, Wanted::PowerSource, &self.sources),
            (Kind::MissingWire, Wanted::Node, &self.wires),
        ];
        for (kind, wanted, names) in lists {
            for (name, at, from, detail) in &names.asked {
                if names.known.contains(name) {
                    continue;
                }
                let mut fault = Fault::new(kind, at.clone(), &**name).detail(detail.as_str());
                if kind == Kind::MissingPowerSource {
                    // the original makes one of the usual kind
                    fault.severity = Severity::Warning;
                }
                if kind != Kind::MissingWire {
                    fault.hint = hint(wanted, name);
                }
                work.faults.add(fault.by(By {
                    name: self.user,
                    from: Some(from),
                }));
            }
        }
    }
}

/// The name of an entry the events can have a fault with.
fn own_name(item: &Item) -> Option<&Name> {
    match item {
        Item::Event(event) => Some(&event.name),
        Item::Track(track) => track.node.name.as_ref(),
        Item::MemoryCell(cell) => cell.node.name.as_ref(),
        Item::Launcher(launcher) => launcher.node.name.as_ref(),
        _ => None,
    }
}

fn name_of(subject: &Subject) -> Option<&Name> {
    match subject {
        Subject::Event(name) | Subject::Section(name) | Subject::Signal(name) => Some(name),
        Subject::Track(name) | Subject::MemoryCell(name) | Subject::Launcher(name) => name.as_ref(),
    }
}

/// A fault the events have, in the words of this crate.
fn told(found: &LinkFault) -> Fault {
    let subject = found.subject.to_string();
    let name = match &found.subject {
        Subject::Event(name) | Subject::Section(name) | Subject::Signal(name) => name.to_string(),
        Subject::Track(name) | Subject::MemoryCell(name) | Subject::Launcher(name) => {
            name.as_deref().unwrap_or_default().to_owned()
        }
    };
    let at = found.at.clone();
    match &found.problem {
        Problem::Missing { wanted, name } => {
            let kind = match wanted {
                Wanted::MemoryCell => Kind::MissingCell,
                Wanted::Track => Kind::MissingTrack,
                Wanted::Event => Kind::MissingEvent,
                Wanted::Sound => Kind::MissingSoundNode,
                Wanted::Model => Kind::MissingModelNode,
                Wanted::Submodel => Kind::MissingSubmodel,
                Wanted::PowerSource => Kind::MissingPowerSource,
                Wanted::Node => Kind::MissingNode,
            };
            Fault::new(kind, at, &**name).detail(subject)
        }
        Problem::RepeatedName => Fault::new(Kind::RepeatedEvent, at, name),
        Problem::NoTrackToTest => Fault::new(Kind::IdleTrackTest, at, name),
        Problem::NotATrack(target) => {
            Fault::new(Kind::IdleTrackTest, at, name).detail(format!("\"{target}\" isn't a track"))
        }
        Problem::ComparisonOff => Fault::new(Kind::ComparisonOff, at, name),
        Problem::SectionLoop => Fault::new(Kind::SectionLoop, at, name),
        Problem::OutsideWorld => Fault::new(Kind::OutsideWorld, at, subject),
        Problem::RepeatedSignal
        | Problem::RepeatedCell
        | Problem::UnusedAspect(_)
        | Problem::ArmsStay
        | Problem::TellsNobody(_) => Fault::new(Kind::Text, at, found.to_string()),
    }
}
