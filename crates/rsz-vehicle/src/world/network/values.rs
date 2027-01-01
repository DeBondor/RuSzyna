// SPDX-License-Identifier: MPL-2.0
//! The state of a vehicle as numbers, for the machines of the other players: what its cab, its model and its sounds are shown by.
//!
//! A [`Level`] changes all the time (a pressure, a current); a lost one is made up for by the next. A [`Switched`] is turned on and
//! off, and must arrive. Both are whole numbers with an id which never changes its meaning; a new one gets a new id. A machine
//! which doesn't know an id leaves it out.

use rsz_brakes::{BrakeDelays, OperatingModes};
use rsz_core::VehicleId;
use rsz_physics::diesel::steam::{SteamReadings, follow_controllers};
use rsz_physics::types::{BySide, Damage, Faults, Horns, LampSet, LoadExchange, TractionMode};
use rsz_physics::{VehicleDefinition, VehicleState};
use rsz_protection::etcs::EtcsCalls;

use super::heard::{Calls, DoorMoves, Heard, Tally};
use crate::world::vehicle::DoorPlaces;
use crate::world::{VehicleWorld, WorldState};

/// A field of the state as a number.
trait Value {
    fn get(&self) -> f64;
    fn set(&mut self, value: f64);
}

impl Value for f64 {
    fn get(&self) -> f64 {
        *self
    }
    fn set(&mut self, value: f64) {
        *self = value;
    }
}

impl Value for f32 {
    fn get(&self) -> f64 {
        f64::from(*self)
    }
    fn set(&mut self, value: f64) {
        *self = value as f32;
    }
}

impl Value for i32 {
    fn get(&self) -> f64 {
        f64::from(*self)
    }
    fn set(&mut self, value: f64) {
        *self = value as i32;
    }
}

impl Value for bool {
    fn get(&self) -> f64 {
        f64::from(u8::from(*self))
    }
    fn set(&mut self, value: f64) {
        *self = value != 0.0;
    }
}

/// Sets of bits.
macro_rules! bits {
    ($($name:ident: $repr:ty),*) => { $(
        impl Value for $name {
            fn get(&self) -> f64 {
                f64::from(self.0)
            }
            fn set(&mut self, value: f64) {
                self.0 = value as $repr;
            }
        }
    )* };
}

bits!(LampSet: u16, Horns: u8, Damage: u16, Faults: u8, LoadExchange: u8);

/// The flags of the brakes; a number with a bit they don't have changes nothing.
macro_rules! flags {
    ($($name:ident: $repr:ty),*) => { $(
        impl Value for $name {
            fn get(&self) -> f64 {
                f64::from(self.bits())
            }
            fn set(&mut self, value: f64) {
                *self = Self::from_bits(value as $repr).unwrap_or(*self);
            }
        }
    )* };
}

flags!(BrakeDelays: u8, OperatingModes: u8);

impl Value for TractionMode {
    fn get(&self) -> f64 {
        f64::from(u8::from(*self == Self::Genset))
    }
    fn set(&mut self, value: f64) {
        *self = if value == 0.0 {
            Self::Catenary
        } else {
            Self::Genset
        };
    }
}

impl Value for DoorMoves {
    fn get(&self) -> f64 {
        f64::from(self.bits())
    }
    fn set(&mut self, value: f64) {
        *self = Self::of_bits(value as i32);
    }
}

impl Value for Calls {
    fn get(&self) -> f64 {
        f64::from(self.bits())
    }
    fn set(&mut self, value: f64) {
        *self = Self::of_bits(value as i32);
    }
}

impl Value for EtcsCalls {
    fn get(&self) -> f64 {
        f64::from(self.bits())
    }
    fn set(&mut self, value: f64) {
        *self = Self::of_bits(value as i32);
    }
}

/// Switches, the first one by the lowest bit.
impl<const COUNT: usize> Value for [bool; COUNT] {
    fn get(&self) -> f64 {
        let bits = self
            .iter()
            .rev()
            .fold(0_u32, |bits, on| bits << 1 | u32::from(*on));
        f64::from(bits)
    }
    fn set(&mut self, value: f64) {
        let bits = value as u32;
        for (at, on) in self.iter_mut().enumerate() {
            *on = bits >> at & 1 != 0;
        }
    }
}

/// The bits of a knob from 0 to 1 among others, and the number of its end.
const KNOB_BITS: usize = 7;
const KNOB_END: u32 = (1 << KNOB_BITS) - 1;

/// Four knobs from 0 to 1, the first one in the lowest bits.
impl Value for [f64; 4] {
    fn get(&self) -> f64 {
        let write = |knob: f64| (knob.clamp(0.0, 1.0) * f64::from(KNOB_END)).round() as u32;
        let bits = self
            .iter()
            .rev()
            .fold(0, |bits, knob| bits << KNOB_BITS | write(*knob));
        f64::from(bits)
    }
    fn set(&mut self, value: f64) {
        let bits = value as u32;
        for (at, knob) in self.iter_mut().enumerate() {
            *knob = f64::from(bits >> (at * KNOB_BITS) & KNOB_END) / f64::from(KNOB_END);
        }
    }
}

/// The same of knobs which may have no place: 0 stands for that, and their places begin with 1.
impl Value for [Option<f64>; 4] {
    fn get(&self) -> f64 {
        let write = |place: f64| (place.clamp(0.0, 1.0) * f64::from(KNOB_END - 1)).round() as u32 + 1;
        let knobs = self.iter().rev();
        f64::from(knobs.fold(0, |bits, knob| bits << KNOB_BITS | knob.map_or(0, write)))
    }
    fn set(&mut self, value: f64) {
        let bits = value as u32;
        for (at, knob) in self.iter_mut().enumerate() {
            let place = (bits >> (at * KNOB_BITS) & KNOB_END).checked_sub(1);
            *knob = place.map(|place| f64::from(place) / f64::from(KNOB_END - 1));
        }
    }
}

/// How a number is sent: whole, so many to the unit, and no farther than these.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Scale {
    per_unit: f64,
    low: f64,
    high: f64,
}

impl Scale {
    fn write(self, value: f64) -> i32 {
        // one which isn't a number is sent as nothing
        let value = if value.is_nan() { 0.0 } else { value };
        (value.clamp(self.low, self.high) * self.per_unit).round() as i32
    }

    fn read(self, sent: i32) -> f64 {
        (f64::from(sent) / self.per_unit).clamp(self.low, self.high)
    }
}

/// The state of a vehicle, to read from.
struct Parts<'a> {
    body: &'a VehicleState,
    world: &'a WorldState,
    doors: BySide<DoorPlaces>,
    /// The number of its load among those it takes, from 1; 0 for none.
    load: i32,
    /// Somebody leads its train.
    driven: bool,
    /// Its broken pantographs, as bits.
    broken: i32,
    heard: Heard,
    tally: Tally,
    /// What is shown and heard of a steam locomotive; nothing for another vehicle.
    steam: SteamReadings,
    fireman: bool,
}

/// The same, to write to.
struct PartsMut<'a> {
    body: &'a mut VehicleState,
    world: &'a mut WorldState,
    doors: BySide<DoorPlaces>,
    load: i32,
    driven: bool,
    broken: i32,
    heard: Heard,
    tally: Tally,
    steam: SteamReadings,
    fireman: bool,
}

/// A table of numbers: the name, the id, how many to the unit, the least and the most of it, and where it is in [`Parts`].
macro_rules! numbers {
    ($(#[$meta:meta])* $name:ident: $repr:ty {
        $( $(#[$doc:meta])* $entry:ident = $id:literal, $per_unit:literal, ($low:expr, $high:expr), [$($path:tt)+]; )*
    }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr($repr)]
        pub enum $name { $( $(#[$doc])* $entry = $id, )* }

        impl $name {
            /// All of them.
            pub const ALL: &'static [Self] = &[$( Self::$entry, )*];

            /// Its id on the way.
            pub fn id(self) -> $repr {
                self as $repr
            }

            /// By its id. None: a machine of a later version sent it.
            pub fn of_id(id: $repr) -> Option<Self> {
                match id {
                    $( $id => Some(Self::$entry), )*
                    _ => None,
                }
            }

            fn scale(self) -> Scale {
                match self {
                    $( Self::$entry => Scale { per_unit: $per_unit, low: $low, high: $high }, )*
                }
            }

            fn get(self, parts: &Parts<'_>) -> i32 {
                let value = match self {
                    $( Self::$entry => Value::get(&parts.$($path)+), )*
                };
                self.scale().write(value)
            }

            fn set(self, parts: &mut PartsMut<'_>, sent: i32) {
                let value = self.scale().read(sent);
                match self {
                    $( Self::$entry => Value::set(&mut parts.$($path)+, value), )*
                }
            }

            /// The value in its unit \\[the one its description names\\].
            pub fn value(self, sent: i32) -> f64 {
                self.scale().read(sent)
            }
        }
    };
}

numbers! {
    /// What changes all the time.
    Level: u8 {
        /// The brake pipe \[bar\].
        BrakePipe = 0, 1000.0, (-1.0, 20.0), [body.air.brake_pipe.pressure];
        /// The main pipe \[bar\].
        MainPipe = 1, 1000.0, (-1.0, 20.0), [body.air.main_pipe.pressure];
        /// The main reservoir \[bar\].
        MainReservoir = 2, 1000.0, (-1.0, 20.0), [body.air.supply.main_reservoir_pressure];
        /// The brake cylinders \[bar\].
        BrakeCylinder = 3, 1000.0, (-1.0, 20.0), [body.air.brakes.cylinder_pressure];
        /// The cylinders by the independent brake \[bar\].
        IndependentCylinder = 4, 1000.0, (-1.0, 20.0), [body.air.brakes.independent_cylinder_pressure];
        /// The control reservoir \[bar\].
        ControlReservoir = 5, 1000.0, (-1.0, 20.0), [body.air.brakes.control_reservoir_pressure];
        /// The mean of the brake pipe over the train \[bar\].
        BrakePipeOfTrain = 6, 1000.0, (-1.0, 20.0), [body.air.brakes.equivalent_pipe_pressure];
        /// The cylinders of the spring brake \[bar\].
        SpringBrake = 7, 1000.0, (-1.0, 20.0), [body.air.brakes.spring.pressure];
        /// The handle of the driver's valve \[notch\].
        BrakeHandle = 8, 1000.0, (-10.0, 100.0), [body.air.brakes.levers.handle_smooth];
        /// The handle of the independent brake, 0 to 1.
        IndependentHandle = 9, 1000.0, (-1.0, 10.0), [body.air.brakes.levers.independent];
        /// The air into the cylinders.
        BrakeFlow = 10, 1000.0, (-1000.0, 1000.0), [body.air.brakes.brake_flow];
        /// The air into the brake pipe.
        PipeFlow = 11, 1000.0, (-1000.0, 1000.0), [body.air.brakes.pipe_flow];
        /// The air through the driver's valve.
        HandleFlow = 12, 1000.0, (-1000.0, 1000.0), [body.air.brakes.handle_flow];
        /// The air through the emergency valve.
        EmergencyFlow = 13, 1000.0, (-1000.0, 1000.0), [body.air.brakes.emergency_valve.flow];
        /// The controller of the electrodynamic brake, 0 to 1.
        ElectrodynamicBrake = 14, 1000.0, (-1.0, 100.0), [body.air.brakes.electrodynamic.controller];
        /// The air of the pantographs \[bar\].
        PantographAir = 15, 1000.0, (-1.0, 20.0), [body.electrics.pantograph_air.pressure];
        /// The voltage at the front pantographs \[V\].
        FrontPantographVoltage = 16, 10.0, (-50_000.0, 50_000.0), [body.electrics.pantograph_circuit.voltage.0[0]];
        /// The voltage at the rear pantographs \[V\].
        RearPantographVoltage = 17, 10.0, (-50_000.0, 50_000.0), [body.electrics.pantograph_circuit.voltage.0[1]];
        /// The voltage the vehicle gets \[V\].
        SupplyVoltage = 18, 10.0, (-50_000.0, 50_000.0), [body.electrics.pantograph_circuit.supply_voltage];
        /// The battery \[V\].
        BatteryVoltage = 19, 100.0, (-1000.0, 1000.0), [body.electrics.low_voltage.battery_voltage];
        /// The 24 V circuits \[V\].
        Voltage24 = 20, 100.0, (-1000.0, 1000.0), [body.electrics.low_voltage.voltage_24v];
        /// The generator of the heating \[V\].
        HeatingVoltage = 21, 10.0, (-50_000.0, 50_000.0), [body.electrics.heating.generator_voltage];
        /// The energy taken from the line \[kWh\].
        EnergyDrawn = 22, 100.0, (0.0, 1e7), [body.electrics.energy.drawn];
        /// The energy given back \[kWh\], below 0.
        EnergyReturned = 23, 100.0, (-1e7, 1e7), [body.electrics.energy.returned];
        /// How bright the compartments are, 0 to 1.
        CompartmentLight = 24, 1000.0, (0.0, 1.0), [body.electrics.lights.compartment_intensity];
        /// The generator set \[1/s\].
        GensetRevolutions = 25, 100.0, (-1000.0, 1000.0), [body.electrics.genset.revolutions];
        /// A motor \[A\].
        MotorCurrent = 26, 10.0, (-100_000.0, 100_000.0), [body.traction.motor_current];
        /// All the motors \[A\].
        TotalCurrent = 27, 10.0, (-100_000.0, 100_000.0), [body.traction.total_current];
        /// From the line \[A\].
        LineCurrent = 28, 10.0, (-100_000.0, 100_000.0), [body.traction.line_current];
        /// The motors \[V\].
        EngineVoltage = 29, 10.0, (-50_000.0, 50_000.0), [body.traction.engine_voltage];
        /// The power of the engine \[kW\].
        EnginePower = 30, 10.0, (-100_000.0, 100_000.0), [body.traction.engine_power];
        /// The engine or the motors \[1/s\].
        EngineRevolutions = 31, 1000.0, (-1000.0, 1000.0), [body.traction.revolutions];
        /// At the wheels \[N\].
        TractiveForce = 32, 1.0, (-2e6, 2e6), [body.traction.force];
        /// The fans of the resistors \[1/s\].
        ResistorFans = 33, 100.0, (-1000.0, 1000.0), [body.traction.resistor_fan_revolutions];
        /// The blowers of the front motors.
        FrontBlower = 34, 100.0, (-10_000.0, 10_000.0), [body.traction.blowers.0[0].revolutions];
        /// The blowers of the rear motors.
        RearBlower = 35, 100.0, (-10_000.0, 10_000.0), [body.traction.blowers.0[1].revolutions];
        /// The cranks of a steam engine \[rad\].
        CrankAngle = 36, 10_000.0, (-100.0, 100.0), [body.traction.crank_angle];
        /// The driving wheels \[1/s\].
        WheelRevolutions = 37, 10_000.0, (-1000.0, 1000.0), [body.body.wheels.revolutions];
        /// What drives the vehicle \[N\].
        DrivingForce = 38, 1.0, (-2e6, 2e6), [body.body.forces.driving];
        /// What its brakes hold with \[N\].
        BrakingForce = 39, 1.0, (-2e6, 2e6), [body.body.forces.braking];
        /// Of the shoes on a wheel \[kN\].
        ShoeForce = 40, 1000.0, (-10_000.0, 10_000.0), [body.body.forces.shoes];
        /// Its sideways acceleration \[m/s2\].
        Lateral = 41, 1000.0, (-100.0, 100.0), [body.body.lateral];
        /// Its upward acceleration \[m/s2\].
        Vertical = 42, 1000.0, (-100.0, 100.0), [body.body.vertical];
        /// At the front coupler \[N\].
        FrontCouplerForce = 43, 1.0, (-2e9, 2e9), [body.couplers.0[0].force];
        /// At the rear coupler \[N\].
        RearCouplerForce = 44, 1.0, (-2e9, 2e9), [body.couplers.0[1].force];
        /// The fill of the diesel engine, 0 to 1.
        EngineFill = 45, 1000.0, (-1.0, 10.0), [body.diesel.engine.fill];
        /// The engine \[degrees C\].
        EngineTemperature = 46, 10.0, (-300.0, 2000.0), [body.diesel.heat.engine_temperature];
        /// Its oil \[degrees C\].
        OilTemperature = 47, 10.0, (-300.0, 2000.0), [body.diesel.heat.oil_temperature];
        /// Its water \[degrees C\].
        WaterTemperature = 48, 10.0, (-300.0, 2000.0), [body.diesel.heat.water_temperature];
        /// Its oil \[bar\].
        OilPressure = 49, 1000.0, (-1.0, 100.0), [body.diesel.oil_pump.pressure];
        /// The fuel burnt.
        FuelUsed = 50, 100.0, (0.0, 1e7), [body.diesel.engine.fuel_used];
        /// The fill of the hydraulic transmission, 0 to 1.
        ConverterFill = 51, 1000.0, (-1.0, 10.0), [body.diesel.converter.fill];
        /// The demand of an integrated controller, -1 to 1.
        IntegratedDemand = 52, 1000.0, (-10.0, 10.0), [body.controllers.integrated.demand];
        /// The analog controller.
        AnalogController = 53, 1000.0, (-1000.0, 1000.0), [body.controllers.analog];
        /// The leaves of the doors on the left, from 0 shut to 1 open.
        LeftDoor = 54, 1000.0, (0.0, 1.0), [doors.0[0].door];
        /// The same on the right.
        RightDoor = 55, 1000.0, (0.0, 1.0), [doors.0[1].door];
        /// The steps of the doors on the left, from 0 folded to 1 out.
        LeftStep = 56, 1000.0, (0.0, 1.0), [doors.0[0].step];
        /// The same on the right.
        RightStep = 57, 1000.0, (0.0, 1.0), [doors.0[1].step];
        /// What it carries, in the unit of its load.
        LoadAmount = 58, 100.0, (0.0, 1e7), [body.load.amount];
        /// Its odometer \[km\].
        Odometer = 59, 100.0, (0.0, 2e7), [body.cab.odometer.km];
        /// The torque of a motor \[N m\].
        MotorMoment = 60, 0.1, (-1e7, 1e7), [body.traction.motor_moment];
        /// The share of the force of induction motors, -1 to 1.
        InductionForce = 61, 200.0, (-10.0, 10.0), [heard.induction[0]];
        /// The frequency of the inverters.
        SwitchingFrequency = 62, 1000.0, (-100_000.0, 100_000.0), [heard.induction[1]];
        /// How hard the clutch of a diesel is pressed.
        ClutchPressure = 63, 200.0, (-10.0, 10.0), [body.diesel.engine.clutch_pressure];
        /// Between the plates of that clutch \[rad/s\].
        ClutchSlip = 64, 10.0, (-10_000.0, 10_000.0), [body.diesel.engine.clutch_slip];
        /// The fill of the retarder, 0 to 1.
        RetarderFill = 65, 200.0, (-1.0, 10.0), [body.diesel.retarder.fill];
        /// The retarder \[1/min\].
        RetarderRevolutions = 66, 1.0, (-100_000.0, 100_000.0), [body.diesel.retarder.revolutions];
        /// The fan of the radiator \[1/min\].
        RadiatorFan = 67, 1.0, (-100_000.0, 100_000.0), [body.diesel.heat.fan];
        /// The fan of its second circuit \[1/min\].
        AuxiliaryFan = 68, 1.0, (-100_000.0, 100_000.0), [body.diesel.heat.auxiliary_fan];
        /// A brake block on its wheel \[N\].
        BlockForce = 69, 0.1, (-2e6, 2e6), [body.air.brakes.unit_force];
        /// The flats on the wheels \[mm\].
        WheelFlat = 70, 10.0, (0.0, 1000.0), [body.body.wheels.flat];
        /// What the generator set gives \[kW\].
        GensetOutput = 71, 1.0, (-100_000.0, 100_000.0), [body.electrics.genset.output];
        /// The pressure the independent valve gives \[bar\].
        IndependentPressure = 72, 100.0, (-1.0, 20.0), [heard.independent];
        /// What the independent handle of an electropneumatic brake asks for, 0 to 1.
        IndependentDemand = 73, 200.0, (-1.0, 10.0), [body.air.brakes.levers.independent_eim];
        /// The pressure the train brake asks the motors for \[bar\].
        ElectrodynamicPressure = 74, 100.0, (-1.0, 20.0), [heard.electrodynamic];
        /// The driver's valve lets the pipe out.
        ValveBraking = 75, 100.0, (-1000.0, 1000.0), [heard.valve[0]];
        /// It fills the pipe.
        ValveReleasing = 76, 100.0, (-1000.0, 1000.0), [heard.valve[1]];
        /// It lets the pipe out in the emergency brake.
        ValveEmergency = 77, 100.0, (-1000.0, 1000.0), [heard.valve[2]];
        /// Its control air.
        ValveWave = 78, 100.0, (-1000.0, 1000.0), [heard.valve[3]];
        /// The air of its time reservoir.
        ValveTimed = 79, 100.0, (-1000.0, 1000.0), [heard.valve[4]];
        /// How often its relays and what sounds like them were heard: counts, not a level, but a lost one does no harm either.
        RelayCounts = 80, 1.0, (0.0, 1_073_741_823.0), [tally.relays];
        /// The same of its front end, and of the permit of its left doors.
        FrontCouplerCounts = 81, 1.0, (0.0, 33_554_431.0), [tally.ends.0[0]];
        /// Of its rear end and its right doors.
        RearCouplerCounts = 82, 1.0, (0.0, 33_554_431.0), [tally.ends.0[1]];
        /// The boiler of a steam locomotive \[bar\].
        BoilerPressure = 83, 100.0, (-1.0, 100.0), [steam.boiler_pressure];
        /// Its steam chests \[bar\].
        ChestPressure = 84, 100.0, (-1.0, 100.0), [steam.chest_pressure];
        /// Its water glass, 0 to 1.
        WaterGlass = 85, 200.0, (0.0, 1.0), [steam.water_glass];
        /// The steam in the chests \[degrees C\].
        SteamTemperature = 86, 1.0, (-300.0, 2000.0), [steam.steam_temperature];
        /// How much hotter it is than that of the boiler \[K\].
        Superheat = 87, 1.0, (0.0, 2000.0), [steam.superheat];
        /// How sharp the beats of the exhaust are \[bar\].
        BeatPressure = 88, 50.0, (0.0, 100.0), [steam.beat_pressure];
        /// The steam out of the blast pipe \[m/s\].
        Blast = 89, 1.0, (0.0, 2000.0), [steam.blast];
        /// The steam out of the safety valves \[kg/s\].
        SafetyValves = 90, 50.0, (0.0, 100.0), [steam.safety_valves];
        /// The steam out of the chimney \[kg/s\].
        ChimneySteam = 91, 50.0, (0.0, 100.0), [steam.chimney_steam];
        /// How black the smoke is, 0 to 1.
        Smoke = 92, 100.0, (0.0, 1.0), [steam.smoke];
        /// The gases of the fire out of the chimney \[kg/s\].
        ChimneyGas = 93, 50.0, (0.0, 100.0), [steam.chimney_gas];
        /// The steam out of the blower \[kg/s\].
        BlowerSteam = 94, 50.0, (0.0, 100.0), [steam.blower];
        /// The steam out of the cylinder cocks and the relief valves \[kg/s\].
        CocksSteam = 95, 50.0, (0.0, 100.0), [steam.cocks];
    }
}

numbers! {
    /// What is switched.
    Switched: u16 {
        /// The battery.
        Battery = 0, 1.0, (0.0, 1.0), [body.electrics.low_voltage.battery_on];
        /// The 24 V circuits have their voltage.
        Power24 = 1, 1.0, (0.0, 1.0), [body.electrics.low_voltage.power_24v];
        /// The 110 V circuits have theirs.
        Power110 = 2, 1.0, (0.0, 1.0), [body.electrics.low_voltage.power_110v];
        /// The converter is switched on.
        ConverterAllowed = 3, 1.0, (0.0, 1.0), [body.electrics.converter.allowed];
        /// It works.
        Converter = 4, 1.0, (0.0, 1.0), [body.electrics.converter.running];
        /// Its relay tripped.
        ConverterOverload = 5, 1.0, (0.0, 1.0), [body.electrics.converter.overloaded];
        /// The heating is switched on.
        HeatingAllowed = 6, 1.0, (0.0, 1.0), [body.electrics.heating.allowed];
        /// It works.
        Heating = 7, 1.0, (0.0, 1.0), [body.electrics.heating.on];
        /// The front pantograph is to be up.
        FrontPantograph = 8, 1.0, (0.0, 1.0), [body.electrics.pantographs.0[0].active];
        /// The rear one.
        RearPantograph = 9, 1.0, (0.0, 1.0), [body.electrics.pantographs.0[1].active];
        /// The small compressor works.
        PantographCompressor = 10, 1.0, (0.0, 1.0), [body.electrics.pantograph_air.compressor_running];
        /// All pantographs are to go down.
        PantographsDown = 11, 1.0, (0.0, 1.0), [body.electrics.pantograph_circuit.all_down];
        /// The preset chosen in the front cab.
        FrontPantographPreset = 12, 1.0, (-100.0, 100.0), [body.electrics.pantograph_circuit.presets.0[0]];
        /// In the rear cab.
        RearPantographPreset = 13, 1.0, (-100.0, 100.0), [body.electrics.pantograph_circuit.presets.0[1]];
        /// The generator set runs.
        Genset = 14, 1.0, (0.0, 1.0), [body.electrics.genset.active];
        /// 1: the traction takes its power from the generator set.
        TractionMode = 15, 1.0, (0.0, 1.0), [body.electrics.traction_mode];
        /// The switch of the lights.
        LightsPosition = 16, 1.0, (-100.0, 100.0), [body.electrics.lights.position];
        /// The dimmer.
        Dimmer = 17, 1.0, (-100.0, 100.0), [body.electrics.lights.dimmer];
        /// What is lit at the front, as bits.
        FrontLamps = 18, 1.0, (0.0, 65_535.0), [body.electrics.lights.lit.0[0]];
        /// At the rear.
        RearLamps = 19, 1.0, (0.0, 65_535.0), [body.electrics.lights.lit.0[1]];
        /// The lights of the compartments.
        CompartmentLights = 20, 1.0, (0.0, 1.0), [body.electrics.lights.compartments.active];
        /// The headlights at the front are switched off.
        FrontHeadlightsOff = 21, 1.0, (0.0, 1.0), [world.lamp_switches.off.0[0]];
        /// At the rear.
        RearHeadlightsOff = 22, 1.0, (0.0, 1.0), [world.lamp_switches.off.0[1]];
        /// The headlights are dimmed.
        HeadlightsDimmed = 23, 1.0, (0.0, 1.0), [world.lamp_switches.dimmed];
        /// The high beam is on.
        HighBeam = 24, 1.0, (0.0, 1.0), [world.lamp_switches.high_beam];
        /// The main circuit breaker is closed.
        MainBreaker = 25, 1.0, (0.0, 1.0), [body.traction.main.line_breaker.closed];
        /// The line contactors are closed.
        LineContactors = 26, 1.0, (0.0, 1.0), [body.traction.main.contactors.closed];
        /// The overload relay of the motors tripped.
        Fuse = 27, 1.0, (0.0, 1.0), [body.traction.fuse_blown];
        /// The high threshold of that relay.
        HighOverload = 28, 1.0, (0.0, 1.0), [body.traction.high_overload_threshold];
        /// The resistors are in the circuit.
        Resistors = 29, 1.0, (0.0, 1.0), [body.traction.resistors_on];
        /// The blowers of the front motors.
        FrontBlowerOn = 30, 1.0, (0.0, 1.0), [body.traction.blowers.0[0].active];
        /// Those of the rear ones.
        RearBlowerOn = 31, 1.0, (0.0, 1.0), [body.traction.blowers.0[1].active];
        /// The compressor is switched on.
        CompressorAllowed = 32, 1.0, (0.0, 1.0), [body.air.supply.compressor.allowed];
        /// It works.
        Compressor = 33, 1.0, (0.0, 1.0), [body.air.supply.compressor.running];
        /// Its preset.
        CompressorPreset = 34, 1.0, (-100.0, 100.0), [body.air.supply.compressor.preset];
        /// The setting of the brake (G, P, R, Mg) as bits.
        BrakeSetting = 35, 1.0, (0.0, 255.0), [body.air.brakes.delay_setting];
        /// The operating mode of the brake as bits.
        BrakeMode = 36, 1.0, (0.0, 255.0), [body.air.brakes.operating_mode];
        /// The hand brake.
        HandBrake = 37, 1.0, (0.0, 1000.0), [body.air.brakes.levers.hand_brake];
        /// The spring brake holds.
        SpringBrakeOn = 38, 1.0, (0.0, 1.0), [body.air.brakes.spring.active];
        /// The emergency brake was pulled.
        AlarmChain = 39, 1.0, (0.0, 1.0), [body.air.brakes.alarm_chain];
        /// The electrodynamic brake works.
        ElectrodynamicBrakeOn = 40, 1.0, (0.0, 1.0), [body.air.brakes.electrodynamic.on];
        /// Sand is strewn.
        Sanding = 41, 1.0, (0.0, 1.0), [body.body.sand.dosing];
        /// The wheels slip.
        Slipping = 42, 1.0, (0.0, 1.0), [body.body.wheels.slipping];
        /// What is damaged, as bits.
        Damage = 43, 1.0, (0.0, 65_535.0), [body.body.damage];
        /// What of the equipment has failed, as bits.
        Faults = 44, 1.0, (0.0, 255.0), [body.body.faults];
        /// The master controller.
        Main = 45, 1.0, (-1000.0, 1000.0), [body.controllers.main];
        /// The second controller.
        Second = 46, 1.0, (-1000.0, 1000.0), [body.controllers.second];
        /// Where the master controller really is.
        MainActual = 47, 1.0, (-1000.0, 1000.0), [body.controllers.main_actual];
        /// Where the second controller really is.
        SecondActual = 48, 1.0, (-1000.0, 1000.0), [body.controllers.second_actual];
        /// The reverser: 1 forwards, -1 backwards, by the cab.
        Direction = 49, 1.0, (-1.0, 1.0), [body.controllers.direction];
        /// The same by the ends of the vehicle.
        DirectionAbsolute = 50, 1.0, (-1.0, 1.0), [body.controllers.direction_absolute];
        /// The shunting mode.
        ShuntMode = 51, 1.0, (0.0, 1.0), [body.controllers.shunt_mode];
        /// The speed control works.
        SpeedControl = 52, 1.0, (0.0, 1.0), [body.controllers.speed_control.active];
        /// The cab which is switched on: 1, -1, 0.
        CabActive = 53, 1.0, (-1.0, 1.0), [body.cab.active];
        /// The cab with somebody in it.
        CabOccupied = 54, 1.0, (-1.0, 1.0), [body.cab.occupied];
        /// This is the leading vehicle of the control cable.
        Master = 55, 1.0, (0.0, 1.0), [body.cab.master];
        /// The horns, as bits.
        Horns = 56, 1.0, (0.0, 255.0), [body.cab.horns];
        /// Those by the emergency.
        EmergencyHorns = 57, 1.0, (0.0, 255.0), [body.cab.emergency_horns];
        /// The signal before the doors close.
        DepartureSignal = 58, 1.0, (0.0, 1.0), [body.cab.departure_signal];
        /// The radio is on.
        Radio = 59, 1.0, (0.0, 1.0), [body.cab.radio];
        /// The mirrors stay folded.
        MirrorsForbidden = 60, 1.0, (0.0, 1.0), [body.cab.mirrors_forbidden];
        /// The common switch of the wipers.
        Wipers = 61, 1.0, (-100.0, 100.0), [body.cab.wipers.selector];
        /// The switch of the first wiper.
        Wiper1 = 62, 1.0, (-100.0, 100.0), [body.cab.wipers.selectors[0]];
        /// Of the second.
        Wiper2 = 63, 1.0, (-100.0, 100.0), [body.cab.wipers.selectors[1]];
        /// Of the third.
        Wiper3 = 64, 1.0, (-100.0, 100.0), [body.cab.wipers.selectors[2]];
        /// Of the fourth.
        Wiper4 = 65, 1.0, (-100.0, 100.0), [body.cab.wipers.selectors[3]];
        /// The doors on the left may be opened.
        LeftDoorPermit = 66, 1.0, (0.0, 1.0), [body.doors.sides.0[0].open_permit];
        /// Those on the right.
        RightDoorPermit = 67, 1.0, (0.0, 1.0), [body.doors.sides.0[1].open_permit];
        /// The lock of the doors is on.
        DoorLock = 68, 1.0, (0.0, 1.0), [body.doors.lock_enabled];
        /// The lamp of the vigilance device.
        VigilanceLamp = 69, 1.0, (0.0, 1.0), [body.security.outputs.vigilance_lamp];
        /// The lamp of the automatic braking system.
        CabSignalLamp = 70, 1.0, (0.0, 1.0), [body.security.outputs.cab_signal_lamp];
        /// The buzzer of the two.
        SecurityBuzzer = 71, 1.0, (0.0, 1.0), [body.security.outputs.buzzer];
        /// The two brake the train.
        SecurityBraking = 72, 1.0, (0.0, 1.0), [body.security.outputs.security_braking];
        /// The lamp of the radio stop.
        RadioStopLamp = 73, 1.0, (0.0, 1.0), [body.security.outputs.radio_stop_lamp];
        /// The fuel pump works.
        FuelPump = 74, 1.0, (0.0, 1.0), [body.diesel.fuel_pump.active];
        /// The oil pump works.
        OilPump = 75, 1.0, (0.0, 1.0), [body.diesel.oil_pump.active];
        /// The water pump works.
        WaterPump = 76, 1.0, (0.0, 1.0), [body.diesel.water_pump.active];
        /// The diesel engine is being started.
        EngineStarting = 77, 1.0, (0.0, 1.0), [body.diesel.engine.ignition_requested];
        /// Its load is being exchanged, as bits.
        LoadExchange = 78, 1.0, (0.0, 255.0), [body.load.exchange];
        /// What it carries: the number among the loads it takes, from 1; 0 for nothing.
        LoadKind = 79, 1.0, (0.0, 10_000.0), [load];
        /// Somebody leads its train.
        Driven = 80, 1.0, (0.0, 1.0), [driven];
        /// Its broken pantographs, the first one by the lowest bit.
        BrokenPantographs = 81, 1.0, (0.0, 255.0), [broken];
        /// The bogies sway at speed.
        Hunting = 82, 1.0, (0.0, 1.0), [body.body.wheels.hunting];
        /// How the doors on the left and their steps move, as bits.
        LeftDoorMoves = 83, 1.0, (0.0, 15.0), [heard.doors.0[0]];
        /// The same on the right.
        RightDoorMoves = 84, 1.0, (0.0, 15.0), [heard.doors.0[1]];
        /// The doors are locked.
        DoorsLocked = 85, 1.0, (0.0, 1.0), [body.doors.locked];
        /// What calls the driver, as bits.
        Calls = 86, 1.0, (0.0, 7.0), [heard.calls];
        /// The releaser is pulled.
        Releaser = 87, 1.0, (0.0, 1.0), [heard.releaser];
        /// The distributor holds the pressure in the cylinders.
        DistributorHolds = 88, 1.0, (0.0, 1.0), [heard.holds];
        /// The spring brake is applied.
        SpringBrakeApplied = 89, 1.0, (0.0, 1.0), [body.air.brakes.spring.activate];
        /// The compressor runs without pressing.
        CompressorIdles = 90, 1.0, (0.0, 1.0), [body.air.supply.compressor.governor_locked];
        /// The fans of the braking resistors run.
        BrakingFans = 91, 1.0, (0.0, 1.0), [body.air.brakes.electrodynamic.resistor_fans];
        /// The water of the diesel engine is heated.
        WaterHeater = 92, 1.0, (0.0, 1.0), [body.diesel.water_heater.active];
        /// The clutch of the retarder is in.
        RetarderClutch = 93, 1.0, (0.0, 1.0), [body.diesel.retarder.clutch];
        /// The starter turns the generator set.
        GensetCranks = 94, 1.0, (0.0, 1.0), [body.electrics.genset.cranking];
        /// The fuse of the radio is in.
        RadioFuse = 95, 1.0, (0.0, 1.0), [body.cab.radio_fuse];
        /// What the ETCS sounds for: a count of its information sounds, and bits.
        EtcsCalls = 96, 1.0, (0.0, f64::from(EtcsCalls::MOST)), [heard.etcs];
        /// The cylinder cocks of a steam locomotive are open.
        CylinderCocks = 97, 1.0, (0.0, 1.0), [body.diesel.steam_controls.cylinder_cocks];
        /// Its blower, 0 to 1.
        SteamBlower = 98, 50.0, (0.0, 1.0), [body.diesel.steam_controls.blower];
        /// The dampers of its ashpan, 0 to 1.
        SteamDampers = 99, 50.0, (0.0, 1.0), [body.diesel.steam_controls.ashpan_dampers];
        /// Its firehole door, 0 to 1.
        SteamFireDoor = 100, 50.0, (0.0, 1.0), [body.diesel.steam_controls.firehole_door];
        /// The coal shovelled \[kg/s\].
        SteamFiring = 101, 50.0, (0.0, 100.0), [body.diesel.steam_controls.firing];
        /// Its live steam injector, 0 to 1.
        LiveInjector = 102, 50.0, (0.0, 1.0), [body.diesel.steam_controls.live_steam_injector];
        /// Its exhaust steam injector, 0 to 1.
        ExhaustInjector = 103, 50.0, (0.0, 1.0), [body.diesel.steam_controls.exhaust_steam_injector];
        /// Its blow-down valve \[kg/s\].
        SteamBlowdown = 104, 50.0, (0.0, 100.0), [body.diesel.steam_controls.blowdown];
        /// Its fireman is at work.
        Fireman = 105, 1.0, (0.0, 1.0), [fireman];
        /// The water in its tender, in tenths of a tonne \[kg\]: these four change slowly, and the levels have no room for more.
        TenderWater = 106, 0.01, (0.0, 1e6), [steam.tender_water];
        /// The coal in its tender, in steps of 20 kg \[kg\].
        TenderCoal = 107, 0.05, (0.0, 1e6), [steam.tender_coal];
        /// The water through its injectors, in steps of 0.2 kg/s \[kg/s\].
        Injectors = 108, 5.0, (0.0, 100.0), [steam.injectors];
        /// The gases in its firebox, in steps of 20 degrees \[degrees C\].
        FireTemperature = 109, 0.05, (-300.0, 3000.0), [steam.fire_temperature];
        /// Its wipers cut off their drives, as bits.
        WiperCutOffs = 110, 1.0, (0.0, 15.0), [body.cab.wipers.cut_off];
        /// The handles of its wipers held, as bits.
        WiperHandles = 111, 1.0, (0.0, 15.0), [body.cab.wipers.handle_held];
        /// The knobs of the reducers of its wipers, seven bits each.
        WiperReducers = 112, 1.0, (0.0, 268_435_455.0), [body.cab.wipers.reducers];
        /// Where the handles of its wipers are dragged to, seven bits each.
        WiperDrags = 113, 1.0, (0.0, 268_435_455.0), [body.cab.wipers.handle_dragged];
    }
}

/// Those which are not as they were.
pub fn changed<K: Copy + PartialEq>(before: &[(K, i32)], now: &[(K, i32)]) -> Vec<(K, i32)> {
    now.iter()
        .filter(|value| !before.contains(value))
        .copied()
        .collect()
}

/// The number of the load of a vehicle among those it takes, from 1.
fn load_number(definition: &VehicleDefinition, state: &VehicleState) -> i32 {
    let known = state.load.kind.as_ref().and_then(|kind| {
        definition
            .fiz
            .load
            .accepted
            .iter()
            .position(|accepted| accepted.name == kind.name)
    });
    known.map_or(0, |index| index as i32 + 1)
}

/// The ids of what only a steam locomotive with the figures of its engine and its tender have. Of any other vehicle they aren't told,
/// for they never change there.
const STEAM_LEVELS: std::ops::RangeInclusive<u8> = 83..=95;
const STEAM_SWITCHED: std::ops::RangeInclusive<u16> = 97..=109;

/// What is shown and heard of a steam locomotive or its tender, and whether its fireman is at work.
fn steam_of(state: &VehicleState) -> (SteamReadings, bool) {
    let steam = state.diesel.steam.as_ref();
    steam.map_or_else(Default::default, |steam| (steam.readings, steam.fireman))
}

/// The bit of a pantograph among the broken ones. No vehicle has as many as eight.
fn bit(index: usize) -> i32 {
    1 << index.min(7)
}

/// The broken pantographs, as bits.
fn broken_pantographs(world: &WorldState) -> i32 {
    let broken = world.moves.pantographs.iter().enumerate();
    broken
        .filter(|(_, arms)| arms.is_broken())
        .fold(0, |bits, (index, _)| bits | bit(index))
}

impl VehicleWorld {
    /// Reads numbers of a vehicle.
    fn read_numbers<T>(&self, id: VehicleId, read: impl Fn(&Parts<'_>) -> Vec<T>) -> Vec<T> {
        let (Some(vehicle), Some(body)) = (self.vehicle(id), self.fleet().vehicle(id)) else {
            return Vec::new();
        };
        read(&Parts {
            body: &body.state,
            world: &vehicle.state,
            doors: DoorPlaces::of(body.definition(), &body.state),
            load: load_number(body.definition(), &body.state),
            driven: vehicle.state.is_driven(),
            broken: broken_pantographs(&vehicle.state),
            heard: match &vehicle.state.replica {
                Some(replica) => replica.heard,
                None => Heard::of(&body.state),
            },
            tally: vehicle.tally,
            steam: steam_of(&body.state).0,
            fireman: steam_of(&body.state).1,
        })
    }

    /// What changes all the time in a vehicle, by the ids of [`Level`]. Nothing for one which isn't there.
    pub fn levels(&self, id: VehicleId) -> Vec<(u8, i32)> {
        self.read_numbers(id, |parts| {
            let has_steam = parts.body.diesel.steam.is_some();
            Level::ALL
                .iter()
                .filter(|level| has_steam || !STEAM_LEVELS.contains(&level.id()))
                .map(|level| (level.id(), level.get(parts)))
                .collect()
        })
    }

    /// What is switched in a vehicle, by the ids of [`Switched`].
    pub fn switched(&self, id: VehicleId) -> Vec<(u16, i32)> {
        self.read_numbers(id, |parts| {
            let has_steam = parts.body.diesel.steam.is_some();
            Switched::ALL
                .iter()
                .filter(|value| has_steam || !STEAM_SWITCHED.contains(&value.id()))
                .map(|value| (value.id(), value.get(parts)))
                .collect()
        })
    }

    /// Takes over levels of a vehicle another machine moves. Ids which aren't known are left out, and values out of all reason are
    /// cut. False: there is no such vehicle, or this machine moves it itself.
    pub fn show_levels(&mut self, id: VehicleId, values: &[(u8, i32)]) -> bool {
        let known = || {
            values
                .iter()
                .filter_map(|(id, sent)| Some((Level::of_id(*id)?, *sent)))
        };
        let told = self.write_numbers(id, |parts| {
            known().for_each(|(level, sent)| level.set(parts, sent))
        });
        if let Some(told) = told {
            self.hear_counts(id, told);
        }
        told.is_some()
    }

    /// The same with what is switched.
    pub fn show_switched(&mut self, id: VehicleId, values: &[(u16, i32)]) -> bool {
        let known = || {
            values
                .iter()
                .filter_map(|(id, sent)| Some((Switched::of_id(*id)?, *sent)))
        };
        self.write_numbers(id, |parts| {
            known().for_each(|(value, sent)| value.set(parts, sent))
        })
        .is_some()
    }

    /// Gives the counts of its sounds as they were told. None: it isn't shown here.
    fn write_numbers(&mut self, id: VehicleId, write: impl FnOnce(&mut PartsMut<'_>)) -> Option<Tally> {
        let Some(Some(vehicle)) = self.vehicles.get_mut(id.index()) else {
            return None;
        };
        let replica = vehicle.state.replica?;
        let tally = vehicle.tally;
        let written = self.fleet.with_turn(id, |turn| {
            let own = turn.own();
            let load = load_number(own.definition, own.state);
            let broken = broken_pantographs(&vehicle.state);
            let (steam, fireman) = steam_of(own.state);
            let mut parts = PartsMut {
                body: own.state,
                world: &mut vehicle.state,
                doors: replica.doors,
                load,
                driven: replica.driven,
                broken,
                heard: replica.heard,
                tally,
                steam,
                fireman,
            };
            write(&mut parts);
            let (steam, fireman) = (parts.steam, parts.fireman);
            let (heard, tally) = (parts.heard, parts.tally);
            let (shown, now, now_broken) = ((parts.doors, parts.driven), parts.load, parts.broken);
            let measures = &vehicle.stock.parts.pantographs;
            for (index, (arms, measures)) in vehicle
                .state
                .moves
                .pantographs
                .iter_mut()
                .zip(measures)
                .enumerate()
            {
                match (arms.is_broken(), now_broken & bit(index) != 0) {
                    (false, true) => arms.break_down(),
                    // repaired there
                    (true, false) => *arms = measures.folded(),
                    _ => {}
                }
            }
            if now != load {
                let kind = usize::try_from(now - 1)
                    .ok()
                    .and_then(|index| own.definition.fiz.load.accepted.get(index));
                own.state.load.kind = kind.cloned();
            }
            if let Some(own) = &mut own.state.diesel.steam {
                (own.readings, own.fireman) = (steam, fireman);
            }
            // the regulator and the reverser of a steam locomotive go with its controllers
            follow_controllers(own.definition, own.state);
            if let Some(motor) = &mut own.state.traction.induction {
                [motor.force_share, motor.switching_frequency] = heard.induction;
            }
            (shown, heard, tally)
        });
        let ((doors, driven), heard, tally) = written?;
        if let Some(replica) = &mut vehicle.state.replica {
            (replica.doors, replica.driven, replica.heard) = (doors, driven, heard);
        }
        Some(tally)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_keeps_its_value_on_the_way() {
        let scale = Level::BrakePipe.scale();
        assert_eq!(scale.write(4.9876), 4988);
        assert_eq!(scale.read(4988), 4.988);
        assert_eq!(scale.write(f64::NAN), 0);
        assert_eq!(scale.read(i32::MAX), 20.0);
        for level in Level::ALL {
            let Scale { per_unit, low, high } = level.scale();
            assert!(
                low < high && (high * per_unit).abs() < f64::from(i32::MAX),
                "{level:?}"
            );
            assert!((low * per_unit).abs() < f64::from(i32::MAX), "{level:?}");
        }
    }

    #[test]
    fn ids_are_known_again() {
        assert!(
            Level::ALL
                .iter()
                .all(|level| Level::of_id(level.id()) == Some(*level))
        );
        assert!(
            Switched::ALL
                .iter()
                .all(|value| Switched::of_id(value.id()) == Some(*value))
        );
        assert_eq!(Level::of_id(250), None);
        // what a message holds
        assert!(Level::ALL.len() <= 96 && Switched::ALL.len() <= 128);
        // these are on the way between versions of the program: never to be changed
        assert_eq!((Level::BrakePipe.id(), Level::Odometer.id()), (0, 59));
        assert_eq!((Switched::Battery.id(), Switched::Driven.id()), (0, 80));
        assert_eq!(Switched::BrokenPantographs.id(), 81);
        assert_eq!(Switched::Hunting.id(), 82);
        assert_eq!((Level::MotorMoment.id(), Level::RearCouplerCounts.id()), (60, 82));
        assert_eq!((Switched::LeftDoorMoves.id(), Switched::RadioFuse.id()), (83, 95));
        assert_eq!(Switched::EtcsCalls.id(), 96);
        assert_eq!((Level::BoilerPressure.id(), Level::CocksSteam.id()), (83, 95));
        assert_eq!((Switched::CylinderCocks.id(), Switched::Fireman.id()), (97, 105));
        assert_eq!(
            (Switched::TenderWater.id(), Switched::FireTemperature.id()),
            (106, 109)
        );
        assert_eq!(
            (Switched::WiperCutOffs.id(), Switched::WiperDrags.id()),
            (110, 113)
        );
    }

    #[test]
    fn only_what_changed_is_sent() {
        assert_eq!(
            changed(&[(0_u8, 1), (1, 2)], &[(0, 1), (1, 3), (2, 0)]),
            [(1, 3), (2, 0)]
        );
    }
}
