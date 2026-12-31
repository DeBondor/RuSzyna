// SPDX-License-Identifier: MPL-2.0
//! The routes a scenery sets by its own events: which switches such an event throws, which signals it clears, and whether its
//! condition holds now. Whoever sets routes from outside asks here what the scenery has against it.

use std::collections::{BTreeMap, BTreeSet};

use rsz_core::{EventId, TrackId};

use super::found::FoundSignals;
use super::indication::IntentKind;
use crate::events::Events;
use crate::program::{Act, Program, Test};

/// The most events one route is made of.
const MOST_PARTS: usize = 256;

/// A signal which a route of a scenery clears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cleared {
    /// Its place in the list of [`FoundSignals`].
    pub signal: usize,
    /// Which of its events does it, by its place in [`super::FoundSignal::events`].
    pub by: usize,
    /// For a train, for shunting, or by the substitute signal.
    pub kind: IntentKind,
}

/// An event of a scenery which throws switches and clears signals, or clears a signal under a condition.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneryRoute {
    /// The event.
    pub event: EventId,
    /// The signals it clears.
    pub clears: Vec<Cleared>,
    /// The switches it throws, and to which path.
    pub switches: Vec<(TrackId, u8)>,
}

/// The routes of a scenery, in the order of its events. Those which clear a signal without any condition and without a switch are left out:
/// they hold nobody back.
pub fn scenery_routes(program: &Program, signals: &FoundSignals) -> Vec<SceneryRoute> {
    let own: BTreeSet<EventId> = (signals.all().iter())
        .flat_map(|signal| signal.events.iter().map(|event| event.event))
        .collect();
    let clears = clearing_events(signals);
    let mut routes = Vec::new();
    for (number, event) in program.events.iter().enumerate() {
        let id = EventId::from(number);
        let Act::Multiple { test, .. } = &event.act else {
            continue;
        };
        if own.contains(&id) || event.ignored {
            continue;
        }
        let route = follow(program, &clears, id);
        if !route.clears.is_empty() && (!route.switches.is_empty() || has_condition(test)) {
            routes.push(route);
        }
    }
    routes
}

fn has_condition(test: &Test) -> bool {
    test.occupied || test.free || !test.comparison.is_empty()
}

/// The events which make a signal let something on.
fn clearing_events(signals: &FoundSignals) -> BTreeMap<EventId, Cleared> {
    let all = signals.all().iter().enumerate();
    all.flat_map(|(place, signal)| {
        signal.events.iter().enumerate().filter_map(move |(by, event)| {
            let request = &event.asked.as_ref()?.request;
            let kind = request.intent.kind;
            let is_on = !request.dark && kind != IntentKind::Stop && signal.head.kind.stands_for_itself();
            is_on.then_some((
                event.event,
                Cleared {
                    signal: place,
                    by,
                    kind,
                },
            ))
        })
    })
    .collect()
}

/// The switches an event throws, by itself or by the events it sets off if its conditions hold, and to which path.
pub fn switches_thrown(program: &Program, event: EventId) -> Vec<(TrackId, u8)> {
    follow(program, &BTreeMap::new(), event).switches
}

fn follow(
    program: &Program,
    clears: &BTreeMap<EventId, Cleared>,
    event: EventId,
) -> SceneryRoute {
    let mut route = SceneryRoute {
        event,
        clears: Vec::new(),
        switches: Vec::new(),
    };
    let mut left = vec![event];
    let mut seen = BTreeSet::new();
    for _ in 0..MOST_PARTS {
        let Some(id) = left.pop() else { break };
        if !seen.insert(id) {
            continue;
        }
        if let Some(signal) = clears.get(&id) {
            route.clears.push(*signal);
            continue;
        }
        match program.events.get(id.index()).map(|event| &event.act) {
            Some(Act::Switch { tracks, state, .. }) => {
                let path = (state & 1) as u8;
                route.switches.extend(tracks.iter().map(|track| (*track, path)));
            }
            Some(Act::Multiple { children, .. }) => {
                let then = children.iter().rev().filter(|(_, otherwise)| !otherwise);
                left.extend(then.map(|(child, _)| *child));
            }
            _ => {}
        }
    }
    route
}

impl Events {
    /// Whether the condition of an event would hold now. `is_taken` tells whether there are vehicles on a track. What is left to chance
    /// isn't drawn and holds.
    pub fn would_run(&self, event: EventId, is_taken: impl Fn(TrackId) -> bool) -> bool {
        let program = self.program();
        let Some(event) = program.events.get(event.index()) else {
            return false;
        };
        let (Act::Multiple { test, .. } | Act::Write { test, .. }) = &event.act else {
            return !event.ignored;
        };
        let tracks = |wanted: bool| test.tracks.iter().all(|track| is_taken(*track) == wanted);
        let cells = || {
            let mut cells = test.cells.iter().filter_map(|cell| self.cell(*cell));
            cells.all(|cell| test.comparison.holds(&cell.text, cell.values))
        };
        !event.ignored
            && (!test.occupied || tracks(true))
            && (!test.free || tracks(false))
            && (test.comparison.is_empty() || cells())
    }
}
