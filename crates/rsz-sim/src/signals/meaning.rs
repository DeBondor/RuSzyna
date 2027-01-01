// SPDX-License-Identifier: MPL-2.0
//! What the signals mean now, what lies ahead of one or of a train, and what stands on the tracks.

use std::collections::BTreeMap;

use rsz_core::{End as VehicleEnd, InstanceId, TrackId, VehicleId};
use rsz_events::signalling::Shown;
use rsz_scenery::{TrackKind, Way as Runs};
use rsz_track::Network;

use super::line::{SignalPlace, Signals};
use super::way::Element;
use crate::sim::Simulation;
use crate::sim::railway::Railway;

/// The most tracks gone over from one place, so that a ring of them ends.
const MOST_TRACKS: usize = 10_000;
/// Faster than this a train is on its way \[m/s\].
const MOVES: f64 = 0.1;

/// A signal ahead.
#[derive(Clone, Debug, PartialEq)]
pub struct Ahead {
    /// Its place in the list of [`Signals`].
    pub signal: usize,
    /// How far it is along the tracks \[m\].
    pub distance: f64,
    /// What it shows. Nothing: neither its lamps nor its cell tell anything.
    pub shown: Option<Shown>,
}

/// The tracks ahead of a place with the switches as they are set, to their end.
pub(super) fn ahead_of(network: &Network, place: SignalPlace) -> impl Iterator<Item = Element> + '_ {
    let element = move |track: TrackId, path: u8, from: Option<f64>, forwards: bool| {
        let owner = network.track(track)?;
        let length = owner.path(path).length();
        let (start, end) = if forwards { (0.0, length) } else { (length, 0.0) };
        let element = Element {
            track,
            path,
            from: from.unwrap_or(start),
            to: end,
            is_switch: owner.kind == TrackKind::Switch,
        };
        Some((element, forwards))
    };
    let first = element(place.track, place.path, Some(place.distance), place.forwards);
    let onward = move |(own, forwards): &(Element, bool)| {
        let (link, turns) = network.onward(own.track, own.path, u8::from(*forwards))?;
        let next = network.track(link.track)?;
        if next.way != Runs::Rail || next.kind == TrackKind::Cross {
            return None;
        }
        let forwards = *forwards != turns;
        let path = match next.kind {
            // from behind out of the path it is joined to, from the points the way it is set
            TrackKind::Switch if forwards => network.state(link.track).set,
            TrackKind::Switch => link.path,
            _ => 0,
        };
        element(link.track, path, None, forwards)
    };
    let steps = std::iter::successors(first, onward).take(MOST_TRACKS);
    steps.map(|(element, _)| element)
}

/// Where vehicles stand on the tracks.
#[derive(Debug, Default)]
pub(super) struct Taken(BTreeMap<TrackId, Vec<(f64, VehicleId)>>);

impl Taken {
    pub fn of(rail: &Railway) -> Self {
        let mut taken = Self::default();
        for vehicle in rail.vehicles.vehicles() {
            if !vehicle.is_rail() || vehicle.state.waiting || !vehicle.state.enabled {
                continue;
            }
            let id = vehicle.id();
            let [front, rear] = vehicle.axles();
            for axle in [front, rear] {
                if let Some(track) = axle.track() {
                    taken.add(track, axle.distance(), id);
                }
            }
            let (Some(first), Some(last)) = (front.track(), rear.track()) else {
                continue;
            };
            if first == last {
                taken.add(first, 0.5 * (front.distance() + rear.distance()), id);
                continue;
            }
            // the tracks under it between its bogies
            let from = SignalPlace {
                track: last,
                path: rear.path(),
                distance: rear.distance(),
                forwards: rear.forwards(),
            };
            let mut gone = 0.0;
            for element in ahead_of(&rail.network, from) {
                if element.track == first || gone > vehicle.state.axle_distance {
                    break;
                }
                taken.add(element.track, 0.5 * (element.from + element.to), id);
                gone += element.length();
            }
        }
        taken
    }

    fn add(&mut self, track: TrackId, distance: f64, vehicle: VehicleId) {
        self.0.entry(track).or_default().push((distance, vehicle));
    }

    /// The vehicles on a stretch.
    pub fn vehicles(&self, element: &Element) -> impl Iterator<Item = VehicleId> + '_ {
        let element = *element;
        let own = self.0.get(&element.track).into_iter().flatten();
        own.filter(move |(distance, _)| element.holds(element.track, *distance))
            .map(|(_, vehicle)| *vehicle)
    }

    pub fn is_on(&self, element: &Element) -> bool {
        self.vehicles(element).next().is_some()
    }

    pub fn is_track_taken(&self, track: TrackId) -> bool {
        self.0.contains_key(&track)
    }
}

impl Signals {
    /// The next signal for trains, or for shunting, on the tracks ahead of a place, but for the one which stands there.
    pub(super) fn next_from(
        &self,
        network: &Network,
        place: SignalPlace,
        own: Option<usize>,
        stops: impl Fn(rsz_events::signalling::SignalKind) -> bool,
    ) -> Option<(usize, f64)> {
        let mut gone = 0.0;
        for element in ahead_of(network, place) {
            for (along, signal) in self.on(element.track, element.path, element.from, element.to) {
                let kind = self.get(signal).map(|signal| signal.head.kind);
                if Some(signal) != own && kind.is_some_and(&stops) {
                    return Some((signal, gone + along));
                }
            }
            gone += element.length();
        }
        None
    }
}

impl Simulation {
    /// The signals of the scenery.
    pub fn signals(&self) -> &Signals {
        self.content.signals()
    }

    /// The states of the lamps of a model of the scenery as they are now: 0 off, 1 on, 2 blinking. For the map of an instructor too.
    pub fn lamps_of(&self, model: InstanceId) -> Option<[f32; 8]> {
        let place = self.content.model(model)?;
        let mut lamps = [0.0; 8];
        for (lamp, first) in lamps.iter_mut().zip(place.lights.iter()) {
            *lamp = *first;
        }
        if let Some(state) = self.rail.objects.get(model) {
            for (lamp, now) in lamps.iter_mut().zip(state.lights) {
                *lamp = now.unwrap_or(*lamp);
            }
        }
        Some(lamps)
    }

    /// What a signal shows and what that means, by its lamps and its memory cell. Nothing where neither tells anything.
    pub fn signal_shown(&self, signal: usize) -> Option<Shown> {
        let own = self.signals().get(signal)?;
        let cell = own.cell.and_then(|cell| self.events.cell(cell));
        // one written as a statement knows itself what it shows
        let written = self.events.written_signals();
        if let Some(shown) = written.and_then(|written| written.shown(&own.name, cell)) {
            return Some(shown);
        }
        own.shown(self.signals().system(), cell, |model| self.lamps_of(model))
    }

    /// The next signal for trains after this one, with the switches as they are set now. Where the tracks end before it: the one the
    /// scenery itself joins it to, if that is only one.
    pub fn signal_ahead(&self, signal: usize) -> Option<Ahead> {
        let signals = self.signals();
        let is_for_trains = rsz_events::signalling::SignalKind::is_for_trains;
        let found = signals
            .place(signal)
            .and_then(|place| signals.next_from(&self.rail.network, place, Some(signal), is_for_trains));
        if let Some((next, distance)) = found {
            return Some(Ahead {
                signal: next,
                distance,
                shown: self.signal_shown(next),
            });
        }
        let [next] = signals.get(signal)?.next[..] else {
            return None;
        };
        let [from, to] = [signal, next].map(|signal| {
            let cell = signals.get(signal)?.cell?;
            self.content.program.cell_position(cell)
        });
        Some(Ahead {
            signal: next,
            distance: from?.distance(to?),
            shown: self.signal_shown(next),
        })
    }

    /// The signals for the way of a vehicle ahead of one of its ends, as far as `reach` \[m\], the nearest first: discs and repeaters among
    /// them.
    pub fn signals_ahead_of(&self, vehicle: VehicleId, end: VehicleEnd, reach: f64) -> Vec<Ahead> {
        let signals = self.signals();
        let Some((place, _)) = self.end_of(vehicle, end) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut gone = 0.0;
        for element in ahead_of(&self.rail.network, place) {
            if gone > reach {
                break;
            }
            for (along, signal) in signals.on(element.track, element.path, element.from, element.to) {
                if gone + along <= reach {
                    found.push(Ahead {
                        signal,
                        distance: gone + along,
                        shown: self.signal_shown(signal),
                    });
                }
            }
            gone += element.length();
        }
        found
    }

    /// Where the axle at an end of a vehicle is, and how fast it goes that way \[m/s\].
    fn end_of(&self, id: VehicleId, end: VehicleEnd) -> Option<(SignalPlace, f64)> {
        let vehicle = self.rail.vehicles.vehicle(id)?;
        let axle = &vehicle.axles()[end.index()];
        let speed = self.rail.vehicles.fleet().vehicle(id)?.state.body.velocity;
        let is_front = end == VehicleEnd::Front;
        let place = SignalPlace {
            track: axle.track()?,
            path: axle.path(),
            distance: axle.distance(),
            forwards: axle.forwards() == is_front,
        };
        Some((place, if is_front { speed } else { -speed }))
    }

    /// Whether a train is on its way to a signal, with no other one between.
    pub(super) fn is_approached(&self, signal: usize) -> bool {
        let signals = self.signals();
        let own = signals
            .get(signal)
            .map(|signal| signal.head.kind)
            .unwrap_or_default();
        let ends = [VehicleEnd::Front, VehicleEnd::Rear];
        self.rail.vehicles.vehicles().any(|vehicle| {
            let place = ends.into_iter().find_map(|end| {
                let (place, speed) = self.end_of(vehicle.id(), end)?;
                (speed > MOVES).then_some(place)
            });
            place.is_some_and(|place| {
                let stops = |kind: rsz_events::signalling::SignalKind| kind.is_for_trains() || kind == own;
                let next = signals.next_from(&self.rail.network, place, None, stops);
                next.is_some_and(|(next, _)| next == signal)
            })
        })
    }
}
