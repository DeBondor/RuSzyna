// SPDX-License-Identifier: MPL-2.0
//! Steps a world, with the player walking in it.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::DVec3;
use rsz_core::{Frame, PHYSICS_DT, VehicleId};
use rsz_walk::ground::{ChunkId, GroundChunk};
use rsz_walk::{VehicleWalk, WalkEvent, WalkState};

use crate::content::vehicle::VehicleKind;
use crate::devices::programs::Board;
use crate::session::SessionAct;
use crate::world::walking::{Asked, Controls, Walking};
use crate::world::{Act, Me, News, Pace, Scene, Start, World};

/// The most time a call makes up for, seconds of the world at the usual speed. What is more is lost: the world goes slower
/// rather than the pictures stopping for good.
const MOST_OWED: f64 = 0.25;

/// What the game asks of the runner.
#[derive(Clone, Debug)]
pub enum Order {
    /// The keys and the mouse.
    Controls(Controls),
    /// The player does something to the world.
    Act(Act),
    /// How fast the time is to go.
    Pace(Pace),
    /// A piece of the ground came.
    Ground(ChunkId, Arc<GroundChunk>),
    /// A piece of the ground is no longer needed.
    DropGround(ChunkId),
    /// The door for other programs was opened, or shut.
    Programs(Option<Arc<Board>>),
    /// The walkable form of a kind of vehicles is known.
    Form(Arc<VehicleKind>, Arc<VehicleWalk>),
    /// The player is put somewhere.
    Place {
        /// What the place is in.
        frame: Frame,
        /// The feet.
        position: DVec3,
        /// Where they look.
        yaw: f64,
    },
    /// The player is put on the seat of a cab, as soon as its form is known.
    Sit(VehicleId, u8),
}

/// Something which happened, for the game.
#[derive(Clone, Debug, PartialEq)]
pub enum Happened {
    /// In the world.
    News(News),
    /// To the player.
    Walk(WalkEvent),
    /// The view jumped, so the picture before has nothing to do with the next one.
    Jumped,
}

/// Where in a vehicle the player begins.
#[derive(Clone, Copy, Debug)]
enum Seat {
    /// On the seat of the driver.
    Cab(VehicleId, u8),
    /// As they were before.
    As(VehicleId, WalkState),
}

impl Seat {
    fn vehicle(self) -> VehicleId {
        match self {
            Self::Cab(vehicle, _) | Self::As(vehicle, _) => vehicle,
        }
    }
}

/// A world with its clock and the player.
pub struct Runner {
    world: Box<dyn World>,
    walking: Walking,
    wanted: Pace,
    time: f64,
    /// Seconds of the world not stepped yet.
    owed: f64,
    /// Where the player is to be put once the form of the vehicle is known.
    seat: Option<Seat>,
    happened: VecDeque<Happened>,
    last: Arc<Scene>,
}

impl Runner {
    /// The world as it was made, before its first step.
    pub fn new(world: Box<dyn World>, start: Start) -> Self {
        let (position, yaw, seat) = match start {
            Start::OnFoot { position, yaw } => (position, yaw, None),
            Start::Cab(vehicle, cab) => (DVec3::ZERO, 0.0, Some(Seat::Cab(vehicle, cab))),
            Start::As(state) => match state.frame {
                Frame::World => (state.position, state.yaw, None),
                Frame::Vehicle(vehicle) => (DVec3::ZERO, state.yaw, Some(Seat::As(vehicle, state))),
            },
        };
        let mut runner = Self {
            world,
            walking: Walking::new(position, yaw),
            wanted: Pace::default(),
            time: 0.0,
            owed: 0.0,
            seat,
            happened: VecDeque::new(),
            last: Arc::new(Scene::default()),
        };
        runner.take_seat();
        runner.last = runner.show(0.0);
        runner
    }

    /// Takes an order. It holds from the next step on.
    pub fn order(&mut self, order: Order) {
        match order {
            Order::Controls(controls) => self.walking.set_controls(controls),
            Order::Act(act) => self.world.act(act),
            Order::Pace(pace) => self.wanted = pace,
            Order::Ground(id, chunk) => self.walking.add_ground(id, chunk),
            Order::DropGround(id) => self.walking.drop_ground(id),
            Order::Programs(board) => self.world.let_in(board),
            Order::Form(kind, form) => {
                self.world.know_form(&kind, &form);
                self.walking.add_form(&kind, form);
                self.walking.follow(&self.last);
                self.take_seat();
            }
            Order::Place { frame, position, yaw } => {
                self.walking.place(frame, position, yaw);
                self.happened.push_back(Happened::Jumped);
            }
            // a guest is put there by the host, who wouldn't believe that somebody leaps into a cab
            Order::Sit(vehicle, _) if self.last.session.as_ref().is_some_and(|session| !session.leads) => {
                self.world.act(Act::Session(SessionAct::TakeOver(vehicle)));
            }
            Order::Sit(vehicle, cab) => {
                if self.last.vehicle(vehicle).is_some() {
                    self.seat = Some(Seat::Cab(vehicle, cab));
                    self.take_seat();
                }
            }
        }
    }

    /// The pace there is.
    pub fn pace(&self) -> Pace {
        let pace = self.world.pace(self.wanted);
        Pace {
            speed: if pace.speed.is_finite() {
                pace.speed.clamp(0.0, Pace::FASTEST)
            } else {
                1.0
            },
            ..pace
        }
    }

    /// The player sits down where they are to begin, once the vehicle can be walked in. Until then they wait at its middle.
    fn take_seat(&mut self) {
        let Some(seat) = self.seat else { return };
        let vehicle = seat.vehicle();
        if self.walking.has_form(vehicle) {
            self.seat = None;
            if let Seat::As(_, state) = seat {
                self.walking.resume(&state);
            } else if let Seat::Cab(_, cab) = seat
                && !self.walking.take_seat(vehicle, cab)
                && let Some(place) = self
                    .walking
                    .world()
                    .vehicle(vehicle)
                    .and_then(|v| v.walk().place_for(0))
            {
                self.walking.place(Frame::Vehicle(vehicle), place, 0.0);
            }
            self.happened.push_back(Happened::Jumped);
        } else if let Some(known) = self.last.vehicle(vehicle) {
            // beside it, so that the scenery around is there in time
            let pose = known.motion.pose;
            self.walking
                .place(Frame::World, pose.to_parent(DVec3::new(4.0, 1.0, 0.0)), 0.0);
        }
    }

    /// Whether the player still waits for their seat.
    pub fn is_waiting(&self) -> bool {
        self.seat.is_some()
    }

    /// The last scene.
    pub fn scene(&self) -> &Arc<Scene> {
        &self.last
    }

    /// What happened since this was asked last.
    pub fn take_happened(&mut self) -> Vec<Happened> {
        self.happened.drain(..).collect()
    }

    /// Lets so many seconds of the clock on the wall pass. The scenes of the steps made are added to `scenes`.
    pub fn advance(&mut self, seconds: f64, scenes: &mut Vec<Arc<Scene>>) {
        self.advance_for(seconds, Duration::MAX, scenes);
    }

    /// Like [`Runner::advance`], but stops after `budget` of wall-clock time (having done at least one step when any is due) so a
    /// slow simulation cannot starve incoming orders or scene updates.
    pub fn advance_for(&mut self, seconds: f64, budget: Duration, scenes: &mut Vec<Arc<Scene>>) {
        // what came of an order is told without a step too, and so in a pause
        self.hear();
        let mut pace = self.pace();
        let stands = pace.paused || pace.speed == 0.0;
        if stands && self.world.is_shared() {
            // the others are still there, and people walk
            pace = Pace::default();
        } else if stands {
            self.owed = 0.0;
            // what the player changes in a pause is seen at once
            self.last = self.show(0.0);
            scenes.push(Arc::clone(&self.last));
            return;
        }
        let most = MOST_OWED * pace.speed.max(1.0);
        self.owed = (self.owed + seconds.max(0.0) * pace.speed).min(most);
        let begun = Instant::now();
        // a hair under a whole step counts as one, or the rounding of the sums would lose steps
        while self.owed >= PHYSICS_DT - 1e-9 {
            self.owed = (self.owed - PHYSICS_DT).max(0.0);
            self.step();
            scenes.push(Arc::clone(&self.last));
            if budget != Duration::MAX && begun.elapsed() >= budget {
                self.owed = self.owed.min(PHYSICS_DT);
                break;
            }
        }
    }

    /// Seconds of the clock on the wall until the next step.
    pub fn next_step(&self) -> f64 {
        let pace = self.pace();
        if self.world.is_shared() && (pace.paused || pace.speed <= 0.0) {
            (PHYSICS_DT - self.owed).max(0.0)
        } else if pace.paused || pace.speed <= 0.0 {
            0.05
        } else {
            ((PHYSICS_DT - self.owed) / pace.speed).max(0.0)
        }
    }

    /// Goes on by one step.
    pub fn step(&mut self) {
        let me = Me {
            waits: self.seat.is_some(),
            ..self.walking.me()
        };
        self.world.step(PHYSICS_DT, &me);
        let pace = self.pace();
        if !pace.paused && pace.speed > 0.0 {
            self.time += PHYSICS_DT;
        }
        self.hear();
        self.last = self.show(PHYSICS_DT);
        self.take_seat();
    }

    /// Takes what the world has to tell.
    fn hear(&mut self) {
        for news in self.world.take_news() {
            if let News::Place { frame, position, yaw } = &news {
                self.walking.place(*frame, *position, *yaw);
                self.happened.push_back(Happened::Jumped);
            }
            if let News::Sit(vehicle, cab) = news {
                self.seat = Some(Seat::Cab(vehicle, cab));
                self.take_seat();
                continue;
            }
            self.happened.push_back(Happened::News(news));
        }
    }

    fn show(&mut self, dt: f64) -> Arc<Scene> {
        let mut scene = Scene {
            time: self.time,
            pace: self.pace(),
            ..Scene::default()
        };
        self.world.show(&mut scene);
        self.walking.follow(&scene);
        // the others see somebody walk by the clock on the wall, however fast the time goes
        let pace = scene.pace;
        let dt = if self.world.is_shared() && !pace.paused && pace.speed > 0.0 {
            dt / pace.speed
        } else {
            dt
        };
        if dt > 0.0 && self.seat.is_none() {
            for asked in self.walking.step(dt, &scene) {
                match asked {
                    Asked::Hurt => self.world.hurt(),
                    Asked::Use(thing) => self.world.act(Act::Use(thing)),
                    Asked::Jumped => self.happened.push_back(Happened::Jumped),
                }
            }
            let events = self.walking.take_events();
            self.happened.extend(events.into_iter().map(Happened::Walk));
        }
        scene.player = self.walking.show(dt);
        Arc::new(scene)
    }
}
