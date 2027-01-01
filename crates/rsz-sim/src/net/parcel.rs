// SPDX-License-Identifier: MPL-2.0
//! What the machines of a session tell each other of a simulation beyond the messages of `rsz-net`, and a train on its way from one
//! to another.

use rsz_ai::service::{Conductor, Duty};
use rsz_ai::{Driver, Telling};
use rsz_cab::Lighting;
use rsz_core::glam::DVec3;
use rsz_core::{Frame, InstanceId, MemCellId, TrackId, VehicleId, WalkerId};
use rsz_events::{Contents, Effect};
use rsz_net::bounded::List;
use rsz_net::channel::{ChannelId, ChannelRule, Senders};
use rsz_net::packet::{TrainMotion, WalkerMotion};
use rsz_net::roles::Role;
use rsz_vehicle::world::network::{Limits, TrainPlace, TrainState, check};
use rsz_walk::{Posture, WalkState, WalkWorld};
use rsz_weather::{Choice, Date};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::heard::DeskNews;
use crate::action::{Action, Refusal};
use crate::inspect::Inspection;
use crate::load::Wish;
use crate::load::ground::GroundDetail;
use crate::planet::PlanetSettings;
use crate::rules::Rules;
use crate::signals::DispatchNews;
use crate::sim::FRAME;

/// What players ask the host for, and what they tell of their trains ([`ToHost`]).
pub const ASKING: ChannelId = ChannelId(32);
/// The submodels events move, as pieces: the key is the number of the model.
pub const PARTS: ChannelId = ChannelId(33);
/// The clips and channels of a model of the scenery, whenever they change. Who joins has those before with the state of the world.
pub const MOVEMENTS: ChannelId = ChannelId(34);
/// The version of all these messages. Raised with every change of what they mean.
pub const VERSION: u16 = 6;

/// The most conductors in a session.
pub const MOST_CONDUCTORS: usize = 64;

/// The channels a session of simulations speaks.
pub fn channels() -> Vec<ChannelRule> {
    let mut all: Vec<ChannelRule> = [
        ChannelId::ANIMALS,
        ChannelId::EVENTS,
        ChannelId::CELLS,
        ChannelId::VEHICLES,
        PARTS,
        MOVEMENTS,
    ]
    .into_iter()
    .map(|id| ChannelRule::new(id, VERSION))
    .collect();
    all.push(ChannelRule {
        senders: Senders::Everybody,
        ..ChannelRule::new(ASKING, VERSION)
    });
    all
}

/// What everybody has to have the same, told with the welcome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Terms {
    /// The file of the scenery.
    pub scenery: String,
    /// The seed of all chance.
    pub seed: u64,
    /// The rules the host has chosen.
    pub rules: Rules,
    /// The hour and the minute, the day, the weather and the temperature it was begun with, where the host chose them.
    pub time: Option<(u8, u8)>,
    /// See [`Terms::time`].
    pub date: Option<Date>,
    /// See [`Terms::time`].
    pub weather: Option<Choice>,
    /// See [`Terms::time`].
    pub temperature: Option<f32>,
    /// The clock of the host, for a scenery which plays today or now.
    pub now: Option<(Date, f64)>,
    /// Which tracks buckle in the heat.
    pub buckling: rsz_track::Buckling,
    /// How many frames were done when the clock of the session began.
    pub begun: u64,
}

impl Terms {
    /// Of a simulation read by a wish.
    pub fn of(wish: &Wish, rules: &Rules, begun: u64) -> Self {
        Self {
            scenery: wish.scenery.clone(),
            seed: wish.seed,
            rules: rules.clone(),
            time: wish.time,
            date: wish.date,
            weather: wish.weather.clone(),
            temperature: wish.temperature,
            now: wish.now,
            buckling: wish.buckling,
            begun,
        }
    }

    /// The bytes for [`rsz_net::HostConfig::settings`].
    pub fn to_bytes(&self) -> Vec<u8> {
        write(self)
    }

    /// From [`rsz_net::message::Welcome::settings`].
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        read(bytes)
    }

    /// What to load to play along.
    pub fn wish(&self, ground: GroundDetail, vehicle_models: bool) -> Wish {
        Wish {
            scenery: self.scenery.clone(),
            seed: self.seed,
            time: self.time,
            date: self.date,
            weather: self.weather.clone(),
            temperature: self.temperature,
            now: self.now,
            ground,
            vehicle_models,
            // the scripts run on the machine of the host
            script_data: None,
            // the sky of the host comes with the state of the world, and the globe is only drawn
            planet: PlanetSettings::default(),
            // the blows at the joints are only heard, and each player sets that for themselves
            rail_joints: true,
            buckling: self.buckling,
            // only a test run leaves vehicles out, and it leads no session
            without_road_traffic: None,
            // each machine chooses for itself, and whoever loads sets its own over this
            regions: Default::default(),
        }
    }

    /// The time of the session at a frame \[s\].
    pub fn world_time(&self, frame: u64) -> f64 {
        frame.saturating_sub(self.begun) as f64 * FRAME
    }

    /// The frame which is done by a time of the session.
    pub fn frame_at(&self, world: f64) -> u64 {
        // a frame just reached isn't to be missed by the last bit of the number
        self.begun + (world.max(0.0) / FRAME + 1e-4) as u64
    }
}

/// From a player to the host, on [`ASKING`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToHost {
    /// The player does something to what another machine moves.
    Act(Action),
    /// What the driver of the player's train goes by now, for the signals and events which ask.
    Driver(VehicleId, Box<Driver>),
    /// The driver of the player's train has taken the command of a memory cell.
    Took(MemCellId),
    /// The player's person had an accident, or fell out of the world, and wants to be put back to where they came in.
    Hurt,
    /// The player wants to be something else in the session.
    Role(Role),
    /// The player has just come in and wants to begin at the desk of this vehicle, by its name.
    Begin(String),
    /// The player looks at the panel of a vehicle another machine moves. Said again and again while they do.
    Inspect(VehicleId),
    /// How a vehicle of the player's train is, for who looks at its panel.
    Inspected(VehicleId, Box<Inspection>),
    /// What is heard at a desk of the player's train.
    Desk(VehicleId, DeskNews),
    /// What the driver of the player's train says at its doors.
    Said(Box<Telling>),
    /// The player clicked a model of the scenery from a camera outside. Only their own machine knows where that was, so the host takes its word
    /// for it, as far as somebody in the session could have been near enough.
    ClickFromAfar(InstanceId, bool),
}

/// From the host to a player, on [`ASKING`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum ToPlayer {
    /// To be done to a train of this machine: somebody asked for it, and may.
    Do(Action),
    /// What was asked for isn't done.
    Refused(Refusal),
    /// The host didn't believe where the person was: they are here.
    Back {
        /// What the place is in.
        frame: Frame,
        /// The feet.
        position: DVec3,
        /// Where they look.
        yaw: f64,
    },
    /// The person of the player sits at the desk of this cab.
    Seated {
        /// The vehicle.
        vehicle: VehicleId,
        /// The number of its cab.
        cab: u8,
    },
    /// Somebody looks at the panel of a vehicle of the player's train and wants to know how it is.
    Inspect(VehicleId),
    /// How the vehicle is whose panel the player looks at.
    Inspected(VehicleId, Box<Inspection>),
    /// What is heard at a desk of another machine, near the player.
    Desk(VehicleId, DeskNews),
    /// What the driver of a train of another machine says at its doors, near the player.
    Said(Box<Telling>),
}

/// Of the vehicles, to everybody, on [`ChannelId::VEHICLES`]. They are given the same numbers everywhere, for they come in the same
/// order.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum OfVehicles {
    /// The trainsets of this text were put on the tracks.
    Placed(String),
    /// A vehicle is gone.
    Removed(VehicleId),
    /// A car waits for its next turn.
    Waits(VehicleId),
    /// A car was put on a road.
    OnRoad {
        /// The car.
        vehicle: VehicleId,
        /// The lane.
        track: TrackId,
        /// Its middle from the start of it \[m\].
        distance: f64,
        /// \[km/h\]
        velocity: f64,
    },
    /// A derailed vehicle is on the rails again.
    Rerailed(VehicleId),
    /// The number of the train and where it goes, for the boards of a vehicle; nothing for a dark one.
    Destination(VehicleId, Option<(String, String)>),
    /// The rules of the session are others from now on.
    Rules(Box<Rules>),
    /// Who leads a train from this vehicle, a person or the computer, and by which timetable and orders: whoever rides along looks at them.
    /// Nothing: nobody does any more. A timetable everybody has already is told by its name alone.
    Duty(VehicleId, Option<Box<(bool, Duty)>>),
    /// The persons who serve trains as their conductors, all of them. Said again now and then for those who came since.
    Conductors(List<Conductor, MOST_CONDUCTORS>),
    /// How the lights of a desk are switched, whoever sits there. After the others, so that a game of before only fails to understand
    /// this one.
    Lights(VehicleId, Lighting),
    /// The routes of the dispatchers and the obstacles of an instructor.
    Dispatch(Box<DispatchNews>),
}

/// What the events did to the world, on [`ChannelId::EVENTS`].
pub type Effects = Vec<Effect>;
/// The memory cells which changed, on [`ChannelId::CELLS`].
pub type Cells = Vec<(MemCellId, Contents)>;

/// A train on its way to another machine.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Parcel {
    /// The time of the session it is of \[s\].
    pub at: f64,
    /// The vehicles.
    pub train: TrainState,
    /// Its drivers.
    pub drivers: Vec<(VehicleId, Driver)>,
    /// What those who drove it before and got up left in its vehicles.
    pub duties: Vec<(VehicleId, Duty)>,
}

/// Bytes of a value.
pub fn write<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).unwrap_or_else(|error| {
        // only a value without an end can't be written
        tracing::error!("a message can't be written: {error}");
        Vec::new()
    })
}

/// A value of bytes from the line.
pub fn read<T: DeserializeOwned>(bytes: &[u8]) -> Option<T> {
    match postcard::from_bytes(bytes) {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::warn!("a message makes no sense: {error}");
            None
        }
    }
}

impl Parcel {
    /// Reads one from the line. What makes no sense in it is refused here and as the train is taken over.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let parcel: Self = read(bytes)?;
        let is_sound = parcel.at.is_finite()
            && check(&parcel.train, &Limits::STATE).is_ok()
            && check(&parcel.drivers, &Limits::STATE).is_ok()
            && check(&parcel.duties, &Limits::STATE).is_ok();
        is_sound.then_some(parcel)
    }

    /// How far the train went by itself in so long since it was sent \[m\]: it has been on its way.
    pub fn way_since(&self, seconds: f64) -> f64 {
        let place = &self.train.place;
        // brakes don't bring it backwards
        let speed = place.speed;
        let time = if place.acceleration * speed < 0.0 {
            seconds.min(-speed / place.acceleration)
        } else {
            seconds
        };
        time * (speed + 0.5 * place.acceleration * time)
    }

    /// The whole train is farther by this \[m\], as its first vehicle looks.
    pub fn go_on(&mut self, way: f64) {
        let place = &mut self.train.place;
        if !way.is_finite() || way == 0.0 {
            return;
        }
        place.along += if place.reversed { -way } else { way };
        place.travelled += way;
        let Some((_, _, first)) = self.train.vehicles.first() else {
            return;
        };
        let front = first.frame.front;
        for (_, _, world) in &mut self.train.vehicles {
            let same_way = world.frame.front.dot(front) >= 0.0;
            world.travelled += if same_way { way } else { -way };
            world.frame.position += front * way;
        }
        self.train.place.position += front * way;
    }
}

/// A place of a train for the line.
pub fn motion_of(train: VehicleId, time: f64, place: &TrainPlace) -> TrainMotion {
    TrainMotion {
        train,
        time,
        track: place.track,
        along: place.along,
        reversed: place.reversed,
        run: place.run,
        travelled: place.travelled,
        position: place.position,
        speed: place.speed,
        acceleration: place.acceleration,
    }
}

/// A place of a train from the line.
pub fn place_of(motion: &TrainMotion) -> TrainPlace {
    TrainPlace {
        track: motion.track,
        along: motion.along,
        reversed: motion.reversed,
        run: motion.run,
        travelled: motion.travelled,
        position: motion.position,
        speed: motion.speed,
        acceleration: motion.acceleration,
    }
}

/// How high somebody stands goes in five bits, from this \[m\] on ...
const LEAST_HEIGHT: f64 = 0.8;
/// ... over so much.
const HEIGHTS: f64 = 1.24;

/// The bit of the action of somebody whose torch is lit. The others are the number of the seat or the ladder: a vehicle with more seats
/// than fit has the right one found by its place ([`fit_seat`]).
const TORCH: u8 = 0b1000_0000;

/// Whether the torch of somebody with this action is lit.
pub fn has_torch(action: u8) -> bool {
    action & TORCH != 0
}

/// A person for the line. The posture has the kind in its lowest three bits and the height in the others, the action the number of the
/// seat or the ladder and whether the torch is lit.
pub fn walker_motion(walker: WalkerId, time: f64, state: &WalkState, torch: bool) -> WalkerMotion {
    let (kind, number) = match state.posture {
        Posture::Ground => (0, 0),
        Posture::Air => (1, 0),
        Posture::Moving => (2, 0),
        Posture::Ladder(number) => (3, number),
        Posture::Sitting(number) => (4, number),
    };
    let height = ((state.height - LEAST_HEIGHT) / HEIGHTS * 31.0)
        .round()
        .clamp(0.0, 31.0) as u8;
    WalkerMotion {
        walker,
        time,
        frame: state.frame,
        position: state.position,
        yaw: state.yaw,
        pitch: state.pitch,
        posture: height << 3 | kind,
        action: number.min((TORCH - 1).into()) as u8 | if torch { TORCH } else { 0 },
    }
}

/// A person from the line. None for a posture nobody has.
pub fn walk_state(
    frame: Frame,
    position: DVec3,
    velocity: DVec3,
    (yaw, pitch): (f64, f64),
    (posture, action): (u8, u8),
) -> Option<WalkState> {
    let action = action & !TORCH;
    let state = WalkState {
        frame,
        position,
        velocity,
        yaw,
        pitch,
        height: LEAST_HEIGHT + f64::from(posture >> 3) / 31.0 * HEIGHTS,
        posture: match posture & 7 {
            0 => Posture::Ground,
            1 => Posture::Air,
            2 => Posture::Moving,
            3 => Posture::Ladder(action.into()),
            4 => Posture::Sitting(action.into()),
            _ => return None,
        },
    };
    state.is_finite().then_some(state)
}

/// The seat somebody sits on, by its number here. Machines work the forms of vehicles out by themselves, so a seat may have another
/// number elsewhere; its place is the same.
pub fn fit_seat(world: &WalkWorld, state: &mut WalkState) {
    /// Two seats aren't as near to each other as this \[m\].
    const SAME: f64 = 0.3;
    let (Frame::Vehicle(vehicle), Posture::Sitting(number)) = (state.frame, state.posture) else {
        return;
    };
    let Some(known) = world.vehicle(vehicle) else {
        return;
    };
    let seats = &known.walk().seats;
    let away = |number: usize| {
        let seat = seats.get(number);
        seat.map_or(f64::MAX, |seat| seat.position.distance(state.position))
    };
    if away(usize::from(number)) < 0.05 {
        return;
    }
    let nearest = (0..seats.len()).min_by(|one, other| away(*one).total_cmp(&away(*other)));
    if let Some(nearest) = nearest.filter(|nearest| away(*nearest) < SAME)
        && let Some(seat) = seats.get(nearest)
    {
        state.posture = Posture::Sitting(nearest as u16);
        state.position = seat.position;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_person_goes_over_the_line() {
        for posture in [
            Posture::Ground,
            Posture::Air,
            Posture::Moving,
            Posture::Ladder(3),
            Posture::Sitting(63),
        ] {
            let state = WalkState {
                frame: Frame::Vehicle(VehicleId(3)),
                position: DVec3::new(1.0, 1.2, -4.0),
                velocity: DVec3::ZERO,
                yaw: 1.0,
                pitch: -0.2,
                height: 1.8,
                posture,
            };
            for torch in [false, true] {
                let sent = walker_motion(WalkerId(2), 7.0, &state, torch);
                let back = walk_state(
                    sent.frame,
                    sent.position,
                    DVec3::ZERO,
                    (sent.yaw, sent.pitch),
                    (sent.posture, sent.action),
                )
                .expect("a posture there is");
                assert_eq!((back.posture, back.frame), (posture, state.frame));
                assert!((back.height - 1.8).abs() < 0.021, "{}", back.height);
                assert_eq!(has_torch(sent.action), torch, "{posture:?}");
            }
        }
        let nobody = walk_state(Frame::World, DVec3::ZERO, DVec3::ZERO, (0.0, 0.0), (7, 0));
        assert!(nobody.is_none());
    }

    #[test]
    fn frames_go_by_the_time_of_the_session() {
        // how many threads there are is for each machine to say, and isn't told
        let rules = Rules {
            threads: None,
            ..Rules::default()
        };
        let terms = Terms::of(&Wish::default(), &rules, 100);
        assert_eq!((terms.frame_at(0.0), terms.frame_at(1.0)), (100, 150));
        assert_eq!(terms.world_time(150), 1.0);
        assert!((0..10_000).all(|frame| terms.frame_at(terms.world_time(100 + frame)) == 100 + frame));
        assert_eq!(Terms::from_bytes(&terms.to_bytes()), Some(terms));
    }

    proptest! {
        #[test]
        fn garbage_from_the_line_harms_nobody(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let _ = Parcel::read(&bytes);
            let _ = Terms::from_bytes(&bytes);
            let _ = read::<ToHost>(&bytes);
            let _ = read::<ToPlayer>(&bytes);
            let _ = read::<OfVehicles>(&bytes);
            let _ = read::<Effects>(&bytes);
            let _ = read::<Cells>(&bytes);
        }
    }
}
