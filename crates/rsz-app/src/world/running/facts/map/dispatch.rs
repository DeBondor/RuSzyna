// SPDX-License-Identifier: MPL-2.0
//! What the map asks of the simulation besides how the world is: the way a route would take, and what an instructor can do with what was
//! picked. The window says what it looks at in [`Asked`], and only that is worked out.

use std::sync::Arc;

use rsz_core::{End, InstanceId, MemCellId, VehicleId};
use rsz_map::{Dispatched, LockedRoute, ObstacleMark, ProposedRoute, RouteEnd, RoutePart, RouteState, Thing};
use rsz_sim::signals::{Element, RouteGoal, RouteKind, SetRoute, Stage, TrainSignal, Way};
use rsz_sim::{Refusal, Simulation};
use rsz_track::MapPath;

use super::Book;

/// What the window looks at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// The two ends of the route which is being chosen.
    pub route: Option<(MemCellId, RouteEnd)>,
    /// What was picked.
    pub thing: Option<Thing>,
}

/// The way of a route for one of its two kinds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WayFact {
    /// Its length, metres, and over how many switches it leaves the straight path. None: there is no way.
    pub way: Option<(f64, usize)>,
    /// Why it can't be set now.
    pub refused: Option<Refusal>,
}

/// The route which is being chosen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteFact {
    /// Its two ends, for one asked for before may still be here.
    pub ends: (MemCellId, RouteEnd),
    /// For a train, and for shunting.
    pub ways: [WayFact; 2],
}

/// What there is for an instructor. Nothing of it for anybody else.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolFacts {
    /// The player may instruct.
    pub instructs: bool,
    /// The obstacles there are to choose from: their names and their models.
    pub obstacles: Arc<Vec<(String, String)>>,
    /// The lamps of the signal which was picked, model by model.
    pub lamps: Vec<(InstanceId, Vec<f32>)>,
    /// What the driver of the train which was picked was told to show.
    pub train: Option<(VehicleId, TrainSignal)>,
    /// Its broken couplers with the names of their vehicles, for who may mend them.
    pub broken: Vec<(VehicleId, End, String)>,
}

/// The two kinds in the order of [`RouteFact::ways`].
pub const KINDS: [RouteKind; 2] = [RouteKind::Train, RouteKind::Shunting];

/// Where a route is to lead, for the simulation.
pub fn goal(to: RouteEnd) -> RouteGoal {
    match to {
        RouteEnd::Signal(cell) => RouteGoal::Signal(cell),
        RouteEnd::Track(track) => RouteGoal::Track(track),
    }
}

fn parts<'e>(elements: impl IntoIterator<Item = &'e Element>) -> Vec<RoutePart> {
    let part = |element: &Element| RoutePart {
        path: MapPath {
            track: element.track,
            path: element.path,
        },
        from: element.from,
        to: element.to,
    };
    elements.into_iter().map(part).collect()
}

fn locked(route: &SetRoute) -> Option<LockedRoute> {
    let to = match route.to {
        Some(cell) => RouteEnd::Signal(cell),
        None => RouteEnd::Track(route.elements.last()?.track),
    };
    Some(LockedRoute {
        number: route.number,
        shunting: route.kind == RouteKind::Shunting,
        state: match route.stage {
            Stage::Throwing => RouteState::Throwing,
            Stage::Set => RouteState::Set,
            Stage::Entered => RouteState::Entered,
            Stage::TakenBack => RouteState::TakenBack,
        },
        from: route.from,
        to,
        parts: parts(route.locked()),
    })
}

type Found = ((MemCellId, RouteEnd), [Result<Way, Refusal>; 2]);

/// Answers what the window asks.
#[derive(Default)]
pub(super) struct Answers {
    /// The ways of the ends asked for last. The tracks don't change, so they are looked for once.
    found: Option<Found>,
    /// The obstacles of the installation, read once somebody may put one down.
    obstacles: Option<Arc<Vec<(String, String)>>>,
}

impl Answers {
    /// The route which is being chosen, and how it is drawn.
    fn route(
        &mut self,
        simulation: &Simulation,
        asked: Option<(MemCellId, RouteEnd)>,
    ) -> Option<(RouteFact, Option<ProposedRoute>)> {
        let Some(ends) = asked else {
            self.found = None;
            return None;
        };
        if self.found.as_ref().is_none_or(|found| found.0 != ends) {
            let way = |kind| simulation.way_between(kind, ends.0, goal(ends.1), None);
            self.found = Some((ends, KINDS.map(way)));
        }
        let (_, found) = self.found.as_ref()?;
        let fact = |place: usize| match &found[place] {
            Ok(way) => WayFact {
                way: Some((way.length(), way.turns())),
                refused: simulation.may_set(KINDS[place], way).err(),
            },
            Err(why) => WayFact {
                way: None,
                refused: Some(*why),
            },
        };
        let ways = [0, 1].map(fact);
        // the one which can be set is shown, or else the one there is
        let shown = (0..2)
            .find(|place| ways[*place].refused.is_none())
            .or_else(|| (0..2).find(|place| ways[*place].way.is_some()));
        let proposed = shown.and_then(|place| {
            Some(ProposedRoute {
                parts: parts(found[place].as_ref().ok()?.elements()),
                allowed: ways[place].refused.is_none(),
            })
        });
        Some((RouteFact { ends, ways }, proposed))
    }

    /// The routes, the obstacles and the way which is being chosen.
    pub fn dispatched(&mut self, simulation: &Simulation, asked: &Asked) -> (Dispatched, Option<RouteFact>) {
        let (route, proposed) = self.route(simulation, asked.route).unzip();
        let dispatch = simulation.dispatch();
        let mark = |obstacle: &rsz_sim::signals::Obstacle| ObstacleMark {
            number: obstacle.number,
            name: obstacle.name.clone(),
            position: obstacle.position,
            hit: obstacle.hit,
        };
        let dispatched = Dispatched {
            routes: dispatch.routes().iter().filter_map(locked).collect(),
            proposed: proposed.flatten(),
            obstacles: dispatch.obstacles().iter().map(mark).collect(),
        };
        (dispatched, route)
    }

    /// What an instructor can do with what was picked. `mends`: they may mend couplers.
    pub fn tools(
        &mut self,
        simulation: &Simulation,
        book: &Book,
        asked: &Asked,
        (instructs, mends): (bool, bool),
    ) -> ToolFacts {
        let mut tools = ToolFacts {
            instructs,
            ..ToolFacts::default()
        };
        if instructs {
            let read = || Arc::new(simulation.obstacle_kinds());
            tools.obstacles = Arc::clone(self.obstacles.get_or_insert_with(read));
        }
        match asked.thing {
            Some(Thing::Signal(signal)) if instructs => {
                let models = book.map.signals().get(signal).map(|signal| &*signal.models);
                let lamps = models.unwrap_or_default().iter().filter_map(|model| {
                    let count = book.scenery.places.models.get(model.index())?.lights.len();
                    let lamps = simulation.lamps_of(*model)?;
                    (count > 0).then(|| (*model, lamps.into_iter().take(count).collect()))
                });
                tools.lamps = lamps.collect();
            }
            Some(Thing::Vehicle(vehicle)) => {
                if let Some(driver) = simulation.driver(vehicle).filter(|_| instructs) {
                    let signal = match (driver.flags.signal_pc6, driver.flags.signal_a1) {
                        (true, _) => TrainSignal::Pc6,
                        (_, true) => TrainSignal::A1,
                        _ => TrainSignal::Usual,
                    };
                    tools.train = Some((vehicle, signal));
                }
                if mends {
                    tools.broken = broken(simulation, vehicle);
                }
            }
            _ => {}
        }
        tools
    }
}

/// The broken couplers of a train.
fn broken(simulation: &Simulation, vehicle: VehicleId) -> Vec<(VehicleId, End, String)> {
    let world = simulation.vehicles();
    let mut found = Vec::new();
    for id in super::super::train_of(simulation, vehicle) {
        let (Some(body), Some(known)) = (world.fleet().vehicle(id), world.vehicle(id)) else {
            continue;
        };
        for end in End::BOTH {
            if body.state.couplers[end].broken {
                found.push((id, end, known.name().to_uppercase()));
            }
        }
    }
    found
}
