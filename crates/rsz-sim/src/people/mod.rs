// SPDX-License-Identifier: MPL-2.0
//! The people of a world: players on foot, aboard and at the desks, on ground which is there wherever one of them is.

pub mod doors;
pub mod reach;
pub mod streaming;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{Frame, PlayerId, VehicleId, WalkerId};
use rsz_vehicle::world::VehicleWorld;
use rsz_vehicle_def::fiz::Couplings;
use rsz_walk::check::{Checker, Refusal as WalkRefusal};
use rsz_walk::{
    Animator, Avatar, Body, Mode, People, SeatRef, VehicleMotion, WalkEvent, WalkInput, WalkState, WalkWorld,
    Walker,
};
use serde::{Deserialize, Serialize};

use crate::action::Rights;
use crate::happening::Happening;
use crate::load::Content;
use crate::objects::Objects;
use doors::Doors;
use streaming::Streaming;

/// Struck more slowly than this one only stumbles \[m/s\].
const HARMLESS: f64 = 1.5;
/// A fall faster than this ends as an accident does \[m/s\].
const DEADLY_FALL: f64 = 14.0;
/// How long it takes from an accident to being put back \[s\]: the picture is dark by then.
const PUT_BACK: f64 = 0.25;
/// And until all is over \[s\].
const RECOVERY: f64 = 2.85;
/// Vehicles nearer than this to somebody can be walked into \[m\], beside the half of their length ...
const VEHICLES_NEAR: f64 = 45.0;
/// ... and the forms of those nearer than this are worked out beforehand.
const FORMS_NEAR: f64 = 400.0;

/// Somebody who plays.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Player {
    /// Their number: 0 is the host, or a player alone.
    pub id: PlayerId,
    /// Their name, as others see it.
    pub name: String,
    /// What they may do.
    pub rights: Rights,
    /// What they wear, by a number.
    pub outfit: u32,
    /// Their person is moved by their own machine: here it is only shown and checked.
    pub remote: bool,
    /// The keys held for the launchers of the scenery, and whether shift is among them.
    pub keys: (Vec<u8>, bool),
}

/// A person in the world.
#[derive(Clone, Debug)]
pub struct Person {
    input: WalkInput,
    /// Where they go back to after an accident.
    home: (DVec3, f64),
    /// Since when they lie there \[s\].
    accident: Option<f64>,
    /// Put into the world, and there is no ground yet: they don't fall.
    waits: bool,
    /// The game of the player walks them on its own ground: they need none here.
    shown: bool,
    /// ... and this is how they are, to be told to others: a walker made of it doesn't know that they are getting up or climbing.
    own: Option<WalkState>,
    /// The torch in their hand is lit.
    torch: bool,
    checker: Option<Checker>,
    animator: Animator,
    avatar: Avatar,
}

/// A person as they are saved.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PersonState {
    player: Player,
    walker: Walker,
    home: (DVec3, f64),
    accident: Option<f64>,
    waits: bool,
    input: WalkInput,
}

/// The person of a player.
pub fn walker_of(player: PlayerId) -> WalkerId {
    WalkerId(player.0.into())
}

/// All people of a world, with what they walk on and in.
pub struct Folk {
    players: BTreeMap<PlayerId, Player>,
    persons: BTreeMap<WalkerId, Person>,
    people: People,
    world: WalkWorld,
    /// The vehicles which can be walked into now.
    given: BTreeSet<VehicleId>,
    /// Those whose forms are being worked out.
    asked: BTreeSet<VehicleId>,
    pub(crate) doors: Doors,
    ground: Streaming,
}

impl Default for Folk {
    fn default() -> Self {
        Self {
            players: BTreeMap::new(),
            persons: BTreeMap::new(),
            people: People::new(Body::default()),
            world: WalkWorld::new(),
            given: BTreeSet::new(),
            asked: BTreeSet::new(),
            doors: Doors::default(),
            ground: Streaming::default(),
        }
    }
}

/// The seat whose place this is: whoever is there sits on it.
pub fn seat_at(world: &WalkWorld, vehicle: VehicleId, position: DVec3) -> Option<SeatRef> {
    let seats = &world.vehicle(vehicle)?.walk().seats;
    let number = seats
        .iter()
        .position(|seat| seat.position.distance(position) < 0.05)?;
    let seat = u16::try_from(number).ok()?;
    Some(SeatRef { vehicle, seat })
}

/// Which people need ground chunks built in `rsz-sim`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GroundNeed {
    /// Every person not already walked by the renderer (singleplayer and host).
    All,
    /// Only local people (client: remote people are never checked here).
    LocalOnly,
    /// Skip building ground chunks (initial restore before `play_along` knows who is local).
    None,
}

impl Folk {
    /// Somebody comes into the world, on foot, at a place with ground below it.
    pub fn enter(&mut self, player: Player, position: DVec3, yaw: f64) {
        let id = walker_of(player.id);
        let walker = Walker::new(Frame::World, position, yaw, &self.people.body);
        self.persons.insert(
            id,
            Person {
                input: WalkInput::default(),
                home: (position, yaw),
                accident: None,
                waits: true,
                shown: false,
                own: None,
                torch: false,
                checker: player.remote.then(|| Checker::new(walker.state())),
                animator: Animator::new(),
                avatar: Avatar::default(),
            },
        );
        self.people.insert(id, walker);
        self.players.insert(player.id, player);
    }

    /// Somebody leaves the world.
    pub fn leave(&mut self, player: PlayerId) -> bool {
        let id = walker_of(player);
        self.persons.remove(&id);
        self.people.remove(id);
        self.players.remove(&player).is_some()
    }

    /// Who plays.
    pub fn players(&self) -> impl Iterator<Item = &Player> {
        self.players.values()
    }

    /// One of them.
    pub fn player(&self, id: PlayerId) -> Option<&Player> {
        self.players.get(&id)
    }

    /// One of them, to change their name or rights.
    pub fn player_mut(&mut self, id: PlayerId) -> Option<&mut Player> {
        self.players.get_mut(&id)
    }

    /// Whether a person is moved by another machine.
    #[cfg(feature = "net")]
    pub(crate) fn set_remote(&mut self, id: PlayerId, remote: bool) {
        let who = walker_of(id);
        if let Some(player) = self.players.get_mut(&id) {
            player.remote = remote;
        }
        let state = self.people.get(who).map(Walker::state);
        if let Some((person, state)) = self.persons.get_mut(&who).zip(state) {
            person.checker = remote.then(|| Checker::new(state));
        }
    }

    /// How a person is now.
    pub fn walker(&self, id: WalkerId) -> Option<&Walker> {
        self.people.get(id)
    }

    /// How a person is, as others are to be told.
    pub fn state(&self, id: WalkerId) -> Option<WalkState> {
        let own = self.persons.get(&id).and_then(|person| person.own);
        own.or_else(|| Some(self.people.get(id)?.state()))
    }

    /// Lights the torch of a player or puts it out, for the others to be told.
    pub fn set_torch(&mut self, player: PlayerId, lit: bool) {
        if let Some(person) = self.persons.get_mut(&walker_of(player)) {
            person.torch = lit;
        }
    }

    /// The torch of a person of this machine is lit.
    pub fn has_torch(&self, id: WalkerId) -> bool {
        self.persons.get(&id).is_some_and(|person| person.torch)
    }

    /// All persons.
    pub fn walkers(&self) -> impl Iterator<Item = (WalkerId, &Walker)> {
        self.people.iter()
    }

    /// How a person moves, for the figure others see.
    pub fn avatar(&self, id: WalkerId) -> Option<Avatar> {
        self.persons.get(&id).map(|person| person.avatar)
    }

    /// How dark it is before the eyes of a person after an accident, 0 to 1.
    pub fn darkness(&self, id: WalkerId) -> f32 {
        let since = self.persons.get(&id).and_then(|person| person.accident);
        since.map_or(0.0, |since| {
            let gone = if since < PUT_BACK {
                since / PUT_BACK
            } else {
                1.0 - (since - PUT_BACK - 1.4) / (RECOVERY - PUT_BACK - 1.4)
            };
            gone.clamp(0.0, 1.0) as f32
        })
    }

    /// The ground, the vehicles near the people and their doors.
    pub fn world(&self) -> &WalkWorld {
        &self.world
    }

    /// What somebody's keys and mouse ask for from now on. Turning the view, raising it and what is done once count for a single
    /// step; what was asked before the step came adds up.
    pub fn walk(&mut self, player: PlayerId, input: WalkInput) -> bool {
        let Some(person) = self.persons.get_mut(&walker_of(player)) else {
            return false;
        };
        let sound = |value: f32| if value.is_finite() { value } else { 0.0 };
        person.input = WalkInput {
            forward: sound(input.forward).clamp(-1.0, 1.0),
            right: sound(input.right).clamp(-1.0, 1.0),
            turn: person.input.turn + sound(input.turn),
            raise: person.input.raise + sound(input.raise),
            action: input.action.or(person.input.action),
            ..input
        };
        true
    }

    /// Puts a person somewhere at once.
    pub fn place(&mut self, id: WalkerId, frame: Frame, position: DVec3, yaw: f64) {
        let body = self.people.body;
        let Some(walker) = self.people.get_mut(id) else {
            return;
        };
        walker.teleport(frame, position, yaw, &body);
        let state = walker.state();
        if let Some(person) = self.persons.get_mut(&id) {
            person.waits = frame == Frame::World;
            person.shown = false;
            person.own = None;
            person.animator = Animator::new();
            if frame == Frame::World {
                person.home = (position, yaw);
            }
            if let Some(checker) = &mut person.checker {
                *checker = Checker::new(state);
            }
        }
    }

    /// Puts a person where another machine has them at once: somebody at the place of a seat sits on it, for one can't stand there.
    pub fn put_back(&mut self, id: WalkerId, frame: Frame, position: DVec3, yaw: f64) {
        let seat = match frame {
            Frame::Vehicle(vehicle) => seat_at(&self.world, vehicle, position),
            Frame::World => None,
        };
        if !seat.is_some_and(|seat| self.seat(id, seat)) {
            self.place(id, frame, position, yaw);
        }
    }

    /// Puts a person onto a seat at once. False: the vehicle or the seat isn't there.
    pub fn seat(&mut self, id: WalkerId, seat: SeatRef) -> bool {
        let Some(found) = self.world.seat(seat).cloned() else {
            return false;
        };
        self.place(id, Frame::Vehicle(seat.vehicle), found.position, found.yaw);
        if let Some(walker) = self.people.get_mut(id) {
            walker.mode = Mode::Sitting(seat);
        }
        true
    }

    /// Puts a person down at the desk of a cab, or on a seat at a window where the vehicle has no such desk. The form of the vehicle is
    /// worked out now if it isn't known.
    pub fn seat_at_desk(
        &mut self,
        id: WalkerId,
        vehicle: VehicleId,
        cab: u8,
        content: &Content,
        vehicles: &VehicleWorld,
    ) -> bool {
        self.give_vehicle(vehicle, content, vehicles);
        let Some(form) = self
            .world
            .vehicle(vehicle)
            .map(|vehicle| Arc::clone(vehicle.walk()))
        else {
            return false;
        };
        let at_window = || {
            let seats = form
                .seats
                .iter()
                .enumerate()
                .filter(|(_, seat)| seat.yaw.cos() > 0.9);
            seats.max_by(|one, other| one.1.position.x.abs().total_cmp(&other.1.position.x.abs()))
        };
        match form.driver_seat(cab).or_else(at_window) {
            Some((number, _)) => {
                u16::try_from(number).is_ok_and(|seat| self.seat(id, SeatRef { vehicle, seat }))
            }
            None => {
                // no seat at all: they stand in the middle of the floor
                let Some(place) = form.place_for(0) else {
                    return false;
                };
                self.place(id, Frame::Vehicle(vehicle), place, 0.0);
                true
            }
        }
    }

    /// The doors opened by hand.
    pub fn doors(&self) -> &Doors {
        &self.doors
    }

    /// Where the feet of somebody are in the world.
    pub fn feet(&self, id: WalkerId) -> Option<DVec3> {
        self.people.get(id)?.feet_in_world(&self.world)
    }

    /// Takes the state of a person another machine moves. An error says why it isn't believed; the person stays where they were then.
    pub fn show(&mut self, id: WalkerId, state: &WalkState, dt: f64) -> Result<(), WalkRefusal> {
        let body = self.people.body;
        let Some(person) = self.persons.get_mut(&id) else {
            return Ok(());
        };
        if let Some(checker) = &mut person.checker {
            checker.check(state, dt, &self.world, &body)?;
        }
        person.waits = false;
        self.people.set_guest(id, state);
        Ok(())
    }

    /// Where the game which walks the person of its player itself has them. They walk on its ground, so none is made here for them.
    pub fn show_own(&mut self, id: WalkerId, state: &WalkState) {
        self.show_unchecked(id, state);
        if let Some(person) = self.persons.get_mut(&id) {
            person.own = Some(*state);
        }
    }

    /// Whether the game walks this person itself (so `rsz-sim` only mirrors them).
    #[cfg(feature = "net")]
    pub(crate) fn is_shown(&self, id: WalkerId) -> bool {
        self.persons.get(&id).is_some_and(|person| person.shown)
    }

    /// Where another machine has a person, without a question: on the machine of another player, who is told by the host.
    /// They aren't walked or checked here, so no ground is made for them.
    pub fn show_unchecked(&mut self, id: WalkerId, state: &WalkState) {
        if let Some(person) = self.persons.get_mut(&id) {
            person.waits = false;
            person.shown = true;
            self.people.set_guest(id, state);
        }
    }

    /// Where the people are, for whatever is only simulated near them.
    pub(crate) fn places(&self) -> Vec<DVec3> {
        self.people
            .iter()
            .filter_map(|(_, walker)| walker.feet_in_world(&self.world))
            .collect()
    }

    /// Whose person is in a vehicle.
    pub fn aboard(&self, vehicle: VehicleId) -> impl Iterator<Item = WalkerId> + '_ {
        let frame = Frame::Vehicle(vehicle);
        let walkers = self.people.iter();
        walkers
            .filter(move |(_, walker)| walker.frame == frame)
            .map(|(id, _)| id)
    }

    fn give_vehicle(&mut self, id: VehicleId, content: &Content, vehicles: &VehicleWorld) {
        if self.given.contains(&id) {
            return;
        }
        let Some((vehicle, motion)) = vehicles.vehicle(id).zip(motion_of(vehicles, id)) else {
            return;
        };
        let Some(kind) = content.depot.of_stock(&vehicle.stock) else {
            return;
        };
        self.world.add_vehicle(id, Arc::clone(kind.walk()), motion);
        self.given.insert(id);
    }

    /// Brings the vehicles near the people to where they are now, with their doors and gangways, and the ground.
    pub(crate) fn follow(
        &mut self,
        content: &Arc<Content>,
        objects: &Objects,
        vehicles: &mut VehicleWorld,
        dt: f64,
        ground: GroundNeed,
    ) {
        if self.persons.is_empty() {
            return;
        }
        // where somebody in a vehicle is depends on where that is now, also when nothing is known of it yet
        let carrying: BTreeSet<VehicleId> = self
            .people
            .iter()
            .filter_map(|(_, walker)| match walker.frame {
                Frame::Vehicle(id) => Some(id),
                Frame::World => None,
            })
            .collect();
        for id in carrying {
            self.give_vehicle(id, content, vehicles);
            if let Some(motion) = motion_of(vehicles, id) {
                self.world.set_motion(id, motion);
            }
        }
        let places = self.places();
        let mut near = BTreeSet::new();
        for vehicle in vehicles.vehicles() {
            if vehicle.state.waiting {
                continue;
            }
            let half = 0.5 * vehicle.stock.definition.length();
            let position = vehicle.state.frame.position;
            let distance = places
                .iter()
                .map(|place| place.distance(position))
                .fold(f64::MAX, f64::min);
            if distance < VEHICLES_NEAR + half {
                near.insert(vehicle.id());
            } else if distance < FORMS_NEAR && !self.asked.contains(&vehicle.id()) {
                self.asked.insert(vehicle.id());
                if let Some(kind) = content
                    .depot
                    .of_stock(&vehicle.stock)
                    .filter(|kind| !kind.has_walk())
                {
                    // worked out beside the simulation, so that nobody waits for it once they are there
                    rayon::spawn(move || {
                        kind.walk();
                    });
                }
            }
        }
        let gone: Vec<VehicleId> = self.given.difference(&near).copied().collect();
        for id in gone {
            self.people.leave_vehicle(id, &self.world);
            self.world.remove_vehicle(id);
            self.given.remove(&id);
        }
        for id in &near {
            self.give_vehicle(*id, content, vehicles);
            if let Some(motion) = motion_of(vehicles, *id) {
                self.world.set_motion(*id, motion);
            }
        }
        self.doors.step(&mut self.world, vehicles, dt);
        for id in &near {
            for end in rsz_core::End::BOTH {
                let gangway = vehicles
                    .joined(*id, end, Couplings::GANGWAY)
                    .filter(|joint| near.contains(&joint.vehicle))
                    .map(|joint| (joint.vehicle, joint.end));
                let known = self.world.vehicle(*id).and_then(|vehicle| vehicle.coupled(end));
                if known != gangway {
                    self.world.uncouple(*id, end);
                    if let Some(other) = gangway {
                        self.world.couple((*id, end), other);
                    }
                }
            }
        }
        let mut riders: BTreeMap<VehicleId, u32> = BTreeMap::new();
        for (_, walker) in self.people.iter() {
            if let Frame::Vehicle(id) = walker.frame {
                *riders.entry(id).or_default() += 1;
            }
        }
        for id in vehicles.ids() {
            let count = riders.get(&id).copied().unwrap_or_default();
            if vehicles
                .vehicle(id)
                .is_some_and(|vehicle| vehicle.state.riders != count)
            {
                vehicles.set_riders(id, count);
            }
        }
        // ground for those who stand on it, or who could step down onto it
        let on_foot = self.people.iter().filter(|(_, walker)| match walker.frame {
            Frame::World => true,
            Frame::Vehicle(id) => vehicles
                .fleet()
                .vehicle(id)
                .is_some_and(|body| body.state.body.velocity.abs() < 12.0),
        });
        let (mut all, mut feet) = (Vec::new(), Vec::new());
        for (id, walker) in on_foot {
            let Some(place) = walker.feet_in_world(&self.world) else {
                continue;
            };
            all.push(place);
            let shown = self.persons.get(&id).is_some_and(|person| person.shown);
            let remote = u16::try_from(id.0)
                .ok()
                .and_then(|raw| self.players.get(&PlayerId(raw)))
                .is_some_and(|player| player.remote);
            let needs = match ground {
                GroundNeed::All => !shown,
                GroundNeed::LocalOnly => !shown && !remote,
                GroundNeed::None => false,
            };
            if needs {
                feet.push(place);
            }
        }
        self.ground.follow(&mut self.world, content, &feet);
        self.ground.follow_things(&mut self.world, content, objects, &all);
    }

    /// Everybody goes on by a step.
    pub(crate) fn step(&mut self, dt: f64, out: &mut Vec<Happening>) {
        if self.persons.is_empty() {
            return;
        }
        let mut inputs = BTreeMap::new();
        let mut held = Vec::new();
        for (id, person) in &mut self.persons {
            if person.checker.is_some() {
                continue;
            }
            if person.waits {
                // nobody falls out of a world which isn't there yet
                let feet = self
                    .people
                    .get(*id)
                    .and_then(|walker| walker.feet_in_world(&self.world));
                person.waits = !feet.is_some_and(|feet| self.world.ground().covers(feet));
            }
            let input = if person.accident.is_some() {
                WalkInput::default()
            } else {
                person.input
            };
            // what counts once
            person.input = WalkInput {
                turn: 0.0,
                raise: 0.0,
                action: None,
                ..person.input
            };
            if person.waits {
                held.push((*id, self.people.get(*id).copied()));
            }
            inputs.insert(*id, input);
        }
        let events = self.people.step(&inputs, dt, &self.world);
        for (id, walker) in held {
            if let Some((own, before)) = self.people.get_mut(id).zip(walker) {
                *own = before;
            }
        }
        for (id, event) in events {
            self.see_to(id, event, out);
        }
        let ids: Vec<WalkerId> = self.persons.keys().copied().collect();
        for id in ids {
            self.recover(id, dt, out);
            self.animate(id, dt);
        }
    }

    fn see_to(&mut self, id: WalkerId, event: WalkEvent, out: &mut Vec<Happening>) {
        let Some(person) = self.persons.get_mut(&id) else {
            return;
        };
        let mut is_hurt = false;
        match event {
            WalkEvent::Struck { speed, .. } => is_hurt = speed > HARMLESS,
            WalkEvent::Landed { speed } => is_hurt = speed > DEADLY_FALL,
            // where they got on or off is where they come to again
            WalkEvent::Frame {
                from: Frame::World, ..
            }
            | WalkEvent::Frame { to: Frame::World, .. } => {
                if let Some(walker) = self.people.get(id)
                    && walker.is_grounded()
                    && let Some(feet) = walker.feet_in_world(&self.world)
                    && self.world.ground().covers(feet)
                {
                    person.home = (feet, walker.yaw);
                }
            }
            WalkEvent::Lost => {
                let (home, yaw) = person.home;
                self.place(id, Frame::World, home, yaw);
                out.push(Happening::Person(id, event));
                return;
            }
            _ => {}
        }
        if is_hurt && person.accident.is_none() {
            person.accident = Some(0.0);
            out.push(Happening::Hurt(id));
        }
        out.push(Happening::Person(id, event));
    }

    fn recover(&mut self, id: WalkerId, dt: f64, _: &mut Vec<Happening>) {
        let Some(person) = self.persons.get_mut(&id) else {
            return;
        };
        let Some(since) = person.accident else { return };
        let now = since + dt;
        person.accident = (now < RECOVERY).then_some(now);
        if since < PUT_BACK && now >= PUT_BACK {
            let (home, yaw) = person.home;
            self.place(id, Frame::World, home, yaw);
        }
    }

    fn animate(&mut self, id: WalkerId, dt: f64) {
        let body = self.people.body;
        if let Some((person, walker)) = self.persons.get_mut(&id).zip(self.people.get(id)) {
            let pull = self.world.pull(walker.frame, walker.position);
            person.avatar = person.animator.update(&walker.state(), pull, dt, &body);
        }
    }

    /// The people as they are to be saved.
    pub(crate) fn save(&self) -> Vec<PersonState> {
        let one = |player: &Player| {
            let id = walker_of(player.id);
            let person = self.persons.get(&id)?;
            Some(PersonState {
                player: player.clone(),
                walker: *self.people.get(id)?,
                home: person.home,
                accident: person.accident,
                waits: person.waits,
                input: person.input,
            })
        };
        self.players.values().filter_map(one).collect()
    }

    /// Everybody is as they were saved, and nobody else is there.
    pub(crate) fn restart(&mut self, states: &[PersonState]) {
        self.players.clear();
        self.persons.clear();
        self.people = People::new(self.people.body);
        self.restore(states);
    }

    /// Puts saved people into an empty world.
    fn restore(&mut self, states: &[PersonState]) {
        for state in states {
            let id = walker_of(state.player.id);
            let numbers = [state.walker.position, state.walker.velocity, state.home.0];
            if !numbers.iter().all(|numbers| numbers.is_finite()) {
                continue;
            }
            self.enter(state.player.clone(), state.home.0, state.home.1);
            self.people.insert(id, state.walker);
            if let Some(person) = self.persons.get_mut(&id) {
                person.accident = state.accident;
                person.waits = state.waits;
                person.input = state.input;
                if let Some(checker) = &mut person.checker {
                    *checker = Checker::new(state.walker.state());
                }
            }
        }
    }

    /// All ground near the people, for a renderer which has none of its own, or to look at.
    pub fn ground(&self) -> &Streaming {
        &self.ground
    }
}

/// How a vehicle moves, for those who stand in it.
pub(crate) fn motion_of(vehicles: &VehicleWorld, id: VehicleId) -> Option<VehicleMotion> {
    let motion = vehicles.motion(id)?;
    Some(VehicleMotion {
        pose: motion.pose,
        velocity: motion.velocity,
        angular_velocity: motion.angular_velocity,
        acceleration: motion.acceleration,
    })
}
