// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/blackboxrecorder.cpp (write_map, write_stop_points)
//! What the simulation gives to the [`Recorder`](super::Recorder): plain values, by the ids of the simulation.

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{MemCellId, TrackId, VehicleId};
use rsz_dynamics::derailment::Notice;

use super::cab::CabSample;
use super::flags::{CameraMode, CouplingFlags, DerailCause, Driver, PassingFlags, StationKind};
use super::record::{HornPoint, StopPoint, Timetable};

/// What is known when the recording begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Start {
    /// The file of the scenario, by its name alone: a path could tell the name of the user of the computer, so its folders
    /// are left out.
    pub scenery: String,
    /// The vehicle the player begins in, `ghostview` for none.
    pub vehicle: String,
    /// The version of the program.
    pub version: String,
}

/// The time of day in the simulation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TimeOfDay {
    /// The year.
    pub year: u16,
    /// The day of the year, 1 to 366.
    pub year_day: u16,
    /// The second of the day.
    pub second: f64,
}

/// A rail track for the map. Half as many points as the track is drawn with are enough.
#[derive(Clone, Debug, PartialEq)]
pub struct MapTrack {
    /// Which one.
    pub track: TrackId,
    /// Its name, may be empty.
    pub name: String,
    /// The points along it; for a switch, the points along each of its two ways, by the position they are taken in.
    pub ways: Ways,
}

/// The points of a track.
#[derive(Clone, Debug, PartialEq)]
pub enum Ways {
    /// A plain track.
    Plain(Vec<Vec3>),
    /// A switch.
    Switch([Vec<Vec3>; 2]),
}

/// A signal for the map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapSignal {
    /// The memory cell which tells what it shows.
    pub cell: MemCellId,
    /// The name, without what the memory cell adds to it.
    pub name: String,
    /// Where it is.
    pub position: DVec3,
}

/// The map of the scenery. The numbers of the points are given when they are written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Map {
    /// The rail tracks.
    pub tracks: Vec<MapTrack>,
    /// The signals.
    pub signals: Vec<MapSignal>,
    /// The stop points of passenger trains (W4). For the heading see [`stop_heading`].
    pub stop_points: Vec<StopPoint>,
    /// The places where the horn is asked for (W6).
    pub horn_points: Vec<HornPoint>,
}

/// The heading of the trains a stop point is for, from the places where the tracks have its event: each with the heading of
/// the trains which read it there. Nothing if it is on no track, or on tracks of both ways.
pub fn stop_heading(places: &[(DVec3, f32)], stop: DVec3) -> Option<f32> {
    let mut here = places.iter().filter(|(place, _)| place.distance(stop) <= 0.5);
    let (_, first) = here.next()?;
    let apart = |heading: f32| {
        let turn = (heading - first).rem_euclid(std::f32::consts::TAU);
        turn.min(std::f32::consts::TAU - turn)
    };
    here.all(|(_, heading)| apart(*heading) <= 0.5).then_some(*first)
}

/// What a coupler holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coupled {
    /// The vehicle at the other end.
    pub other: VehicleId,
    /// Its coupler: 0 the front one, 1 the rear one.
    pub other_side: u8,
    /// What is coupled.
    pub flags: CouplingFlags,
}

/// The motion of a vehicle off the track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OffTrack {
    /// It came to rest.
    pub at_rest: bool,
    /// What put it there.
    pub cause: DerailCause,
    /// From the axis of the track \[m\], to the left of its front positive.
    pub offset: f32,
    /// The roll of the body \[rad\], to the left positive.
    pub roll: f32,
    /// The way on the ground \[m\].
    pub travelled: f32,
    /// On its side.
    pub lying: bool,
}

/// A vehicle as it is now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenVehicle<'a> {
    /// Which one.
    pub id: VehicleId,
    /// Its name.
    pub name: &'a str,
    /// Its type.
    pub kind: &'a str,
    /// The number of the train of its driver, empty for none.
    pub train: &'a str,
    /// The length \[m\].
    pub length: f32,
    /// The width \[m\].
    pub width: f32,
    /// 1 rail, 2 road.
    pub category: u8,
    /// Where it is.
    pub position: DVec3,
    /// The heading of its front \[rad\], from +z towards +x.
    pub heading: f32,
    /// The speed \[km/h\], positive along its front.
    pub speed_kmh: f32,
    /// Who drives it.
    pub driver: Driver,
    /// What its couplers hold, the front one first.
    pub couplers: [Option<Coupled>; 2],
    /// Where its couplers are.
    pub coupler_positions: [DVec3; 2],
    /// Its derailment, while it is off the rails, and whether it overturned.
    pub derailed: Option<(&'a Notice, bool)>,
    /// Its motion off the track, if it has left it.
    pub off_track: Option<OffTrack>,
}

/// What a signal tells now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenAspect<'a> {
    /// The memory cell of the signal.
    pub cell: MemCellId,
    /// Its first number: the speed at the signal.
    pub speed: f32,
    /// Its second number: the speed at the next one.
    pub next_speed: f32,
    /// Its text.
    pub command: &'a str,
}

/// Where the player is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Player {
    /// The vehicle.
    pub vehicle: Option<VehicleId>,
    /// In the cab, not outside.
    pub in_cab: bool,
    /// The cab: 1 the front one, -1 the rear one, 0 none.
    pub cab: i8,
}

/// All a look around takes in.
#[derive(Clone, Copy, Debug)]
pub struct Surroundings<'a> {
    /// The time of day.
    pub time: TimeOfDay,
    /// The player.
    pub player: Player,
    /// The timetable of the player's train, if it has one. Its time and vehicle are filled in by the recorder.
    pub timetable: Option<&'a Timetable>,
    /// Every vehicle on the scenery.
    pub vehicles: &'a [SeenVehicle<'a>],
    /// The way each switch is set to.
    pub switches: &'a [(TrackId, u8)],
    /// What each signal tells.
    pub signals: &'a [SeenAspect<'a>],
}

/// Where the player looks from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// How.
    pub mode: CameraMode,
    /// Which of the views from outside, see [`Camera::view`](super::Camera::view).
    pub view: u8,
    /// The vehicle the camera goes with.
    pub vehicle: Option<VehicleId>,
    /// Where it is.
    pub position: DVec3,
    /// Where it looks \[rad\], as the heading of a vehicle.
    pub heading: f32,
    /// And how far up \[rad\].
    pub pitch: f32,
}

/// A signal which was passed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Passed<'a> {
    /// The memory cell the aspect was read from, if it is one.
    pub cell: Option<MemCellId>,
    /// The name of the event which tells the aspect.
    pub event: &'a str,
    /// Where the signal is.
    pub position: DVec3,
    /// The speeds it showed when it was passed, at it and at the next one \[km/h\].
    pub speeds: [f32; 2],
    /// The speed of the train \[km/h\].
    pub train_speed_kmh: f32,
    /// How far past it the train had got \[m\].
    pub overrun: f32,
    /// How it was passed.
    pub flags: PassingFlags,
}

/// A train at a station of its timetable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Visit<'a> {
    /// What it did.
    pub kind: StationKind,
    /// The row of the timetable, from 1.
    pub row: u16,
    /// The station.
    pub station: &'a str,
    /// Where the stop point is.
    pub position: DVec3,
    /// The head of the train before the stop point \[m\], below 0 past it.
    pub distance: f32,
    /// How far before it the head was to stop \[m\].
    pub stop_at: f32,
    /// The length of the train \[m\].
    pub train_length: f32,
    /// The platform, see [`StopPoint::platform`].
    pub platform: f32,
    /// The arrival by the timetable, minutes of the day.
    pub arrival: Option<f32>,
    /// The departure.
    pub departure: Option<f32>,
}

/// What a [`Recorder`](super::Recorder) wants to be given now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Due {
    /// A sample of the player's train, if the player is in one: [`Recorder::cab`](super::Recorder::cab).
    pub cab: bool,
    /// Where the player looks from: [`Recorder::camera`](super::Recorder::camera).
    pub camera: bool,
    /// A look around: [`Recorder::look`](super::Recorder::look).
    pub look: bool,
}

/// So that a caller needs no number of a recording to make a sample.
impl Default for CabSample {
    fn default() -> Self {
        Self::new(0.0, super::VehicleNo::MIN)
    }
}
