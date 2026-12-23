// SPDX-License-Identifier: MPL-2.0
//! The black box: a session in a file, in the format of the original, so that its tools read ours and we read theirs.
//!
//! - [`Record`] is what the file is made of, [`Recorder`] decides what is written and when, [`BlackBox`] joins it to a file
//!   written on a thread of its own;
//! - [`RecordReader`] gives the records one by one, [`Recording`] keeps them and answers for any moment.

mod cab;
mod file;
mod flags;
mod folder;
mod read;
mod record;
mod recorder;
mod recording;
mod session;
#[cfg(test)]
mod tests;
mod view;
mod wire;

pub use cab::{CabEdition, CabSample, ComputerReference};
pub use file::{BackgroundFile, State};
pub use flags::{
    CabDevices, CabFlags, CameraMode, CouplingFlags, DerailCause, DerailPhase, Driver, Engine, Lights,
    Movement, PassingFlags, SecurityFlags, StationKind, TrackKind,
};
pub use folder::{Keep, LocalTime, file_name, prune, scenery_stem};
pub use read::{Fault, Item, RecordReader};
pub use record::{
    Camera, Clock, Command, Coupling, Derailment, DriverChange, End, HEADER_SIZE, HornPoint, HornRequest,
    Info, Look, MAGIC, PlayerVehicle, RECORD_HEADER_SIZE, Record, Signal, SignalAspect, SignalPassed,
    Station, StopPoint, SwitchState, Timetable, TimetableRow, Track, VERSION, Vehicle, VehicleRemoved,
    VehicleState, encode_header,
};
pub use recorder::{
    CAB_INTERVAL, Coupled, Due, KEYFRAME_INTERVAL, LOOK_INTERVAL, Map, MapSignal, MapTrack, OffTrack, Passed,
    Player, Recorder, SeenAspect, SeenVehicle, Start, Surroundings, TimeOfDay, View, Visit,
};
pub use recording::Recording;
pub use session::{BlackBox, Limits};
pub use view::{Ways, stop_heading};
pub use wire::{SignalNo, VehicleNo};
