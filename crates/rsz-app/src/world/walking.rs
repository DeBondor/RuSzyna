// SPDX-License-Identifier: MPL-2.0
//! The player on foot: what the keys ask for, the ground and the vehicles around them, and what becomes of an accident.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, Frame, VehicleId, WalkerId};
use rsz_walk::ground::{ChunkId, GroundChunk};
use rsz_walk::vehicle::OpeningKind;
use rsz_walk::{
    Animator, Body, Mode, People, Posture, SeatRef, VehicleMotion, VehicleWalk, WalkAction, WalkEvent,
    WalkInput, WalkState, WalkWorld, Walker,
};

use crate::content::vehicle::VehicleKind;
use crate::world::scene::{PlayerScene, Scene, Usable, VehicleScene};
use crate::world::{Me, Thing};

/// The player's own person among the people here. Others have the numbers the world gives them, which are smaller.
const ME: WalkerId = WalkerId(u32::MAX);
/// How far one reaches for a door, metres.
const REACH: f64 = 1.9;
/// How long the darkness after an accident takes to come, to stay and to go, seconds.
const DARKNESS: [f64; 3] = [0.25, 1.4, 1.2];
/// Struck more slowly than this one only stumbles, m/s.
const HARMLESS: f64 = 1.5;
/// A fall faster than this ends as an accident does, m/s.
const DEADLY_FALL: f64 = 14.0;

/// What the keys and the mouse ask for now.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controls {
    /// -1 to 1.
    pub forward: f32,
    /// -1 to 1.
    pub right: f32,
    /// Held.
    pub run: bool,
    /// Held.
    pub jump: bool,
    /// Held.
    pub crouch: bool,
    /// All the turning of the view since the start: radians to the left, and up.
    pub turned: DVec2,
    /// How many times the use key was pressed since the start.
    pub uses: u32,
    /// The torch is on.
    pub torch: bool,
}

/// The accident and the way back from it.
#[derive(Clone, Copy, Debug, Default)]
struct Accident {
    since: Option<f64>,
    moved: bool,
}

impl Accident {
    fn darkness(&self) -> f32 {
        let Some(since) = self.since else { return 0.0 };
        let [come, stay, go] = DARKNESS;
        let dark = if since < come {
            since / come
        } else {
            1.0 - (since - come - stay) / go
        };
        dark.clamp(0.0, 1.0) as f32
    }
}

/// What the runner has to do after a step.
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    /// The use key on something which is the world's.
    Use(Thing),
    /// The view jumped.
    Jumped,
    /// The player had an accident, or fell out of the world.
    Hurt,
}

/// The player and all they can touch.
pub struct Walking {
    world: WalkWorld,
    people: People,
    animator: Animator,
    body: Body,
    controls: Controls,
    turned: DVec2,
    used: u32,
    /// The walkable forms known of the kinds of vehicles, by the addresses of the kinds.
    forms: HashMap<usize, Arc<VehicleWalk>>,
    /// Which form each vehicle has now.
    given: HashMap<VehicleId, (usize, bool)>,
    /// Where the player goes back to after an accident.
    home: (DVec3, f64),
    accident: Accident,
    /// The place the player waits at until there is ground.
    waiting: bool,
    events: Vec<WalkEvent>,
}

fn address(kind: &Arc<VehicleKind>) -> usize {
    Arc::as_ptr(kind) as usize
}

impl Walking {
    /// Somebody standing in the world.
    pub fn new(position: DVec3, yaw: f64) -> Self {
        let body = Body::default();
        let mut people = People::new(body);
        people.insert(ME, Walker::new(Frame::World, position, yaw, &body));
        Self {
            world: WalkWorld::new(),
            people,
            animator: Animator::new(),
            body,
            controls: Controls::default(),
            turned: DVec2::ZERO,
            used: 0,
            forms: HashMap::new(),
            given: HashMap::new(),
            home: (position, yaw),
            accident: Accident::default(),
            waiting: true,
            events: Vec::new(),
        }
    }

    /// What the keys ask for from now on.
    pub fn set_controls(&mut self, controls: Controls) {
        self.controls = controls;
    }

    /// A piece of the ground came.
    pub fn add_ground(&mut self, id: ChunkId, chunk: Arc<GroundChunk>) {
        self.world.add_chunk(id, chunk);
    }

    /// A piece of the ground is no longer needed.
    pub fn drop_ground(&mut self, id: ChunkId) {
        self.world.remove_chunk(id);
    }

    /// The walkable form of a kind of vehicles is known. Those which are there get it at the next step.
    pub fn add_form(&mut self, kind: &Arc<VehicleKind>, form: Arc<VehicleWalk>) {
        self.forms.insert(address(kind), form);
    }

    /// Puts the player somewhere at once.
    pub fn place(&mut self, frame: Frame, position: DVec3, yaw: f64) {
        if let Some(me) = self.people.get_mut(ME) {
            me.teleport(frame, position, yaw, &self.body);
            // the host of a session puts back who sits, too
            if let Frame::Vehicle(vehicle) = frame
                && let Some(seat) = rsz_sim::people::seat_at(&self.world, vehicle, position)
            {
                me.mode = Mode::Sitting(seat);
            }
        }
        self.animator = Animator::new();
        self.waiting = frame == Frame::World;
        if frame == Frame::World {
            self.home = (position, yaw);
        }
    }

    /// Puts the player onto the driver's seat of a cab, or of a vehicle without that cab onto a seat at a window. Nothing happens
    /// when its form isn't known or has no seats.
    pub fn take_seat(&mut self, vehicle: VehicleId, cab: u8) -> bool {
        let Some(form) = self
            .world
            .vehicle(vehicle)
            .map(|vehicle| Arc::clone(vehicle.walk()))
        else {
            return false;
        };
        let at_window = || {
            let ahead = form
                .seats
                .iter()
                .enumerate()
                .filter(|(_, seat)| seat.yaw.cos() > 0.9);
            ahead.max_by(|a, b| a.1.position.x.abs().total_cmp(&b.1.position.x.abs()))
        };
        let Some((number, seat)) = form.driver_seat(cab).or_else(at_window) else {
            return false;
        };
        let (position, yaw) = (seat.exit, seat.yaw);
        self.place(Frame::Vehicle(vehicle), position, yaw);
        if let (Ok(seat), Some(me)) = (u16::try_from(number), self.people.get_mut(ME)) {
            me.mode = Mode::Sitting(SeatRef { vehicle, seat });
            me.position = form.seats.get(number).map_or(position, |seat| seat.position);
        }
        true
    }

    /// The player is as they were before: a vehicle they were in has to have its form.
    pub fn resume(&mut self, state: &WalkState) {
        self.place(state.frame, state.position, state.yaw);
        let Some(me) = self.people.get_mut(ME) else { return };
        me.pitch = state.pitch;
        if let (Frame::Vehicle(vehicle), Posture::Sitting(seat)) = (state.frame, state.posture) {
            // by its place: in another form than it was the numbers may be others
            let mut state = WalkState {
                posture: Posture::Sitting(seat),
                ..*state
            };
            rsz_sim::net::fit_seat(&self.world, &mut state);
            if let Posture::Sitting(seat) = state.posture
                && let Some(place) = self
                    .world
                    .seat(SeatRef { vehicle, seat })
                    .map(|seat| seat.position)
                && place.distance(state.position) < 0.3
            {
                me.mode = Mode::Sitting(SeatRef { vehicle, seat });
                me.position = place;
            }
        }
    }

    /// Whether the walkable form of a vehicle is known.
    pub fn has_form(&self, vehicle: VehicleId) -> bool {
        self.given.get(&vehicle).is_some_and(|given| given.1)
    }

    /// The player for others.
    pub fn me(&self) -> Me {
        let walker = self.people.get(ME);
        Me {
            state: walker.copied().unwrap_or_else(|| self.at_home()).state(),
            driving: walker.and_then(|walker| self.driving(walker)),
            waits: false,
            torch: self.controls.torch,
        }
    }

    fn at_home(&self) -> Walker {
        Walker::new(Frame::World, self.home.0, self.home.1, &self.body)
    }

    fn driving(&self, walker: &Walker) -> Option<(VehicleId, u8)> {
        let Mode::Sitting(seat) = walker.mode else {
            return None;
        };
        Some((seat.vehicle, self.world.seat(seat)?.driver?))
    }

    /// Everything there is to walk on, for whoever looks for something in it.
    pub fn world(&self) -> &WalkWorld {
        &self.world
    }

    /// What happened to the player since this was asked last.
    pub fn take_events(&mut self) -> Vec<WalkEvent> {
        std::mem::take(&mut self.events)
    }

    /// Brings the vehicles to where the scene has them.
    pub fn follow(&mut self, scene: &Scene) {
        let gone: Vec<VehicleId> = self
            .given
            .keys()
            .filter(|id| scene.vehicle(**id).is_none())
            .copied()
            .collect();
        for id in gone {
            self.people.leave_vehicle(id, &self.world);
            self.world.remove_vehicle(id);
            self.given.remove(&id);
        }
        for vehicle in &scene.vehicles {
            self.follow_vehicle(vehicle);
        }
        for vehicle in &scene.vehicles {
            for (end, wanted) in End::BOTH.into_iter().zip(vehicle.coupled) {
                let now = self
                    .world
                    .vehicle(vehicle.id)
                    .and_then(|known| known.coupled(end));
                if now == wanted {
                    continue;
                }
                self.world.uncouple(vehicle.id, end);
                if let Some(other) = wanted {
                    self.world.couple((vehicle.id, end), other);
                }
            }
        }
    }

    fn follow_vehicle(&mut self, vehicle: &VehicleScene) {
        let kind = address(&vehicle.kind);
        let form = self.forms.get(&kind);
        let given = (kind, form.is_some());
        if self.given.get(&vehicle.id) != Some(&given) {
            let form = form.cloned().unwrap_or_else(|| Arc::new(vehicle.kind.solid()));
            self.world.add_vehicle(vehicle.id, form, vehicle.motion);
            self.given.insert(vehicle.id, given);
        }
        let Some(known) = self.world.vehicle(vehicle.id) else {
            return;
        };
        if known.motion() != &vehicle.motion {
            self.world.set_motion(vehicle.id, vehicle.motion);
        }
        for (opening, open) in vehicle.doors.iter().enumerate() {
            let open = f64::from(*open);
            let now = self
                .world
                .vehicle(vehicle.id)
                .map(|known| known.openness(opening));
            if now.is_some_and(|now| (now - open).abs() > 1e-6) {
                self.world.set_door(vehicle.id, opening, open);
            }
        }
    }

    /// The door the player looks at, by hand or not, and whether it is open.
    fn door(&self) -> Option<(VehicleId, usize, bool)> {
        let me = self.people.get(ME)?;
        let (feet, eyes) = (me.feet_in_world(&self.world)?, me.eyes_in_world(&self.world)?);
        let ahead = eyes.rotation * DVec3::Z;
        let mut best: Option<(f64, (VehicleId, usize, bool))> = None;
        for (id, vehicle) in self.world.vehicles() {
            let motion: &VehicleMotion = vehicle.motion();
            if motion.pose.position.distance(feet) > 60.0 {
                continue;
            }
            let local = motion.pose.to_local(feet);
            for (number, opening) in vehicle.walk().openings.iter().enumerate() {
                let by_hand = matches!(opening.kind, OpeningKind::Side(_) | OpeningKind::Manual);
                if !by_hand || opening.distance(local) > REACH || (local.y - opening.center.y).abs() > 1.8 {
                    continue;
                }
                let middle = motion.pose.to_parent(opening.center + DVec3::Y);
                let score = (middle - eyes.position).normalize_or_zero().dot(ahead);
                if score > 0.35 && best.is_none_or(|best| score > best.0) {
                    best = Some((score, (id, number, vehicle.openness(number) > 0.5)));
                }
            }
        }
        best.map(|best| best.1)
    }

    fn usable(&self) -> Option<(Usable, Option<WalkAction>, Option<Thing>)> {
        let me = self.people.get(ME)?;
        if matches!(me.mode, Mode::Sitting(_)) {
            return Some((Usable::StandUp, Some(WalkAction::Stand), None));
        }
        if let Some(rsz_walk::Usable::Seat(seat)) = rsz_walk::usable(me, &self.world) {
            return Some((Usable::Seat, Some(WalkAction::Sit(seat)), None));
        }
        let (vehicle, opening, open) = self.door()?;
        Some((Usable::Door { open }, None, Some(Thing::Door(vehicle, opening))))
    }

    /// Moves the player on by `dt` seconds. The world has to be brought to its new place before.
    pub fn step(&mut self, dt: f64, scene: &Scene) -> Vec<Asked> {
        let mut asked = Vec::new();
        for person in &scene.people {
            self.people.set_guest(person.id, &person.state);
        }
        if self.waiting {
            // nobody falls out of a world which isn't there yet
            let here = self.people.get(ME).and_then(|me| me.feet_in_world(&self.world));
            if here.is_some_and(|here| self.world.ground().covers(here)) {
                self.waiting = false;
            } else {
                self.turned = self.controls.turned;
                self.used = self.controls.uses;
                return asked;
            }
        }
        let turn = self.controls.turned - self.turned;
        self.turned = self.controls.turned;
        let mut input = WalkInput {
            forward: self.controls.forward.clamp(-1.0, 1.0),
            right: self.controls.right.clamp(-1.0, 1.0),
            turn: turn.x as f32,
            raise: turn.y as f32,
            run: self.controls.run,
            jump: self.controls.jump,
            crouch: self.controls.crouch,
            action: None,
        };
        if self.accident.since.is_some() {
            input = WalkInput::default();
            self.used = self.controls.uses;
        }
        if self.used != self.controls.uses {
            self.used = self.controls.uses;
            if let Some((_, action, thing)) = self.usable() {
                input.action = action;
                asked.extend(thing.map(Asked::Use));
            }
        }
        let events = self.people.step(&BTreeMap::from([(ME, input)]), dt, &self.world);
        for (_, event) in events {
            match event {
                WalkEvent::Struck { speed, .. } if speed > HARMLESS => self.begin_accident(&mut asked),
                WalkEvent::Landed { speed } if speed > DEADLY_FALL => self.begin_accident(&mut asked),
                WalkEvent::Lost => {
                    self.place(Frame::World, self.home.0, self.home.1);
                    asked.extend([Asked::Hurt, Asked::Jumped]);
                }
                _ => {}
            }
            self.events.push(event);
        }
        if self.end_accident(dt) {
            asked.push(Asked::Jumped);
        }
        asked
    }

    fn begin_accident(&mut self, asked: &mut Vec<Asked>) {
        if self.accident.since.is_none() {
            asked.push(Asked::Hurt);
            self.accident = Accident {
                since: Some(0.0),
                moved: false,
            };
        }
    }

    /// Goes on with the darkness; true when the player was put back.
    fn end_accident(&mut self, dt: f64) -> bool {
        let Some(since) = &mut self.accident.since else {
            return false;
        };
        *since += dt;
        let now = *since;
        if now > DARKNESS.iter().sum() {
            self.accident = Accident::default();
        } else if now > DARKNESS[0] && !self.accident.moved {
            self.accident.moved = true;
            let (position, yaw) = self.home;
            self.place(Frame::World, position, yaw);
            self.waiting = false;
            return true;
        }
        false
    }

    /// The player for a picture. `dt` is the time since the last one, 0 when nothing moved.
    pub fn show(&mut self, dt: f64) -> Option<PlayerScene> {
        let me = self.people.get(ME)?;
        let state = me.state();
        let place = me.position;
        let pull = self.world.pull(me.frame, place);
        let avatar = self.animator.update(&state, pull, dt, &self.body);
        let me = self.people.get(ME)?;
        let seat = match me.mode {
            Mode::Sitting(seat) => self.world.seat(seat).map_or(0.45, |seat| seat.cushion as f32),
            _ => 0.45,
        };
        Some(PlayerScene {
            frame: me.frame,
            feet: me.position,
            eyes: me.eyes(),
            yaw: me.yaw,
            pitch: me.pitch,
            avatar,
            seat,
            turned: self.turned,
            usable: self.usable().map(|usable| usable.0),
            torch: self.controls.torch,
            blackout: self.accident.darkness(),
        })
    }
}
