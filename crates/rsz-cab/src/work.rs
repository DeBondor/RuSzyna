// SPDX-License-Identifier: MPL-2.0
//! The cab together with the vehicles, for the time of a call: what the handlers of the commands and the parts of the update
//! work with. `occupied`, `controlled` and `pantographUnit` of the original are asked for by the same names.

use rsz_core::{End, VehicleId};
use rsz_physics::types::Side;
use rsz_physics::{Fleet, Vehicle, VehicleCommand, VehicleDefinition, VehicleState};
use rsz_vehicle_def::cab::{CabSound, Control, Lamp};
use rsz_vehicle_def::fiz::TrainKind;

use crate::cab::{Cab, CabRequest, Crew};
use crate::gauge::{Aimed, Gauge};
use crate::sound::{SoundCue, SoundSource};
use crate::units::{Consist, Units, cab_end};

pub(crate) struct Work<'a> {
    pub cab: &'a mut Cab,
    pub fleet: &'a mut Fleet,
}

/// Neither the units nor the fleet change behind the back of a [`Work`], which holds both.
const LOOKED_UP: &str = "the units were looked up as the call began";

impl<'a> Work<'a> {
    /// Looks the units of the train up. None without the vehicle.
    pub fn begin(cab: &'a mut Cab, fleet: &'a mut Fleet) -> Option<Self> {
        cab.units = Units::of(fleet, cab.vehicle)?;
        Some(Self { cab, fleet })
    }

    /// Looks over the whole train, once a frame and before a command.
    pub fn survey(&mut self) {
        self.cab.consist = Consist::of(self.fleet, self.cab.vehicle);
    }

    pub fn vehicle(&self, id: VehicleId) -> &Vehicle {
        self.fleet.vehicle(id).expect(LOOKED_UP)
    }

    /// The state of the vehicle the driver sits in.
    pub fn occupied(&self) -> &VehicleState {
        &self.vehicle(self.cab.units.occupied).state
    }

    pub fn occupied_kind(&self) -> &VehicleDefinition {
        self.vehicle(self.cab.units.occupied).definition()
    }

    /// The state of the vehicle whose motors he controls.
    pub fn controlled(&self) -> &VehicleState {
        &self.vehicle(self.cab.units.controlled).state
    }

    pub fn controlled_kind(&self) -> &VehicleDefinition {
        self.vehicle(self.cab.units.controlled).definition()
    }

    /// The state of the vehicle with the pantographs.
    pub fn collecting(&self) -> &VehicleState {
        &self.vehicle(self.cab.units.pantographs).state
    }

    pub fn tell(&mut self, id: VehicleId, command: VehicleCommand) -> bool {
        self.cab.order(self.fleet, id, command)
    }

    /// Gives the vehicle the driver sits in a command. Returns whether it did anything.
    pub fn tell_occupied(&mut self, command: VehicleCommand) -> bool {
        self.tell(self.cab.units.occupied, command)
    }

    /// Gives the vehicle with the motors a command.
    pub fn tell_controlled(&mut self, command: VehicleCommand) -> bool {
        self.tell(self.cab.units.controlled, command)
    }

    /// Gives the vehicle with the pantographs a command.
    pub fn tell_collecting(&mut self, command: VehicleCommand) -> bool {
        self.tell(self.cab.units.pantographs, command)
    }

    pub fn request(&mut self, request: CabRequest) {
        self.cab.request(request);
    }

    /// The end of the vehicle the cab is at (`cab_to_end`).
    pub fn end(&self) -> End {
        cab_end(self.cab.place.number())
    }

    /// The side of the vehicle at the left hand of the driver.
    pub fn left(&self) -> Side {
        if self.end() == End::Front {
            Side::Left
        } else {
            Side::Right
        }
    }

    /// The side at his right hand.
    pub fn right(&self) -> Side {
        self.left().other()
    }

    /// Whether the cab is the engine room.
    pub fn is_engine_room(&self) -> bool {
        self.cab.place == rsz_vehicle_def::cab::CabPlace::Middle
    }

    /// Whether it is an electric multiple unit.
    pub fn is_unit(&self) -> bool {
        self.controlled_kind().train_kind() == TrainKind::Emu
    }

    /// Whether a person drives.
    pub fn is_person(&self) -> bool {
        self.cab.crew == Crew::Person
    }

    /// Whether the 24 V or the 110 V circuits of the cab have their voltage.
    pub fn has_low_voltage(&self) -> bool {
        self.occupied().electrics.low_voltage.is_available()
    }

    /// Whether the submodel of a control is there.
    pub fn is_present(&self, control: Control) -> bool {
        self.cab.panel.is_present(control)
    }

    /// Whether the definition names a control.
    pub fn has(&self, control: Control) -> bool {
        self.cab.panel.has(control)
    }

    /// One of the controls there is only one of, or the first of the others.
    pub fn gauge(&self, control: Control) -> Option<&Gauge> {
        self.cab.panel.gauge(control)
    }

    /// Whether it springs back.
    pub fn is_push(&self, control: Control) -> bool {
        self.gauge(control).is_some_and(Gauge::is_push)
    }

    /// Whether it is a push button without a middle.
    pub fn is_plain_push(&self, control: Control) -> bool {
        self.gauge(control).is_some_and(Gauge::is_plain_push)
    }

    /// Whether it stays where it is put, or springs back from two sides.
    pub fn is_toggle(&self, control: Control) -> bool {
        self.gauge(control).is_none_or(Gauge::is_toggle)
    }

    /// The value a control goes to.
    pub fn target(&self, control: Control) -> f32 {
        self.gauge(control).map_or(0.0, Gauge::target)
    }

    /// Moves a control to a value. Without a sound of its own nothing is heard.
    pub fn set(&mut self, control: Control, value: f32) {
        self.aim(control, None, |gauge| gauge.aim(value));
    }

    /// The same with the sound of a switch, if it has none of its own.
    pub fn switch(&mut self, control: Control, value: f32) {
        self.aim(control, Some(CabSound::Switch), |gauge| gauge.aim(value));
    }

    /// The same with another sound.
    pub fn set_with(&mut self, control: Control, value: f32, sound: CabSound) {
        self.aim(control, Some(sound), |gauge| gauge.aim(value));
    }

    /// Turns a switch past its end.
    pub fn switch_round(&mut self, control: Control, value: f32, forward: bool, positions: i32) {
        self.aim(control, Some(CabSound::Switch), |gauge| {
            gauge.aim_round(value, forward, positions)
        });
    }

    fn aim(&mut self, control: Control, sound: Option<CabSound>, work: impl FnOnce(&mut Gauge) -> Aimed) {
        let Some(at) = self.cab.panel.place_of(control) else {
            return;
        };
        let Some(gauge) = self.cab.panel.gauges_mut().get_mut(at) else {
            return;
        };
        let aimed = work(gauge);
        let is_exclusive = gauge.is_smooth();
        let source = match (aimed, sound) {
            // the sound of a position is always heard whole
            (Aimed::Sounds(own), _) => SoundSource::Gauge(at, own),
            (Aimed::Silent, Some(sound)) => SoundSource::Cab(sound),
            _ => return,
        };
        self.cab.noise.cue(SoundCue {
            source,
            is_exclusive: is_exclusive && !matches!(aimed, Aimed::Sounds(crate::gauge::GaugeSound::Value(_))),
            gain: 1.0,
        });
    }

    /// Puts a control at a value at once.
    pub fn put(&mut self, control: Control, value: f32) {
        if let Some(at) = self.cab.panel.place_of(control)
            && let Some(gauge) = self.cab.panel.gauges_mut().get_mut(at)
        {
            gauge.put(value);
        }
    }

    /// Starts a sound of the cab.
    pub fn play(&mut self, sound: CabSound) {
        self.cab.noise.play(SoundSource::Cab(sound));
    }

    /// Lights a lamp or puts it out, wherever the cab has one.
    pub fn light(&mut self, lamp: Lamp, lit: bool) {
        for (at, known) in self.cab.panel.lamps_mut().iter_mut().enumerate() {
            if known.shows == lamp && known.turn(lit) {
                self.cab.noise.play(SoundSource::Lamp(at, lit));
            }
        }
    }
}

/// 1 for a switch which is on, 0 for one which is off.
pub(crate) fn on(state: bool) -> f32 {
    if state { 1.0 } else { 0.0 }
}
