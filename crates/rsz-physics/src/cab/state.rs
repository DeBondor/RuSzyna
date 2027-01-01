// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h, physics/components/wipers.h, vehicle/odometerreading.h
//! The cabs: who drives, the horns, the radio, the mirrors, the wipers, the odometer.

use serde::{Deserialize, Serialize};

use crate::types::state_macro::state;
use crate::types::{CabActions, Horns};

/// The most wipers with a switch of their own (`Wipers::controlCount`).
pub const WIPER_SWITCHES: usize = 4;

/// The stroke of a wiper moved by the air of its valve, while the valve is held (`Wipers::Handle`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WiperStroke {
    /// None.
    #[default]
    None,
    /// Out.
    Out,
    /// Back.
    Back,
}

/// Where the state of the odometer comes from (`odometer::origin`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OdometerSource {
    /// Kept from an earlier session.
    Saved,
    /// The file a screen in Python kept it in.
    Legacy,
    /// The counter of the cab.
    Counter,
    /// Made up; the counter of the cab can still replace it.
    #[default]
    Guessed,
}

state! {
    /// A wiper (`Wipers::Arm`).
    pub struct WiperArm {
        /// Where it is: 0 parked, 1 at the far end.
        pub position: f64,
        /// It goes back.
        pub returning: bool,
        /// How long since it was last parked \[s\].
        pub out_timer: f64,
        /// How long since it was last at the far end \[s\].
        pub park_timer: f64,
        /// The position of the switch an electric wiper works by, taken in the park position.
        pub working_position: i32,
        /// The stroke by hand.
        pub handle: WiperStroke,
    }

    /// What a wiper did in the step (`WiperMotion`), for its sounds and the drops on the glass.
    pub struct WiperMotion {
        /// Went out.
        pub stroke_out: bool,
        /// Went back on its drive.
        pub stroke_back: bool,
        /// Stands at the far end.
        pub at_end: bool,
        /// Stands parked.
        pub parked: bool,
        /// A pneumatic one moved by its air.
        pub moved_by_air: bool,
    }

    /// The wipers (`Wipers`).
    pub struct WiperState {
        /// Each of them.
        pub arms: Vec<WiperArm>,
        /// What each of them did in the last step.
        pub motions: Vec<WiperMotion>,
        /// The position of the common switch; starts with the default of the definition.
        pub selector: i32,
        /// The positions of the switches of their own.
        pub selectors: [i32; WIPER_SWITCHES],
        /// The valve of a wiper is shut.
        pub cut_off: [bool; WIPER_SWITCHES],
        /// How far the knob of the reducer of a pneumatic wiper is open, 0 to 1.
        pub reducers: [f64; WIPER_SWITCHES] = [1.0; WIPER_SWITCHES],
        /// The lever of a wiper is held.
        pub handle_held: [bool; WIPER_SWITCHES],
        /// Where the lever of a wiper is dragged to, 0 parked to 1 at the far end, while somebody drags it.
        pub handle_dragged: [Option<f64>; WIPER_SWITCHES],
    }

    /// The distance the vehicle has run in its life (`odometer::reading`).
    pub struct Odometer {
        /// What it shows \[km\].
        pub km: f64,
        /// What it showed at the start of the session \[km\].
        pub start: f64,
        /// Where that came from.
        pub source: OdometerSource,
        /// The made up state a guessed one counts from \[km\].
        pub guess: f64,
        /// A cab shows it in this session.
        pub shown: bool,
    }

    /// The cabs of the vehicle and who is in them.
    pub struct CabState {
        /// The cab the vehicle is driven from: 1 the front one, -1 the rear one, 0 none (`CabActive`).
        pub active: i32,
        /// The cab with the crew: 1, -1 or 0 (`CabOccupied`).
        pub occupied: i32,
        /// The active cab of the train is here (`CabMaster`).
        pub master: bool,
        /// Activating a cab follows the crew by itself; starts with that of the definition (`AutomaticCabActivation`).
        pub automatic_activation: bool = true,
        /// What deactivating the cab does; starts with that of the definition (`InactiveCabFlag`).
        pub inactive_actions: CabActions,
        /// The pantographs are still to be seen to after a change of the cab (`InactiveCabPantsCheck`).
        pub inactive_pantographs_check: bool,
        /// Prepared for being hauled dead (`PulleeMode`).
        pub pullee_mode: bool,
        /// The horns blown (`WarningSignal`).
        pub horns: Horns,
        /// The horns the emergency brake blows (`EmergencyBrakeWarningSignal`).
        pub emergency_horns: Horns,
        /// The signal of departure at the doors (`DepartureSignal`).
        pub departure_signal: bool,
        /// The radio is switched on (`Radio`).
        pub radio: bool,
        /// The fuse of the radio is in (`RadioFuse`).
        pub radio_fuse: bool = true,
        /// The signalling of the braking of the last car (`Signalling`).
        pub brake_signalling: bool,
        /// The mirrors have to stay folded (`MirrorForbidden`).
        pub mirrors_forbidden: bool,
        /// The wipers.
        pub wipers: WiperState,
        /// The odometer.
        pub odometer: Odometer,
    }
}

impl Odometer {
    /// The vehicle ran so many metres, whichever way.
    pub fn run(&mut self, metres: f64) {
        self.km += metres.abs() / 1000.0;
    }

    /// Whether the vehicle has run in this session.
    pub fn moved(&self) -> bool {
        self.km != self.start
    }
}
