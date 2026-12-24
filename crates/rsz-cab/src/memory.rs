// SPDX-License-Identifier: MPL-2.0
//! All a cab remembers, for a saved drive: one made from it goes on as the one it was taken from, to the bit.
//!
//! What the definition says isn't in it, nor are the sounds waiting to be started and the commands already done. The state of the
//! vehicles is saved with them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rsz_core::{ByEnd, Rng, VehicleId};
use rsz_input::{Command, ContinuousCommands, KeyDetent, LAP_POSITION, Phase};
use rsz_physics::Fleet;
use rsz_protection::etcs::EtcsSounds;
use rsz_vehicle_def::cab::{CabPlace, CabSound, Control, Lamp as LampKind};
use serde::{Deserialize, Serialize};

use crate::cab::{
    BreakerControl, Cab, CabRequest, CabSettings, Crew, Helpers, Meters, Receiver, RemoteBreaker, RoomLight,
    Tachometer,
};
use crate::gauge::{GaugeMemory, Subject};
use crate::kit::CabKit;
use crate::panel::Panel;
use crate::sound::{CabNoise, Loop};
use crate::units::{Consist, Units};

/// All a [`Cab`] remembers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CabMemory {
    vehicle: VehicleId,
    place: CabPlace,
    missing: Option<CabPlace>,
    /// By their places in the panel, which follow from the definition.
    gauges: Vec<GaugeMemory>,
    lamps: Vec<(LampKind, bool)>,
    units: Units,
    consist: Consist,
    lights: [RoomLight; 3],
    breaker: BreakerControl,
    remote_breakers: [RemoteBreaker; 2],
    tachometer: Tachometer,
    meters: Meters,
    helpers: Helpers,
    distance_counter: f32,
    pantograph_presets: ByEnd<i32>,
    instrument_light: bool,
    dashboard_light: bool,
    timetable_light: bool,
    radio_channel: i32,
    radio_volume: f32,
    receiver: Receiver,
    /// The key of the brake handle is held in the lap position.
    detent: bool,
    etcs_sounds: EtcsSounds,
    /// How long each screen has waited for its next picture \[s\], and the points touched on it.
    screens: Vec<(f64, Vec<[f32; 2]>)>,
    held: BTreeSet<Command>,
    pressed: BTreeSet<Command>,
    rng: Rng,
    loops: BTreeMap<CabSound, Loop>,
    requests: Vec<CabRequest>,
    crew: Crew,
    settings: CabSettings,
}

impl CabMemory {
    /// The vehicle it is of.
    pub fn vehicle(&self) -> VehicleId {
        self.vehicle
    }
}

/// Whether a key holds the handle in the lap position: one which is held there stays there.
fn is_held(mut detent: KeyDetent) -> bool {
    detent.move_to(LAP_POSITION, LAP_POSITION + 0.5, false) == LAP_POSITION
}

fn detent(held: bool) -> KeyDetent {
    let mut detent = KeyDetent::default();
    if held {
        detent.move_to(LAP_POSITION - 1.0, LAP_POSITION, false);
    }
    detent
}

impl Cab {
    /// All of it.
    pub fn memory(&self) -> CabMemory {
        CabMemory {
            vehicle: self.vehicle,
            place: self.place,
            missing: self.missing,
            gauges: self.panel.gauges().iter().map(crate::Gauge::memory).collect(),
            lamps: self
                .panel
                .lamps()
                .iter()
                .map(|lamp| (lamp.shows, lamp.is_lit()))
                .collect(),
            units: self.units,
            consist: self.consist,
            lights: self.lights,
            breaker: self.breaker,
            remote_breakers: self.remote_breakers,
            tachometer: self.tachometer,
            meters: self.meters,
            helpers: self.helpers,
            distance_counter: self.distance_counter,
            pantograph_presets: self.pantograph_presets,
            instrument_light: self.instrument_light,
            dashboard_light: self.dashboard_light,
            timetable_light: self.timetable_light,
            radio_channel: self.radio_channel,
            radio_volume: self.radio_volume,
            receiver: self.receiver,
            detent: is_held(self.detent),
            etcs_sounds: self.etcs_sounds,
            screens: self.screens.iter().map(crate::CabScreen::memory).collect(),
            held: self.held.active().collect(),
            pressed: self.pressed.clone(),
            rng: self.rng.clone(),
            loops: self.noise.loops().clone(),
            requests: self.requests.clone(),
            crew: self.crew,
            settings: self.settings,
        }
    }

    /// The cab as it was remembered, in a vehicle which is as it was then. Nothing is done to the vehicle. Every screen wants a
    /// picture at once, for there is none yet.
    ///
    /// None if the vehicle isn't there, or its definition has other controls now.
    pub fn from_memory(fleet: &Fleet, kit: Arc<CabKit>, memory: &CabMemory) -> Option<Self> {
        let place = memory.place;
        let mut panel = match kit.cabs.get(place) {
            Some(definition) => Panel::new(Some(definition), kit.parts(place)),
            None => Panel::empty(),
        };
        let gauges = panel.gauges().iter().map(|gauge| gauge.shows);
        let lamps = panel.lamps().iter().map(|lamp| lamp.shows);
        let is_same = gauges.eq(memory.gauges.iter().map(|gauge| gauge.shows))
            && lamps.eq(memory.lamps.iter().map(|(lamp, _)| *lamp));
        if !is_same {
            return None;
        }
        let odometer = Subject::Control(Control::Odometer);
        let counts = panel.gauge(Control::Odometer).is_some_and(crate::Gauge::is_defined);
        for (gauge, state) in panel.gauges_mut().iter_mut().zip(&memory.gauges) {
            if counts && gauge.shows == odometer {
                gauge.clear_offset();
            }
            gauge.remember(state);
        }
        for (lamp, (_, lit)) in panel.lamps_mut().iter_mut().zip(&memory.lamps) {
            lamp.turn(*lit);
        }
        let mut screens = kit.cabs.get(place).map_or_else(Vec::new, |definition| {
            crate::screens::screens_of(definition, kit.parts(place), &memory.settings)
        });
        for (screen, state) in screens.iter_mut().zip(&memory.screens) {
            screen.remember(state);
        }
        let mut held = ContinuousCommands::default();
        for command in &memory.held {
            held.admit(*command, Phase::Press);
        }
        let units = memory.units;
        let vehicles = [units.occupied, units.controlled, units.pantographs];
        let are_there = vehicles.iter().chain(&units.second);
        let units = if are_there.into_iter().all(|id| fleet.vehicle(*id).is_some()) {
            units
        } else {
            Units::of(fleet, memory.vehicle)?
        };
        fleet.vehicle(memory.vehicle)?;
        Some(Self {
            vehicle: memory.vehicle,
            place,
            missing: memory.missing,
            panel,
            units,
            consist: memory.consist,
            lights: memory.lights,
            breaker: memory.breaker,
            remote_breakers: memory.remote_breakers,
            tachometer: memory.tachometer,
            meters: memory.meters,
            helpers: memory.helpers,
            distance_counter: memory.distance_counter,
            pantograph_presets: memory.pantograph_presets,
            instrument_light: memory.instrument_light,
            dashboard_light: memory.dashboard_light,
            timetable_light: memory.timetable_light,
            radio_channel: memory.radio_channel,
            radio_volume: memory.radio_volume,
            receiver: memory.receiver,
            detent: detent(memory.detent),
            etcs_sounds: memory.etcs_sounds,
            screens,
            held,
            pressed: memory.pressed.clone(),
            rng: memory.rng.clone(),
            noise: CabNoise::of_loops(memory.loops.clone()),
            orders: Vec::new(),
            requests: memory.requests.clone(),
            faults: Vec::new(),
            crew: memory.crew,
            settings: memory.settings,
            kit,
        })
    }
}

#[cfg(test)]
mod tests;
