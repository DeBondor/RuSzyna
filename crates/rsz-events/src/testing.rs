// SPDX-License-Identifier: MPL-2.0
//! A small world for the tests.

use std::collections::BTreeMap;
use std::sync::Arc;

use rsz_core::{TrackId, VehicleId};
use rsz_scenery::Scenery;
use rsz_text::{Diagnostics, MemoryFiles};

use crate::cell::Contents;
use crate::events::{Events, Moment};
use crate::link::{Linker, Options};
use crate::program::Program;
use crate::world::{Effect, Note, TrainFacts, VehicleFacts, World};

/// Remembers what happens to it.
#[derive(Default)]
pub(crate) struct Yard {
    pub vehicles: BTreeMap<TrackId, Vec<VehicleId>>,
    pub drivers: Vec<VehicleId>,
    /// The driver in charge, by the vehicle.
    pub in_charge: BTreeMap<VehicleId, VehicleId>,
    pub facts: VehicleFacts,
    pub train: Option<TrainFacts>,
    pub departure: f64,
    pub effects: Vec<Effect>,
    /// What was written into the cells, by the name.
    pub cells: Vec<(String, Contents)>,
    pub lost: Vec<(Option<VehicleId>, Option<VehicleId>)>,
    pub launched: Vec<(u32, Option<VehicleId>)>,
    pub gave_up: bool,
    /// The signals which couldn't show what they were asked for.
    pub refused: Vec<String>,
}

impl World for Yard {
    fn vehicles_on(&self, track: TrackId) -> Vec<VehicleId> {
        self.vehicles.get(&track).cloned().unwrap_or_default()
    }
    fn has_driver(&self, vehicle: VehicleId) -> bool {
        self.drivers.contains(&vehicle)
    }
    fn driver_in_charge(&self, vehicle: VehicleId) -> Option<VehicleId> {
        self.in_charge.get(&vehicle).copied()
    }
    fn vehicle(&self, _: VehicleId) -> VehicleFacts {
        self.facts.clone()
    }
    fn train(&self, _: VehicleId) -> Option<TrainFacts> {
        self.train.clone()
    }
    fn seconds_until_departure(&self, _: VehicleId, _: i32, _: f64) -> f64 {
        self.departure
    }
    fn apply(&mut self, effect: Effect) {
        self.effects.push(effect);
    }
    fn note(&mut self, note: Note<'_>) {
        match note {
            Note::Cell { name, contents } => {
                let name = name.map(|name| name.to_string()).unwrap_or_default();
                self.cells.push((name, contents.clone()));
            }
            Note::AlreadyQueued { by, first, .. } => self.lost.push((by, first)),
            Note::Launched { event, by } => self.launched.push((event.0, by)),
            Note::TooManyEvents => self.gave_up = true,
            Note::CantShow { signal, .. } => self.refused.push(signal.to_string()),
            _ => {}
        }
    }
}

impl Yard {
    /// The texts written into a cell, in their order.
    pub fn texts_of(&self, cell: &str) -> Vec<&str> {
        let of = self.cells.iter().filter(|(name, _)| name == cell);
        of.map(|(_, contents)| &*contents.text).collect()
    }
}

/// Reads a scenery out of its text.
pub(crate) fn read(text: &str) -> Scenery {
    let mut files = MemoryFiles::default();
    files.insert("scenery/test.scn", text);
    Scenery::read(&files, "test.scn", &Default::default(), &Diagnostics::default())
        .expect("the file is there")
}

pub(crate) fn link(text: &str, options: Options) -> Program {
    Linker::link(&read(text).entries, &options, &|_, submodel| {
        submodel != "missing"
    })
}

pub(crate) fn start(text: &str) -> Events {
    Events::new(Arc::new(link(text, Options::default())), 1)
}

/// One step up to the time.
pub(crate) fn step(events: &mut Events, world: &mut Yard, now: f64) {
    let moment = Moment {
        now,
        dt: now - events.state().moment.now,
        ..events.state().moment
    };
    events.begin_step(world, moment);
    events.finish_step(world, &[]);
}

/// Steps of a tenth of a second up to the time.
pub(crate) fn step_to(events: &mut Events, world: &mut Yard, end: f64) {
    let start = events.state().moment.now;
    for index in 1..=((end - start) * 10.0).round() as u32 {
        step(events, world, start + f64::from(index) / 10.0);
    }
}
