// SPDX-License-Identifier: MPL-2.0
//! The map of the scenery, made once on a thread of its own when somebody first opens it, and the state of the world on it.

pub mod dispatch;

use std::sync::{Arc, Mutex, OnceLock, PoisonError, Weak};

use rsz_core::glam::DVec3;
use rsz_core::{Frame, PlayerId};
use rsz_events::Events;
use rsz_map::{Live, Map, Moment, Options, VehicleMark, train_label};
use rsz_model::eu07m::Rigged;
use rsz_model::{Aabb, LoadOptions};
use rsz_net::roles::{Permission, Permissions};
use rsz_sim::{Right, Simulation, walker_of};

use crate::content::Content;
use dispatch::{Answers, Asked, RouteFact, ToolFacts};

/// The map with what of the scenery never changes.
pub struct Book {
    /// The map.
    pub map: Map,
    /// The scenery as it was read: its tracks, its wires and its program.
    pub scenery: Arc<rsz_sim::load::Content>,
    /// The memory cells as they were at the start. Only the program in it is of use: the state is in the [`Moment`].
    pub events: Events,
    /// What the window looks at.
    asked: Mutex<Asked>,
}

impl Book {
    /// Tells the simulation what the window looks at. It is answered with the next scene, also while the time stands.
    pub fn ask(&self, asked: Asked) {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner) = asked;
    }

    /// What the window looks at.
    pub fn asked(&self) -> Asked {
        *self.asked.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The world at a moment, to draw it and to point at it.
    pub fn live<'a>(&'a self, moment: &'a Moment) -> Live<'a> {
        Live::at(&self.scenery.network, &self.scenery.wires, &self.events, moment)
    }
}

/// The map as it is now.
#[derive(Clone)]
pub struct MapFacts {
    /// The map.
    pub book: Arc<Book>,
    /// The world on it.
    pub moment: Moment,
    /// Where the player is, and which way their vehicle points.
    pub me: Option<(DVec3, Option<DVec3>)>,
    /// What the player may order from it.
    pub may: Permissions,
    /// The route which is being chosen.
    pub route: Option<RouteFact>,
    /// What an instructor can do.
    pub tools: ToolFacts,
}

impl std::fmt::Debug for MapFacts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MapFacts")
            .field("me", &self.me)
            .finish_non_exhaustive()
    }
}

impl PartialEq for MapFacts {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.book, &other.book)
            && self.moment == other.moment
            && self.me == other.me
            && self.may == other.may
            && self.route == other.route
            && self.tools == other.tools
    }
}

/// The size of a model of the scenery, for the platforms among them.
fn size_of(content: &Content, name: &str) -> Option<[rsz_core::glam::Vec3; 2]> {
    let name = name.trim_start_matches(['/', '#']);
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    let model = Rigged::load(
        &content.files,
        &format!("models/{name}"),
        &LoadOptions::scenery(),
        &rsz_text::Diagnostics::default(),
    )
    .ok()?
    .model;
    let parts = model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0));
    let bounds = parts
        .iter()
        .filter_map(|part| part.bounds())
        .reduce(Aabb::union)?;
    Some([bounds.min, bounds.max])
}

fn make(content: &Content, scenery: Arc<rsz_sim::load::Content>) -> Book {
    let events = Events::new(Arc::clone(&scenery.program), scenery.seed);
    let size_of = |name: &str| size_of(content, name);
    let map = Map::new(
        &content.entries,
        &scenery.network,
        &scenery.wires,
        &events,
        &Options {
            size_of: Some(&size_of),
            surfaces: Some(content.platforms.surfaces()),
        },
    );
    tracing::info!(
        stations = map.stations().len(),
        signals = map.signals().len(),
        switches = map.switches().len(),
        "the map is made"
    );
    // they are looked for once, as somebody asks first: here, so that neither the simulation nor the window waits for it
    let signals = scenery.signals().all().len();
    tracing::debug!(signals, "the signals are known");
    Book {
        map,
        scenery,
        events,
        asked: Mutex::default(),
    }
}

/// Makes the map when it is first asked for.
pub struct Books {
    content: Weak<Content>,
    made: Arc<OnceLock<Arc<Book>>>,
    begun: bool,
    answers: Answers,
    answered: Asked,
}

impl Books {
    /// Of a scenery.
    pub fn new(content: &Arc<Content>) -> Self {
        Self {
            content: Arc::downgrade(content),
            made: Arc::default(),
            begun: false,
            answers: Answers::default(),
            answered: Asked::default(),
        }
    }

    fn book(&mut self, simulation: &Simulation) -> Option<Arc<Book>> {
        if let Some(made) = self.made.get() {
            return Some(Arc::clone(made));
        }
        if !std::mem::replace(&mut self.begun, true) {
            let content = self.content.upgrade()?;
            let (scenery, made) = (Arc::clone(simulation.content()), Arc::clone(&self.made));
            let work = move || {
                // nobody else fills it
                let _ = made.set(Arc::new(make(&content, scenery)));
            };
            if let Err(error) = std::thread::Builder::new().name("rsz-map".into()).spawn(work) {
                tracing::error!(%error, "no thread for the map");
            }
        }
        None
    }

    /// Whether the window looks at something else than the last facts were made for.
    pub fn is_asked(&self) -> bool {
        self.made.get().is_some_and(|book| book.asked() != self.answered)
    }

    /// The facts as they are now. Nothing until the map is made.
    pub fn facts(&mut self, simulation: &Simulation, me: PlayerId) -> Option<MapFacts> {
        let book = self.book(simulation)?;
        let vehicles = marks(simulation);
        let live = Live::new(
            simulation.network(),
            &book.scenery.wires,
            simulation.events(),
            &vehicles,
        );
        self.answered = book.asked();
        let (dispatched, route) = self.answers.dispatched(simulation, &self.answered);
        let moment = Moment::of(&book.map, &live, &book.scenery.network).with(dispatched);
        let instructs = simulation.has_right(me, Right::Instruct);
        let mends = simulation.has_right(me, Right::Spawn);
        let tools = self
            .answers
            .tools(simulation, &book, &self.answered, (instructs, mends));
        let rights = [
            (Right::Switches, Permission::Switches),
            (Right::Events, Permission::Events),
            (Right::Signals, Permission::Signals),
        ];
        let may = rights
            .into_iter()
            .filter(|(right, _)| simulation.has_right(me, *right))
            .fold(Permissions::NONE, |all, (_, one)| all.with(one));
        Some(MapFacts {
            moment,
            me: place(simulation, me),
            may,
            route,
            tools,
            book,
        })
    }
}

fn place(simulation: &Simulation, me: PlayerId) -> Option<(DVec3, Option<DVec3>)> {
    let who = walker_of(me);
    let feet = simulation.folk().feet(who)?;
    let front = match simulation.folk().walker(who)?.frame {
        Frame::Vehicle(vehicle) => super::front_of(simulation, vehicle),
        Frame::World => None,
    };
    // to the decimetre, so that somebody who stands has the same facts
    Some(((feet * 10.0).round() / 10.0, front))
}

/// The rail vehicles, those with the driver of a train by its name.
fn marks(simulation: &Simulation) -> Vec<VehicleMark> {
    let world = simulation.vehicles();
    let vehicles = simulation
        .view()
        .vehicles()
        .filter(|seen| seen.vehicle().is_rail());
    vehicles
        .filter_map(|seen| {
            let id = seen.id();
            let driver = simulation.driver(id);
            let leads = driver.filter(|_| world.driver_in_charge(id).is_none_or(|leader| leader == id));
            let label = leads.map(|driver| {
                let run = &driver.service.run;
                let train = if run.count() > 0 { run.name() } else { "none" };
                train_label(train, &seen.name().to_uppercase())
            });
            Some(VehicleMark {
                id,
                position: seen.pose.position,
                front: seen.pose.rotation * DVec3::Z,
                length: world.fleet().vehicle(id)?.definition().length(),
                label,
                speed: seen.velocity(),
            })
        })
        .collect()
}
