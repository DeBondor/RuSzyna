// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Train.h, vehicle/cab/train.cpp
//! The cab a person is in: `TTrain` of the original.

use std::sync::Arc;

use rsz_core::glam::Vec3;
use rsz_core::{ByEnd, End, Rng, VehicleId};
use rsz_input::{Command, ContinuousCommands, KeyDetent, Phase};
use rsz_physics::types::{BySide, LampSet};
use rsz_physics::{CommandError, Fleet, VehicleCommand};
use rsz_protection::etcs::EtcsSounds;
use rsz_vehicle_def::cab::{CabDef, CabPlace, Control, FmRadio};
use serde::{Deserialize, Serialize};

use crate::gauge::Pose;
use crate::kit::CabKit;
use crate::panel::Panel;
use crate::sound::CabNoise;
use crate::units::{Consist, Units};

/// More of what a cab gives than ever waits between two pictures.
const MOST_WAITING: usize = 1024;

/// Who drives from the cab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Crew {
    /// A person.
    #[default]
    Person,
    /// The program; a person may look on, and what he does still works.
    Computer,
    /// Nobody here: the cab goes along with the vehicle only to be heard. It never gives a command and asks for nothing.
    Listener,
}

/// Where the person stands who gives a command.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Standing {
    /// In the cab.
    #[default]
    Inside,
    /// Outside, next to this end of a vehicle (`freefly`). None with no vehicle in reach.
    Outside(Option<(VehicleId, End)>),
}

/// A command for the cab.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CabInput {
    /// What is to be done.
    pub command: Command,
    /// Whether the key goes down, is held or let go.
    pub phase: Phase,
    /// Its parameters (`param1`, `param2`).
    pub value: [f64; 2],
    /// Where from.
    pub standing: Standing,
}

impl CabInput {
    /// A command from the seat, without parameters.
    pub fn new(command: Command, phase: Phase) -> Self {
        Self {
            command,
            phase,
            value: [0.0; 2],
            standing: Standing::Inside,
        }
    }

    /// The same with a number.
    pub fn with(command: Command, value: f64) -> Self {
        Self {
            value: [value, 0.0],
            ..Self::new(command, Phase::Press)
        }
    }
}

/// A command the cab gave a vehicle. It is done already; another computer does the same with it.
#[derive(Clone, Debug, PartialEq)]
pub struct Order {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// The command.
    pub command: VehicleCommand,
}

/// A call over the radio for the dispatcher.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioCall {
    /// The first button, `Zew 1`.
    One,
    /// The other one, `Zew 3`.
    Three,
}

/// What a cab asks of those who run the world, for the vehicles alone can't do it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum CabRequest {
    /// The lamps of the train as the selector of the cab says (`SetLights`).
    SetLamps(VehicleId),
    /// The position of the dimmer taken over (`SetLightDimmings`).
    FollowDimmer(VehicleId),
    /// The lamps of the position of the selector for lights set one by one.
    CustomLamps(VehicleId, ByEnd<LampSet>),
    /// The next coupling of an end joined.
    Couple(VehicleId, End),
    /// The end uncoupled.
    Uncouple(VehicleId, End),
    /// The adapter of a vehicle nearby put on the coupler.
    AttachAdapter(VehicleId, End),
    /// The adapter taken off.
    RemoveAdapter(VehicleId, End),
    /// The driver moved the reverser, or went to another cab: the way of the train is to be found anew (`DirectionChange`).
    DirectionChanged(VehicleId),
    /// The radio-stop sent to everybody around.
    RadioStop(VehicleId),
    /// The test of the radio-stop: only this vehicle hears it.
    RadioStopTest(VehicleId),
    /// A call on the channel of the radio.
    RadioCall(VehicleId, RadioCall, i32),
    /// The program takes the train over, or gives it back.
    ComputerDrives(VehicleId, bool),
    /// The person goes to a cab of a vehicle coupled to this one. [`crate::Cab::move_to`] does it.
    MoveTo(VehicleId, i32),
    /// For testing: the vehicle moved along the track \[m\].
    MoveAlong(VehicleId, f64),
}

/// What the player sets for all cabs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CabSettings {
    /// How many times in a second a held key moves a brake lever over its whole way (`brakespeed`).
    pub brake_speed: f64,
    /// How far a key moves the handle of a brake valve with notches (`brakestep`).
    pub brake_step: f64,
    /// The volume the radio starts with.
    pub radio_volume: f32,
    /// The least time between two pictures of a screen \[ms\] (`python.updatetime`).
    pub screen_interval: i32,
    /// Commands for testing work (`DebugModeFlag`).
    pub debug: bool,
}

impl Default for CabSettings {
    fn default() -> Self {
        Self {
            brake_speed: 3.0,
            brake_step: 1.0,
            radio_volume: 0.75,
            screen_interval: 200,
            debug: false,
        }
    }
}

/// The state the cab keeps of the line breaker, besides the vehicle's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreakerControl {
    /// Open.
    #[default]
    Open,
    /// Closed.
    Closed,
    /// The control was held long enough: the breaker closes when it is let go, or at once.
    Closing,
}

/// The switch of the engine of another vehicle in multiple (`remote_linebreaker`, `remote_switch`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct RemoteBreaker {
    /// Closed by a command, in a cab without a switch for it.
    pub held_without_switch: bool,
    /// The vehicle it worked last.
    pub engine: Option<VehicleId>,
    /// How long it has been held closed with the vehicle ready to start \[s\].
    pub held_time: f64,
    /// Held long enough.
    pub ready: bool,
}

/// The light of a cab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomLight {
    /// It is on.
    pub is_on: bool,
    /// It is dimmed.
    pub is_dimmed: bool,
}

/// All lights somebody at the desk of a cab switches, and which are no state of the vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lighting {
    /// Of the engine room, the front cab and the rear cab, by [`CabPlace::index`].
    pub rooms: [RoomLight; 3],
    /// Of the meters.
    pub instruments: bool,
    /// Of the desk.
    pub dashboard: bool,
    /// Of the timetable.
    pub timetable: bool,
}

impl Lighting {
    /// How bright the light of a cab is, 0 to 1: half as bright without the converter.
    pub fn level(&self, place: CabPlace, has_110v: bool) -> f32 {
        let light = self.rooms[place.index()];
        let brightness = match (light.is_on, light.is_dimmed) {
            (false, _) => 0.0,
            (true, true) => 0.4,
            (true, false) => 1.0,
        };
        brightness * if has_110v { 1.0 } else { 0.5 }
    }
}

/// The broadcast receiver of a cab.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Receiver {
    /// The cab has one.
    pub is_present: bool,
    /// How it sounds.
    pub kind: FmRadio,
    /// It is on.
    pub is_on: bool,
    /// It was tuned once, by the driver or to its first station.
    pub is_tuned: bool,
    /// Its volume, 0 to 1.
    pub volume: f32,
    /// Its dial, 0 to 100 over the whole band.
    pub dial: f32,
    pub(crate) volume_change: i32,
    pub(crate) tune_change: i32,
    pub(crate) tune_time: f32,
}

impl Receiver {
    /// The bottom of the band \[MHz\].
    pub const BAND_START: f32 = 87.5;
    /// The top of the band \[MHz\].
    pub const BAND_END: f32 = 108.0;

    /// The frequency it is tuned to \[MHz\].
    pub fn frequency(&self) -> f32 {
        Self::BAND_START + self.dial * 0.01 * (Self::BAND_END - Self::BAND_START)
    }

    /// The place on the dial of a frequency \[MHz\].
    pub(crate) fn dial_of(frequency: f32) -> f32 {
        let share = (frequency - Self::BAND_START) / (Self::BAND_END - Self::BAND_START);
        if share.is_finite() {
            (100.0 * share).clamp(0.0, 100.0)
        } else {
            0.0
        }
    }
}

impl Default for Receiver {
    fn default() -> Self {
        Self {
            is_present: false,
            kind: FmRadio::Cheap,
            is_on: false,
            is_tuned: false,
            volume: 0.5,
            dial: 50.0,
            volume_change: 0,
            tune_change: 0,
            tune_time: 0.0,
        }
    }
}

/// The button of the battery, where it has to be held.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct BatteryButton {
    /// The time it still has to be held \[s\], under 0 with none (`fBatteryTimer`).
    pub timer: f32,
    /// A repeated press may switch it over.
    pub allows_toggle: bool,
    /// The button held down has switched the battery already.
    pub fired: bool,
}

/// The speedometer (`fTacho...`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Tachometer {
    /// The speed it shows \[km/h\].
    pub speed: f32,
    /// The same of one whose hand jumps.
    pub jumping: f32,
    /// The second it jumped in last.
    pub(crate) second: u8,
    /// How far its clockwork is wound up, 0 to 3: it is heard from 3 on, until it falls under 1.
    pub(crate) winding: f32,
}

/// Lamps switched by the cab itself, and timers.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Helpers {
    pub main_relay_time: f32,
    pub converter_time: f32,
    pub blink_time: f64,
    pub battery: BatteryButton,
    pub master_in_use: bool,
    pub master_return_delay: f32,
    pub door_permit_timers: BySide<f32>,
    pub length_timer: f32,
    pub shows_next_current: bool,
    pub coupling_disconnect: bool,
    pub coupling_disconnect_back: bool,
    /// The ignition key turned after the engine, not by the player.
    pub key_by_itself: bool,
    pub previous_battery: bool,
    pub previous_direction: i32,
    pub local_brake_pressure: Option<f64>,
    pub local_brake_change: f64,
    pub pipe_out: f64,
    pub pipe_in: f64,
}

impl Default for Helpers {
    fn default() -> Self {
        Self {
            main_relay_time: 0.0,
            converter_time: 0.0,
            blink_time: 0.0,
            battery: BatteryButton {
                timer: -1.0,
                allows_toggle: true,
                fired: false,
            },
            master_in_use: false,
            master_return_delay: 0.0,
            door_permit_timers: BySide([-1.0; 2]),
            length_timer: -1.0,
            shows_next_current: false,
            coupling_disconnect: false,
            coupling_disconnect_back: false,
            key_by_itself: false,
            previous_battery: false,
            previous_direction: 0,
            local_brake_pressure: None,
            local_brake_change: 0.0,
            pipe_out: 0.0,
            pipe_in: 0.0,
        }
    }
}

/// What the meters of the cab show, worked out once a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Meters {
    /// The high voltage \[V\].
    pub high_voltage: f32,
    /// The currents \[A\]: the whole one, and those of three branches.
    pub currents: [f32; 4],
    /// The revolutions of up to three engines \[1/s\], from index 1.
    pub revolutions: [f32; 4],
    /// The pressure of the control reservoir of the driver's valve \[bar\].
    pub handle_pressure: f64,
}

/// The cab a person is in.
#[derive(Clone, Debug)]
pub struct Cab {
    pub(crate) vehicle: VehicleId,
    pub(crate) kit: Arc<CabKit>,
    /// The cab which is loaded. Without any, the panel is empty.
    pub(crate) place: CabPlace,
    /// The occupied cab the definition hasn't got, while another one is loaded in its place.
    pub(crate) missing: Option<CabPlace>,
    pub(crate) panel: Panel,
    pub(crate) units: Units,
    pub(crate) consist: Consist,
    pub(crate) lights: [RoomLight; 3],
    pub(crate) breaker: BreakerControl,
    pub(crate) remote_breakers: [RemoteBreaker; 2],
    pub(crate) tachometer: Tachometer,
    pub(crate) meters: Meters,
    pub(crate) helpers: Helpers,
    pub(crate) distance_counter: f32,
    pub(crate) instrument_light: bool,
    pub(crate) dashboard_light: bool,
    pub(crate) timetable_light: bool,
    pub(crate) radio_channel: i32,
    pub(crate) radio_volume: f32,
    pub(crate) receiver: Receiver,
    pub(crate) detent: KeyDetent,
    pub(crate) etcs_sounds: EtcsSounds,
    pub(crate) screens: Vec<crate::screens::CabScreen>,
    pub(crate) held: ContinuousCommands,
    /// All which were pressed and not let go yet.
    pub(crate) pressed: std::collections::BTreeSet<Command>,
    pub(crate) rng: Rng,
    pub(crate) noise: CabNoise,
    pub(crate) orders: Vec<Order>,
    pub(crate) requests: Vec<CabRequest>,
    pub(crate) faults: Vec<CommandError>,
    /// Who drives from it.
    pub crew: Crew,
    /// What the player sets.
    pub settings: CabSettings,
}

impl Cab {
    /// The vehicle it is in.
    pub fn vehicle(&self) -> VehicleId {
        self.vehicle
    }

    /// Which of its cabs. The person may be in another one which the definition hasn't got; see [`Self::missing_place`].
    pub fn place(&self) -> CabPlace {
        self.place
    }

    /// The cab the vehicle is occupied from while [`Self::place`] is shown in its place.
    pub fn missing_place(&self) -> Option<CabPlace> {
        self.missing
    }

    /// The definition of the cab.
    pub fn definition(&self) -> Option<&CabDef> {
        self.kit.cabs.get(self.place)
    }

    /// What it shares with the others of its kind.
    pub fn kit(&self) -> &Arc<CabKit> {
        &self.kit
    }

    /// Its controls and lamps.
    pub fn panel(&self) -> &Panel {
        &self.panel
    }

    /// The vehicles it works on.
    pub fn units(&self) -> &Units {
        &self.units
    }

    /// What the driver has to know of the train.
    pub fn consist(&self) -> &Consist {
        &self.consist
    }

    /// How every submodel of the cab stands, but for the light.
    pub fn poses(&self) -> impl Iterator<Item = Pose<'_>> {
        self.panel.poses()
    }

    /// The light of a cab.
    pub fn light(&self, place: CabPlace) -> RoomLight {
        self.lights[place.index()]
    }

    /// How bright the light of a cab is, 0 to 1: see [`Lighting::level`].
    pub fn light_level(&self, place: CabPlace, fleet: &Fleet) -> f32 {
        let has_110v = fleet
            .vehicle(self.vehicle)
            .is_some_and(|vehicle| vehicle.state.electrics.low_voltage.power_110v);
        self.lighting().level(place, has_110v)
    }

    /// All its lights.
    pub fn lighting(&self) -> Lighting {
        Lighting {
            rooms: self.lights,
            instruments: self.instrument_light,
            dashboard: self.dashboard_light,
            timetable: self.timetable_light,
        }
    }

    /// Sets them, with their switches, as somebody has them who sits at the same desk of another machine.
    pub fn set_lighting(&mut self, lighting: Lighting) {
        if lighting == self.lighting() {
            return;
        }
        self.lights = lighting.rooms;
        self.instrument_light = lighting.instruments;
        self.dashboard_light = lighting.dashboard;
        self.timetable_light = lighting.timetable;
        let is_dimmed = self.lights[self.place.index()].is_dimmed;
        for (control, is_on) in [
            (Control::CabLightDimSwitch, is_dimmed),
            (Control::InstrumentLightSwitch, lighting.instruments),
            (Control::DashboardLightSwitch, lighting.dashboard),
            (Control::TimetableLightSwitch, lighting.timetable),
        ] {
            if let Some(at) = self.panel.place_of(control)
                && let Some(gauge) = self.panel.gauges_mut().get_mut(at)
            {
                gauge.put(crate::work::on(is_on));
            }
        }
    }

    /// The sounds which are heard in it.
    pub fn noise(&self) -> &CabNoise {
        &self.noise
    }

    /// The same, to take those which are to be started.
    pub fn noise_mut(&mut self) -> &mut CabNoise {
        &mut self.noise
    }

    /// The speedometer.
    pub fn tachometer(&self) -> &Tachometer {
        &self.tachometer
    }

    /// What its meters show.
    pub fn meters(&self) -> &Meters {
        &self.meters
    }

    /// The state it keeps of the line breaker.
    pub fn breaker(&self) -> BreakerControl {
        self.breaker
    }

    /// The way since the button of the length of the train was pressed \[m\].
    pub fn counted_distance(&self) -> Option<f32> {
        (self.distance_counter >= 0.0).then_some(self.distance_counter)
    }

    /// The channel of the radio.
    pub fn radio_channel(&self) -> i32 {
        self.radio_channel
    }

    /// The volume of the radio, 0 to 1.
    pub fn radio_volume(&self) -> f32 {
        self.radio_volume
    }

    /// The broadcast receiver.
    pub fn receiver(&self) -> &Receiver {
        &self.receiver
    }

    /// The commands given to vehicles since they were last taken, in their order. They are done already.
    pub fn take_orders(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.orders)
    }

    /// What others are to do.
    pub fn take_requests(&mut self) -> Vec<CabRequest> {
        std::mem::take(&mut self.requests)
    }

    /// The commands a vehicle couldn't even try, each once.
    pub fn take_faults(&mut self) -> Vec<CommandError> {
        std::mem::take(&mut self.faults)
    }

    pub(crate) fn request(&mut self, request: CabRequest) {
        if self.crew != Crew::Listener && self.requests.len() < MOST_WAITING {
            self.requests.push(request);
        }
    }

    /// The middle of the room, a metre over its floor: where what has no place of its own is heard.
    pub fn middle(&self) -> Vec3 {
        let room = self.definition().map_or([[0.0; 3]; 2], |cab| cab.room);
        (Vec3::from(room[0]) + Vec3::from(room[1])) * 0.5 + Vec3::Y
    }

    /// Gives a vehicle a command. Returns whether it did anything.
    pub(crate) fn order(&mut self, fleet: &mut Fleet, vehicle: VehicleId, command: VehicleCommand) -> bool {
        if self.crew == Crew::Listener {
            return false;
        }
        match fleet.command(vehicle, command.clone()) {
            Ok(changed) => {
                if self.orders.len() < MOST_WAITING {
                    self.orders.push(Order { vehicle, command });
                }
                changed
            }
            Err(error) => {
                if self.faults.len() < MOST_WAITING && !self.faults.contains(&error) {
                    self.faults.push(error);
                }
                false
            }
        }
    }
}
