// SPDX-License-Identifier: MPL-2.0
//! The ways from a signal over the tracks to another one, whatever the switches are set to now.

use std::cmp::Reverse;
use std::collections::{BTreeSet, BinaryHeap};

use rsz_core::TrackId;
use rsz_events::signalling::SignalKind;
use rsz_scenery::{TrackKind, Way as Runs};
use rsz_track::Network;
use serde::{Deserialize, Serialize};

use super::RouteKind;
use super::line::Signals;

/// The most stretches of tracks looked at for one way, so that the search ends in the largest scenery.
const MOST_LOOKED_AT: usize = 40_000;
/// The most signals between the first one and the last one.
const MOST_LEGS: usize = 12;
/// Of a track which derails what runs onto it.
const DERAILS: i32 = 128;

/// A stretch of a track on a way.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Element {
    /// The track.
    pub track: TrackId,
    /// Its path, which a switch has to be set to.
    pub path: u8,
    /// Along the path, where the way comes onto it \[m\].
    pub from: f64,
    /// Along the path, where the way leaves it \[m\].
    pub to: f64,
    /// It is a switch.
    pub is_switch: bool,
}

impl Element {
    /// How long it is \[m\].
    pub fn length(&self) -> f64 {
        (self.to - self.from).abs()
    }

    /// Whether a place of the track is on it. A switch is one thing with both of its paths.
    pub fn holds(&self, track: TrackId, distance: f64) -> bool {
        let (low, high) = (self.from.min(self.to), self.from.max(self.to));
        self.track == track && (self.is_switch || (low..=high).contains(&distance))
    }

    /// Whether two ways can't both have what they have of a track.
    pub fn meets(&self, other: &Self) -> bool {
        let (low, high) = (self.from.min(self.to), self.from.max(self.to));
        let (first, last) = (other.from.min(other.to), other.from.max(other.to));
        self.track == other.track && (self.is_switch || other.is_switch || (low < last && first < high))
    }
}

/// A way from one signal to the next one, or to its goal.
#[derive(Clone, Debug, PartialEq)]
pub struct Leg {
    /// The signal it begins at, by its place in the list of [`Signals`].
    pub from: usize,
    /// The signal it ends at. Nothing: it ends with a track.
    pub to: Option<usize>,
    /// The tracks, from the signal on.
    pub elements: Vec<Element>,
}

/// A whole way, with the signals between.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// From signal to signal.
    pub legs: Vec<Leg>,
}

impl Way {
    /// How long it is \[m\].
    pub fn length(&self) -> f64 {
        self.elements().map(Element::length).sum()
    }

    /// All its tracks.
    pub fn elements(&self) -> impl Iterator<Item = &Element> {
        self.legs.iter().flat_map(|leg| &leg.elements)
    }

    /// The switches it needs, and how they have to be set.
    pub fn switches(&self) -> impl Iterator<Item = (TrackId, u8)> + '_ {
        let switches = self.elements().filter(|element| element.is_switch);
        switches.map(|element| (element.track, element.path))
    }

    /// How many switches it leaves the straight path of.
    pub fn turns(&self) -> usize {
        self.switches().filter(|(_, path)| *path != 0).count()
    }
}

/// What ends a way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Signal(usize),
    Track(TrackId),
}

/// Whether trains or shunting movements stop at a signal of the kind, so that a new part of the way begins there.
fn divides(kind: RouteKind, signal: SignalKind) -> bool {
    match kind {
        RouteKind::Train => matches!(
            signal,
            SignalKind::Main | SignalKind::Block | SignalKind::Blocking
        ),
        RouteKind::Shunting => signal.stands_for_itself(),
    }
}

/// Whether a way may go on past a signal which was reached: the ones of the automatic block and the discs which close a track aren't set by
/// a dispatcher.
fn leads_past(kind: SignalKind) -> bool {
    matches!(kind, SignalKind::Main | SignalKind::Shunting)
}

/// A track gone over, in one direction.
#[derive(Clone, Copy, Debug)]
struct Step {
    element: Element,
    /// The one before, by its place in the list.
    before: Option<usize>,
    /// The signals passed so far.
    legs: usize,
    has_via: bool,
}

/// The first of what waits: with the fewest turns, then the shortest, then the one found first.
#[derive(PartialEq)]
struct Rank {
    turns: u32,
    length: f64,
    place: usize,
}

impl Eq for Rank {}

impl PartialOrd for Rank {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Rank {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.turns.cmp(&other.turns))
            .then(self.length.total_cmp(&other.length))
            .then(self.place.cmp(&other.place))
    }
}

impl Signals {
    /// The way from a signal to an end which leaves the straight path of the fewest switches, and of those the shortest. Nothing: none leads
    /// there. It goes over the track `via`, if one is given.
    pub(super) fn way(
        &self,
        network: &Network,
        kind: RouteKind,
        from: usize,
        end: End,
        via: Option<TrackId>,
    ) -> Option<Way> {
        let place = self.place(from)?;
        let first = network.track(place.track)?;
        let segment = first.path(place.path);
        let start = Element {
            track: place.track,
            path: place.path,
            from: place.distance,
            to: if place.forwards { segment.length() } else { 0.0 },
            is_switch: first.kind == TrackKind::Switch,
        };
        let mut steps = vec![Step {
            element: start,
            before: None,
            legs: 0,
            has_via: via.is_none_or(|via| via == start.track),
        }];
        let mut waiting = BinaryHeap::from([Reverse(Rank {
            turns: u32::from(start.is_switch && start.path != 0),
            length: 0.0,
            place: 0,
        })]);
        let mut seen = BTreeSet::new();
        while let Some(Reverse(rank)) = waiting.pop()
            && steps.len() < MOST_LOOKED_AT
        {
            let step = steps[rank.place];
            let Element { track, path, to, .. } = step.element;
            let forwards = to >= step.element.from;
            if rank.place > 0 && !seen.insert((track, path, forwards, step.has_via)) {
                continue;
            }
            // the signals on the way
            let mut legs = step.legs;
            let mut is_closed = false;
            for (along, signal) in self.on(track, path, step.element.from, to) {
                if signal == from {
                    continue;
                }
                if end == End::Signal(signal) && step.has_via {
                    return Some(self.trace(kind, from, &steps, rank.place, Some((along, signal))));
                }
                let own = self
                    .get(signal)
                    .map(|signal| signal.head.kind)
                    .unwrap_or_default();
                if divides(kind, own) {
                    legs += 1;
                    if !leads_past(own) || legs > MOST_LEGS {
                        is_closed = true;
                        break;
                    }
                }
            }
            if is_closed {
                continue;
            }
            if end == End::Track(track) && step.has_via {
                return Some(self.trace(kind, from, &steps, rank.place, None));
            }
            let Some((link, turns)) = network.onward(track, path, u8::from(forwards)) else {
                continue;
            };
            let Some(next) = network.track(link.track) else {
                continue;
            };
            let is_passable = next.way == Runs::Rail
                && next.kind != TrackKind::Cross
                && network.state(link.track).damage & DERAILS == 0;
            if !is_passable {
                continue;
            }
            let onward = forwards != turns;
            let is_switch = next.kind == TrackKind::Switch;
            // from its points a switch leads to both of its paths, from behind only out of the one
            let paths = match (is_switch, onward) {
                (true, true) => 0..=1,
                (true, false) => link.path..=link.path,
                (false, _) => 0..=0,
            };
            for path in paths {
                let length = next.path(path).length();
                let place = steps.len();
                steps.push(Step {
                    element: Element {
                        track: link.track,
                        path,
                        from: if onward { 0.0 } else { length },
                        to: if onward { length } else { 0.0 },
                        is_switch,
                    },
                    before: Some(rank.place),
                    legs,
                    has_via: step.has_via || via == Some(link.track),
                });
                waiting.push(Reverse(Rank {
                    turns: rank.turns + u32::from(is_switch && path != 0),
                    length: rank.length + step.element.length(),
                    place,
                }));
            }
        }
        None
    }

    /// The way which led to a step, cut at the signals between.
    fn trace(
        &self,
        kind: RouteKind,
        from: usize,
        steps: &[Step],
        last: usize,
        goal: Option<(f64, usize)>,
    ) -> Way {
        let back = std::iter::successors(Some(last), |place| steps[*place].before);
        let mut elements: Vec<Element> = back.map(|place| steps[place].element).collect();
        elements.reverse();
        if let (Some((along, _)), Some(last)) = (goal, elements.last_mut()) {
            last.to = last.from + along * if last.to >= last.from { 1.0 } else { -1.0 };
        }
        let mut legs = Vec::new();
        let mut own = Leg {
            from,
            to: None,
            elements: Vec::new(),
        };
        for element in elements {
            let mut rest = element;
            for (along, signal) in self.on(element.track, element.path, element.from, element.to) {
                let known = self.get(signal).map(|signal| signal.head.kind);
                let is_between = goal.is_none_or(|(_, goal)| goal != signal) && signal != from;
                if !is_between || !known.is_some_and(|known| divides(kind, known)) {
                    continue;
                }
                let cut = element.from + along * if element.to >= element.from { 1.0 } else { -1.0 };
                own.elements.push(Element { to: cut, ..rest });
                rest.from = cut;
                own.to = Some(signal);
                let next = Leg {
                    from: signal,
                    to: None,
                    elements: Vec::new(),
                };
                legs.push(std::mem::replace(&mut own, next));
            }
            own.elements.push(rest);
        }
        own.to = goal.map(|(_, signal)| signal);
        legs.push(own);
        Way { legs }
    }
}
