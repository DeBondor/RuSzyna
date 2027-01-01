// SPDX-License-Identifier: MPL-2.0
//! What a world looks like after a step: plain data, whole, so that a picture can be drawn from any one of them and a lost one
//! does no harm. What seldom changes is behind an `Arc`, and the same `Arc` means that nothing changed.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use rsz_core::glam::{DVec2, DVec3, Vec2, Vec3};
use rsz_core::{Frame, InstanceId, Pose, TrackId, VehicleId, WalkerId};
use rsz_launcher_core::text::Message;
use rsz_model::Motion;
use rsz_net::roles::Role;
use rsz_scenery::Name;
use rsz_sim::movement::Movement;
use rsz_track::Cleared;
use rsz_walk::ground::GroundChunk;
use rsz_walk::{Avatar, VehicleMotion, WalkState};
use rsz_weather::{Date, Season};

use crate::content::vehicle::VehicleKind;
use crate::session::SessionScene;
use crate::session::voice::VoiceInbox;
use crate::world::running::facts::Facts;
use crate::world::running::facts::steps::Mark;
use crate::world::weather::AirScene;
use crate::world::works::Works;
use crate::world::{Pace, Thing};

/// The world at a moment.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    /// Seconds of the world since the start. Every step adds to it.
    pub time: f64,
    /// How fast the time goes.
    pub pace: Pace,
    /// All vehicles, by their numbers.
    pub vehicles: Vec<VehicleScene>,
    /// Everybody else on foot or on a seat, by their numbers.
    pub people: Vec<PersonScene>,
    /// The models of the scenery which are no longer as the scenery has them.
    pub models: Arc<BTreeMap<InstanceId, ModelChange>>,
    /// What an instructor has put onto the tracks. Another `Arc` whenever one came or went.
    pub obstacles: Arc<[ObstacleScene]>,
    /// How the disconnectors of the overhead line stand, in the order of the catenary. Another `Arc` whenever one was switched.
    pub disconnectors: Option<Arc<[rsz_track::catenary::Switch]>>,
    /// The models which events hide or move, for they are no part of the ground to walk on.
    pub changing: Arc<HashSet<InstanceId>>,
    /// Those of them near the player with something to bump into, as they stand now, by their numbers for the walkers. Another `Arc` for
    /// one which changed.
    pub things: Vec<(u64, Arc<GroundChunk>)>,
    /// The time of the simulation, which the clips of the models go by, seconds.
    pub moment: f64,
    /// The state of the tracks once it differs from the scenery: which switches are set and how far their blades are. Another
    /// `Arc` whenever something of it which is seen changed.
    pub tracks: Option<Arc<rsz_track::State>>,
    /// The tracks and wires which events have hidden or shown. Another `Arc` whenever one of them changed.
    pub shown: Arc<rsz_sim::objects::Shown>,
    /// How far trains have cleared the tracks of the snow which was brought, by the tracks. None yet: nobody has. Another `Arc` once a
    /// second at most.
    pub swept: Option<Arc<BTreeMap<TrackId, Cleared>>>,
    /// Lamps which belong to no model: flares, the lamp of somebody else.
    pub lamps: Arc<[SceneLamp]>,
    /// The animals beside the line, as they are at the moment.
    pub animals: Vec<rsz_wildlife::Instance>,
    /// The weather and the time of the day.
    pub weather: WeatherScene,
    /// The answer to the last [`Act::Look`](crate::world::Act::Look).
    pub looked: Option<Arc<Looked>>,
    /// The player sits at controls which answer: the keys are those of the vehicle then, and not those for walking.
    pub drives: bool,
    /// The player got up and stands in the cab they drive from: they walk, and work its controls with the mouse.
    pub stands: bool,
    /// The cab the player drives in, for the devices on their own desk.
    pub cab: Option<Arc<CabScene>>,
    /// The numbers a driver goes by, and what to do next.
    pub driving: Option<Arc<DrivingScene>>,
    /// The lesson of driving, if the scenery has one and it isn't over.
    pub lesson: Option<Arc<LessonScene>>,
    /// The player's own person; the runner fills it in.
    pub player: Option<PlayerScene>,
    /// The session with others. Nothing alone.
    pub session: Option<Arc<SessionScene>>,
    /// Where the voices of the others arrive.
    pub voices: Option<VoiceInbox>,
    /// What the scripts of screens and signs are told.
    pub displays: crate::displays::DisplayScene,
    /// What is heard of the running scenery, once somebody listens.
    pub noises: Option<Arc<crate::world::running::noises::NoiseScene>>,
    /// What the windows of the player show, while they are open: see [`Act::Watch`](crate::world::Act::Watch).
    pub facts: Facts,
}

/// An obstacle an instructor has put down.
#[derive(Clone, Debug)]
pub struct ObstacleScene {
    /// Its number, never given twice.
    pub number: u32,
    /// Its model and how it stands, as one of the scenery. Nothing for one whose file isn't here.
    pub place: Option<Arc<rsz_sim::load::places::ModelPlace>>,
}

/// What the devices of the player need to know of the cab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CabScene {
    /// Where the controls are, so that a slider or a lever begins there.
    pub controls: rsz_input::CabState,
    /// The lamps and the needles of a real desk.
    pub desk: Option<rsz_input::DeskState>,
    /// How the vehicle moves, for a seat on a moving platform. Its time is that of the scene.
    pub motion: Option<rsz_input::MotionState>,
}

/// What the panel of the driver shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DrivingScene {
    /// km/h.
    pub speed: f64,
    /// The speed allowed now by signals, signs and the track, km/h. Nothing when there is no limit.
    pub limit: Option<f64>,
    /// The next limit when it is lower, km/h, and how far it is, metres.
    pub next: Option<(f64, f64)>,
    /// Pressure in the brake pipe, in the brake cylinders and in the main reservoir, bar.
    pub pressures: [f64; 3],
    /// The numbers of the throttle.
    pub throttle: [i32; 2],
    /// The handle of the train brake.
    pub brake: f64,
    /// The brake of the locomotive, 0 to 10, where there is one.
    pub independent_brake: Option<f64>,
    /// 1 forwards, -1 backwards, 0 neither.
    pub direction: i32,
    /// How many positions the controller has, and the shunting beside it. One with a demand has 100: per cents.
    pub throttle_positions: [i32; 2],
    /// Where the handle of the train brake goes from and to, and where it stands while nothing is braked. Nothing without a handle.
    pub brake_positions: Option<[f64; 3]>,
    /// What to do next to get moving.
    pub advice: Option<AdviceScene>,
}

/// The next thing to do.
#[derive(Clone, Debug, PartialEq)]
pub struct AdviceScene {
    /// The step in a few words.
    pub name: Message,
    /// Why.
    pub why: Message,
    /// The command which does it, and whether its key is held. Nothing: one waits.
    pub command: Option<(rsz_input::Command, bool)>,
    /// What stands in the way, or is waited for.
    pub obstacles: Vec<Message>,
    /// The control which does it.
    pub mark: Option<Mark>,
}

/// What the lesson of driving has to say now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LessonScene {
    /// The number of the step, from 0, and how many there are. After the last one both are the same.
    pub step: [usize; 2],
    /// What to do. At the end the words its author wrote for it, with the names of commands in braces; empty without any.
    pub words: Message,
    /// The command which does it.
    pub command: Option<rsz_input::Command>,
    /// What does it in the cab, or the flap over it.
    pub mark: Option<Mark>,
    /// Where its control is and the way of the eye to where that is seen from, in the axes of the vehicle.
    pub view: Option<(DVec3, DVec3)>,
    /// It is done: the next step comes in a moment.
    pub is_done: bool,
}

impl LessonScene {
    /// All steps are done.
    pub fn is_over(&self) -> bool {
        self.step[0] >= self.step[1]
    }
}

/// How much the head of somebody inside a vehicle is shaken from its rest place at a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VehicleShake {
    /// Offset in the frame of the vehicle \[m\] (`x` left, `y` up, `z` front), before camera scaling.
    pub offset: DVec3,
    /// Roll angle \[rad\], as in `TDynamicObject::shake_angles`.
    pub roll: f64,
    /// Pitch angle \[rad\], as in `TDynamicObject::shake_angles`.
    pub pitch: f64,
}

/// A vehicle.
#[derive(Clone, Debug)]
pub struct VehicleScene {
    /// Its number.
    pub id: VehicleId,
    /// Its name in the scenery.
    pub name: Name,
    /// Its files, its skin and its load. Another `Arc` means other models.
    pub kind: Arc<VehicleKind>,
    /// Where it is and how it moves.
    pub motion: VehicleMotion,
    /// How much the head of somebody inside it is shaken at this moment.
    pub shake: VehicleShake,
    /// What of its models moves, shows or shines.
    pub parts: Arc<[PartState]>,
    /// How far open its doors are, 0 to 1, by the numbers of the openings of its walkable form. Those which aren't there are
    /// closed.
    pub doors: Arc<[f32]>,
    /// The vehicle at each end people can walk into: front, rear.
    pub coupled: [Option<(VehicleId, rsz_core::End)>; 2],
    /// Its lamps, in its own frame.
    pub lamps: Arc<[SceneLamp]>,
    /// What of it smokes, sparks and shines from inside.
    pub works: Arc<Works>,
}

/// Which model of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum VehicleModel {
    /// The one seen from outside.
    #[default]
    Main,
    /// The simple interior.
    Interior,
    /// The cab of a number: 0 the engine room, 1 the front one, 2 the rear one.
    Cab(u8),
    /// The load.
    Load,
    /// One of those fastened to it, by its place in the list.
    Attachment(u8),
}

/// What a submodel of a vehicle does now. One which isn't named is as its file has it.
#[derive(Clone, Debug, PartialEq)]
pub struct PartState {
    /// In which model.
    pub model: VehicleModel,
    /// The submodel, by its name in any case. The first of that name follows.
    pub submodel: Name,
    /// How it moves.
    pub motion: Motion,
    /// Shown or hidden, with all below it.
    pub visible: Option<bool>,
    /// How strongly it shines, 0 to 1.
    pub emission: Option<f32>,
    /// What those below it do on their own.
    pub below: Below,
    /// The name is that of no submodel but of a clip, which shows the model at this share of its length, 0 to 1.
    pub clip: Option<f32>,
}

impl Default for PartState {
    fn default() -> Self {
        Self {
            model: VehicleModel::Main,
            submodel: "".into(),
            motion: Motion::None,
            visible: None,
            emission: None,
            below: Below::Nothing,
            clip: None,
        }
    }
}

/// What only whoever has the model can do with a submodel: move those below it, which have no names of their own to be called by, or turn it by
/// its shape.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Below {
    /// Nothing but to go with it.
    #[default]
    Nothing,
    /// A wiper: the first one below it is turned round its `y` axis by so many turns, and so is the first one below that.
    Wiper(f32),
    /// The drums of a number: the one whose name begins with a digit is turned round its `y` axis by the turns at the place of the digit.
    Drums([f32; 10]),
    /// A knob without an axis of its own: it is turned itself, by so many turns, where [`Seat`](crate::content::knob::Seat) has it.
    Knob(f32),
}

/// A lamp, with its place and direction in the frame of what it belongs to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneLamp {
    /// Metres.
    pub position: DVec3,
    /// The way it shines; nothing for one which shines to all sides.
    pub direction: Option<Vec3>,
    /// Linear, times its strength: 1 lights a white wall 1 m away fully.
    pub colour: Vec3,
    /// The light ends here, metres.
    pub range: f32,
    /// Half of the angle of the cone, radians.
    pub angle: f32,
    /// It is a headlight: its beam is seen in fog, and things cast shadows in it.
    pub beam: bool,
}

/// What became of a model of the scenery.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelChange {
    /// The states of its lights, as [`rsz_scenery::Model::lights`].
    pub lights: Option<Arc<[f32]>>,
    /// Since when each of them flashes, by the time of [`Scene::moment`], of those an event made flash.
    pub flash_since: Option<Arc<[Option<f64>]>>,
    /// The text on its display.
    pub text: Option<Name>,
    /// The submodels which were moved, by their names, each from its place at rest.
    pub motions: Vec<(Name, Motion)>,
    /// The clips started and the channels set, by the time of [`Scene::moment`].
    pub movement: Movement,
    /// It is gone.
    pub hidden: bool,
}

/// Somebody.
#[derive(Clone, Debug)]
pub struct PersonScene {
    /// Their number.
    pub id: WalkerId,
    /// Their name, if others see it.
    pub name: Option<Name>,
    /// Where they are, and how they stand.
    pub state: WalkState,
    /// How they move.
    pub avatar: Avatar,
    /// Their torch is lit.
    pub torch: bool,
    /// What they do in the session, which is seen by what they wear.
    pub role: Role,
}

/// The player's own person.
#[derive(Clone, Copy, Debug)]
pub struct PlayerScene {
    /// What the places are in.
    pub frame: Frame,
    /// The feet.
    pub feet: DVec3,
    /// The eyes, with `+z` where they look.
    pub eyes: Pose,
    /// Where they look, as in [`rsz_walk::Walker`].
    pub yaw: f64,
    /// Up is positive.
    pub pitch: f64,
    /// How they move.
    pub avatar: Avatar,
    /// Height of the seat they sit on, metres.
    pub seat: f32,
    /// All the turning of the view which is in here already, radians to the left and up. The rest of what the mouse did is put
    /// on top when the picture is drawn, so the view answers at once.
    pub turned: DVec2,
    /// What they could use now.
    pub usable: Option<Usable>,
    /// The torch is on.
    pub torch: bool,
    /// How dark it is before their eyes after an accident, 0 to 1.
    pub blackout: f32,
}

/// Something within reach.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Usable {
    /// A seat.
    Seat,
    /// Up from the seat.
    StandUp,
    /// A door.
    Door {
        /// It is open.
        open: bool,
    },
}

/// The name and the state of something looked at.
#[derive(Clone, Debug, PartialEq)]
pub struct Looked {
    /// What was asked about.
    pub thing: Thing,
    /// What it is called.
    pub name: Message,
    /// What there is to say of it, line by line.
    pub facts: Vec<Message>,
}

/// The weather as it is drawn and heard, and the time.
#[derive(Clone, Debug, PartialEq)]
pub struct WeatherScene {
    /// The day.
    pub date: Date,
    /// Local time, seconds since midnight.
    pub seconds: f64,
    /// Hours the local time is before the universal one.
    pub zone: i8,
    /// The season.
    pub season: Season,
    /// Where the sky is looked at from: degrees to the east and to the north.
    pub place: DVec2,
    /// Cover of the clouds, 0 to 1; to 2 with what falls.
    pub overcast: f32,
    /// Degrees Celsius.
    pub temperature: f32,
    /// How far one sees in the haze, metres.
    pub visibility: f32,
    /// Fog on the ground: how high it is and how far one sees in it, metres.
    pub ground_fog: Option<(f32, f32)>,
    /// Height of the ground, metres.
    pub ground: f32,
    /// How hard it rains, 0 to 1.
    pub rain: f32,
    /// How hard it snows, 0 to 1.
    pub snow: f32,
    /// How wet things are, 0 to 1.
    pub wetness: f32,
    /// The snow which lies, metres.
    pub snow_depth: f32,
    /// The wind, m/s, to the west and to the north.
    pub wind: Vec2,
    /// The ice around the wires, metres: glaze, hard rime, soft rime, wet snow.
    pub wire_ice: [f32; 4],
    /// The sky is looked at from the moment itself, so the sun stands where it should. A change by hand is a cut.
    pub cuts: u32,
    /// The clouds, and what lies on the ground.
    pub air: AirScene,
}

impl Default for WeatherScene {
    fn default() -> Self {
        Self {
            date: Date {
                year: 2024,
                month: 6,
                day: 21,
            },
            seconds: 12.0 * 3600.0,
            zone: 2,
            season: Season::Summer,
            place: DVec2::new(19.0, 52.0),
            overcast: 0.0,
            temperature: 15.0,
            visibility: 20_000.0,
            ground_fog: None,
            ground: 0.0,
            rain: 0.0,
            snow: 0.0,
            wetness: 0.0,
            snow_depth: 0.0,
            wind: Vec2::ZERO,
            wire_ice: [0.0; 4],
            cuts: 0,
            air: AirScene::default(),
        }
    }
}

impl WeatherScene {
    /// The wind at a place with the gust which goes over it, m/s: for the picture of what stands in it.
    pub fn wind_at(&self, place: DVec3) -> Vec2 {
        rsz_weather::wind::over_land(self.wind, self.air.gusts, DVec2::new(place.x, place.z))
    }
}

impl Scene {
    /// A vehicle by its number.
    pub fn vehicle(&self, id: VehicleId) -> Option<&VehicleScene> {
        let place = self
            .vehicles
            .binary_search_by_key(&id, |vehicle| vehicle.id)
            .ok()?;
        self.vehicles.get(place)
    }

    /// The pose of a frame in the world.
    pub fn pose(&self, frame: Frame) -> Option<Pose> {
        match frame {
            Frame::World => Some(Pose::IDENTITY),
            Frame::Vehicle(id) => self.vehicle(id).map(|vehicle| vehicle.motion.pose),
        }
    }
}

/// One pose after another: `within` is given in the frame of `of`.
pub fn compose(of: &Pose, within: &Pose) -> Pose {
    Pose {
        position: of.to_parent(within.position),
        rotation: (of.rotation * within.rotation).normalize(),
    }
}
