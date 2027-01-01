// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/train.cpp (Init, UpdateCab, CabChange, MoveToVehicle), vehicle/cab/setup.cpp (InitializeCab, set_cab_controls), vehicle/cabdefinitions.cpp
//! Somebody sits down in a cab, goes to the other one or to another vehicle; and the controls of a cab as he finds them.

use std::sync::Arc;

use rsz_brakes::{BrakeDelays, HandlePosition};
use rsz_core::{Rng, VehicleId};
use rsz_input::{ContinuousCommands, KeyDetent};
use rsz_physics::controllers::{positions, speed_control};
use rsz_physics::types::{CoolingSwitchKind, LampSet, Side};
use rsz_physics::{Fleet, VehicleCommand as V};
use rsz_protection::etcs::EtcsSounds;
use rsz_vehicle::odometer::counter_seed;
use rsz_vehicle_def::cab::{CabPlace, Control};

use crate::cab::{
    BreakerControl, Cab, CabRequest, CabSettings, Crew, Helpers, Meters, Receiver, RoomLight, Tachometer,
};
use crate::commands::{BrakePositions, are_oil_and_fuel_on, cooling_switch, has_impulse_converter};
use crate::commands::{REMOTE_CONTROLS, is_running, is_threshold_high, remote_engine};
use crate::commands::{change_pantograph_selection, inverters};
use crate::gauge::Gauge;
use crate::kit::CabKit;
use crate::panel::Panel;
use crate::sound::CabNoise;
use crate::units::{Consist, Units};
use crate::work::{Work, on};

impl Cab {
    /// Somebody sits down in a vehicle, in the cab it is occupied from. A vehicle without that cab shows another one it has, and one
    /// without any cab has an empty panel: it can still be driven by commands.
    ///
    /// None if there is no such vehicle. A person is at the desk from now on: where the cab activates itself, it does so if the train
    /// isn't driven from another one. The driver of the program does that as he starts.
    pub fn enter(
        fleet: &mut Fleet,
        vehicle: VehicleId,
        kit: Arc<CabKit>,
        crew: Crew,
        settings: CabSettings,
    ) -> Option<Self> {
        let units = Units::of(fleet, vehicle)?;
        let occupied = CabPlace::from_number(fleet.vehicle(vehicle)?.state.cab.occupied);
        let radio_volume = settings.radio_volume;
        let mut cab = Self {
            vehicle,
            kit,
            place: occupied,
            missing: None,
            panel: Panel::empty(),
            units,
            consist: Consist::default(),
            lights: [RoomLight::default(); 3],
            breaker: BreakerControl::Open,
            remote_breakers: Default::default(),
            tachometer: Tachometer::default(),
            meters: Meters::default(),
            helpers: Helpers::default(),
            distance_counter: -1.0,
            instrument_light: false,
            dashboard_light: false,
            timetable_light: false,
            radio_channel: 1,
            radio_volume,
            receiver: Receiver::default(),
            detent: KeyDetent::default(),
            etcs_sounds: EtcsSounds::default(),
            screens: Vec::new(),
            held: ContinuousCommands::default(),
            pressed: Default::default(),
            rng: Rng::named(u64::from(vehicle.0), "cab"),
            noise: CabNoise::default(),
            orders: Vec::new(),
            requests: Vec::new(),
            faults: Vec::new(),
            crew,
            settings,
        };
        let mut work = Work::begin(&mut cab, fleet)?;
        work.survey();
        work.settle_in();
        work.load_or_fallback(occupied);
        if work.is_person() && work.occupied().cab.occupied != 0 && work.occupied().cab.active == 0 {
            work.tell_occupied(V::CabActivisationAuto { enforce: false });
        }
        Some(cab)
    }

    /// Goes to a cab of another vehicle: the one left is put to rest, and the other one gets its crew
    /// ([`CabRequest::MoveTo`], `MoveToVehicle`). False without such a vehicle; then nothing changed.
    ///
    /// The driver of the train has to be told by the caller, as has the world who is where.
    pub fn move_to(&mut self, fleet: &mut Fleet, vehicle: VehicleId, place: i32, kit: Arc<CabKit>) -> bool {
        if fleet.vehicle(vehicle).is_none() {
            return false;
        }
        let is_person = self.crew == Crew::Person;
        if is_person && let Some(mut work) = Work::begin(self, fleet) {
            work.leave();
        }
        self.vehicle = vehicle;
        self.kit = kit;
        self.held.clear();
        self.pressed.clear();
        self.noise.silence();
        // the switches of the vehicles which were left don't count here
        self.helpers = Helpers::default();
        self.breaker = BreakerControl::Open;
        self.remote_breakers = Default::default();
        let Some(mut work) = Work::begin(self, fleet) else {
            return false;
        };
        work.tell_occupied(V::SetCabOccupied { cab: place });
        let brakes = &work.occupied().air.brakes;
        let cut_off = brakes.handle.position(HandlePosition::CutOff);
        if is_person && brakes.levers.handle_smooth == cut_off {
            // the desk is at rest: this takes the pressure of the pipe over as that of the driver's valve, and moves nothing
            work.tell_occupied(V::ChangeCab { direction: 0 });
        }
        if is_person {
            work.tell_occupied(V::CabActivisationAuto { enforce: true });
        }
        work.survey();
        work.settle_in();
        let occupied = CabPlace::from_number(work.occupied().cab.occupied);
        work.load_or_fallback(occupied);
        work.request(CabRequest::DirectionChanged(vehicle));
        true
    }

    /// Lets go of everything held, for a player who looked away or left.
    pub fn let_go(&mut self, fleet: &mut Fleet) {
        use rsz_input::Phase;
        for command in std::mem::take(&mut self.pressed) {
            self.receive(&crate::cab::CabInput::new(command, Phase::Release), fleet);
        }
    }

    /// Shows one of the cabs without moving the crew there, for looking at it (`TakeCab`). False if the vehicle hasn't got it.
    pub fn show(&mut self, fleet: &mut Fleet, place: CabPlace) -> bool {
        if self.place == place && self.definition().is_some() {
            return true;
        }
        match Work::begin(self, fleet) {
            Some(mut work) => {
                // setting a cab up puts the dimmer to its default: the setting of the player stays
                let dimmer = work.occupied().electrics.lights.dimmer;
                let loaded = work.load(place);
                if loaded {
                    work.tell_occupied(V::SetDimmerPosition { position: dimmer });
                    work.put(Control::ModernDimmerSwitch, dimmer as f32);
                }
                loaded
            }
            None => false,
        }
    }
}

impl Cab {
    /// The controls are set anew to the state of the vehicle.
    pub(crate) fn reload(&mut self, fleet: &mut Fleet, place: CabPlace) {
        if let Some(mut work) = Work::begin(self, fleet) {
            work.survey();
            work.load(place);
        }
    }
}

impl Work<'_> {
    /// What is known of a vehicle as somebody comes to it.
    fn settle_in(&mut self) {
        // a converter found running has started before: its compressor running doesn't overload it
        let runs = self.controlled().electrics.converter.running;
        self.cab.helpers.converter_time = if runs {
            crate::update::CONVERTER_RELAY_TIME
        } else {
            0.0
        };
    }

    /// The vehicle is left as one nobody is in.
    fn leave(&mut self) {
        self.tell_occupied(V::CabDeactivisation { enforce: false });
        self.tell_occupied(V::SetCabOccupied { cab: 0 });
        let position = self.occupied().air.brakes.handle.position(HandlePosition::CutOff);
        self.tell_occupied(V::BrakeLevelSet { position });
        let position = positions::no_power(self.occupied_kind());
        self.tell_occupied(V::SetMainCtrlPos { position });
        self.tell_occupied(V::SetScndCtrlPos { position: 0 });
    }

    /// Loads a cab, or the first one there is if the vehicle hasn't got it.
    fn load_or_fallback(&mut self, wanted: CabPlace) {
        self.cab.missing = None;
        match self.cab.kit.cabs.fallback(wanted) {
            Some(place) => {
                self.load(place);
                self.cab.missing = Some(wanted).filter(|wanted| *wanted != place);
            }
            None => {
                self.cab.panel = Panel::empty();
                self.cab.screens.clear();
                self.cab.place = wanted;
            }
        }
    }

    /// Loads a cab. False if the definition hasn't got it: then the one loaded before stays.
    fn load(&mut self, place: CabPlace) -> bool {
        let kit = Arc::clone(&self.cab.kit);
        let Some(definition) = kit.cabs.get(place) else {
            return false;
        };
        let parts = kit.parts(place);
        self.cab.panel = Panel::new(Some(definition), parts);
        self.cab.place = place;
        self.cab.screens = crate::screens::screens_of(definition, parts, &self.cab.settings);
        self.prepare_receiver(definition.fm_radio);
        self.read_odometer();
        self.tell_occupied(V::ShowOdometer);
        self.set_controls();
        change_pantograph_selection(self, 0);
        true
    }

    fn prepare_receiver(&mut self, kind: Option<rsz_vehicle_def::cab::FmRadio>) {
        let has_volume = self.has(Control::FmRadioVolumeSwitch);
        let has_switch = self.has(Control::FmRadioSwitch);
        let has_parts = has_volume
            || has_switch
            || self.has(Control::FmRadioTuneSwitch)
            || self.has(Control::FmRadioScale);
        let receiver = &mut self.cab.receiver;
        receiver.is_present = kind.is_some() || has_parts;
        receiver.kind = kind.unwrap_or(receiver.kind);
        if receiver.is_present && !receiver.is_on && has_volume && !has_switch {
            // one without a switch goes on with its volume, so that starts at its off position
            receiver.volume = 0.0;
        }
    }

    /// The counter of the cab: its offset is the state a vehicle nobody knows more of starts from.
    fn read_odometer(&mut self) {
        let Some(at) = self.cab.panel.place_of(Control::Odometer) else {
            return;
        };
        let Some(gauge) = self.cab.panel.gauges_mut().get_mut(at) else {
            return;
        };
        if !gauge.is_defined() {
            return;
        }
        let seed = gauge
            .first_scale()
            .and_then(|(offset, scale)| counter_seed(offset, scale));
        for gauge in self.cab.panel.gauges_mut() {
            if gauge.shows == crate::gauge::Subject::Control(Control::Odometer) {
                gauge.clear_offset();
            }
        }
        if let Some(km) = seed {
            let mut odometer = self.controlled().cab.odometer.clone();
            rsz_vehicle::odometer::seed(&mut odometer, km);
            self.tell_controlled(V::SetOdometer(Box::new(odometer)));
        }
        // the vehicle the counter counts for is one whose odometer is kept
        self.tell_controlled(V::ShowOdometer);
    }

    /// The person goes to the next cab of the vehicle (`CabChange`). False at its end, or with no cab that way.
    pub fn change_cab(&mut self, direction: i32) -> bool {
        let occupied = self.occupied().cab.occupied;
        if !self.is_person() {
            // the program chooses its cab: the person only looks out of another one
            let next = occupied + direction.signum();
            if next.abs() <= 1 {
                self.tell_occupied(V::SetCabOccupied { cab: next });
            }
            return false;
        }
        let kit = Arc::clone(&self.cab.kit);
        let step = kit.cabs.change_step(CabPlace::from_number(occupied), direction);
        if step == 0 {
            return false;
        }
        self.tell_occupied(V::CabDeactivisationAuto { enforce: false });
        let went = self.tell_occupied(V::ChangeCab {
            direction: step.signum(),
        }) && (step.abs() < 2
            || self.tell_occupied(V::ChangeCab {
                direction: step.signum(),
            }));
        let place = CabPlace::from_number(self.occupied().cab.occupied);
        let loaded = went && self.load(place);
        if loaded {
            self.cab.missing = None;
        }
        // the desk of the other cab, or that of the one before again
        self.tell_occupied(V::CabActivisationAuto { enforce: false });
        if loaded {
            let vehicle = self.cab.vehicle;
            self.request(CabRequest::DirectionChanged(vehicle));
        }
        loaded
    }

    /// Goes along with a change of the cab by somebody else, once a frame (`UpdateCab`).
    pub fn follow_occupied(&mut self) {
        let occupied = CabPlace::from_number(self.occupied().cab.occupied);
        if self.cab.missing == Some(occupied) {
            // the program drives on from the cab it chose, but a person works the desk he sees: so the vehicle is occupied from that
            // one, or the reverser would drive the other way
            if self.is_person() && self.cab.kit.cabs.get(self.cab.place).is_some() {
                self.tell_occupied(V::CabDeactivisationAuto { enforce: false });
                let shown = self.cab.place.number();
                for _ in 0..2 {
                    let direction = shown - self.occupied().cab.occupied;
                    if direction != 0 {
                        self.tell_occupied(V::ChangeCab {
                            direction: direction.signum(),
                        });
                    }
                }
                self.tell_occupied(V::CabActivisationAuto { enforce: false });
                if self.occupied().cab.occupied == shown {
                    self.cab.missing = None;
                    let vehicle = self.cab.vehicle;
                    self.request(CabRequest::DirectionChanged(vehicle));
                }
            }
            return;
        }
        if occupied != self.cab.place && !self.is_person() && !self.load(occupied) {
            self.cab.missing = Some(occupied);
        }
    }

    /// The controls as the state of the vehicle has them (`set_cab_controls`), at once and in silence.
    fn set_controls(&mut self) {
        self.set_supply_controls();
        self.set_drive_controls();
        self.set_light_controls();
        self.set_door_controls();
        self.set_brake_controls();
        self.set_engine_controls();
        self.put(Control::RadioChannelSwitch, (self.cab.radio_channel - 1) as f32);
        self.put(Control::RadioVolumeSwitch, self.cab.radio_volume);
        for (at, (vehicle, index)) in inverters(self).into_iter().enumerate() {
            let state = on(crate::commands::is_inverter_on(self, vehicle, index));
            self.put(Control::InverterToggleButton(at as u8), state);
        }
    }

    /// Puts a switch which stays where the state is, and one which springs back to its middle.
    fn put_or_middle(&mut self, control: Control, state: bool) {
        let value = if self.is_plain_push(control) {
            0.5
        } else {
            on(state)
        };
        self.put(control, value);
    }

    /// Puts a switch where the state is, unless it springs back.
    fn put_unless_push(&mut self, control: Control, state: bool) {
        if !self.is_plain_push(control) {
            self.put(control, on(state));
        }
    }

    fn set_supply_controls(&mut self) {
        let state = self.occupied();
        let (battery, master) = (
            state.electrics.low_voltage.power_24v,
            rsz_physics::cab::driving::is_cab_master(state),
        );
        self.put_or_middle(Control::BatterySwitch, battery);
        self.put_or_middle(Control::CabActivationSwitch, master);
        if self.is_present(Control::MainSwitch) {
            let is_on = self.cab.breaker != BreakerControl::Open;
            self.put_or_middle(Control::MainSwitch, is_on);
        }
        for (index, [switch, ..]) in REMOTE_CONTROLS.into_iter().enumerate() {
            if self.is_present(switch) {
                let runs = remote_engine(self, index).is_some_and(|engine| is_running(self, engine));
                self.put_or_middle(switch, runs);
            }
        }
        self.put(Control::PantValvesUpdateButton, 0.0);
        self.put(Control::PantValvesOffButton, 0.0);
        let valve = self.collecting().electrics.pantograph_air.valve.clone();
        if !self.is_push(Control::PantSelectedSwitch) {
            self.put(Control::PantSelectedSwitch, on(valve.enabled));
        } else if !self.has(Control::PantSelectedOffSwitch) {
            // one switch for both, with its rest in the middle
            self.put(Control::PantSelectedSwitch, 0.5);
        }
        if !self.is_push(Control::PantSelectedOffSwitch) {
            self.put(Control::PantSelectedOffSwitch, on(valve.disabled));
        }
        self.put(Control::PantValvesSwitch, 0.5);
        let air = &self.controlled().electrics.pantograph_air;
        self.put(Control::PantCompressorValveSwitch, on(!air.connected_to_main));
        let runs = self.collecting().electrics.pantograph_air.compressor_running;
        self.put(Control::PantCompressorSwitch, on(runs));

        let converter = self.occupied().electrics.converter.clone();
        if !has_impulse_converter(self) {
            self.put(Control::ConverterSwitch, on(converter.allowed));
        }
        self.put(Control::ConverterLocalSwitch, on(converter.allowed_locally));
        // in a multiple unit the compressor can be in any of the vehicles
        let compressor = self.occupied().air.supply.compressor.clone();
        let is_enabled = compressor.allowed || self.cab.consist.compressor_switched_on;
        self.put(Control::CompressorSwitch, on(is_enabled));
        self.put(Control::CompressorLocalSwitch, on(compressor.allowed_locally));
        self.put(Control::CompressorListSwitch, (compressor.preset - 1) as f32);
        // as it was switched, not whether the heating has its power (MaSzyna #1343): with the voltage of the line gone the switch
        // stays on
        let heats = self.controlled().electrics.heating.allowed;
        if !self.is_push(Control::TrainHeatingSwitch) && !self.occupied_kind().fiz.heating.switch_impulse {
            self.put(Control::TrainHeatingSwitch, on(heats));
        }
    }

    fn set_drive_controls(&mut self) {
        let forced = self.controlled().traction.main.contactors.forced_open;
        self.put(Control::StlinOffButton, on(forced));
        self.put(Control::MaxCurrentSwitch, on(is_threshold_high(self)));
        let state = self.controlled();
        let (motors, excitation) = (
            state.controllers.disconnector.on,
            state.diesel.guard.emergency_excitation,
        );
        self.put(Control::EmergencyMotorsSwitch, on(motors));
        self.put(Control::EmergencyExcitationSwitch, on(excitation));
        self.put(
            Control::AutoRelaySwitch,
            on(self.occupied().controllers.auto_relay),
        );
        self.put(
            Control::NextCurrentSwitch,
            on(self.cab.helpers.shows_next_current),
        );
        if self.is_push(Control::ScndCtrl) {
            // one which springs from two sides rests in the middle
            self.put(
                Control::ScndCtrl,
                if self.is_toggle(Control::ScndCtrl) {
                    0.5
                } else {
                    0.0
                },
            );
        }
        if !self.is_push(Control::TempomatSwitch) {
            let engaged = speed_control::is_engaged(self.controlled_kind(), self.controlled());
            self.put(Control::TempomatSwitch, on(engaged));
        }
    }

    fn set_light_controls(&mut self) {
        if self.is_present(Control::ModernDimmerSwitch) {
            let position = self.occupied_kind().fiz.lights.default_dimmer;
            self.tell_occupied(V::SetDimmerPosition { position });
            self.put(Control::ModernDimmerSwitch, position as f32);
        }
        let lights = self.occupied().electrics.lights.clone();
        self.put(Control::LightsSwitch, (lights.position - 1) as f32);
        let lit = lights.lit[self.end()];
        for (lamp, control) in [
            (LampSet::HEADLIGHT_LEFT, Control::LeftLightSwitch),
            (LampSet::HEADLIGHT_RIGHT, Control::RightLightSwitch),
            (LampSet::HEADLIGHT_UPPER, Control::UpperLightSwitch),
        ] {
            if lit.has(lamp) {
                self.put(control, 1.0);
            }
        }
        for (lamp, control, shared) in [
            (
                LampSet::RED_LEFT,
                Control::LeftEndSwitch,
                Control::LeftLightSwitch,
            ),
            (
                LampSet::RED_RIGHT,
                Control::RightEndSwitch,
                Control::RightLightSwitch,
            ),
        ] {
            if lit.has(lamp) {
                match self.is_present(control) {
                    true => self.put(control, 1.0),
                    false => self.put(shared, -1.0),
                }
            }
        }
        if lights.dimmer == 1 {
            self.put(Control::DimHeadlightsSwitch, 1.0);
        }
        if self.cab.lights[self.cab.place.index()].is_dimmed {
            self.put(Control::CabLightDimSwitch, 1.0);
        }
        self.put_or_middle(Control::CompartmentLightsSwitch, lights.compartments.enabled);
        self.put(Control::InstrumentLightSwitch, on(self.cab.instrument_light));
        self.put(Control::DashboardLightSwitch, on(self.cab.dashboard_light));
        self.put(Control::TimetableLightSwitch, on(self.cab.timetable_light));
    }

    fn set_door_controls(&mut self) {
        let doors = self.occupied().doors.clone();
        let sides: [(Side, Control, Control); 2] = [
            (
                self.left(),
                Control::DoorLeftPermitSwitch,
                Control::DoorLeftSwitch,
            ),
            (
                self.right(),
                Control::DoorRightPermitSwitch,
                Control::DoorRightSwitch,
            ),
        ];
        for (side, permit, switch) in sides {
            if !self.is_push(permit) {
                self.put(permit, on(doors.sides[side].open_permit));
            }
            self.put(switch, on(!doors.sides[side].closed));
        }
        self.put(Control::DoorPermitPresetSwitch, doors.permit_preset as f32);
        self.put(Control::DoorSignallingSwitch, on(doors.lock_enabled));
        if !self.is_push(Control::DoorStepSwitch) {
            self.put(Control::DoorStepSwitch, on(doors.step_enabled));
        }
    }

    fn set_brake_controls(&mut self) {
        let brakes = &self.occupied().air.brakes;
        let (delay, mode, chain) = (brakes.delay_setting, brakes.operating_mode, brakes.alarm_chain);
        self.put(Control::BrakeProfileSwitch, BrakePositions::of_delay(delay));
        self.put(Control::BrakeProfileGSwitch, on(delay == BrakeDelays::G));
        self.put(Control::BrakeProfileRSwitch, on(delay.contains(BrakeDelays::R)));
        self.put(Control::BrakeOpModeSwitch, BrakePositions::of_mode(mode));
        self.put(Control::AlarmChain, on(chain));
        self.put(
            Control::SignallingSwitch,
            on(self.controlled().cab.brake_signalling),
        );
        let allowed = self.occupied().body.sand.automatic_allowed;
        self.put_unless_push(Control::AutoSandAllowSwitch, allowed);
        let wipers = self.occupied().cab.wipers.clone();
        self.put(Control::WipersSwitch, wipers.selector as f32);
        for (at, cut_off) in wipers.cut_off.into_iter().enumerate() {
            // without switches of their own all of them show the common one
            let position = wipers.selector_of(&self.occupied_kind().fiz.wipers, at);
            self.put(Control::WiperSwitch(at as u8), position as f32);
            self.put(Control::WiperCutOffSwitch(at as u8), on(cut_off));
        }
        for (at, setting) in wipers.reducers.into_iter().enumerate() {
            self.put(Control::WiperReducer(at as u8), setting as f32);
        }
    }

    fn set_engine_controls(&mut self) {
        let diesel = self.controlled().diesel.clone();
        for which in [
            CoolingSwitchKind::Automatic,
            CoolingSwitchKind::WaterShutters,
            CoolingSwitchKind::OilShutters,
            CoolingSwitchKind::Fan,
        ] {
            let (control, state) = cooling_switch(which, &diesel.cooling_switches);
            self.put(control, on(state));
        }
        self.put(Control::WaterPumpBreakerSwitch, on(diesel.water_pump_breaker));
        self.put_unless_push(Control::WaterPumpSwitch, diesel.water_pump.enabled);
        self.put(Control::WaterHeaterBreakerSwitch, on(diesel.water_heater.breaker));
        self.put(Control::WaterHeaterSwitch, on(diesel.water_heater.enabled));
        self.put(Control::WaterCircuitsLinkSwitch, on(diesel.water_circuits_link));
        self.put_unless_push(Control::FuelPumpSwitch, diesel.fuel_pump.enabled);
        self.put_unless_push(Control::OilPumpSwitch, diesel.oil_pump.enabled);
        self.put_unless_push(Control::OilFuelPumpSwitch, are_oil_and_fuel_on(self));
        let genset = rsz_physics::electrics::sources::genset_selected(self.controlled());
        self.put(Control::TractionModeSwitch, on(genset));
        self.put_unless_push(Control::GensetSwitch, self.controlled().electrics.genset.enabled);
        let blowers = self.controlled().traction.blowers.clone();
        let [front, rear] = &blowers.0;
        self.put_unless_push(Control::MotorBlowersFrontSwitch, front.enabled);
        self.put_unless_push(Control::MotorBlowersRearSwitch, rear.enabled);
        self.put_unless_push(Control::MotorBlowersAllOffSwitch, front.disabled || rear.disabled);
    }
}

impl Gauge {
    /// It is one of a cab, and it can be seen.
    pub fn is_seen(&self) -> bool {
        self.submodels().next().is_some()
    }
}
