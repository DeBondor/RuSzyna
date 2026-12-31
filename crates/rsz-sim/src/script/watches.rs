// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/EvLaunch.cpp
//! What the scripts wait for: the launchers they made.

use std::collections::BTreeMap;

use rsz_core::{EventId, InstanceId, MemCellId, TrackId, VehicleId};
use rsz_events::{Contents, Events, Heard, LooseLauncher, Observer};
use rsz_scenery::{Comparison, Operator, Pass, Timing, Trigger};
use rsz_script::request::{self, Watch, When};
use rsz_script::{Cause, CircuitId, HandlerCall, HandlerId, LauncherId};
use rsz_track::SectionId;
use serde::{Deserialize, Serialize};

use crate::sim::railway::Railway;

/// So many launchers of scripts there are at once. Each is looked at in every step.
const MOST_WATCHES: usize = 1 << 14;

/// One of them, with what is needed to see that it happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Waiting {
    /// As one of the scenery.
    Launcher(Box<LooseLauncher>),
    /// The time comes, s of the simulation.
    At(f64, Option<VehicleId>),
    /// With the vehicles which are there.
    Enter(TrackId, Vec<VehicleId>),
    Leave(TrackId, Vec<VehicleId>),
    /// With whether it is taken.
    Taken(CircuitId, bool),
    Freed(CircuitId, bool),
    Ran(EventId),
    /// With what it holds.
    Changed(MemCellId, Contents),
    Clicked(InstanceId),
}

/// A vehicle with an axle on the circuit. It may stand on another track with its middle.
fn on_circuit(rail: &Railway, circuit: CircuitId) -> Option<VehicleId> {
    let section = SectionId(circuit.0);
    let is_own = |track: TrackId| {
        let track = rail.network.track(track);
        track.is_some_and(|track| track.sections.contains(&section))
    };
    let mut vehicles = rail.vehicles.vehicles();
    let there = vehicles.find(|vehicle| vehicle.axles().iter().filter_map(|axle| axle.track()).any(is_own));
    there.map(|vehicle| vehicle.id())
}

fn is_taken(rail: &Railway, circuit: CircuitId) -> bool {
    rail.network.is_busy(SectionId(circuit.0))
}

/// The same to the bit: a number which is none isn't another one in every step.
fn same(one: &Contents, other: &Contents) -> bool {
    one.text == other.text && one.values.map(f64::to_bits) == other.values.map(f64::to_bits)
}

fn launcher(made: &request::Launcher) -> LooseLauncher {
    let timing = match made.when {
        When::Never => Timing::Never,
        When::Once => Timing::Once,
        When::Every(seconds) => Timing::Every(seconds),
        When::At { hour, minute } => Timing::At { hour, minute },
    };
    let trigger = made.trigger.as_ref().map(|trigger| match trigger {
        // as the numbers of a scenery: shift counts only for a capital letter
        request::Trigger::Key(key) => Trigger::Key {
            code: key.to_ascii_uppercase() as u8,
            shift: key.is_ascii_uppercase(),
        },
        request::Trigger::Radio(message) => Trigger::Radio(-message),
    });
    let condition = made.check.as_ref().map(|check| {
        let text = check.equals.text.as_ref();
        let comparison = Comparison {
            pass: Pass::All,
            text: text.map(|text| (Operator::Equal, text.as_str().into())),
            values: check.equals.values.map(|value| Some((Operator::Equal, value?))),
        };
        (check.cell, comparison)
    });
    let mut launcher = LooseLauncher::new(timing);
    launcher.place = made.place;
    launcher.trigger = trigger;
    launcher.condition = condition;
    launcher.by_train = made.by_train;
    launcher
}

impl Waiting {
    /// Of what a script asked for, from now on.
    pub fn new(watch: &Watch, rail: &Railway, events: &Events, now: f64) -> Self {
        let on = |track: TrackId| rail.network.state(track).vehicles.clone();
        match watch {
            Watch::Launcher(made) => Self::Launcher(Box::new(launcher(made))),
            Watch::After(seconds, vehicle) => Self::At(now + seconds, *vehicle),
            Watch::Enter(track) => Self::Enter(*track, on(*track)),
            Watch::Leave(track) => Self::Leave(*track, on(*track)),
            Watch::Taken(circuit) => Self::Taken(*circuit, is_taken(rail, *circuit)),
            Watch::Freed(circuit) => Self::Freed(*circuit, is_taken(rail, *circuit)),
            Watch::Ran(event) => Self::Ran(*event),
            Watch::Changed(cell) => Self::Changed(*cell, events.cell(*cell).cloned().unwrap_or_default()),
            Watch::Clicked(model) => Self::Clicked(*model),
        }
    }

    /// The vehicles it happened by since it was asked last; `None` where there is none to name.
    fn poll(
        &mut self,
        rail: &Railway,
        events: &Events,
        observers: &[Observer],
        now: f64,
    ) -> Vec<Option<VehicleId>> {
        // which of these aren't among those
        let news = |these: &[VehicleId], those: &[VehicleId]| {
            let new = these.iter().filter(|id| !those.contains(id));
            new.map(|id| Some(*id)).collect::<Vec<_>>()
        };
        let once = |is_so: bool| if is_so { vec![None] } else { Vec::new() };
        match self {
            Self::Launcher(launcher) => once(launcher.poll(events, observers)),
            Self::At(time, vehicle) if now >= *time => vec![*vehicle],
            Self::Enter(track, known) | Self::Leave(track, known)
                if *known == rail.network.state(*track).vehicles =>
            {
                Vec::new()
            }
            Self::Enter(track, known) => {
                let here = rail.network.state(*track).vehicles.clone();
                let new = news(&here, known);
                *known = here;
                new
            }
            Self::Leave(track, known) => {
                let here = rail.network.state(*track).vehicles.clone();
                let gone = news(known, &here);
                *known = here;
                gone
            }
            Self::Taken(circuit, known) => {
                let before = std::mem::replace(known, is_taken(rail, *circuit));
                if *known && !before {
                    vec![on_circuit(rail, *circuit)]
                } else {
                    Vec::new()
                }
            }
            Self::Freed(circuit, known) => {
                let before = std::mem::replace(known, is_taken(rail, *circuit));
                once(before && !*known)
            }
            Self::Changed(cell, known) => match events.cell(*cell) {
                Some(contents) if !same(contents, known) => {
                    *known = contents.clone();
                    vec![None]
                }
                _ => Vec::new(),
            },
            Self::At(..) | Self::Ran(_) | Self::Clicked(_) => Vec::new(),
        }
    }
}

/// The launchers of the scripts, by their numbers: the order they were made in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Watches(BTreeMap<LauncherId, Waiting>);

/// The function of a launcher has its number.
fn call(launcher: LauncherId, activator: Option<VehicleId>) -> HandlerCall {
    HandlerCall {
        handler: HandlerId(launcher.0),
        by: Cause::Launcher(launcher),
        activator,
    }
}

impl Watches {
    /// One more.
    pub fn add(&mut self, launcher: LauncherId, waiting: Waiting) -> Result<(), String> {
        if self.0.len() >= MOST_WATCHES {
            return Err(format!("the scripts have {MOST_WATCHES} launchers already"));
        }
        self.0.insert(launcher, waiting);
        Ok(())
    }

    /// It is gone.
    pub fn remove(&mut self, launcher: LauncherId) {
        self.0.remove(&launcher);
    }

    /// Whether it is there.
    pub fn has(&self, launcher: LauncherId) -> bool {
        self.0.contains_key(&launcher)
    }

    /// One of them.
    pub fn get(&self, launcher: LauncherId) -> Option<&Waiting> {
        self.0.get(&launcher)
    }

    /// The events somebody waits for.
    pub fn events(&self) -> impl Iterator<Item = EventId> {
        self.0.values().filter_map(|waiting| match waiting {
            Waiting::Ran(event) => Some(*event),
            _ => None,
        })
    }

    /// Those which go off in this step by how the world is. To be asked once a step.
    pub fn poll(
        &mut self,
        rail: &Railway,
        events: &Events,
        observers: &[Observer],
        now: f64,
    ) -> Vec<HandlerCall> {
        let mut calls = Vec::new();
        self.0.retain(|launcher, waiting| {
            let by = waiting.poll(rail, events, observers, now);
            let is_over = matches!(waiting, Waiting::At(..)) && !by.is_empty();
            calls.extend(by.into_iter().map(|by| call(*launcher, by)));
            !is_over
        });
        calls
    }

    /// Those which go off by something heard.
    pub fn hear(&self, heard: &Heard, events: &Events) -> Vec<HandlerCall> {
        let of = |by: Option<VehicleId>, is_meant: &dyn Fn(&Waiting) -> bool| {
            let meant = self.0.iter().filter(|(_, waiting)| is_meant(waiting));
            meant.map(|(launcher, _)| call(*launcher, by)).collect()
        };
        match heard {
            Heard::Called { .. } => Vec::new(),
            Heard::Ran { event, by } => of(*by, &|waiting| *waiting == Waiting::Ran(*event)),
            Heard::Clicked { model, .. } => of(None, &|waiting| *waiting == Waiting::Clicked(*model)),
            Heard::Radio { message, from } => of(None, &|waiting| match waiting {
                Waiting::Launcher(launcher) => launcher.hears(events, *message, *from),
                _ => false,
            }),
        }
    }

    /// Those which wait for an event of a script which is called.
    pub fn ran(&self, by: &HandlerCall) -> Vec<HandlerCall> {
        let Cause::Event(event) = by.by else {
            return Vec::new();
        };
        let meant = self
            .0
            .iter()
            .filter(|(_, waiting)| **waiting == Waiting::Ran(event));
        meant.map(|(launcher, _)| call(*launcher, by.activator)).collect()
    }

    /// Whether there are only as many as there may be.
    pub fn is_sound(&self) -> bool {
        self.0.len() <= MOST_WATCHES
    }
}
