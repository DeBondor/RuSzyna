// SPDX-License-Identifier: MPL-2.0
//! The Lua scripts of a scenery, with the world as they see it.

use std::collections::BTreeMap;

use rsz_core::{End, EventId, MemCellId, TrackId, VehicleId};
use rsz_events::{Contents, Events, Observer};
use rsz_script::circuits::next_circuit;
use rsz_script::lua::MAX_LOG_LINE;
use rsz_script::request::{Kind, Reply, Request};
use rsz_script::{
    CellValues, CircuitId, Folders, HandlerCall, LauncherId, Level, Limits, NewEvent, SceneryScripts,
    ScriptEvents, SimulationTime, World,
};
use rsz_track::SectionId;
use rsz_weather::Command;

use super::railway::Railway;
use super::sky::Sky;
use crate::happening::Happening;
use crate::load::Content;
use crate::script::{Asked, Work};
use crate::trial::RESULT_CELL_LAYER;

/// The scripts of a running scenery with the events they made.
pub(crate) struct Scripts {
    lua: SceneryScripts,
    events: ScriptEvents,
    /// Circuits a script asked for which the scenery hasn't got, by their numbers past those which are there.
    circuits: Vec<String>,
    /// Their launchers and all else they have in the world.
    work: Work,
    /// The weather they asked for in this step.
    weather: Vec<Command>,
    told: Told,
    /// Their events took too long in a step already, and that was told.
    overran: bool,
}

/// How often each error was told, so that the same one isn't told in every frame.
#[derive(Default)]
struct Told(BTreeMap<String, u32>);

/// The same error is told so often.
const MOST_TOLD: u32 = 3;
/// So many different errors are told: a script may write the time, or a long text, into each.
const MOST_ERRORS: usize = 1000;
/// So many circuits which aren't there are remembered, and none with a longer name than this many bytes.
const MOST_CIRCUITS: usize = 4096;
const LONGEST_CIRCUIT: usize = 1024;
/// So many trainsets wait for the next frame at most, with so many bytes of text. All trains of a large scenery are a few hundred, and
/// the text of a long one is some kilobytes.
const MOST_SPAWNS: usize = 1024;
const MOST_SPAWN_TEXT: usize = 8 << 20;

impl Told {
    fn tell(&mut self, rail: &mut Railway, mut text: String) {
        text.truncate(text.floor_char_boundary(MAX_LOG_LINE));
        if !self.0.contains_key(&text) {
            match self.0.len() {
                MOST_ERRORS => {
                    text = format!(
                        "the scripts make over {MOST_ERRORS} different errors; the others aren't told"
                    )
                }
                more if more > MOST_ERRORS => return,
                _ => {}
            }
        }
        let count = self.0.entry(text.clone()).or_default();
        *count = count.saturating_add(1);
        if *count <= MOST_TOLD {
            rail.out.push(Happening::Script { error: true, text });
        }
    }

    fn tell_refused(&mut self, rail: &mut Railway, refused: u32) {
        if refused > 0 {
            let text = format!(
                "spawn_trainset: some are left out, at most {MOST_SPAWNS} trainsets and {MOST_SPAWN_TEXT} bytes of them \
                 can be given at once"
            );
            self.tell(rail, text);
        }
    }
}

struct Seen<'a> {
    rail: &'a mut Railway,
    events: &'a mut Events,
    own: &'a mut ScriptEvents,
    circuits: &'a mut Vec<String>,
    work: &'a mut Work,
    weather: &'a mut Vec<Command>,
    sky: &'a Sky,
    spawns: &'a mut Vec<String>,
    /// How many trainsets were too many.
    refused: &'a mut u32,
    time: SimulationTime,
}

impl Seen<'_> {
    fn first(&self) -> usize {
        self.rail.network.sections().len()
    }

    fn asked(&mut self) -> Asked<'_> {
        Asked {
            rail: self.rail,
            events: self.events,
            own: self.own,
            work: self.work,
            circuits: self.circuits,
            sky: self.sky,
            weather: self.weather,
            now: self.time.seconds,
        }
    }

    /// Of the events of the scripts about to run at once, those somebody waits for.
    fn tell_ran(&mut self, now: &[HandlerCall]) {
        for call in now {
            self.work.ran(call);
        }
    }
}

impl World for Seen<'_> {
    fn exists(&self, kind: Kind, id: u32) -> bool {
        match kind {
            Kind::Vehicle => self.rail.vehicles.vehicle(VehicleId(id)).is_some(),
            Kind::Launcher => self.work.watches.has(LauncherId(id)),
            _ => true,
        }
    }

    fn find(&mut self, kind: Kind, name: &str) -> Option<u32> {
        match kind {
            Kind::Event => self.find_event(name).map(|event| event.0),
            Kind::Track => self.find_track(name).map(|track| track.0),
            Kind::Circuit => {
                let section = self.rail.network.find_section(&name.to_lowercase());
                section.map(|section| section.0)
            }
            Kind::Vehicle => {
                let mut vehicles = self.rail.vehicles.vehicles();
                let found = vehicles.find(|vehicle| vehicle.name().eq_ignore_ascii_case(name));
                found.map(|vehicle| vehicle.id().0)
            }
            Kind::Cell => self.find_cell(name).map(|cell| cell.0),
            kind => self.asked().find(kind, name),
        }
    }

    fn ask(&mut self, request: &Request) -> Reply {
        self.asked().answer(request)
    }

    fn time(&self) -> SimulationTime {
        self.time
    }

    fn find_event(&self, name: &str) -> Option<EventId> {
        let name = name.to_lowercase();
        self.events
            .program()
            .event(&name)
            .or_else(|| self.own.find(&name))
    }

    fn event_name(&self, event: EventId) -> Option<String> {
        if self.own.has(event) {
            return self.own.name(event).map(str::to_owned);
        }
        self.events.program().event_name(event).map(ToString::to_string)
    }

    fn create_event(&mut self, event: NewEvent, now: &mut Vec<HandlerCall>) -> Option<EventId> {
        let before = now.len();
        let made = self.own.create(event, self.time.seconds, now);
        self.tell_ran(&now[before..]);
        made
    }

    fn dispatch_event(
        &mut self,
        event: EventId,
        activator: Option<VehicleId>,
        delay: f64,
        now: &mut Vec<HandlerCall>,
    ) {
        if self.own.has(event) {
            let before = now.len();
            self.own.dispatch(event, activator, delay, self.time.seconds, now);
            self.tell_ran(&now[before..]);
        } else {
            self.events
                .launch_later(self.rail, event, activator, delay.max(0.0));
        }
    }

    fn find_track(&self, name: &str) -> Option<TrackId> {
        self.rail.network.find(&name.to_lowercase())
    }

    fn track_occupied(&self, track: TrackId) -> Option<bool> {
        self.rail.network.track(track)?;
        Some(!self.rail.network.is_empty(track))
    }

    fn find_circuit(&mut self, name: &str) -> Option<CircuitId> {
        let name = name.to_lowercase();
        if let Some(section) = self.rail.network.find_section(&name) {
            return Some(CircuitId(section.0));
        }
        let at = self.circuits.iter().position(|other| *other == name);
        let at = match at {
            Some(at) => at,
            None if self.circuits.len() < MOST_CIRCUITS && name.len() <= LONGEST_CIRCUIT => {
                self.circuits.push(name);
                self.circuits.len() - 1
            }
            None => return None,
        };
        u32::try_from(self.first() + at).ok().map(CircuitId)
    }

    fn circuit_occupied(&self, circuit: CircuitId) -> Option<bool> {
        let index = circuit.0 as usize;
        if index < self.first() {
            return Some(self.rail.network.is_busy(SectionId(circuit.0)));
        }
        // one without tracks is never taken
        self.circuits.get(index - self.first()).map(|_| false)
    }

    fn circuit_length(&self, name: &str) -> Option<f64> {
        let section = self.rail.network.find_section(&name.to_lowercase())?;
        let tracks = self.rail.network.tracks().iter();
        let own = tracks.filter(|track| track.sections.contains(&section));
        Some(own.map(|track| track.length).sum())
    }

    fn train_name(&self, vehicle: VehicleId) -> Option<String> {
        let driver = self.rail.drivers.get(vehicle)?;
        Some(driver.service.run.name().to_owned())
    }

    fn vehicle_name(&self, vehicle: VehicleId) -> Option<String> {
        Some(self.rail.vehicles.vehicle(vehicle)?.name().to_owned())
    }

    fn send_command(&mut self, vehicle: VehicleId, command: &CellValues) {
        let contents = Contents::new(command.text.as_str(), [command.value1, command.value2]);
        self.rail.command_at_once(self.events, vehicle, contents);
    }

    fn next_circuit(&self, vehicle: VehicleId, end: End) -> Option<String> {
        let axles = self.rail.vehicles.vehicle(vehicle)?.axles();
        let axle = &axles[end.index()];
        let network = &self.rail.network;
        let direction = axle.direction() * end.sign();
        let connected = |track: TrackId, direction: f64| {
            let path = network.state(track).set & 1;
            let own = u8::from(direction >= 0.0);
            let (link, _) = network.onward(track, path, own)?;
            // the next track is gone on along from the end it is joined by
            Some((link.track, if link.end == 0 { 1.0 } else { -1.0 }))
        };
        let circuits = |track: TrackId| {
            network
                .track(track)
                .map(|track| track.sections.clone())
                .unwrap_or_default()
        };
        let found = next_circuit(axle.track()?, direction, connected, circuits)?;
        Some(network.sections().get(found.index())?.name.to_string())
    }

    fn spawn_trainset(&mut self, definition: &str) {
        // the texts are kept outside of what Lua holds
        let held: usize = self.spawns.iter().map(String::len).sum();
        if self.spawns.len() < MOST_SPAWNS && held + definition.len() <= MOST_SPAWN_TEXT {
            self.spawns.push(definition.to_owned());
        } else {
            *self.refused += 1;
        }
    }

    fn find_cell(&self, name: &str) -> Option<MemCellId> {
        self.events.program().cell(&name.to_lowercase())
    }

    fn read_cell(&self, cell: MemCellId) -> Option<CellValues> {
        let contents = self.events.cell(cell)?;
        Some(CellValues {
            text: contents.text.to_string(),
            value1: contents.values[0],
            value2: contents.values[1],
        })
    }

    fn write_cell(&mut self, cell: MemCellId, values: &CellValues) {
        let text = values.text.as_str().into();
        let numbers = [Some(values.value1), Some(values.value2)];
        self.events.write_cell(cell, Some(&text), numbers);
    }
}

fn folders(content: &Content) -> Folders {
    // scripts read their files below the folder of the scenery on the disk: of the add-on it is from, or of the game
    let folder = |layer: &std::sync::Arc<rsz_vfs::Layer>| layer.root().join("scenery");
    let layers = content.files.layers();
    // a run in test mode puts a scenery of its own over that, without the scripts beside it
    let is_of_files = |layer: &&std::sync::Arc<rsz_vfs::Layer>| !layer.id().starts_with(RESULT_CELL_LAYER);
    let mut folders = layers.iter().rev().filter(is_of_files).map(folder);
    let own = folders.find(|folder| folder.join(&content.scenery).is_file());
    Folders {
        scenery: own.or_else(|| layers.first().map(folder)),
        data: content.script_data.clone(),
    }
}

/// The events the scenery names which neither it nor a script has: they are told as those of a scenery without scripts are.
fn tell_missing(content: &Content, rail: &mut Railway, is_made: impl Fn(&str) -> bool) {
    for (name, fault) in content.program.wanted_of_scripts() {
        if !is_made(name) {
            let text = format!("no script made the event: {fault}");
            rail.out.push(Happening::Script { error: true, text });
        }
    }
}

/// What the scripts are told of the time.
fn time_of(sky: &Sky, now: f64) -> SimulationTime {
    let clock = sky.world().clock();
    let date = clock.date();
    // days from 1 January 1970, by the calendar of a year beginning in March
    let (year, month) = if date.month > 2 {
        (i64::from(date.year), i64::from(date.month) - 3)
    } else {
        (i64::from(date.year) - 1, i64::from(date.month) + 9)
    };
    let days = 365 * year + year.div_euclid(4) - year.div_euclid(100)
        + year.div_euclid(400)
        + (153 * month + 2) / 5
        + i64::from(date.day)
        - 1
        - 719_468;
    SimulationTime {
        seconds: now,
        date: days * 86_400 + clock.seconds() as i64,
    }
}

impl Scripts {
    /// Runs the scripts of a scenery. None if it has none, or if Lua can't be started.
    ///
    /// In the original a script runs where the scenery names it, and doesn't find what comes later. Here all of the scenery is there.
    pub fn begin(
        content: &Content,
        rail: &mut Railway,
        events: &mut Events,
        sky: &Sky,
        spawns: &mut Vec<String>,
    ) -> Option<Self> {
        if content.scripts.is_empty() {
            return None;
        }
        let lua = match SceneryScripts::new(folders(content), Limits::default(), content.seed) {
            Ok(lua) => lua,
            Err(error) => {
                tracing::error!("{error}");
                tell_missing(content, rail, |_| false);
                return None;
            }
        };
        let first = content.program.first_free_event();
        let mut scripts = Self {
            lua,
            events: ScriptEvents::new(first, content.seed),
            circuits: Vec::new(),
            work: Work::default(),
            weather: Vec::new(),
            told: Told::default(),
            overran: false,
        };
        let mut refused = 0;
        for name in &content.scripts {
            let mut seen = Seen {
                rail: &mut *rail,
                events: &mut *events,
                own: &mut scripts.events,
                circuits: &mut scripts.circuits,
                work: &mut scripts.work,
                weather: &mut scripts.weather,
                sky,
                spawns: &mut *spawns,
                refused: &mut refused,
                time: time_of(sky, 0.0),
            };
            if let Err(error) = scripts.lua.run_file(name, &mut seen) {
                let text = error.to_string();
                rail.out.push(Happening::Script { error: true, text });
            }
        }
        scripts.told.tell_refused(rail, refused);
        let mut now = Vec::new();
        scripts.events.start(0.0, &mut now);
        for call in now {
            scripts.call(call, rail, events, sky, 0.0, spawns);
        }
        tell_missing(content, rail, |name| scripts.events.find(name).is_some());
        scripts.take_log(rail);
        Some(scripts)
    }

    fn call(
        &mut self,
        call: HandlerCall,
        rail: &mut Railway,
        events: &mut Events,
        sky: &Sky,
        now: f64,
        spawns: &mut Vec<String>,
    ) {
        self.work.ran(&call);
        let mut refused = 0;
        let mut seen = Seen {
            rail: &mut *rail,
            events,
            own: &mut self.events,
            circuits: &mut self.circuits,
            work: &mut self.work,
            weather: &mut self.weather,
            sky,
            spawns,
            refused: &mut refused,
            time: time_of(sky, now),
        };
        if let Err(error) = self.lua.call_handler(call, &mut seen) {
            self.told.tell(rail, error.to_string());
        }
        self.told.tell_refused(rail, refused);
    }

    /// Runs the functions of the scripts whose time has come: first those of their launchers, then those of their events the scenery called,
    /// then their events out of the queue. When they take too long for one step, those left come first in the next.
    ///
    /// How long that is goes by the clock too, so two computers may differ in it. Scripts run on one only: a guest has none, and is told
    /// what they did.
    pub fn step(
        &mut self,
        rail: &mut Railway,
        events: &mut Events,
        sky: &Sky,
        now: f64,
        spawns: &mut Vec<String>,
        observers: &[Observer],
    ) {
        self.lua.begin_step();
        self.work.begin_step(rail, events, observers, now);
        loop {
            let next = self.work.next(&mut self.events, events, now);
            let Some(call) = next.or_else(|| self.events.due(now)) else {
                break;
            };
            self.call(call, rail, events, sky, now, spawns);
            // an event of the scenery it set off may have called one of a script
            self.work.hear(events);
            if self.lua.is_step_over() {
                let left = self.events.put_off(now) + self.work.waiting();
                if left > 0 && !std::mem::replace(&mut self.overran, true) {
                    tracing::warn!(
                        "the events of the scripts take too long for one step, so {left} wait for the next one; this is told once"
                    );
                }
                break;
            }
        }
        self.take_log(rail);
    }

    fn take_log(&mut self, rail: &mut Railway) {
        for line in self.lua.take_log() {
            rail.out.push(Happening::Script {
                error: line.level == Level::Error,
                text: line.text,
            });
        }
    }

    /// The weather they asked for since this was called last.
    pub fn take_weather(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.weather)
    }

    /// Their launchers and all else they have in the world, to be saved.
    pub fn save_work(&self, events: &Events) -> Work {
        self.work.to_be_saved(events)
    }

    /// Brings that back.
    pub fn restore_work(&mut self, work: &Work, rail: &mut Railway, events: &mut Events) {
        self.work = work.clone();
        self.work.put_back(rail, events);
    }

    /// The scripts, their events and the circuits they asked for. An error says why a script can't be saved.
    pub fn save(&self) -> Result<(Vec<u8>, ScriptEvents, Vec<String>), rsz_script::SaveError> {
        Ok((self.lua.save()?, self.events.clone(), self.circuits.clone()))
    }

    /// Brings saved scripts back.
    pub fn restore(
        content: &Content,
        saved: &(Vec<u8>, ScriptEvents, Vec<String>),
    ) -> Result<Self, rsz_script::RestoreError> {
        Ok(Self {
            lua: SceneryScripts::restore(folders(content), Limits::default(), &saved.0)?,
            events: saved.1.clone(),
            circuits: saved.2.clone(),
            work: Work::default(),
            weather: Vec::new(),
            told: Told::default(),
            overran: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_weather::{Date, Setup, Stations};

    #[test]
    fn scripts_get_the_seconds_since_1970() {
        for (year, month, day, days) in [(1970, 1, 1, 0), (2000, 3, 1, 11_017), (2024, 2, 29, 19_782)] {
            let setup = Setup {
                date: Date { year, month, day },
                seconds: 3600.0,
                ..Setup::default()
            };
            let sky = Sky::new(rsz_weather::World::new(&setup, Stations::builtin()).0, 0);
            let time = time_of(&sky, 5.0);
            assert_eq!((time.date, time.seconds), (days * 86_400 + 3600, 5.0));
        }
    }
}
