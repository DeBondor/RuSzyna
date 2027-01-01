// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp, vehicle/DynObj.h
//! The sounds a vehicle can have: their keys in the `.mmd`, how each is written, where it comes from and how far it is heard.

use serde::{Deserialize, Serialize};

use crate::sound::{Form, Placement};

/// The section a key belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Sounds,
    Internal,
}

/// Where a sound comes from when it doesn't say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum At {
    /// The middle of the vehicle on the rail.
    Origin,
    /// The middle of the vehicle, half way up.
    Middle,
    /// Both the couplers.
    Couplers,
    Doors,
    Speakers,
    Mirrors,
    Motors,
    AcMotors,
    Blowers,
    Bogies,
    Pantographs,
}

/// How a sound is given.
#[derive(Clone, Copy, Debug)]
pub(super) struct Slot {
    pub slot: SoundSlot,
    pub key: &'static str,
    pub section: Section,
    pub form: Form,
    pub placement: Placement,
    pub range: f32,
    pub at: At,
}

const fn form(multipart: bool, range: bool, amplitude: bool, frequency: bool) -> Form {
    Form {
        multipart,
        range,
        amplitude,
        frequency,
    }
}

const ONE: Form = form(false, false, false, false);
const ONE_R: Form = form(false, true, false, false);
const ONE_A: Form = form(false, false, true, false);
const ONE_F: Form = form(false, false, false, true);
const ONE_AF: Form = form(false, false, true, true);
const ONE_RA: Form = form(false, true, true, false);
const ONE_RAF: Form = form(false, true, true, true);
const PARTS_R: Form = form(true, true, false, false);

macro_rules! slots {
    ($( $(#[$meta:meta])* $slot:ident $section:ident $key:literal $form:ident $placement:ident $range:literal $at:ident; )*) => {
        /// A sound of a vehicle.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum SoundSlot { $( $(#[$meta])* $slot, )* }

        pub(super) static SLOTS: &[Slot] = &[ $( Slot {
            slot: SoundSlot::$slot,
            key: $key,
            section: Section::$section,
            form: $form,
            placement: Placement::$placement,
            range: $range,
            at: At::$at,
        }, )* ];
    };
}

slots! {
    /// The engine. Its volume and pitch go by its revolutions, but the volume of an electric one by revolutions and power.
    Engine Sounds "engine:" ONE_RAF Engine 50.0 Middle;
    /// The engine of a vehicle whose own one is not that of the sound.
    FakeEngine Sounds "fakeengine:" ONE Engine 50.0 Origin;
    /// The revolutions of the diesel engine rise.
    EngineRevving Sounds "dieselinc:" ONE_R Engine 50.0 Middle;
    /// The pump of the oil.
    OilPump Sounds "oilpump:" ONE Engine 50.0 Middle;
    /// The pump of the fuel.
    FuelPump Sounds "fuelpump:" ONE Engine 50.0 Middle;
    /// The pump of the cooling water.
    WaterPump Sounds "waterpump:" ONE Engine 50.0 Middle;
    /// The heater of the cooling water.
    WaterHeater Sounds "waterheater:" ONE Engine 50.0 Middle;
    /// The genset of a vehicle which has one besides the pantographs, by its revolutions [1/min].
    Genset Sounds "genset:" ONE_RAF Engine 50.0 Middle;
    /// The revolutions of the genset rise.
    GensetRevving Sounds "gensetinc:" ONE_R Engine 50.0 Middle;
    /// The genset starts.
    GensetIgnition Sounds "gensetignition:" ONE Engine 50.0 Middle;
    /// The genset stops.
    GensetShutdown Sounds "gensetshutdown:" ONE Engine 50.0 Middle;
    /// A motor.
    TractionMotor Sounds "tractionmotor:" ONE_RAF External 50.0 Motors;
    /// A motor, by the frequency of the inverter.
    TractionAcMotor Sounds "tractionacmotor:" ONE_RAF External 50.0 AcMotors;
    /// The blower of a motor.
    MotorBlower Sounds "motorblower:" ONE_RAF Engine 50.0 Blowers;
    /// The inverter.
    Inverter Sounds "inverter:" ONE_RAF Engine 50.0 Middle;
    /// The fans of the resistors, by the share of their highest revolutions.
    Ventilator Sounds "ventilator:" ONE_RAF Engine 50.0 Middle;
    /// The fan of the radiator of the main circuit.
    RadiatorFan Sounds "radiatorfan1:" ONE Engine 50.0 Middle;
    /// The fan of the radiator of the second circuit.
    RadiatorFanAuxiliary Sounds "radiatorfan2:" ONE Engine 50.0 Middle;
    /// The gears.
    Transmission Sounds "transmission:" ONE_R Engine 50.0 Middle;
    /// The blocks on the wheels, by the share of the top speed.
    BrakeFriction Sounds "brakesound:" ONE_AF External 100.0 Origin;
    /// The squeal of the brake.
    BrakeSqueal Sounds "brake:" ONE_RA External 100.0 Origin;
    /// The pressure in the brake cylinders rises.
    BrakeCylinderRise Sounds "brakecylinderinc:" ONE External 50.0 Origin;
    /// The pressure in the brake cylinders falls.
    BrakeCylinderFall Sounds "brakecylinderdec:" ONE External 50.0 Origin;
    /// The pressure of the electropneumatic brake rises.
    EpBrakeRise Sounds "epbrakeinc:" ONE External 50.0 Origin;
    /// The pressure of the electropneumatic brake falls.
    EpBrakeFall Sounds "epbrakedec:" ONE External 50.0 Origin;
    /// The emergency brake lets the air out.
    EmergencyBrake Sounds "emergencybrake:" ONE Engine 50.0 Origin;
    /// The accelerator of the brake lets the air out as the brake takes.
    BrakeAccelerator Sounds "brakeacc:" ONE External 50.0 Origin;
    /// The brake is let go.
    BrakeRelease Sounds "unbrake:" ONE_R External 50.0 Origin;
    /// The spring brake is put on.
    SpringBrakeOn Sounds "springbrake:" ONE External 50.0 Origin;
    /// The spring brake is let go.
    SpringBrakeOff Sounds "springbrakeoff:" ONE External 50.0 Origin;
    /// The vehicle runs off the rails.
    Derailment Sounds "derail:" ONE_R External 400.0 Origin;
    /// The squeal of a curve.
    Curve Sounds "curve:" ONE_R External 200.0 Origin;
    /// The low horn.
    Horn1 Sounds "horn1:" PARTS_R External 1000.0 Origin;
    /// The high horn.
    Horn2 Sounds "horn2:" PARTS_R External 1000.0 Origin;
    /// The third horn or whistle.
    Horn3 Sounds "horn3:" PARTS_R External 1000.0 Origin;
    /// A pantograph touches the line.
    PantographUp Sounds "pantographup:" ONE External 50.0 Pantographs;
    /// A pantograph leaves the line.
    PantographDown Sounds "pantographdown:" ONE External 50.0 Pantographs;
    /// An arc at a pantograph. Without it the simulator makes a crackle.
    PantographArc Sounds "pantographarc:" ONE External 250.0 Pantographs;
    /// The compressor.
    Compressor Sounds "compressor:" PARTS_R Engine 50.0 Middle;
    /// The compressor runs without pressing.
    CompressorIdle Sounds "compressoridle:" PARTS_R Engine 50.0 Middle;
    /// The compressor of the pantographs.
    SmallCompressor Sounds "small-compressor:" PARTS_R Engine 50.0 Middle;
    /// The converter.
    Converter Sounds "converter:" PARTS_R Engine 50.0 Middle;
    /// The fan of the braking resistors.
    BrakingResistorFan Sounds "brakingresistorventilator:" PARTS_R Engine 50.0 Middle;
    /// The heating of the train.
    Heater Sounds "heater:" ONE Engine 50.0 Middle;
    /// The battery is switched on.
    Battery Sounds "battery:" ONE Engine 50.0 Middle;
    /// The turbocharger.
    Turbo Sounds "turbo:" PARTS_R Engine 50.0 Middle;
    /// The signal of departure, from the loudspeakers over the doors.
    DepartureSignal Sounds "departuresignal:" PARTS_R General 25.0 Speakers;
    /// A door opens.
    DoorOpen Sounds "dooropen:" ONE General 50.0 Doors;
    /// A door closes.
    DoorClose Sounds "doorclose:" ONE General 50.0 Doors;
    /// A door is locked.
    DoorLock Sounds "doorlock:" ONE General 50.0 Doors;
    /// A door is unlocked.
    DoorUnlock Sounds "doorunlock:" ONE General 50.0 Doors;
    /// The step of a door comes out.
    DoorStepOpen Sounds "doorstepopen:" ONE General 50.0 Doors;
    /// The step of a door goes in.
    DoorStepClose Sounds "doorstepclose:" ONE General 50.0 Doors;
    /// A door is allowed to be opened.
    DoorPermit Sounds "doorpermit:" ONE General 50.0 Doors;
    /// A mirror unfolds.
    MirrorOpen Sounds "mirroropen:" ONE General 50.0 Mirrors;
    /// A mirror folds.
    MirrorClose Sounds "mirrorclose:" ONE General 50.0 Mirrors;
    /// The load is taken off. Heard from half the length of the vehicle.
    Unloading Sounds "unloading:" ONE General 50.0 Origin;
    /// The load is put on. Heard from half the length of the vehicle.
    Loading Sounds "loading:" ONE General 50.0 Origin;
    /// The sander.
    Sand Sounds "sand:" PARTS_R External 50.0 Origin;
    /// The valve which lets the brake go.
    Releaser Sounds "releaser:" PARTS_R External 50.0 Origin;
    /// The noise of the running wheels, by the share of the top speed.
    RunningNoise Sounds "outernoise:" ONE_AF External 200.0 Bogies;
    /// A flat place on a wheel.
    WheelFlat Sounds "wheelflat:" ONE_F External 200.0 Origin;
    /// The engine starts.
    EngineIgnition Internal "ignition:" ONE Engine 50.0 Middle;
    /// The engine stops.
    EngineShutdown Internal "shutdown:" ONE Engine 50.0 Middle;
    /// The clutch slips.
    ClutchSlip Internal "engageslippery:" ONE_AF Engine 50.0 Middle;
    /// The wipers leave their place.
    WiperFromPark Internal "wiperfrompark:" ONE Internal 50.0 Origin;
    /// The wipers go back to their place.
    WiperToPark Internal "wipertopark:" ONE Internal 50.0 Origin;
    /// The air moves a pneumatic wiper.
    WiperAir Internal "wiperair:" ONE Internal 50.0 Origin;
    /// The retarder.
    Retarder Internal "retarder:" ONE_AF Engine 50.0 Middle;
    /// The main switch closes.
    LineBreakerClose Internal "linebreakerclose:" ONE Engine 50.0 Origin;
    /// The main switch opens.
    LineBreakerOpen Internal "linebreakeropen:" ONE Engine 50.0 Origin;
    /// A contactor of the main circuit works.
    MotorRelay Internal "relay:" ONE Engine 50.0 Middle;
    /// A contactor of the shunts works.
    MotorShuntField Internal "shuntfield:" ONE Engine 50.0 Middle;
    /// The last resistor is switched out.
    MotorWithoutResistors Internal "wejscie_na_bezoporow:" ONE Engine 50.0 Middle;
    /// The motors are switched to parallel.
    MotorParallel Internal "wejscie_na_drugi_uklad:" ONE Engine 50.0 Middle;
    /// The relay of the direction goes to forward.
    DirectionRelayForward Internal "directionrelay_d:" ONE Engine 50.0 Origin;
    /// The relay of the direction goes to backward.
    DirectionRelayBackward Internal "directionrelay_r:" ONE Engine 50.0 Origin;
    /// The relay of the direction goes to neutral.
    DirectionRelayNeutral Internal "directionrelay_n:" ONE Engine 50.0 Origin;
    /// A pneumatic switch works.
    PneumaticRelay Internal "pneumaticrelay:" ONE External 50.0 Origin;
    /// The wheels slip or slide, by the share of the top speed.
    WheelSlip Internal "slipperysound:" ONE_A External 100.0 Origin;
    /// The vehicle starts with a jolt.
    StartJolt Internal "startjolt:" ONE General 50.0 Origin;
    /// The couplers are put together.
    CouplerAttach Internal "couplerattach:" ONE External 50.0 Couplers;
    /// The couplers are taken apart.
    CouplerDetach Internal "couplerdetach:" ONE External 50.0 Couplers;
    /// The hoses of the brake pipe are put together.
    BrakeHoseAttach Internal "brakehoseattach:" ONE External 50.0 Couplers;
    /// The hoses of the brake pipe are taken apart.
    BrakeHoseDetach Internal "brakehosedetach:" ONE External 50.0 Couplers;
    /// The hoses of the main pipe are put together.
    MainHoseAttach Internal "mainhoseattach:" ONE External 50.0 Couplers;
    /// The hoses of the main pipe are taken apart.
    MainHoseDetach Internal "mainhosedetach:" ONE External 50.0 Couplers;
    /// The cables of the control are put together.
    ControlAttach Internal "controlattach:" ONE External 50.0 Couplers;
    /// The cables of the control are taken apart.
    ControlDetach Internal "controldetach:" ONE External 50.0 Couplers;
    /// The gangways are put together.
    GangwayAttach Internal "gangwayattach:" ONE External 50.0 Couplers;
    /// The gangways are taken apart.
    GangwayDetach Internal "gangwaydetach:" ONE External 50.0 Couplers;
    /// The heating of the train is put together.
    HeatingAttach Internal "heatingattach:" ONE External 50.0 Couplers;
    /// The heating of the train is taken apart.
    HeatingDetach Internal "heatingdetach:" ONE External 50.0 Couplers;
    /// The couplers are pulled tight.
    CouplerStretch Internal "couplerstretch:" ONE External 50.0 Couplers;
    /// The couplers are pulled tight with force.
    CouplerStretchLoud Internal "couplerstretch_loud:" ONE External 50.0 Couplers;
    /// The buffers meet.
    BufferClash Internal "bufferclamp:" ONE External 50.0 Couplers;
    /// The buffers meet with force.
    BufferClashLoud Internal "bufferclamp_loud:" ONE External 50.0 Couplers;
    /// An adapter is put on a coupler.
    CouplerAdapterAttach Internal "coupleradapterattach:" ONE External 50.0 Couplers;
    /// An adapter is taken off a coupler.
    CouplerAdapterDetach Internal "coupleradapterremove:" ONE External 50.0 Couplers;
    // those of a steam locomotive are ours: the original has none
    /// A beat of its exhaust, by how sharp it is.
    SteamBeat Sounds "steambeat:" ONE_RA External 200.0 Middle;
    /// The steam out of its blast pipe.
    SteamBlast Sounds "steamblast:" ONE_RA External 100.0 Middle;
    /// Its safety valves blow off.
    SteamSafetyValves Sounds "steamsafetyvalves:" ONE_RA External 200.0 Middle;
    /// Its blower.
    SteamBlower Sounds "steamblower:" ONE_RA External 50.0 Middle;
    /// Its cylinder cocks let steam and water out.
    SteamCocks Sounds "steamcocks:" ONE_RA External 100.0 Middle;
    /// Its injectors feed the boiler.
    SteamInjectors Sounds "steaminjectors:" ONE_RA External 50.0 Middle;
}

impl SoundSlot {
    /// All of them.
    pub fn all() -> impl Iterator<Item = Self> {
        SLOTS.iter().map(|slot| slot.slot)
    }

    /// Its key in the `.mmd`, with the colon.
    pub fn key(self) -> &'static str {
        self.slot().key
    }

    pub(super) fn slot(self) -> &'static Slot {
        // the table has a line for each, in their order
        SLOTS.iter().find(|slot| slot.slot == self).unwrap_or(&SLOTS[0])
    }
}

/// The sound with that key in that section.
pub(super) fn by_key(section: Section, key: &str) -> Option<&'static Slot> {
    // the original takes this one without its colon too
    let key = if key == "radiatorfan2" {
        "radiatorfan2:"
    } else {
        key
    };
    SLOTS
        .iter()
        .find(|slot| slot.section == section && slot.key == key)
}
