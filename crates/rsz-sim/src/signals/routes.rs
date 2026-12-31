// SPDX-License-Identifier: MPL-2.0
//! The routes a dispatcher sets: asked for, looked over, thrown, locked, and let go again behind the train.
//!
//! A route goes from a signal to the next one; an order over more signals makes as many routes. Nothing of it is done unless all of it can
//! be: the way is free, no other route needs a track of it, the scenery has no route of its own over it and none of its conditions is
//! against it. Then the switches are thrown and stay locked. The signal is cleared once they all lie as they should, shows what the
//! signalling system makes of the route and of the next signal, and follows that one. It goes back to stop as the train passes it, and
//! what the train has left behind is free for the next route.

use rsz_core::{EventId, MemCellId, TrackId};
use rsz_events::Program;
use rsz_events::signalling::{
    AspectEvent, FoundSignal, Indication, Intent, IntentKind, SignalKind, SpeedLimit,
};
use rsz_scenery::Name;
use rsz_track::Network;
use serde::{Deserialize, Serialize};

use super::line::{SYSTEM, SignalPlace, Signals};
use super::meaning::{Taken, ahead_of};
use super::tools::Obstacle;
use super::way::{Element, End, Leg, Way};
use super::{RouteGoal, RouteKind, RouteOrder};
use crate::action::Refusal;
use crate::happening::Happening;
use crate::sim::{Simulation, placing};
use rsz_events::signalling::SignallingSystem;

/// The most routes at one time.
const MOST_ROUTES: usize = 256;
/// The most stretches of tracks in one route: it has to go into a message of a session.
const MOST_ELEMENTS: usize = 1000;
/// A vehicle which goes faster is on the move \[m/s\].
const MOVES: f64 = 0.1;
/// The speed over a switch to its branch where neither the switch nor the scenery gives one \[km/h\]: that of S10 to S13, the lowest one
/// the lights of Ie-1 have.
const ASIDE: i32 = 40;

/// How far a route is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stage {
    /// Its switches are on their way, and the signal still says stop.
    Throwing,
    /// The signal was cleared.
    Set,
    /// A train is on it. What it has left is let go.
    Entered,
    /// It was taken back and the signal says stop, but a train is near it: the switches stay locked until that has stopped.
    TakenBack,
}

/// What became of a route.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteNews {
    /// Its switches are locked.
    Locked,
    /// Its signal was cleared.
    Cleared,
    /// A train came onto it.
    Entered,
    /// It is over: the train is through, or it was taken back.
    Over,
    /// Something else threw a switch of it, or a switch didn't go over. The signal says stop.
    Broken,
}

/// A route from a signal to the next one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SetRoute {
    /// Its number, never given twice.
    pub number: u32,
    /// For what.
    pub kind: RouteKind,
    /// The signal it begins at, by the memory cell drivers read it from.
    pub from: MemCellId,
    /// The one it ends at. Nothing: it ends with a track.
    pub to: Option<MemCellId>,
    /// Its tracks, from the first signal on.
    pub elements: Vec<Element>,
    /// So many of them, from the start on, are let go already.
    pub let_go: usize,
    /// How far it is.
    pub stage: Stage,
    /// The aspect which was asked for last.
    pub aspect: Name,
    /// The first of its tracks vehicles stood on as it was set.
    stood: usize,
    /// The events of the scenery which throw its switches.
    waits: Vec<EventId>,
}

impl SetRoute {
    /// The tracks which are still locked.
    pub fn locked(&self) -> &[Element] {
        self.elements.get(self.let_go..).unwrap_or_default()
    }

    /// Whether all it names is there.
    pub(super) fn is_sound(&self, network: &Network, program: &Program) -> bool {
        let is_there = |element: &Element| {
            let paths = network.track(element.track).map_or(0, |track| track.paths.len());
            usize::from(element.path) < paths && element.from.is_finite() && element.to.is_finite()
        };
        let is_cell = |cell: &MemCellId| cell.index() < program.cell_count();
        self.elements.len() <= MOST_ELEMENTS
            && self.elements.iter().all(is_there)
            && is_cell(&self.from)
            && self.to.iter().all(is_cell)
            && self
                .waits
                .iter()
                .all(|event| event.index() < program.event_count())
    }
}

/// The routes which are set, and what an instructor has put down. A part of the state of a simulation: it is saved, and every machine of a
/// session has it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dispatch {
    /// The numbers given so far, of routes and of obstacles.
    pub(super) given: u32,
    pub(super) routes: Vec<SetRoute>,
    pub(super) obstacles: Vec<Obstacle>,
}

impl Dispatch {
    /// The routes, in the order they were set in.
    pub fn routes(&self) -> &[SetRoute] {
        &self.routes
    }

    /// The obstacles.
    pub fn obstacles(&self) -> &[Obstacle] {
        &self.obstacles
    }

    /// Whether nobody has set or put down anything.
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty() && self.obstacles.is_empty()
    }

    /// The route which holds a switch.
    pub fn holds(&self, track: TrackId) -> Option<&SetRoute> {
        let holds = |element: &Element| element.track == track && element.is_switch;
        self.routes.iter().find(|route| route.locked().iter().any(holds))
    }

    /// The same, if all it names is there: it may come from a file or from the line.
    pub(crate) fn sound(&self, network: &Network, program: &Program) -> Option<Self> {
        let is_sound = self.routes.len() <= MOST_ROUTES
            && self.routes.iter().all(|route| route.is_sound(network, program))
            && self.obstacles.iter().all(Obstacle::is_sound);
        is_sound.then(|| self.clone())
    }
}

/// The event which puts a signal to stop.
fn stop_event(signal: &FoundSignal) -> Option<&AspectEvent> {
    let stop = SYSTEM.compose(&Intent::default(), None, &signal.head)?;
    signal.event_of(&stop.name)
}

/// The event which lets shunting past a signal.
fn shunting_event(signal: &FoundSignal) -> Option<&AspectEvent> {
    let intent = Intent {
        kind: IntentKind::Shunting,
        ..Intent::default()
    };
    let aspect = SYSTEM.compose(&intent, None, &signal.head)?;
    // "ms2" gives the usual speed, "m40" and the like another one
    let mut events = signal.events.iter().filter(|event| !event.is_inner);
    let usual = events.find(|event| matches!(&*event.alias, "ms2" | "m2" | "z2") && event.asked.is_some());
    usual.or_else(|| signal.event_of(&aspect.name))
}

/// The event which shows an aspect, or which picks it by the next signal as the scenery has it.
fn event_for<'a>(signal: &'a FoundSignal, aspect: &str) -> Option<&'a AspectEvent> {
    signal.event_of(aspect).filter(|event| !event.picks).or_else(|| {
        let picks = match aspect {
            "S2" | "S3" | "S4" | "S5" => "s2",
            "S10" | "S11" | "S12" | "S13" => "s10",
            "S10a" | "S11a" | "S12a" | "S13a" => "s10a",
            "S6" | "S7" | "S8" | "S9" => "s6",
            _ => return None,
        };
        let mut events = signal.events.iter();
        events.find(|event| event.picks && !event.is_inner && &*event.alias == picks)
    })
}

/// The event which lets a train go at the speed of its route with the next signal as it is: the one for the aspect of the system, or for
/// the first one which allows less that the scenery has an event for.
fn proceed_event<'a>(
    signal: &'a FoundSignal,
    speed: SpeedLimit,
    next: Option<&Indication>,
) -> Option<(Name, &'a AspectEvent)> {
    let slow = speed.lower(SpeedLimit::Kmh(ASIDE));
    let tries = [(speed, next), (speed, None), (slow, next), (slow, None)];
    tries.into_iter().find_map(|(speed, next)| {
        let aspect = SYSTEM.compose(&Intent::proceed(speed), next, &signal.head)?;
        let told = SYSTEM.interpret(&aspect, &signal.head);
        let event = event_for(signal, &aspect.name).filter(|_| told.lets_trains_on())?;
        Some((aspect.name, event))
    })
}

impl Simulation {
    /// The routes which are set and what an instructor has put down.
    pub fn dispatch(&self) -> &Dispatch {
        &self.dispatch
    }

    /// The way from a signal to where a route is to lead: over the fewest switches set aside, and of those ways the shortest. An error if
    /// there is no such signal, or no way.
    pub fn way_between(
        &self,
        kind: RouteKind,
        from: MemCellId,
        to: RouteGoal,
        via: Option<TrackId>,
    ) -> Result<Way, Refusal> {
        let signals = self.signals();
        let from = signals.of_cell(from).ok_or(Refusal::NoSuchThing)?;
        let end = match to {
            RouteGoal::Signal(cell) => End::Signal(signals.of_cell(cell).ok_or(Refusal::NoSuchThing)?),
            RouteGoal::Track(track) => {
                self.rail.network.track(track).ok_or(Refusal::NoSuchThing)?;
                End::Track(track)
            }
        };
        let way = signals.way(&self.rail.network, kind, from, end, via);
        way.ok_or(Refusal::NoWay)
    }

    /// Whether a route may be set along a way now, and if not why.
    pub fn may_set(&self, kind: RouteKind, way: &Way) -> Result<(), Refusal> {
        self.look_over_way(kind, way, &Taken::of(&self.rail))
    }

    fn look_over_way(&self, kind: RouteKind, way: &Way, taken: &Taken) -> Result<(), Refusal> {
        if self.dispatch.routes.len() + way.legs.len() > MOST_ROUTES {
            return Err(Refusal::Impossible);
        }
        let mut wanted = std::collections::BTreeMap::new();
        if way
            .switches()
            .any(|(track, path)| *wanted.entry(track).or_insert(path) != path)
        {
            // a loop which comes back over its own switch
            return Err(Refusal::NoWay);
        }
        if way.legs.iter().any(|leg| leg.elements.len() > MOST_ELEMENTS) {
            return Err(Refusal::Impossible);
        }
        for leg in &way.legs {
            self.look_over_leg(kind, leg, taken)?;
        }
        let own: Vec<usize> = way.legs.iter().map(|leg| leg.from).collect();
        self.is_clear_of_scenery(way, &own)
    }

    /// Whether one part of a way can be had: its signal can say so, its tracks are free, and nobody else needs them.
    fn look_over_leg(&self, kind: RouteKind, leg: &Leg, taken: &Taken) -> Result<(), Refusal> {
        let signals = self.signals();
        let network = &self.rail.network;
        let signal = signals.get(leg.from).ok_or(Refusal::NoSuchThing)?;
        let can_say = match kind {
            RouteKind::Train => {
                let is_main = signal.head.kind == SignalKind::Main;
                is_main && proceed_event(signal, self.speed_of(leg), None).is_some()
            }
            RouteKind::Shunting => shunting_event(signal).is_some(),
        };
        if !can_say || stop_event(signal).is_none() {
            return Err(Refusal::NoAspect);
        }
        if self
            .signal_shown(leg.from)
            .is_some_and(|shown| shown.told.lets_on())
        {
            return Err(Refusal::RouteTaken);
        }
        let across: Vec<TrackId> = leg
            .elements
            .iter()
            .flat_map(|element| network.rails_across(element.track))
            .filter(|track| leg.elements.iter().all(|element| element.track != *track))
            .collect();
        let is_wanted = |other: &Element| {
            leg.elements.iter().any(|own| own.meets(other)) || across.contains(&other.track)
        };
        let mut locked = self.dispatch.routes.iter().flat_map(SetRoute::locked);
        if locked.any(is_wanted) {
            return Err(Refusal::RouteTaken);
        }
        if across.iter().any(|track| taken.is_track_taken(*track)) {
            return Err(Refusal::Occupied);
        }
        let first = leg.elements.first().and_then(|first| network.track(first.track));
        let before = first.map_or(&[][..], |track| &track.sections);
        let rules = self.rail.vehicles.run_through_rules();
        for element in &leg.elements {
            let has_to_be_free = kind == RouteKind::Train || element.is_switch;
            // a section which reaches back over the signal has the train in it which waits there
            let sections = network
                .track(element.track)
                .map_or(&[][..], |track| &track.sections);
            let mut sections = sections.iter().filter(|section| !before.contains(section));
            if has_to_be_free && (taken.is_on(element) || sections.any(|section| network.is_busy(*section))) {
                return Err(Refusal::Occupied);
            }
            let state = network.state(element.track);
            if element.is_switch && state.run_through && state.set != element.path && rules.refuses_throws {
                return Err(Refusal::Damaged);
            }
        }
        self.is_allowed_by_scenery(kind, leg)
    }

    /// The routes of the scenery which are this one: they clear its signal, and throw no switch of it another way. Those which name the
    /// most of its switches, for the others may be of something else.
    fn same_routes(&self, kind: RouteKind, leg: &Leg) -> Vec<(EventId, usize)> {
        let wanted = match kind {
            RouteKind::Train => IntentKind::Proceed,
            RouteKind::Shunting => IntentKind::Shunting,
        };
        let switches: Vec<&Element> = leg.elements.iter().filter(|element| element.is_switch).collect();
        let same = |(track, path): &(TrackId, u8)| {
            let own = switches.iter().find(|element| element.track == *track);
            own.map(|element| element.path == *path)
        };
        let mut found: Vec<(usize, EventId, usize)> = Vec::new();
        for route in self.signals().scenery_routes() {
            let clears = |cleared: &&rsz_events::signalling::Cleared| {
                cleared.signal == leg.from && cleared.kind == wanted
            };
            let Some(cleared) = route.clears.iter().find(clears) else {
                continue;
            };
            let known: Vec<bool> = route.switches.iter().filter_map(same).collect();
            if known.iter().all(|same| *same) {
                found.push((known.len(), route.event, cleared.by));
            }
        }
        let most = found.iter().map(|route| route.0).max().unwrap_or_default();
        found.retain(|route| route.0 == most);
        found.into_iter().map(|(_, event, by)| (event, by)).collect()
    }

    /// Whether the scenery would set the same route now, where it has it.
    fn is_allowed_by_scenery(&self, kind: RouteKind, leg: &Leg) -> Result<(), Refusal> {
        let same = self.same_routes(kind, leg);
        let is_taken = |track: TrackId| !self.rail.network.is_empty(track);
        let mut allowed = same
            .iter()
            .map(|(event, _)| self.events.would_run(*event, is_taken));
        if same.is_empty() || allowed.any(|allowed| allowed) {
            Ok(())
        } else {
            Err(Refusal::HeldByScenery)
        }
    }

    /// Whether no signal the scenery has cleared leads over a track of a way. `own` are the signals of the way.
    fn is_clear_of_scenery(&self, way: &Way, own: &[usize]) -> Result<(), Refusal> {
        let signals = self.signals();
        let ours: Vec<MemCellId> = self.dispatch.routes.iter().map(|route| route.from).collect();
        for (number, signal) in signals.all().iter().enumerate() {
            // those of the automatic block let trains go all the time, and nothing is set for that
            let is_route = matches!(signal.head.kind, SignalKind::Main | SignalKind::Shunting);
            let Some(cell) = signal.cell.filter(|cell| is_route && !ours.contains(cell)) else {
                continue;
            };
            let contents = self.events.cell(cell);
            let told = contents.and_then(|cell| Indication::of_cell(&cell.text, cell.values));
            let Some(told) = told.filter(|told| told.lets_on() && !own.contains(&number)) else {
                continue;
            };
            let Some(place) = signals.place(number) else {
                continue;
            };
            let is_end = |kind: SignalKind| {
                kind.is_for_trains() || (kind == SignalKind::Shunting && !told.lets_trains_on())
            };
            for mut element in ahead_of(&self.rail.network, place) {
                let on = signals.on(element.track, element.path, element.from, element.to);
                let end = on.into_iter().find(|(_, other)| {
                    *other != number && signals.get(*other).is_some_and(|other| is_end(other.head.kind))
                });
                if let Some((along, _)) = end {
                    let way = if element.to >= element.from { 1.0 } else { -1.0 };
                    element.to = element.from + way * along;
                }
                if way.elements().any(|own| own.meets(&element)) {
                    return Err(Refusal::RouteTaken);
                }
                if end.is_some() {
                    break;
                }
            }
        }
        Ok(())
    }

    /// The speed of a route: as the scenery gives it where it has the same one, else that of its switches.
    fn speed_of(&self, leg: &Leg) -> SpeedLimit {
        let signal = self.signals().get(leg.from);
        let of_scenery = self
            .same_routes(RouteKind::Train, leg)
            .into_iter()
            .find_map(|(_, by)| {
                let signal = signal?;
                let aspect = signal.events.get(by)?.aspect()?;
                SYSTEM.interpret(aspect, &signal.head).speed
            });
        of_scenery.unwrap_or_else(|| {
            let switches = leg.elements.iter().filter(|element| element.is_switch);
            switches.fold(SpeedLimit::Line, |speed, element| {
                let track = self.rail.network.track(element.track);
                let limit = track.map_or(-1.0, |track| track.speeds.path_limit(element.path));
                if limit > 0.0 {
                    speed.lower(SpeedLimit::Kmh(limit as i32))
                } else if element.path != 0 {
                    speed.lower(SpeedLimit::Kmh(ASIDE))
                } else {
                    speed
                }
            })
        })
    }

    /// Does what a dispatcher orders.
    pub(crate) fn route(&mut self, order: &RouteOrder) -> Result<(), Refusal> {
        match order {
            RouteOrder::Set { kind, from, to, via } => self.set_route(*kind, *from, *to, *via).map(drop),
            RouteOrder::Cancel(number) => self.take_back(*number),
        }
    }

    /// Sets a route and returns the numbers of its parts, the first one first.
    pub(super) fn set_route(
        &mut self,
        kind: RouteKind,
        from: MemCellId,
        to: RouteGoal,
        via: Option<TrackId>,
    ) -> Result<Vec<u32>, Refusal> {
        if !self.rail.leads {
            return Err(Refusal::Elsewhere);
        }
        let way = self.way_between(kind, from, to, via)?;
        let taken = Taken::of(&self.rail);
        self.look_over_way(kind, &way, &taken)?;
        let content = std::sync::Arc::clone(&self.content);
        let cell = |signal: usize| content.signals().get(signal).and_then(|signal| signal.cell);
        let mut numbers = Vec::new();
        for leg in way.legs {
            let Some(from) = cell(leg.from) else {
                return Err(Refusal::NoSuchThing);
            };
            self.dispatch.given = self.dispatch.given.wrapping_add(1);
            let number = self.dispatch.given;
            let mut waits = Vec::new();
            for element in leg.elements.iter().filter(|element| element.is_switch) {
                if self.rail.network.state(element.track).set == element.path {
                    continue;
                }
                // the scenery's own event tells its cells of it, too
                if let Some(event) = content.signals().switch_event(element.track, element.path) {
                    self.events.launch(&mut self.rail, event, None);
                    waits.push(event);
                } else {
                    self.rail.throw(element.track, element.path.into(), None, None);
                }
            }
            let stood = leg.elements.iter().position(|element| taken.is_on(element));
            self.dispatch.routes.push(SetRoute {
                number,
                kind,
                from,
                to: leg.to.and_then(cell),
                stood: stood.unwrap_or(leg.elements.len()),
                elements: leg.elements,
                let_go: 0,
                stage: Stage::Throwing,
                aspect: Name::default(),
                waits,
            });
            self.tell_route(number, RouteNews::Locked);
            numbers.push(number);
        }
        self.settle_events();
        Ok(numbers)
    }

    /// Takes a route back: its signal says stop at once, and its switches are free as soon as no train is on its way to it. One with a train
    /// on it can only be taken back while that stands.
    fn take_back(&mut self, number: u32) -> Result<(), Refusal> {
        if !self.rail.leads {
            return Err(Refusal::Elsewhere);
        }
        let place = self
            .dispatch
            .routes
            .iter()
            .position(|route| route.number == number);
        let place = place.ok_or(Refusal::NoSuchThing)?;
        let taken = Taken::of(&self.rail);
        let moves = |vehicle: rsz_core::VehicleId| {
            let body = self.rail.vehicles.fleet().vehicle(vehicle);
            body.is_some_and(|body| body.state.body.velocity.abs() > MOVES)
        };
        let mut locked = self.dispatch.routes[place].locked().iter();
        let is_moving = locked.any(|element| taken.vehicles(element).any(moves));
        let route = &mut self.dispatch.routes[place];
        match route.stage {
            Stage::Entered if is_moving => return Err(Refusal::Occupied),
            Stage::TakenBack => return Err(Refusal::NothingToDo),
            Stage::Throwing | Stage::Set | Stage::Entered => route.stage = Stage::TakenBack,
        }
        let from = route.from;
        self.stop_signal(from);
        self.settle_events();
        Ok(())
    }

    fn tell_route(&mut self, number: u32, news: RouteNews) {
        self.rail.out.push(Happening::Route { number, news });
    }

    /// Takes the routes on by a frame.
    pub(crate) fn step_routes(&mut self) {
        if self.dispatch.routes.is_empty() {
            return;
        }
        let taken = Taken::of(&self.rail);
        let mut routes = std::mem::take(&mut self.dispatch.routes);
        // from the last one on, so that each signal is cleared after the one it tells of
        for place in (0..routes.len()).rev() {
            if let Some(news) = self.step_route(&mut routes[place], &taken) {
                let route = routes.remove(place);
                self.tell_route(route.number, news);
            }
        }
        self.dispatch.routes = routes;
        self.settle_events();
    }

    /// Takes one on. Returns how it ended, if it did.
    fn step_route(&mut self, route: &mut SetRoute, taken: &Taken) -> Option<RouteNews> {
        let is_right = |element: &&Element| self.rail.network.state(element.track).set == element.path;
        let mut switches = route.locked().iter().filter(|element| element.is_switch);
        let lie_right = switches.all(|element| is_right(&element));
        if route.stage == Stage::Throwing {
            let is_waited_for = |event: &EventId| self.events.queued_time(*event).is_some();
            if !lie_right {
                let waits = route.waits.iter().any(is_waited_for);
                return (!waits).then_some(RouteNews::Broken);
            }
            let mut switches = route.elements.iter().filter(|element| element.is_switch);
            if switches.any(|element| self.rail.network.blades(element.track).moving()) {
                return None;
            }
            route.waits.clear();
            if !self.clear_signal(route) {
                return Some(RouteNews::Broken);
            }
            route.stage = Stage::Set;
            self.tell_route(route.number, RouteNews::Cleared);
            return None;
        }
        if !lie_right {
            // the scenery wins: its events are the truth
            self.stop_signal(route.from);
            return Some(RouteNews::Broken);
        }
        let came = route
            .elements
            .iter()
            .take(route.stood)
            .any(|element| taken.is_on(element));
        if route.stage != Stage::Entered && came {
            route.stage = Stage::Entered;
            self.tell_route(route.number, RouteNews::Entered);
            if route.kind == RouteKind::Train {
                self.stop_signal(route.from);
            }
        }
        match route.stage {
            Stage::Set => {
                // it follows the next signal
                self.clear_signal(route);
                None
            }
            Stage::TakenBack => {
                let from = self.signals().of_cell(route.from);
                let is_near = from.is_some_and(|from| self.is_approached(from));
                (!is_near).then_some(RouteNews::Over)
            }
            Stage::Entered => {
                if route.kind == RouteKind::Shunting && !self.is_tail_before(route, taken) {
                    self.stop_signal(route.from);
                }
                self.let_go(route, taken)
            }
            Stage::Throwing => None,
        }
    }

    /// Lets go of what the train has left. The route is over as the train is on its last track with no switch left behind it: then the train
    /// itself holds what it stands on. Before that nobody is let in from the other end.
    fn let_go(&mut self, route: &mut SetRoute, taken: &Taken) -> Option<RouteNews> {
        let is_tail_before = self.is_tail_before(route, taken);
        while !is_tail_before
            && let Some(element) = route.elements.get(route.let_go)
            && !taken.is_on(element)
        {
            route.let_go += 1;
        }
        let network = &self.rail.network;
        let needs_lock =
            |element: &Element| element.is_switch || !network.rails_across(element.track).is_empty();
        let locked = route.locked();
        let is_there = locked.last().is_none_or(|last| taken.is_on(last));
        let is_over = !is_tail_before && is_there && !locked.iter().any(needs_lock);
        is_over.then_some(RouteNews::Over)
    }

    /// Whether a train on a route has a part which hasn't passed its signal yet.
    fn is_tail_before(&self, route: &SetRoute, taken: &Taken) -> bool {
        let signals = self.signals();
        let place = signals.of_cell(route.from).and_then(|from| signals.place(from));
        let Some(place) = place else { return false };
        let own = route.elements.iter().take(route.stood);
        let Some(first) = own.flat_map(|element| taken.vehicles(element)).next() else {
            return false;
        };
        let train: Vec<_> = placing::train_of(&self.rail, first)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let length: f64 = (train.iter())
            .filter_map(|id| Some(self.rail.vehicles.vehicle(*id)?.stock.definition.length()))
            .sum();
        let back = SignalPlace {
            forwards: !place.forwards,
            ..place
        };
        let mut gone = 0.0;
        for element in ahead_of(&self.rail.network, back) {
            if taken.vehicles(&element).any(|vehicle| train.contains(&vehicle)) {
                return true;
            }
            gone += element.length();
            if gone > length {
                break;
            }
        }
        false
    }

    /// Has a signal show what its route and the next signal make of it, if it doesn't already. False: it can't.
    fn clear_signal(&mut self, route: &mut SetRoute) -> bool {
        let content = std::sync::Arc::clone(&self.content);
        let signals = content.signals();
        let Some(from) = signals.of_cell(route.from) else {
            return false;
        };
        let to = route.to.and_then(|cell| signals.of_cell(cell));
        let Some(signal) = signals.get(from) else {
            return false;
        };
        let event = match route.kind {
            RouteKind::Shunting => {
                let event = shunting_event(signal);
                event.and_then(|event| Some((event.aspect()?.name.clone(), event)))
            }
            RouteKind::Train => {
                let shown = to.and_then(|to| self.signal_shown(to));
                let leg = Leg {
                    from,
                    to,
                    elements: route.elements.clone(),
                };
                proceed_event(
                    signal,
                    self.speed_of(&leg),
                    shown.as_ref().map(|shown| &shown.told),
                )
            }
        };
        let Some((aspect, event)) = event else {
            return false;
        };
        if route.aspect == aspect {
            return true;
        }
        self.events.launch(&mut self.rail, event.event, None);
        if let Some(own) = event.aspect().filter(|_| !event.picks) {
            self.tell_discs(signals, from, &SYSTEM.interpret(own, &signal.head));
        }
        route.aspect = aspect;
        true
    }

    /// Puts a signal to stop with its discs, unless it is already.
    fn stop_signal(&mut self, cell: MemCellId) {
        let content = std::sync::Arc::clone(&self.content);
        let signals = content.signals();
        let Some(own) = signals.of_cell(cell) else { return };
        let is_on = self.signal_shown(own).is_none_or(|shown| shown.told.lets_on());
        let Some(signal) = signals.get(own).filter(|_| is_on) else {
            return;
        };
        if let Some(stop) = stop_event(signal) {
            self.events.launch(&mut self.rail, stop.event, None);
            if let Some(aspect) = stop.aspect() {
                self.tell_discs(signals, own, &SYSTEM.interpret(aspect, &signal.head));
            }
        }
    }

    /// The warning discs and repeaters of a signal follow it, but for those which its own events tell.
    fn tell_discs(&mut self, signals: &Signals, of: usize, told: &Indication) {
        for (number, disc) in signals.all().iter().enumerate() {
            let is_disc = matches!(disc.head.kind, SignalKind::Distant | SignalKind::Repeater);
            let Some(place) = signals
                .place(number)
                .filter(|_| is_disc && disc.belongs_to.is_none())
            else {
                continue;
            };
            let next = signals.next_from(&self.rail.network, place, None, SignalKind::is_for_trains);
            if next.is_none_or(|(next, _)| next != of) {
                continue;
            }
            let aspect = SYSTEM.repeat(told, &disc.head);
            let shown = self.signal_shown(number).and_then(|shown| shown.aspect);
            if let Some(event) = disc
                .event_of(&aspect.name)
                .filter(|_| shown.as_ref() != Some(&aspect))
            {
                self.events.launch(&mut self.rail, event.event, None);
            }
        }
    }
}
