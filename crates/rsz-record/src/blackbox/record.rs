// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/blackbox.h, vehicle/blackbox.cpp, docs/blackbox_doc.md
//! The records a black box is made of.

use rsz_core::glam::{DVec3, Vec3};
use rsz_dynamics::derailment::Reason;
use serde::{Deserialize, Serialize};

use super::cab::CabSample;
use super::flags::{
    CameraMode, CouplingFlags, DerailCause, DerailPhase, Driver, PassingFlags, StationKind, TrackKind,
};
use super::wire::{Bytes, SignalNo, VehicleNo, Wire, wire};

/// How a file begins.
pub const MAGIC: [u8; 8] = *b"EU07BBX\0";
/// The version of the format.
pub const VERSION: u16 = 1;
/// The bytes before the first record: the magic, the version and two bytes which are kept free.
pub const HEADER_SIZE: usize = 12;
/// The bytes before the content of a record: its kind and its length.
pub const RECORD_HEADER_SIZE: usize = 5;

wire! {
    /// What was recorded. Once, first.
    Info {
        /// The file of the scenario.
        scenery: String,
        /// The local time the recording began, `YYYY-MM-DDTHH:MM:SS`.
        started: String,
        /// The year in the simulation.
        year: u16,
        /// The day of that year, 1 to 366.
        year_day: u16,
        /// The second of that day.
        second_of_day: f64,
        /// The vehicle the player was to begin in, `ghostview` for none.
        start_vehicle: String,
        /// The version of the simulator.
        version: String,
        /// Seconds between the samples of the player's train.
        cab_interval: f32,
        /// Seconds between the looks at the other vehicles.
        look_interval: f32,
        /// Seconds between the looks which list all vehicles.
        keyframe_interval: f32,
    }
    /// The map: a rail track, or one of the two ways of a switch, which share the number.
    Track {
        /// The number.
        number: u32,
        /// The name, may be empty.
        name: String,
        /// What it is.
        kind: TrackKind,
        /// The position of the switch this way is taken in.
        way: u8,
        /// 1 for rails.
        category: u8,
        /// Points along it.
        points: Vec<Vec3>,
    }
    /// The map: a signal.
    Signal {
        /// The number.
        number: SignalNo,
        /// The name.
        name: String,
        /// Where it is.
        position: DVec3,
    }
    /// The map: a place where the trains are told to sound the horn (W6).
    HornPoint {
        /// The number.
        number: u32,
        /// The name of the event.
        name: String,
        /// Where it is.
        position: DVec3,
        /// How long the horn is to sound \[s\].
        duration: f32,
        /// The tone, bits: 1 low, 2 high.
        tone: f32,
    }
    /// A vehicle, before it appears in any other record.
    Vehicle {
        /// Its number.
        number: VehicleNo,
        /// Its name.
        name: String,
        /// Its type.
        kind: String,
        /// The number of its train, if it leads one with a timetable.
        train: String,
        /// The length \[m\].
        length: f32,
        /// The width \[m\].
        width: f32,
        /// 1 rail, 2 road.
        category: u8,
    }
    /// A vehicle is gone.
    VehicleRemoved {
        /// When.
        time: f64,
        /// Which.
        vehicle: VehicleNo,
    }
    /// A vehicle in a look around.
    VehicleState {
        /// Which.
        vehicle: VehicleNo,
        /// Where.
        position: Vec3,
        /// The heading of its front \[rad\], from +z towards +x.
        heading: f32,
        /// The speed \[km/h\], positive along its front.
        speed_kmh: f32,
        /// Who drives it.
        driver: Driver,
    }
    /// A look around: the vehicles which moved, changed speed or got another driver, or all of them.
    Look {
        /// When.
        time: f64,
        /// All vehicles are listed, so that a reader may begin here.
        keyframe: bool,
        /// The vehicles.
        vehicles: Vec<VehicleState>,
    }
    /// The position of a switch, at the beginning and when it changed.
    SwitchState {
        /// When.
        time: f64,
        /// The number of the track.
        track: u32,
        /// The way which is set.
        way: u8,
    }
    /// What a signal tells, at the beginning and when it changed.
    SignalAspect {
        /// When.
        time: f64,
        /// Which.
        signal: SignalNo,
        /// The speed at the signal \[km/h\]: 0 stop, -1 no limit.
        speed: f32,
        /// The speed at the next one \[km/h\].
        next_speed: f32,
        /// The command of its memory cell, as `SetVelocity`.
        command: String,
    }
    /// A station of a timetable.
    TimetableRow {
        /// The name.
        station: String,
        /// The kilometre.
        km: f32,
        /// The highest speed before it \[km/h\].
        limit_kmh: Option<f32>,
        /// The arrival, minutes of the day.
        arrival: Option<f32>,
        /// The departure.
        departure: Option<f32>,
        /// A technical stop.
        technical: bool,
    }
    /// The timetable of the player's train.
    Timetable {
        /// When it was got.
        time: f64,
        /// The vehicle the player was in.
        vehicle: VehicleNo,
        /// The number of the train.
        train: String,
        /// Its category.
        category: String,
        /// Where from.
        from: String,
        /// Where to.
        to: String,
        /// The highest speed of the train \[km/h\].
        limit_kmh: Option<f32>,
        /// The stations, numbered from 1 by the records of stations.
        rows: Vec<TimetableRow>,
    }
    /// A train at a station of its timetable.
    Station {
        /// When.
        time: f64,
        /// The vehicle which leads the train.
        vehicle: VehicleNo,
        /// What the train did.
        kind: StationKind,
        /// The row of the timetable, from 1.
        row: u16,
        /// The name.
        station: String,
        /// Where the stop point is.
        position: DVec3,
        /// How far the head is before the stop point \[m\], below 0 past it.
        distance: f32,
        /// How far before it the head was to stop \[m\].
        stop_at: f32,
        /// The length of the train \[m\].
        train_length: f32,
        /// Above 0 the length of the platform, below 0 the stop is for trains shorter than that, 0 not known.
        platform: f32,
        /// The arrival by the timetable, minutes of the day.
        arrival: Option<f32>,
        /// The departure.
        departure: Option<f32>,
    }
    /// Where the player looks from.
    Camera {
        /// When.
        time: f64,
        /// How.
        mode: CameraMode,
        /// Which of the views from outside: 0 the front, 1 the rear, 2 a bogie, 3 driving by, 4 around a vehicle, 5 shunting,
        /// 6 a coupling, 7 beside the track.
        view: u8,
        /// The vehicle the camera goes with.
        vehicle: Option<VehicleNo>,
        /// Where it is.
        position: DVec3,
        /// Where it looks \[rad\], as the heading of a vehicle.
        heading: f32,
        /// And how far up \[rad\].
        pitch: f32,
    }
    /// A command of the player: a control pressed or let go.
    Command {
        /// When.
        time: f64,
        /// The vehicle, none for a command to the whole simulation.
        vehicle: Option<VehicleNo>,
        /// Pressed, not let go.
        pressed: bool,
        /// The first parameter.
        first: f64,
        /// The second one.
        second: f64,
        /// The name, as in `eu07_input-keyboard.ini`.
        name: String,
    }
    /// A person or the computer took over.
    DriverChange {
        /// When.
        time: f64,
        /// Which vehicle.
        vehicle: VehicleNo,
        /// Who drives now.
        driver: Driver,
    }
    /// A train passed a signal.
    SignalPassed {
        /// When it was noticed.
        time: f64,
        /// The vehicle which leads the train.
        vehicle: VehicleNo,
        /// The signal, none if it isn't on the map.
        signal: Option<SignalNo>,
        /// The event which tells what it shows.
        event: String,
        /// Where the signal is.
        position: DVec3,
        /// The speed at the signal when it was passed \[km/h\]: 0 stop, -1 no limit.
        speed: f32,
        /// The speed at the next one \[km/h\].
        next_speed: f32,
        /// The speed of the train \[km/h\].
        train_speed_kmh: f32,
        /// How far past the signal the train had got \[m\].
        overrun: f32,
        /// How it was passed.
        flags: PassingFlags,
    }
    /// The player went to another vehicle or cab, or out of it.
    PlayerVehicle {
        /// When.
        time: f64,
        /// The vehicle.
        vehicle: Option<VehicleNo>,
        /// In the cab, not outside.
        in_cab: bool,
        /// The cab: 1 the front one, -1 the rear one, 0 none.
        cab: i8,
    }
    /// The time of day, every second.
    Clock {
        /// The time of the recording.
        time: f64,
        /// The year.
        year: u16,
        /// The day of the year, 1 to 366.
        year_day: u16,
        /// The second of the day.
        second_of_day: f64,
    }
    /// A train was told to sound the horn.
    HornRequest {
        /// When.
        time: f64,
        /// The vehicle which leads the train.
        vehicle: VehicleNo,
        /// How long \[s\].
        duration: f32,
        /// The tone, bits: 1 low, 2 high.
        tone: f32,
        /// Where.
        position: DVec3,
    }
    /// A coupler: what is coupled at the beginning, then each change.
    Coupling {
        /// When.
        time: f64,
        /// The vehicle.
        vehicle: VehicleNo,
        /// Its coupler: 0 the front one, 1 the rear one.
        side: u8,
        /// The vehicle coupled to it now.
        other: Option<VehicleNo>,
        /// The coupler of that one.
        other_side: u8,
        /// What is coupled now.
        flags: CouplingFlags,
        /// What was before.
        previous_flags: CouplingFlags,
        /// The vehicle coupled before.
        previous_other: Option<VehicleNo>,
        /// Where the coupler is.
        position: DVec3,
    }
    /// The end of the recording. A file without it was cut short.
    End {
        /// When.
        time: f64,
    }
}

/// The map: a stop point of a passenger train (W4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StopPoint {
    /// The number.
    pub number: u32,
    /// The station, as the scenery names it; what follows a `#` tells the stop points of one station apart.
    pub station: String,
    /// Where it is.
    pub position: DVec3,
    /// Below 0 the head stops that many metres before it, above 0 the middle of the train.
    pub stop_at: f32,
    /// Above 0 the length of the platform, below 0 the stop is for trains shorter than that, 0 not known.
    pub platform: f32,
    /// The heading of the trains it is for \[rad\], if that is known.
    pub heading: Option<f32>,
}

impl Wire for StopPoint {
    const LEAST: usize = 37;
    fn put(&self, out: &mut Vec<u8>) {
        self.number.put(out);
        self.station.put(out);
        self.position.put(out);
        self.stop_at.put(out);
        self.platform.put(out);
        self.heading.unwrap_or(f32::NAN).put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        Some(Self {
            number: u32::take(bytes)?,
            station: String::take(bytes)?,
            position: DVec3::take(bytes)?,
            stop_at: f32::take(bytes)?,
            platform: f32::take(bytes)?,
            // came later: an older recording ends before it
            heading: f32::take(bytes).filter(|heading| !heading.is_nan()),
        })
    }
}

/// A vehicle derails, leaves the track, or comes to rest off it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Derailment {
    /// When.
    pub time: f64,
    /// Which vehicle.
    pub vehicle: VehicleNo,
    /// How far it has got.
    pub phase: DerailPhase,
    /// What did it, roughly.
    pub cause: DerailCause,
    /// Where the vehicle is.
    pub position: DVec3,
    /// The heading of its front \[rad\].
    pub heading: f32,
    /// The speed \[km/h\], positive along its front.
    pub speed_kmh: f32,
    /// How far it is from the axis of the track \[m\], to the left of its front positive.
    pub offset: f32,
    /// The roll of its body \[rad\], to the left positive.
    pub roll: f32,
    /// How far it went on the ground \[m\].
    pub travelled: f32,
    /// On its side.
    pub lying: bool,
    /// The code of what did it, finer, 0 when it isn't known: see [`Derailment::reason`].
    pub reason_code: u8,
    /// The track it derailed on, empty for one without a name.
    pub track: String,
}

impl Derailment {
    /// What did it, if the code is known.
    pub fn reason(&self) -> Option<Reason> {
        Reason::from_code(self.reason_code).filter(|reason| *reason != Reason::None)
    }
}

impl Wire for Derailment {
    const LEAST: usize = 59;
    fn put(&self, out: &mut Vec<u8>) {
        self.time.put(out);
        self.vehicle.put(out);
        self.phase.put(out);
        self.cause.put(out);
        self.position.put(out);
        for value in [
            self.heading,
            self.speed_kmh,
            self.offset,
            self.roll,
            self.travelled,
        ] {
            value.put(out);
        }
        self.lying.put(out);
        self.reason_code.put(out);
        self.track.put(out);
    }
    fn take(bytes: &mut Bytes<'_>) -> Option<Self> {
        Some(Self {
            time: f64::take(bytes)?,
            vehicle: VehicleNo::take(bytes)?,
            phase: DerailPhase::take(bytes)?,
            cause: DerailCause::take(bytes)?,
            position: DVec3::take(bytes)?,
            heading: f32::take(bytes)?,
            speed_kmh: f32::take(bytes)?,
            offset: f32::take(bytes)?,
            roll: f32::take(bytes)?,
            travelled: f32::take(bytes)?,
            lying: bool::take(bytes)?,
            // the last two came later
            reason_code: u8::take(bytes).unwrap_or(0),
            track: String::take(bytes).unwrap_or_default(),
        })
    }
}

macro_rules! records {
    ($($(#[$doc:meta])* $variant:ident($content:ty) = $code:literal,)*) => {
        /// A record: what it is and what is in it.
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        pub enum Record {
            $($(#[$doc])* $variant($content),)*
        }

        impl Record {
            /// The code of its kind in the file.
            pub fn code(&self) -> u8 {
                match self {
                    $(Self::$variant(_) => $code,)*
                }
            }

            fn put(&self, out: &mut Vec<u8>) {
                match self {
                    $(Self::$variant(content) => content.put(out),)*
                }
            }

            /// Reads the content of a record of this kind.
            pub(crate) fn decode(code: u8, content: &[u8]) -> Decoded {
                let mut bytes = Bytes(content);
                match code {
                    $($code => <$content>::take(&mut bytes).map_or(Decoded::Short, |content| Decoded::Known(Self::$variant(content))),)*
                    _ => Decoded::Unknown,
                }
            }
        }

        $(impl From<$content> for Record {
            fn from(content: $content) -> Self {
                Self::$variant(content)
            }
        })*
    };
}

/// What became of the bytes of a record.
// nearly all of them are records, and only one is held at a time: a box would only cost
#[allow(clippy::large_enum_variant)]
pub(crate) enum Decoded {
    Known(Record),
    /// A kind of a later version.
    Unknown,
    /// Shorter than its kind is.
    Short,
}

records! {
    /// What was recorded.
    Info(Info) = 0x01,
    /// The map: a track.
    Track(Track) = 0x10,
    /// The map: a signal.
    Signal(Signal) = 0x11,
    /// A vehicle.
    Vehicle(Vehicle) = 0x12,
    /// A vehicle is gone.
    VehicleRemoved(VehicleRemoved) = 0x13,
    /// The map: a stop point.
    StopPoint(StopPoint) = 0x14,
    /// The map: a horn point.
    HornPoint(HornPoint) = 0x15,
    /// The player's train.
    Cab(CabSample) = 0x20,
    /// A look around.
    Look(Look) = 0x21,
    /// A switch.
    SwitchState(SwitchState) = 0x22,
    /// What a signal tells.
    SignalAspect(SignalAspect) = 0x23,
    /// The timetable of the player's train.
    Timetable(Timetable) = 0x24,
    /// Where the player looks from.
    Camera(Camera) = 0x25,
    /// A command of the player.
    Command(Command) = 0x30,
    /// Another driver.
    DriverChange(DriverChange) = 0x31,
    /// A signal passed.
    SignalPassed(SignalPassed) = 0x32,
    /// The player's vehicle.
    PlayerVehicle(PlayerVehicle) = 0x33,
    /// The time of day.
    Clock(Clock) = 0x34,
    /// A train at a station.
    Station(Station) = 0x35,
    /// The horn is asked for.
    HornRequest(HornRequest) = 0x36,
    /// A coupler.
    Coupling(Coupling) = 0x37,
    /// A derailment.
    Derailment(Derailment) = 0x38,
    /// The end.
    End(End) = 0x3f,
}

impl Record {
    /// Adds the whole record to the bytes: its kind, its length and its content.
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.push(self.code());
        let length_at = out.len();
        out.extend_from_slice(&[0; 4]);
        let start = out.len();
        self.put(out);
        let length = u32::try_from(out.len() - start).unwrap_or(u32::MAX).to_le_bytes();
        if let Some(place) = out.get_mut(length_at..start) {
            place.copy_from_slice(&length);
        }
    }

    /// The time of the recording it tells of; none for the map, the vehicles and the information at the beginning.
    pub fn time(&self) -> Option<f64> {
        Some(match self {
            Self::Info(_)
            | Self::Track(_)
            | Self::Signal(_)
            | Self::Vehicle(_)
            | Self::StopPoint(_)
            | Self::HornPoint(_) => return None,
            Self::VehicleRemoved(record) => record.time,
            Self::Cab(record) => record.time,
            Self::Look(record) => record.time,
            Self::SwitchState(record) => record.time,
            Self::SignalAspect(record) => record.time,
            Self::Timetable(record) => record.time,
            Self::Camera(record) => record.time,
            Self::Command(record) => record.time,
            Self::DriverChange(record) => record.time,
            Self::SignalPassed(record) => record.time,
            Self::PlayerVehicle(record) => record.time,
            Self::Clock(record) => record.time,
            Self::Station(record) => record.time,
            Self::HornRequest(record) => record.time,
            Self::Coupling(record) => record.time,
            Self::Derailment(record) => record.time,
            Self::End(record) => record.time,
        })
    }
}

/// Adds the header of a file to the bytes.
pub fn encode_header(out: &mut Vec<u8>) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&VERSION.to_le_bytes());
    out.extend_from_slice(&[0; 2]);
}
