// SPDX-License-Identifier: MPL-2.0
//! What the windows of the player show of the simulation: plain data behind an `Arc`, worked out only while a window asks for it by
//! [`Wanted`], and only now and then. An unchanged `Arc` says that nothing changed.

pub mod ahead;
pub mod aid;
pub mod conductor;
pub mod hands;
pub mod map;
pub mod rules;
pub mod service;
pub mod steps;
pub mod trains;
pub mod vehicle;

use std::sync::Arc;

use rsz_ai::{Telling, Told};
use rsz_core::glam::DVec3;
use rsz_core::{End, Frame, PlayerId, VehicleId};
use rsz_events::Substitutes;
use rsz_panels::{CommandOutcome, Hands, Page};
use rsz_record::drive::DriveLog;
use rsz_sim::record::Ended;
use rsz_sim::{Simulation, walker_of};

use super::panels::{Desk, PanelAct, Shown};
use crate::content::Content;
use ahead::AheadFacts;
use aid::AidFacts;
use conductor::ConductorFacts;
use hands::HandFacts;
use map::{Books, MapFacts};
use rules::RulesFacts;
use service::{ServiceFacts, Visits};
use steps::StepFact;
use trains::TrainFacts;
use vehicle::{PanelOf, VehicleFacts};

/// The numbers beside the picture are worked out this many frames apart: ten times a second.
const NUMBERS: u64 = 5;
/// What is read rather than watched, five times a second.
const TABLES: u64 = 10;
/// The lists of all trains and the drive, once a second.
const LISTS: u64 = 50;
/// A train this near to somebody on foot is the one whose timetable is shown, metres, as in the original.
const NEARBY: f64 = 20.0;

/// Which facts somebody looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// Those of the driving aid.
    pub aid: bool,
    /// The line ahead.
    pub ahead: bool,
    /// The steps of the driver still to be done.
    pub steps: bool,
    /// The timetable and the task.
    pub service: bool,
    /// The map as it is now.
    pub map: bool,
    /// All trains, and the events on keys.
    pub trains: bool,
    /// What can be done at the vehicle one stands beside.
    pub hands: bool,
    /// What a conductor can do in the train.
    pub conductor: bool,
    /// The drive up to now.
    pub log: bool,
    /// The panel of a vehicle.
    pub panel: Option<PanelOf>,
    /// A page of the debug window.
    pub debug: Option<Shown>,
}

/// The facts, each only while it is wanted.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    /// For the driving aid.
    pub aid: Option<Arc<AidFacts>>,
    /// The line ahead of who drives.
    pub ahead: Option<Arc<AheadFacts>>,
    /// The steps of the driver, the oldest first.
    pub steps: Option<Arc<Vec<StepFact>>>,
    /// The timetable and the task of the train one drives, rides in or stands beside.
    pub service: Option<Arc<ServiceFacts>>,
    /// The map. Nothing while it is being made.
    pub map: Option<Arc<MapFacts>>,
    /// The trains.
    pub trains: Option<Arc<TrainFacts>>,
    /// The vehicle one stands beside, and what can be done there.
    pub hands: Option<Arc<HandFacts>>,
    /// The train one is in or stands beside, for its conductor.
    pub conductor: Option<Arc<ConductorFacts>>,
    /// The drive.
    pub log: Option<Arc<DriveLog>>,
    /// The vehicle whose panel is open.
    pub vehicle: Option<Arc<VehicleFacts>>,
    /// The page of the debug window which is in front.
    pub debug: Option<Arc<Page>>,
    /// By which rules the world runs.
    pub rules: Option<Arc<RulesFacts>>,
}

/// A drive which was ended.
#[derive(Clone, Debug)]
pub struct EndedDrive(pub Box<Ended>);

impl PartialEq for EndedDrive {
    fn eq(&self, other: &Self) -> bool {
        self.0.log == other.0.log && self.0.path == other.0.path
    }
}

/// Keeps the facts up to date.
pub struct Reporter {
    wanted: Wanted,
    books: Books,
    facts: Facts,
    /// When the trains were at their stops.
    visits: Visits,
    /// The signals which can show the substitute signal, once somebody looks at the line.
    substitutes: Option<Substitutes>,
    /// The pages of the debug window.
    desk: Desk,
}

fn put<T: PartialEq>(place: &mut Option<Arc<T>>, new: Option<T>) {
    if place.as_deref() != new.as_ref() {
        *place = new.map(Arc::new);
    }
}

impl Reporter {
    /// One nobody asks yet.
    pub fn new(content: &Arc<Content>, rules: RulesFacts) -> Self {
        Self {
            wanted: Wanted::default(),
            books: Books::new(content),
            facts: Facts {
                rules: Some(Arc::new(rules)),
                ..Facts::default()
            },
            visits: Visits::default(),
            substitutes: None,
            desk: Desk::default(),
        }
    }

    /// What is looked at from now on.
    pub fn want(&mut self, wanted: Wanted, simulation: &mut Simulation, me: PlayerId) {
        if wanted != self.wanted {
            if wanted.panel != self.wanted.panel {
                // the nearest one is looked for anew, not kept from another choice
                self.facts.vehicle = None;
            }
            if wanted.debug != self.wanted.debug {
                self.facts.debug = None;
                self.desk.want(wanted.debug);
            }
            self.wanted = wanted;
            self.refresh(simulation, me, |_| true);
        }
    }

    /// The facts as they are now.
    pub fn facts(&self) -> Facts {
        self.facts.clone()
    }

    /// The rules the world runs by from now on. Whether they are others than before.
    pub fn rule(&mut self, chosen: &rsz_launcher_core::settings::Rules) -> bool {
        let Some(known) = self.facts.rules.as_mut().filter(|known| known.chosen != *chosen) else {
            return false;
        };
        Arc::make_mut(known).chosen = chosen.clone();
        true
    }

    /// Whether the debug mode is on.
    pub fn debug(&mut self, on: bool) {
        if let Some(known) = self.facts.rules.as_mut().filter(|known| known.debug != on) {
            Arc::make_mut(known).debug = on;
        }
    }

    /// After a frame of the simulation.
    pub fn follow(&mut self, simulation: &mut Simulation, me: PlayerId) {
        let frame = simulation.frames();
        if frame.is_multiple_of(NUMBERS) {
            self.visits.follow(simulation);
        }
        self.desk.follow(simulation, me);
        self.refresh(simulation, me, |every| frame.is_multiple_of(every));
    }

    /// What a driver told: the times of the trains at their stops are kept also while nobody looks.
    pub fn hear(&mut self, simulation: &Simulation, telling: &Telling) {
        if let Told::Station(visit) = &telling.what {
            self.visits.arrived(simulation, telling.by, visit);
        }
    }

    /// The window of the map looks at something else: that is answered at once, also while the time stands.
    pub fn answer(&mut self, simulation: &Simulation, me: PlayerId) {
        if self.wanted.map && self.books.is_asked() {
            put(&mut self.facts.map, self.books.facts(simulation, me));
        }
    }

    /// The debug window did something: what it shows of it doesn't wait, also while the time stands.
    pub fn work_panels(&mut self, hands: &mut impl Hands, me: PlayerId, act: PanelAct) -> CommandOutcome {
        let is_command = matches!(act, PanelAct::Do(_));
        let outcome = self.desk.work(hands, me, act);
        if self.wanted.debug.is_some() && (is_command || self.desk.has_new_pictures()) {
            put(&mut self.facts.debug, self.desk.page(hands.simulation(), me));
        }
        outcome
    }

    /// Whether somebody looks at the map.
    pub fn shows_map(&self) -> bool {
        self.wanted.map
    }

    /// Something was done: what is shown of it shouldn't wait.
    pub fn hurry(&mut self, simulation: &mut Simulation, me: PlayerId) {
        self.refresh(simulation, me, |every| every <= TABLES);
    }

    fn refresh(&mut self, simulation: &mut Simulation, me: PlayerId, due: impl Fn(u64) -> bool) {
        let (wanted, facts) = (self.wanted, &mut self.facts);
        let driven = simulation.desks().of_player(me);
        if !wanted.aid {
            facts.aid = None;
        } else if due(NUMBERS) {
            put(
                &mut facts.aid,
                driven.and_then(|vehicle| aid::aid(simulation, vehicle)),
            );
        }
        if !wanted.ahead {
            facts.ahead = None;
        } else if due(NUMBERS) {
            let program = simulation.events().program();
            let known = self.substitutes.get_or_insert_with(|| Substitutes::of(program));
            put(
                &mut facts.ahead,
                driven.and_then(|vehicle| ahead::ahead(simulation, vehicle, known)),
            );
        }
        if !wanted.steps {
            facts.steps = None;
        } else if due(NUMBERS) {
            put(
                &mut facts.steps,
                driven.map(|vehicle| steps::steps(simulation, vehicle)),
            );
        }
        if !wanted.service {
            facts.service = None;
        } else if due(TABLES) {
            let vehicle = driven.or_else(|| beside(simulation, me));
            let before = facts.service.clone();
            let new = vehicle
                .and_then(|vehicle| service::service(simulation, vehicle, &self.visits, before.as_deref()));
            put(&mut facts.service, new);
        }
        if !wanted.hands {
            facts.hands = None;
        } else if due(TABLES) {
            put(&mut facts.hands, hands::hands(simulation, me));
        }
        if !wanted.conductor {
            facts.conductor = None;
        } else if due(TABLES) {
            put(&mut facts.conductor, conductor::conductor(simulation, me));
        }
        if !wanted.trains {
            facts.trains = None;
        } else if due(LISTS) {
            put(&mut facts.trains, Some(trains::trains(simulation, me)));
        }
        match wanted.panel {
            None => {
                facts.vehicle = None;
                simulation.look_at(self.desk.looks_at());
            }
            Some(_) if !due(TABLES) => {}
            Some(of) => {
                // the one found first stays, wherever its player goes
                let known = facts.vehicle.as_ref().map(|known| known.vehicle);
                let known = known.filter(|_| of == PanelOf::Nearest);
                let vehicle = known.or_else(|| vehicle::meant(simulation, of, me));
                simulation.look_at(vehicle);
                put(
                    &mut facts.vehicle,
                    vehicle.and_then(|vehicle| vehicle::vehicle(simulation, vehicle, me)),
                );
            }
        }
        if wanted.debug.is_none() {
            facts.debug = None;
        } else if due(NUMBERS) {
            put(&mut facts.debug, self.desk.page(simulation, me));
        }
        if !wanted.map {
            facts.map = None;
        } else if due(TABLES) {
            put(&mut facts.map, self.books.facts(simulation, me));
        }
        if !wanted.log {
            facts.log = None;
        } else if due(LISTS) {
            put(&mut facts.log, simulation.records_mut().log());
        }
    }
}

/// The vehicle somebody is in, or a rail vehicle near to them.
pub(super) fn beside(simulation: &Simulation, me: PlayerId) -> Option<VehicleId> {
    let who = walker_of(me);
    if let Some(Frame::Vehicle(vehicle)) = simulation.folk().walker(who).map(|walker| walker.frame) {
        return Some(vehicle);
    }
    let feet = simulation.folk().feet(who)?;
    let world = simulation.vehicles();
    world
        .nearest_vehicle(feet, NEARBY)
        .filter(|vehicle| world.vehicle(*vehicle).is_some_and(|vehicle| vehicle.is_rail()))
}

/// The unit vector a vehicle's own front points to.
fn front_of(simulation: &Simulation, vehicle: VehicleId) -> Option<DVec3> {
    let seen = simulation.view().vehicle(vehicle)?;
    Some(seen.pose.rotation * DVec3::Z)
}

/// All vehicles of a train, from its front.
fn train_of(simulation: &Simulation, vehicle: VehicleId) -> Vec<VehicleId> {
    let coupler = rsz_vehicle_def::fiz::Couplings::COUPLER;
    let train = simulation.vehicles().train(vehicle, End::Front, coupler);
    train.into_iter().map(|(id, _)| id).collect()
}
