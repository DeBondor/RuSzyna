// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/blackbox.h, docs/blackbox_doc.md
//! The codes and the bits of the records.

use super::wire::{bits, codes};

codes! {
    /// Who drives a vehicle.
    Driver {
        /// Nobody.
        None = 0,
        /// A person.
        Human = 1,
        /// The computer.
        Computer = 2,
    }
    /// Whether a record of the map is a plain track or a way of a switch.
    TrackKind {
        /// A plain track.
        Plain = 0,
        /// One of the two ways of a switch.
        SwitchWay = 1,
    }
    /// What the driver of the train goes by: the lights the train is to show depend on it.
    Movement {
        /// No driver, or standing by.
        Idle = 0,
        /// A train run.
        Train = 1,
        /// Shunting.
        Shunting = 2,
    }
    /// What drives the vehicle whose motors the cab drives.
    Engine {
        /// Nothing of its own.
        None = 0,
        /// Electric, series motors.
        Electric = 1,
        /// Electric, induction motors.
        ElectricInduction = 2,
        /// A diesel engine with a mechanical or a hydraulic transmission.
        Diesel = 3,
        /// A diesel-electric one.
        DieselElectric = 4,
        /// Steam.
        Steam = 5,
    }
    /// What a train did at a station of its timetable.
    StationKind {
        /// It stopped at the stop point of a stop.
        Stopped = 1,
        /// It passed a station where the timetable has no stop.
        Passed = 2,
        /// It left the stop point of a stop behind before it was time to go: without stopping, or leaving too early.
        Missed = 3,
        /// It was still at the stop point when it was time to go.
        Ready = 4,
    }
    /// Where the player looks from.
    CameraMode {
        /// From the cab.
        Cab = 0,
        /// One of the views of the train from outside.
        External = 1,
        /// The free camera.
        Free = 2,
        /// The camera for finding faults.
        Debug = 3,
    }
    /// What put a vehicle off the rails, as the motion off the track knows it. The finer reason is beside it.
    DerailCause {
        /// The flange climbed the rail.
        FlangeClimbed = 1,
        /// It overturned in a curve.
        Overturned = 2,
        /// The end of the track.
        EndOfTrack = 3,
        /// The coupling of a vehicle off the track pulled it off.
        PulledOff = 4,
        /// A collision.
        Collision = 5,
    }
    /// How far a derailment has got.
    DerailPhase {
        /// The vehicle left the track.
        LeftTrack = 0,
        /// It came to rest off it.
        AtRest = 1,
        /// It derailed, by any model: written as it happens.
        Derailed = 2,
    }
}

bits! {
    /// The state of the cab.
    CabFlags(u8) {
        /// The player is in the cab, not looking around outside.
        IN_CAB = 0x01;
        /// The train is started, so what the computer would do is worked out.
        COMPUTER_VALID = 0x02;
        /// The vigilance device or the cab signalling blinks.
        ALERTER_BLINKING = 0x04;
        /// One of them beeps.
        ALERTER_BEEPING = 0x08;
        /// The wheels slip.
        WHEEL_SLIP = 0x10;
        /// Radio-stop was received.
        RADIO_STOP = 0x20;
        /// The alarm chain was pulled.
        ALARM_CHAIN = 0x40;
    }
    /// What is switched on in the player's train.
    CabDevices(u32) {
        /// The battery.
        BATTERY = 0x0001;
        /// The main breaker is closed.
        MAIN_BREAKER = 0x0002;
        /// The front pantograph is up.
        PANTOGRAPH_FRONT = 0x0004;
        /// The rear pantograph is up.
        PANTOGRAPH_REAR = 0x0008;
        /// The converter.
        CONVERTER = 0x0010;
        /// The compressor.
        COMPRESSOR = 0x0020;
        /// The line contactors: the motors are connected.
        LINE_CONTACTORS = 0x0040;
        /// The overload relay tripped.
        OVERLOAD_RELAY = 0x0080;
        /// Sanding.
        SANDING = 0x0100;
        /// The horn.
        HORN = 0x0200;
        /// The left doors are open. Left and right are those of the vehicle, seen from its front.
        DOORS_LEFT = 0x0400;
        /// The right doors are open.
        DOORS_RIGHT = 0x0800;
        /// The radio.
        RADIO = 0x1000;
        /// The heating of the train.
        HEATING = 0x2000;
        /// The spring brake is applied.
        SPRING_BRAKE = 0x4000;
        /// The shunting mode.
        SHUNT_MODE = 0x8000;
        /// The departure signal sounds.
        DEPARTURE_SIGNAL = 0x0001_0000;
        /// The left doors may be opened.
        DOOR_PERMIT_LEFT = 0x0002_0000;
        /// The right doors may be opened.
        DOOR_PERMIT_RIGHT = 0x0004_0000;
        /// The steps come out with the doors.
        DOOR_STEP = 0x0008_0000;
        /// The doors lock above a speed.
        DOOR_LOCK = 0x0010_0000;
        /// The doors are locked now.
        DOORS_LOCKED = 0x0020_0000;
        /// The brakes of the vehicle are being released.
        BRAKE_RELEASER = 0x0040_0000;
        /// The fuel pump.
        FUEL_PUMP = 0x0080_0000;
        /// The oil pump.
        OIL_PUMP = 0x0100_0000;
        /// The fans of the traction motors.
        MOTOR_BLOWERS = 0x0200_0000;
        /// The diesel engine is too hot.
        ENGINE_HOT = 0x0400_0000;
        /// The cruise control holds a speed.
        SPEED_CONTROL = 0x0800_0000;
    }
    /// The train protection: the vigilance device and the cab signalling.
    SecurityFlags(u8) {
        /// The lamp of the vigilance device blinks: the driver has to acknowledge.
        VIGILANCE = 0x01;
        /// The lamp of the cab signalling blinks: a magnet was passed.
        CAB_SIGNAL = 0x02;
        /// The vigilance device beeps.
        VIGILANCE_BEEPING = 0x04;
        /// The cab signalling beeps.
        CAB_SIGNAL_BEEPING = 0x08;
        /// Not acknowledged in time: the train is braked.
        BRAKING = 0x10;
    }
    /// How a signal was passed.
    PassingFlags(u8) {
        /// A signal for shunting.
        SHUNT = 0x01;
        /// It showed stop.
        AT_STOP = 0x02;
        /// The stop of an automatic block signal, which may be passed slowly.
        AUTOMATIC_BLOCK = 0x04;
    }
    /// The lights at an end of a train.
    Lights(u16) {
        /// The left headlight.
        HEADLIGHT_LEFT = 0x001;
        /// The left red marker.
        RED_MARKER_LEFT = 0x002;
        /// The upper headlight.
        HEADLIGHT_UPPER = 0x004;
        /// The right headlight.
        HEADLIGHT_RIGHT = 0x010;
        /// The right red marker.
        RED_MARKER_RIGHT = 0x020;
        /// The boards at the rear end.
        REAR_END_SIGNALS = 0x040;
        /// The left auxiliary light.
        AUXILIARY_LEFT = 0x080;
        /// The right auxiliary light.
        AUXILIARY_RIGHT = 0x100;
        /// The left high beam.
        HIGH_BEAM_LEFT = 0x200;
        /// The right high beam.
        HIGH_BEAM_RIGHT = 0x400;
    }
    /// What is coupled between two vehicles.
    CouplingFlags(u8) {
        /// The coupler itself.
        COUPLER = 0x01;
        /// The brake pipe.
        BRAKE_PIPE = 0x02;
        /// The control of a multiple unit.
        CONTROL = 0x04;
        /// The high voltage.
        HIGH_VOLTAGE = 0x08;
        /// The gangway.
        GANGWAY = 0x10;
        /// The main reservoir pipe.
        MAIN_PIPE = 0x20;
        /// The heating of the train.
        HEATING = 0x40;
        /// Not to be undone in shunting: between the cars of a unit.
        PERMANENT = 0x80;
    }
}
