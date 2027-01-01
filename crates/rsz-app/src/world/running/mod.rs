// SPDX-License-Identifier: MPL-2.0
//! A scenery which lives: the simulation of `rsz-sim` behind the line. The trains drive by their timetables, signals and events work,
//! and who sits down in a cab drives.
//!
//! The simulation goes in frames of two steps, so every second step of the runner is one of its frames and the one between shows the
//! trains half way. The player's person is walked by the runner, as anywhere in the game, and only shown to the simulation.

mod brake_buttons;
mod company;
mod dispatch;
mod drive;
pub mod facts;
mod instructor;
mod kinds;
mod lesson;
mod making;
pub mod noises;
pub mod outside;
mod panel;
pub mod panels;
mod shape;
mod works;

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{InstanceId, PlayerId, Pose, TrackId, VehicleId};
use rsz_input::{Command, Phase, steps_of};
use rsz_launcher_core::text::Message;
use rsz_model::Motion;
use rsz_scenery::Name;
use rsz_sim::load::kind::{Kind, KindKey};
use rsz_sim::objects::{ObjectState, States};
use rsz_sim::pace::blend;
use rsz_sim::{Action, FRAME, Happening, Leaving, Refusal, Simulation};
use rsz_track::Cleared;
use rsz_vfs::UserDir;
use rsz_walk::vehicle::OpeningKind;
use rsz_walk::{VehicleMotion, VehicleWalk};

use crate::content::Content;
use crate::content::vehicle::VehicleKind;
use crate::devices::programs::Board;
use crate::session::Party;
use crate::session::saving::{SaveWish, Saver};
use crate::stage::line::levers;
use crate::text::{plain, say, say_with};
use crate::world::looks;
use crate::world::scene::{
    CabScene, DrivingScene, Looked, ModelChange, ObstacleScene, Scene, VehicleScene, VehicleShake,
};
use crate::world::weather::weather_scene;
use crate::world::{Act, Me, News, Pace, Thing, World};
use company::Company;
use drive::Drive;
use facts::Reporter;
use facts::rules::RulesFacts;
use kinds::Kinds;
pub use making::RunningMaker;
use outside::{Outside, Within};
use shape::Shape;

/// The forms of the vehicles this near to the start are worked out while the game loads, metres.
const FORMS_FIRST: f64 = 150.0;
/// The parts of vehicles this near to the player are looked at in every frame, metres.
const CLOSE: f64 = 120.0;
/// Those of vehicles which move are this far, metres.
const LIVELY: f64 = 700.0;
/// So many frames go by between two looks at a vehicle which stands farther away than [`CLOSE`], and at one beyond [`LIVELY`].
const SELDOM: [u64; 2] = [5, 25];
/// Frames a cab is asked for again when the player was just put into it.
const LONGEST_WAY: u32 = 50;
/// The assistant is asked this many frames apart.
const ADVISED: u64 = 10;
/// What the trains left of the snow is told anew once in so many seconds, as the original looks at it.
const SWEPT_EVERY: f64 = 1.0;

/// What is kept of a vehicle.
struct Kept {
    name: Name,
    kind: Arc<VehicleKind>,
    /// The same for the simulation.
    own: Option<Arc<Kind>>,
    shape: Shape,
}

/// The running scenery.
pub struct RunningWorld {
    content: Arc<Content>,
    simulation: Party,
    kinds: Kinds,
    me: PlayerId,
    place: DVec3,
    /// How the person of the player was in the last frame.
    person: Option<rsz_walk::WalkState>,
    /// The others.
    company: Company,
    saver: Saver,
    /// How far the player has driven \[m\].
    driven: f64,
    /// The cab the player sat down in last, asked for once.
    seat: Option<(VehicleId, u8)>,
    /// They sit there, or stood up.
    sits: bool,
    /// The vehicle the player was in last, and who was the conductor of its train.
    conductor: Option<(VehicleId, Option<PlayerId>)>,
    /// Frames that cab was waited for.
    waited: u32,
    /// The next step is the second one of a frame.
    halfway: bool,
    /// The last frame was one: in a session the time may stand still.
    moved: bool,
    kept: BTreeMap<VehicleId, Kept>,
    names: shape::Names,
    /// The forms the player walks in, by the addresses of the kinds.
    forms: HashMap<usize, Arc<VehicleWalk>>,
    objects: Arc<States>,
    /// How the tracks look, and the number of the simulation for that.
    tracks: Option<Arc<rsz_track::State>>,
    outlook: u64,
    /// What the trains left of the snow, the number of the simulation for that, and when it was asked.
    swept: Option<Arc<BTreeMap<TrackId, Cleared>>>,
    sweeps: u64,
    swept_at: f64,
    models: Arc<BTreeMap<InstanceId, ModelChange>>,
    /// What an instructor has put down.
    obstacles: Arc<[ObstacleScene]>,
    disconnectors: Option<Arc<[rsz_track::catenary::Switch]>>,
    /// Whether each track-side protection point model is currently hidden by its memory cell.
    hidden_points: Vec<bool>,
    /// Buttons pressed by hand, to be let go after the next frame.
    pressed: Vec<Command>,
    cab: Option<Arc<CabScene>>,
    driving: Option<Arc<DrivingScene>>,
    /// The lesson of the scenery, as long as it runs.
    lesson: Option<Box<lesson::Running>>,
    asked: Option<Thing>,
    looked: Option<Arc<Looked>>,
    outside: Outside,
    cuts: u32,
    /// The day and the clock of the last scene, to see it jump.
    clock: Option<(rsz_weather::Date, f64)>,
    news: Vec<News>,
    /// What is kept of the drive in the player's folders.
    drive: Option<Drive>,
    displays: crate::displays::watch::Watcher,
    noises: noises::Noises,
    reporter: Reporter,
    /// The player's folder, for the logs of the physics.
    data: Option<UserDir>,
}

/// More than the clock goes on by between two scenes \[s\], however fast the time goes.
const JUMP: f64 = 10.0;
const DAY: f64 = 86_400.0;

/// Whether the clock went from one time to another by a jump. Midnight is none.
fn is_jump(before: (rsz_weather::Date, f64), now: (rsz_weather::Date, f64)) -> bool {
    let went = (now.1 - before.1).abs();
    if before.0 == now.0 {
        went > JUMP
    } else {
        DAY - went > JUMP
    }
}

/// Whether an action is a key which moves the clock on.
fn moves_the_clock(action: &Action) -> bool {
    matches!(
        action,
        Action::Cab {
            command: Command::TimeJump | Command::TimeJumpLarge | Command::TimeJumpSmall,
            ..
        }
    )
}

fn address(kind: &Arc<VehicleKind>) -> usize {
    Arc::as_ptr(kind) as usize
}

impl RunningWorld {
    fn new(
        content: &Arc<Content>,
        simulation: Party,
        kinds: Kinds,
        saver: Saver,
        ears: &Arc<noises::Ears>,
        rules: RulesFacts,
    ) -> Self {
        let me = simulation.me();
        let place = simulation.folk().feet(rsz_sim::walker_of(me));
        let desk = simulation.desks().of_player(me);
        let seat = desk.and_then(|id| Some((id, simulation.desks().get(id)?.place)));
        let mut world = Self {
            content: Arc::clone(content),
            simulation,
            kinds,
            me,
            place: place.unwrap_or(DVec3::ZERO),
            person: None,
            company: Company::default(),
            saver,
            driven: 0.0,
            sits: seat.is_some(),
            conductor: None,
            seat,
            waited: 0,
            halfway: false,
            moved: false,
            kept: BTreeMap::new(),
            names: shape::Names::default(),
            forms: HashMap::new(),
            objects: Arc::default(),
            tracks: None,
            outlook: 0,
            swept: None,
            sweeps: 0,
            swept_at: f64::NEG_INFINITY,
            models: Arc::default(),
            obstacles: Arc::default(),
            disconnectors: None,
            hidden_points: vec![false; content.point_models.len()],
            pressed: Vec::new(),
            cab: None,
            driving: None,
            lesson: lesson::Running::of(content).map(Box::new),
            asked: None,
            looked: None,
            outside: Outside::default(),
            cuts: 0,
            clock: None,
            news: Vec::new(),
            drive: None,
            displays: Default::default(),
            noises: noises::Noises::new(Arc::clone(ears), content.files.clone(), content.seed),
            reporter: Reporter::new(content, rules),
            data: None,
        };
        world.look_over(true);
        world
    }

    /// The simulation, for whoever wants to know more than is drawn.
    pub fn simulation(&self) -> &Simulation {
        &self.simulation
    }

    /// The simulation with whoever shares it.
    pub fn party(&self) -> &Party {
        &self.simulation
    }

    /// Works out how one walks in the vehicles around, or reads it where it was kept. The simulation needs it as well, and would do it anew.
    fn prepare_forms(&mut self, cache: Option<&UserDir>) {
        use rayon::prelude::*;

        let near = self.simulation.view();
        let near = near
            .vehicles()
            .filter(|seen| seen.pose.position.distance(self.place) < FORMS_FIRST);
        let mut wanted: HashMap<usize, (Arc<VehicleKind>, VehicleId)> = HashMap::new();
        for seen in near {
            if let Some(kept) = self.kept.get(&seen.id()) {
                let first = || (Arc::clone(&kept.kind), seen.id());
                wanted.entry(address(&kept.kind)).or_insert_with(first);
            }
        }
        let content = &self.content;
        let made: Vec<_> = wanted
            .into_par_iter()
            .map(|(_, (kind, id))| {
                let form = crate::stage::trains::form(content, &kind, cache);
                (id, Arc::new(form))
            })
            .collect();
        for (id, form) in made {
            if let Some(kind) = self.simulation.view().kind(id) {
                kind.set_walk(form);
            }
        }
    }

    /// Looks at the vehicles after a frame. `all`: also at those far away.
    fn look_over(&mut self, all: bool) {
        self.kinds.receive();
        let frame = self.simulation.frames();
        let view = self.simulation.view();
        let inside = self.simulation.desks().of_player(self.me);
        self.kept.retain(|id, _| view.vehicle(*id).is_some());
        for seen in view.vehicles() {
            let id = seen.id();
            if !self.kept.contains_key(&id) {
                let Some(kind) = self.kinds.find(&self.content, seen.vehicle()) else {
                    continue;
                };
                let kept = Kept {
                    name: seen.name().into(),
                    kind,
                    own: view.kind(id),
                    shape: Shape::default(),
                };
                self.kept.insert(id, kept);
            }
            let Some(kept) = self.kept.get_mut(&id) else {
                continue;
            };
            let away = seen.pose.position.distance_squared(self.place);
            let near = away < LIVELY * LIVELY;
            let every = if away < CLOSE * CLOSE || near && seen.velocity().abs() > 0.01 {
                1
            } else {
                SELDOM[usize::from(!near)]
            };
            if all || (frame + u64::from(id.0)).is_multiple_of(every) {
                let desk = self.simulation.desks().get(id);
                let form = self.forms.get(&address(&kept.kind));
                let look = shape::Look {
                    simulation: &self.simulation,
                    seen: &seen,
                    kind: &kept.kind,
                    form: form.map(|form| &**form),
                    own: kept.own.as_deref(),
                    cab: desk.map(|desk| (&desk.cab, desk.place)),
                    from_cab: inside == Some(id),
                };
                kept.shape.update(&look, &mut self.names);
            }
        }
        let objects_changed = !Arc::ptr_eq(&self.objects, view.objects());
        let mut points_changed = false;
        for (slot, &(point, _)) in self.hidden_points.iter_mut().zip(&self.content.point_models) {
            let hidden = self.simulation.is_point_hidden(point);
            if *slot != hidden {
                *slot = hidden;
                points_changed = true;
            }
        }
        if objects_changed || points_changed {
            let last = if objects_changed {
                std::mem::replace(&mut self.objects, Arc::clone(view.objects()))
            } else {
                Arc::clone(&self.objects)
            };
            let mut models = changes(
                &self.content,
                self.simulation.events().program(),
                &self.objects,
                &last,
                &self.models,
                self.simulation.time(),
            );
            for (&hidden, &(_, id)) in self.hidden_points.iter().zip(&self.content.point_models) {
                if hidden {
                    models.insert(
                        id,
                        ModelChange {
                            hidden: true,
                            ..ModelChange::default()
                        },
                    );
                }
            }
            self.models = Arc::new(models);
        }
    }

    /// Whoever sits down at the desk of a cab drives, and whoever gets up leaves it.
    fn follow_seat(&mut self, driving: Option<(VehicleId, u8)>) {
        if driving == self.seat {
            // who stands in the cab has the train as long as they are there, also who took it over standing beside its driver
            if driving.is_none() && self.simulation.frames().is_multiple_of(SELDOM[1]) && self.went_away() {
                let left = self.simulation.act(self.me, &Action::LeaveCab(Leaving::Braked));
                if left.is_ok() {
                    self.news.push(News::Say(say("say.cab_left")));
                }
            }
            return;
        }
        let at = self.simulation.desks().of_player(self.me);
        let before = std::mem::replace(&mut self.seat, driving);
        match driving {
            Some((vehicle, cab)) => match self.simulation.act(self.me, &Action::TakeCab { vehicle, cab }) {
                // who was put into a train far away is there for the simulation some frames later
                Err(Refusal::TooFar) if self.waited < LONGEST_WAY => {
                    self.waited += 1;
                    self.seat = before;
                    return;
                }
                // in a session it takes a moment: `Happening::CabTaken` tells of it
                Ok(()) => {}
                Err(Refusal::NothingToDo | Refusal::NoSuchThing) => {
                    self.news.push(News::Say(say("say.no_controls")));
                }
                Err(why) => self.refuse(why),
            },
            None => {
                if let Some(vehicle) = at {
                    // a train the program drives while the player looks on goes on by itself
                    let person = self.simulation.driver(vehicle).is_none_or(|driver| driver.person);
                    if !person {
                        let _ = self
                            .simulation
                            .act(self.me, &Action::LeaveCab(Leaving::ToComputer));
                    } else if !self.went_away() {
                        // some controls are out of reach from the seat: they keep the train while they are in the cab
                        self.news.push(News::Say(say("say.cab_stood")));
                    }
                }
            }
        }
        self.waited = 0;
    }

    /// The player came to another desk without walking there, by the keys for it or with the computer: they sit there from now on.
    fn follow_desk(&mut self) {
        for moved in self.simulation.desks_mut().take_moved() {
            if moved.player != self.me {
                continue;
            }
            let (vehicle, cab) = (moved.vehicle, moved.cab);
            self.simulation
                .seat_person(rsz_sim::walker_of(self.me), vehicle, cab);
            let form = self.simulation.folk().world().vehicle(vehicle);
            let has_seat = form.is_some_and(|form| form.walk().driver_seat(cab).is_some());
            // so that they aren't taken for somebody who gets up, or sits down anew
            self.seat = has_seat.then_some((vehicle, cab));
            self.waited = 0;
            self.news.push(News::Sit(vehicle, cab));
        }
    }

    /// Whether the player has a desk which is out of their reach.
    fn went_away(&self) -> bool {
        self.simulation.desks().of_player(self.me).is_some() && !self.simulation.is_at_controls(self.me)
    }

    fn refuse(&mut self, why: Refusal) {
        let [en, pl] = why.text();
        self.news.push(News::Say(Message {
            key: why.key().to_owned(),
            pl: pl.to_owned(),
            en: en.to_owned(),
        }));
    }

    /// Does something. Why it can't be done is told, unless there was nothing to be done with the thing at all.
    fn attempt(&mut self, action: &Action) {
        match self.simulation.act(self.me, action) {
            Ok(()) | Err(Refusal::NoCab | Refusal::NothingToDo | Refusal::NoSuchThing) => {}
            Err(Refusal::Locked) if moves_the_clock(action) => self.tell_clock_locked(),
            Err(why) => self.refuse(why),
        }
    }

    fn tell_clock_locked(&mut self) {
        self.news.push(News::Say(say("weather.clock_locked")));
    }

    fn use_thing(&mut self, thing: &Thing) {
        match thing {
            Thing::Door(vehicle, opening) => {
                if let Some((opening, open)) = self.door(*vehicle, *opening) {
                    self.attempt(&Action::Door {
                        vehicle: *vehicle,
                        opening,
                        open: !open,
                    });
                }
            }
            Thing::Control(vehicle, submodel) => {
                let desk = self.simulation.desks().get(*vehicle);
                let clicked = desk.and_then(|desk| desk.cab.clicked(submodel));
                if let Some(command) = clicked.and_then(|clicked| clicked.left.or(clicked.right)) {
                    // the mouse says where a lever is to go, a hand moves it on by a notch
                    let command = steps_of(command).map_or(command, |[more, _]| more);
                    self.attempt(&Action::cab(command, Phase::Press));
                    self.pressed.push(command);
                }
            }
            Thing::Model(model) => self.attempt(&Action::Click {
                model: *model,
                shift: false,
            }),
            Thing::Disconnector(index) => self.attempt(&Action::Disconnector { index: *index as u32 }),
            Thing::Track(track) => {
                let is_switch = self
                    .simulation
                    .network()
                    .track(*track)
                    .is_some_and(|track| track.kind == rsz_scenery::TrackKind::Switch);
                if is_switch {
                    let path = 1 - (self.simulation.network().state(*track).set & 1);
                    self.attempt(&Action::Switch { track: *track, path });
                }
            }
            Thing::Vehicle(_) | Thing::Person(_) => {}
        }
    }

    /// A door by its number in the form the player walks in: its number in the simulation, and whether it is open.
    fn door(&self, vehicle: VehicleId, opening: usize) -> Option<(u16, bool)> {
        let kept = self.kept.get(&vehicle)?;
        let form = self.forms.get(&address(&kept.kind))?;
        let number = shape::same_opening(form, opening, kept.own.as_deref()?)?;
        let open = match form.openings.get(opening)?.kind {
            OpeningKind::Side(side) => {
                let doors = self.simulation.vehicles();
                doors
                    .doors(vehicle, rsz_sim::people::doors::physical(side))
                    .openness
                    > 0.5
            }
            _ => self.simulation.folk().doors().is_open(vehicle, number),
        };
        Some((number, open))
    }

    fn describe(&self, thing: &Thing) -> Option<Looked> {
        let (name, facts) = match thing {
            Thing::Vehicle(id) => {
                let kept = self.kept.get(id)?;
                let body = self.simulation.vehicles().fleet().vehicle(*id);
                let load = body.map(|body| &body.state.load).filter(|load| load.amount > 0.0);
                let load = load.and_then(|load| Some((load.kind.as_ref()?.name.as_str(), load.amount)));
                let mut facts = looks::vehicle(&kept.kind, load);
                let speed = self.simulation.view().vehicle(*id)?.velocity().abs() * 3.6;
                if speed >= 1.0 {
                    facts.push(say_with("look.speed", &[("speed", &format!("{speed:.0}"))]));
                }
                if let Some(driver) = self.simulation.driver(*id) {
                    facts.push(say(if driver.person {
                        "look.driven_by_person"
                    } else {
                        "look.driven_by_computer"
                    }));
                }
                (plain(kept.name.to_uppercase()), facts)
            }
            Thing::Door(id, opening) => {
                let (_, open) = self.door(*id, *opening)?;
                let state = if open {
                    "look.door_open"
                } else {
                    "look.door_closed"
                };
                (say("look.door"), vec![say(state)])
            }
            Thing::Track(id) => looks::track(self.simulation.network(), *id)?,
            Thing::Disconnector(index) => levers::describe(&self.simulation, *index)?,
            Thing::Model(id) => {
                let lights = self.models.get(id).and_then(|change| change.lights.as_deref());
                looks::model(&self.content, *id, lights)?
            }
            Thing::Control(id, submodel) => {
                let kept = self.kept.get(id)?;
                let desk = self.simulation.desks().get(*id);
                let clicked = desk.and_then(|desk| Some((&desk.cab, desk.cab.clicked(submodel)?.control)));
                match clicked {
                    Some((cab, control)) => {
                        let fleet = self.simulation.vehicles().fleet();
                        let condition = cab.condition(control, fleet);
                        let condition = looks::in_both(|language| condition.text(language));
                        let own = fleet.vehicle(*id).and_then(|body| {
                            brake_buttons::words(control, &body.definition().fiz.brakes, &body.state)
                        });
                        match own {
                            Some((name, hint)) => (name, std::iter::once(condition).chain(hint).collect()),
                            None => (
                                looks::in_both(|language| rsz_cab::guide::control_name(control, language)),
                                vec![condition],
                            ),
                        }
                    }
                    None => (looks::control(&kept.kind, submodel)?, Vec::new()),
                }
            }
            Thing::Person(id) => {
                let session = self.simulation.scene()?;
                let known = |player: &&crate::session::PlayerLine| rsz_sim::walker_of(player.id) == *id;
                let player = session.players.iter().find(known)?;
                let role = crate::session::lead::role_name(player.role);
                (plain(player.name.clone()), vec![role])
            }
        };
        Some(Looked {
            thing: thing.clone(),
            name,
            facts,
        })
    }

    fn look(&mut self) {
        let looked = self.asked.as_ref().and_then(|thing| self.describe(thing));
        if looked.as_ref() != self.looked.as_deref() {
            self.looked = looked.map(Arc::new);
        }
    }

    /// The programs outside with what they are answered with.
    fn with_outside(&mut self, work: impl FnOnce(&mut Outside, Within<'_>)) {
        let within = Within {
            simulation: &mut self.simulation,
            content: &self.content,
            me: self.me,
            pace: Pace::default(),
        };
        work(&mut self.outside, within);
    }

    /// A frame of the simulation, with what came of it.
    fn frame(&mut self, me: &Me) {
        if !me.waits {
            self.person = Some(me.state);
            let mut state = me.state;
            rsz_sim::net::fit_seat(self.simulation.folk().world(), &mut state);
            self.simulation.show_person(self.me, &state);
            self.simulation.set_torch(self.me, me.torch);
            if let Some(pose) = self.simulation.view().frame(me.state.frame) {
                self.place = pose.0.to_parent(me.state.position);
                if self.drive.is_some() {
                    let view = drive::view(me, pose.0);
                    self.simulation.records_mut().look_from(view);
                }
            }
            self.sits = me.driving.is_some();
            self.follow_seat(me.driving);
        }
        self.moved = self.simulation.step() > 0;
        self.me = self.simulation.me();
        self.follow_desk();
        self.company
            .follow(self.simulation.people(), self.simulation.torches());
        for command in std::mem::take(&mut self.pressed) {
            self.attempt(&Action::cab(command, Phase::Release));
        }
        let around = noises::Around {
            me: self.me,
            feet: (me.state.frame, me.state.position),
        };
        for happening in self.simulation.take_happenings() {
            self.noises.hear(&self.simulation, &around, &happening);
            self.outside.hear(&self.simulation, &happening);
            self.tell(happening);
        }
        let news = self.simulation.take_news();
        self.news.extend(news);
        self.news.extend(self.saver.take_news());
        self.noises.frame(&mut self.simulation, &around);
        let spoken = self.noises.take_captions(&self.simulation);
        self.news.extend(spoken.into_iter().map(News::Caption));
        self.look_over(false);
        let frame = self.simulation.frames();
        let advice = frame.is_multiple_of(ADVISED).then(|| {
            let vehicle = self.simulation.desks().of_player(self.me);
            let advice = self.simulation.advise(self.me, rsz_cab::guide::Goal::Moving);
            advice
                .zip(vehicle)
                .map(|(advice, vehicle)| panel::advice(&self.simulation, vehicle, advice))
        });
        let vehicle = self.simulation.desks().of_player(self.me);
        let before = self.driving.take();
        if let Some(vehicle) = vehicle {
            let vehicles = self.simulation.vehicles();
            if self.moved && vehicles.vehicle(vehicle).is_some_and(|own| !own.is_replica()) {
                let body = vehicles.fleet().vehicle(vehicle);
                self.driven += body.map_or(0.0, |body| body.state.body.velocity.abs()) * FRAME;
            }
            let last = before.and_then(|before| before.advice.clone());
            self.driving = panel::driving(&self.simulation, vehicle, advice.unwrap_or(last)).map(Arc::new);
        }
        self.cab = vehicle
            .and_then(|vehicle| panel::cab(&self.simulation, vehicle))
            .map(Arc::new);
        if frame.is_multiple_of(ADVISED) {
            self.look();
            self.follow_conductor();
        }
        self.reporter.follow(&mut self.simulation, self.me);
        if let Some(lesson) = &mut self.lesson
            && self.moved
            && !lesson.go_on(&mut self.simulation, self.me, FRAME)
        {
            self.lesson = None;
        }
        self.follow_instructor();
    }

    /// The clock is that of the player's computer, since the weather is.
    fn is_clock_locked(&self) -> bool {
        self.simulation.is_clock_locked()
    }

    /// Whoever moved the clock on, and on whichever machine: what the last picture had of the light is worth nothing for the next one then.
    fn follow_clock(&mut self) {
        let clock = self.simulation.sky().world().clock();
        let now = (clock.date(), clock.seconds());
        let before = self.clock.replace(now);
        self.cuts += u32::from(before.is_some_and(|before| is_jump(before, now)));
    }

    /// Writes the drive down. Why it can't be is told, if the player asked for it.
    fn save(&mut self, wish: SaveWish) {
        let vehicle = match self.person.map(|person| person.frame) {
            Some(rsz_core::Frame::Vehicle(id)) => Some(id),
            _ => None,
        };
        let kind = vehicle.and_then(|id| Some((id, Arc::clone(&self.kept.get(&id)?.kind))));
        let me = crate::session::saving::Me {
            state: self.person,
            vehicle: kind.as_ref().map(|(id, kind)| (*id, &**kind)),
            driven: self.driven,
        };
        let by_hand = wish.kind == rsz_launcher_core::saves::SaveKind::ByHand;
        if let Err(message) = self.saver.save(&mut self.simulation, &me, wish)
            && by_hand
        {
            self.news.push(News::Say(message));
        }
    }

    /// Somebody became the conductor of the train the player is in, or is it no more.
    fn follow_conductor(&mut self) {
        let now = match self.person.map(|person| person.frame) {
            Some(rsz_core::Frame::Vehicle(id)) => {
                let own = self.simulation.conductor_of(id);
                Some((id, own.map(|own| own.player)))
            }
            _ => None,
        };
        let before = std::mem::replace(&mut self.conductor, now);
        let (Some((was, last)), Some((id, new))) = (before, now) else {
            return;
        };
        if last == new || !self.simulation.vehicles().same_train(was, id) {
            return;
        }
        self.news.push(News::Say(match new {
            Some(player) if player == self.me => say("conductor.now_you"),
            Some(player) => say_with("conductor.now", &[("name", &self.name_of(player))]),
            None => say("conductor.no_more"),
        }));
    }

    fn name_of(&self, player: PlayerId) -> String {
        let session = self.simulation.scene();
        let session = session.as_ref().and_then(|session| {
            let mut players = session.players.iter();
            Some(players.find(|known| known.id == player)?.name.clone())
        });
        let known = || Some(self.simulation.folk().player(player)?.name.clone());
        session.or_else(known).unwrap_or_default()
    }

    /// Who is in a train hears of the signal to go also where the whistle doesn't reach.
    fn hear_signal(&mut self, vehicle: VehicleId, person: PlayerId) {
        if person == self.me {
            self.news.push(News::Say(say("conductor.called")));
            return;
        }
        let own = self.person.map(|person| person.frame);
        if let Some(rsz_core::Frame::Vehicle(id)) = own
            && self.simulation.vehicles().same_train(id, vehicle)
        {
            let name = self.name_of(person);
            self.news
                .push(News::Say(say_with("conductor.calls", &[("name", &name)])));
        }
    }

    fn tell(&mut self, happening: Happening) {
        match happening {
            Happening::Message(text) => self.news.push(News::Say(plain(text))),
            Happening::Refused { player, why } if player == self.me => self.refuse(why),
            Happening::CabTaken { player, vehicle } if player == self.me => {
                self.news.push(News::Say(say("say.cab_taken")));
                if let (Some(drive), Some(kept)) = (&mut self.drive, self.kept.get(&vehicle)) {
                    drive.note_vehicle(&kept.kind);
                }
            }
            Happening::Script { error, text } => {
                if error {
                    tracing::warn!("a script: {text}");
                } else {
                    tracing::info!("a script: {text}");
                }
            }
            Happening::Driver(telling) => {
                self.reporter.hear(&self.simulation, &telling);
                if let rsz_ai::Told::DepartureCall {
                    person: Some(person), ..
                } = telling.what
                {
                    self.hear_signal(telling.by, person);
                }
            }
            Happening::Route { number, news } => self.tell_route(number, news),
            Happening::ObstacleHit { obstacle, vehicle } => self.tell_hit(obstacle, vehicle),
            Happening::Accident(notice) => tracing::info!("an accident: {notice:?}"),
            _ => {}
        }
    }
}

/// The models which aren't as the scenery has them. `last` are the states `before` was made of: what didn't change since is taken over,
/// for one barrier which turns changes something every frame.
fn changes(
    content: &Content,
    program: &rsz_events::Program,
    states: &States,
    last: &States,
    before: &BTreeMap<InstanceId, ModelChange>,
    moment: f64,
) -> BTreeMap<InstanceId, ModelChange> {
    let change = |(id, state): (&InstanceId, &Arc<ObjectState>)| {
        let of_pole;
        let (number, own_lights): (InstanceId, &[f32]) = match program.pole(*id) {
            Some((pole, what)) => {
                of_pole = [what.lights; 8];
                (content.pole_number(pole), &of_pole)
            }
            None => (*id, &content.places.models.get(id.index())?.lights),
        };
        let old = before.get(&number);
        if last.get(id).is_some_and(|last| Arc::ptr_eq(last, state))
            && let Some(before) = old
        {
            return Some((number, before.clone()));
        }
        let last = state.lights.iter().rposition(Option::is_some);
        let lights = last.map(|last| {
            let count = own_lights.len().max(last + 1);
            let lights: Vec<f32> = (0..count)
                .map(|number| {
                    let own = own_lights.get(number).copied().unwrap_or(0.0);
                    state.lights.get(number).copied().flatten().unwrap_or(own)
                })
                .collect();
            let old = old.and_then(|old| old.lights.as_ref());
            match old.filter(|old| ***old == *lights) {
                Some(old) => Arc::clone(old),
                None => lights.into(),
            }
        });
        let flash_since = lights.as_deref().and_then(|lights| {
            crate::stage::lights::flash_since(
                old.and_then(|old| old.lights.as_deref()).unwrap_or(own_lights),
                lights,
                old.and_then(|old| old.flash_since.as_ref()),
                moment,
            )
        });
        let motions = state.parts.iter().map(|part| {
            let motion = Motion::RotateXyz {
                degrees: part.angles,
                offset: part.shift.as_vec3(),
            };
            (part.submodel.clone(), motion)
        });
        let text = state.skins[0].as_ref().filter(|skin| skin.starts_with('*'));
        Some((
            number,
            ModelChange {
                lights,
                flash_since,
                text: text.cloned(),
                motions: motions.collect(),
                movement: state.movement.clone(),
                hidden: state.visible == Some(false),
            },
        ))
    };
    states.iter().filter_map(change).collect()
}

impl Drop for RunningWorld {
    /// The drive is over, however the player left it. After a fault in the simulation nothing of it can be trusted any more.
    fn drop(&mut self) {
        if let Some(drive) = self.drive.take()
            && !std::thread::panicking()
        {
            drive.finish(&mut self.simulation);
        }
    }
}

impl World for RunningWorld {
    fn step(&mut self, _dt: f64, me: &Me) {
        if self.halfway {
            self.halfway = false;
        } else {
            self.frame(me);
            self.halfway = true;
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Use(thing) => self.use_thing(&thing),
            Act::Input(event) => {
                if event.action == rsz_input::Command::GlobalRadioStop.into() {
                    // no cab does this: it is sent from where one stands
                    if event.phase == rsz_input::Phase::Press {
                        self.attempt(&Action::RadioStop(self.place));
                    }
                } else if event.action == Command::DebugToggle.into() {
                    if event.phase == rsz_input::Phase::Press {
                        self.switch_debug();
                    }
                } else if let rsz_input::Action::Command(command) = event.action {
                    self.attempt(&Action::Cab {
                        command,
                        phase: event.phase,
                        value: event.value,
                    });
                }
            }
            Act::Power(share) => self.attempt(&Action::Power(share)),
            Act::SceneryEvent(number) => {
                let name = format!("keyctrl{number:02}");
                if let Some(event) = self.simulation.content().program.event(&name) {
                    self.attempt(&Action::Event(event));
                }
            }
            Act::Weather(command) => {
                match self.simulation.act(self.me, &Action::Weather(Box::new(command))) {
                    Ok(()) => {}
                    Err(Refusal::Locked) => self.tell_clock_locked(),
                    Err(Refusal::NotAllowed) => self.refuse(Refusal::NotAllowed),
                    Err(why) => {
                        tracing::warn!("the weather: {why:?}");
                        self.news.push(News::Say(say("weather.not_understood")));
                    }
                }
            }
            Act::Watch(wanted) => self.reporter.want(wanted, &mut self.simulation, self.me),
            Act::Do { action, afar } => {
                let done = if afar {
                    self.simulation.order(self.me, &action)
                } else {
                    self.simulation.act(self.me, &action)
                };
                if let Err(why) = done {
                    self.refuse(why);
                }
                self.reporter.hurry(&mut self.simulation, self.me);
            }
            Act::Panels(act) => self.work_panels(act),
            Act::LogPhysics { vehicle, on } => self.log_physics(vehicle, on),
            Act::Rules(chosen) => self.change_rules(&chosen),
            Act::Own(own) => self.take_own(own),
            Act::Report(language) => {
                let written = match &self.drive {
                    Some(drive) => drive.export_report(&mut self.simulation, language),
                    None => Err("nothing of this drive is kept".to_owned()),
                };
                self.news.push(News::Say(match written {
                    Ok(name) => say_with("say.report_written", &[("file", &name)]),
                    Err(why) => {
                        tracing::warn!("the report can't be written: {why}");
                        say("say.report_failed")
                    }
                }));
            }
            Act::StopLesson => {
                if self.lesson.take().is_some() {
                    tracing::info!("the player stopped the lesson");
                }
            }
            Act::EndDrive => {
                let ended = self
                    .drive
                    .take()
                    .and_then(|drive| drive.finish(&mut self.simulation));
                self.news
                    .push(News::Ended(ended.map(|ended| facts::EndedDrive(Box::new(ended)))));
            }
            Act::Look(thing) => {
                self.asked = thing;
                self.look();
            }
            Act::Save(wish) => self.save(wish),
            // the clock goes as that on the wall while it is locked
            Act::Session(crate::session::SessionAct::Speed(speed))
                if speed != 1.0 && self.is_clock_locked() =>
            {
                self.tell_clock_locked();
            }
            Act::Session(act) => self.simulation.command(act),
        }
    }

    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<VehicleWalk>) {
        // so that both walk in the same one, if the simulation hasn't made its own yet
        let key = KindKey::new(&kind.folder, &kind.type_name, kind.skin.as_deref());
        let depot = &self.simulation.content().depot;
        if let Some(own) = depot.all().into_iter().find(|own| own.key == key) {
            own.set_walk(Arc::clone(form));
        }
        self.forms.insert(address(kind), Arc::clone(form));
        self.look_over(true);
    }

    fn let_in(&mut self, programs: Option<Arc<Board>>) {
        self.with_outside(|outside, mut within| outside.connect(programs, &mut within));
    }

    fn show(&mut self, scene: &mut Scene) {
        // also while the time stands
        self.with_outside(Outside::serve);
        self.reporter.answer(&self.simulation, self.me);
        self.follow_obstacles();
        levers::follow(&mut self.disconnectors, &self.simulation);
        let share = if self.halfway && self.moved { 0.5 } else { 1.0 };
        let view = self.simulation.view();
        let vehicles = view.vehicles().filter_map(|seen| {
            let kept = self.kept.get(&seen.id())?;
            let motion = self.simulation.vehicles().motion(seen.id())?;
            let before = seen.before;
            let pose: Pose = blend(&before, &seen.pose, share);
            let shake = seen.shake(share);
            Some(VehicleScene {
                id: seen.id(),
                name: kept.name.clone(),
                kind: Arc::clone(&kept.kind),
                motion: VehicleMotion {
                    pose,
                    velocity: motion.velocity,
                    angular_velocity: motion.angular_velocity,
                    acceleration: motion.acceleration,
                },
                shake: VehicleShake {
                    offset: shake.offset,
                    roll: shake.roll,
                    pitch: shake.pitch,
                },
                parts: Arc::clone(&kept.shape.parts),
                doors: Arc::clone(&kept.shape.doors),
                coupled: rsz_core::End::BOTH.map(|end| seen.coupled(end)),
                lamps: Arc::clone(&kept.shape.lamps),
                works: Arc::clone(&kept.shape.works),
            })
        });
        scene.vehicles = vehicles.collect();
        scene.vehicles.sort_by_key(|vehicle| vehicle.id);
        scene.models = Arc::clone(&self.models);
        scene.obstacles = Arc::clone(&self.obstacles);
        scene.disconnectors.clone_from(&self.disconnectors);
        scene.changing = Arc::clone(self.simulation.content().footing.changing());
        let things = self.simulation.folk().ground().things();
        scene.things = things.map(|(id, chunk)| (id, Arc::clone(chunk))).collect();
        let network = self.simulation.network();
        if network.outlook() != self.outlook {
            self.outlook = network.outlook();
            self.tracks = Some(Arc::new(network.seen()));
        }
        scene.tracks = self.tracks.clone();
        if !Arc::ptr_eq(&scene.shown, self.simulation.objects().shown()) {
            scene.shown = Arc::clone(self.simulation.objects().shown());
        }
        if network.sweeps() != self.sweeps && (network.time() - self.swept_at).abs() >= SWEPT_EVERY {
            (self.sweeps, self.swept_at) = (network.sweeps(), network.time());
            self.swept = Some(Arc::new(network.swept()));
        }
        scene.swept = self.swept.clone();
        let now = self.simulation.time() - (1.0 - share) * FRAME;
        self.simulation.wildlife().show(now, &mut scene.animals);
        scene.moment = now;
        self.follow_clock();
        scene.weather = weather_scene(self.simulation.sky().world(), self.cuts);
        scene.weather.seconds -= (1.0 - share) * FRAME;
        scene.weather.season = self.content.season(scene.weather.date);
        scene.looked = self.looked.clone();
        let has_desk = self.simulation.desks().of_player(self.me).is_some();
        // nobody walks while they sit; who took a train over standing beside its driver works it standing
        scene.drives = has_desk && self.sits;
        scene.stands = has_desk && !self.sits;
        scene.cab = self.cab.clone();
        scene.driving = self.driving.clone();
        scene.lesson = self.lesson.as_ref().and_then(|lesson| lesson.scene());
        self.displays.follow(&self.simulation, self.me, self.place, scene);
        scene.noises = self.noises.scene();
        scene.facts = self.reporter.facts();
        scene.voices = self.simulation.voices();
        scene.session = self.simulation.scene();
        if let Some(session) = &scene.session {
            scene.people = self.company.show(share, session);
        }
    }

    fn pace(&self, wanted: Pace) -> Pace {
        let mut pace = self.simulation.pace(wanted);
        if self.is_clock_locked() && !self.simulation.is_visit() {
            pace.speed = 1.0;
        }
        pace
    }

    fn is_shared(&self) -> bool {
        self.simulation.is_shared()
    }

    fn hurt(&mut self) {
        self.simulation.hurt();
    }

    fn take_news(&mut self) -> Vec<News> {
        std::mem::take(&mut self.news)
    }
}

#[cfg(test)]
mod clicks_tests;
#[cfg(test)]
mod dials_tests;
#[cfg(test)]
mod moving_tests;
#[cfg(test)]
mod own_tests;
#[cfg(test)]
mod seen_tests;
