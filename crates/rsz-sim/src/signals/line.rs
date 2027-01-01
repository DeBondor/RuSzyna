// SPDX-License-Identifier: MPL-2.0
//! The signals of a scenery and where they stand along the tracks.

use std::collections::BTreeMap;

use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{EventId, InstanceId, MemCellId, TrackId};
use rsz_events::signalling::{
    FoundSignal, FoundSignals, PolishSignals, SceneryRoute, SignallingSystem, cell_read_at, scenery_routes,
    switch_events,
};
use rsz_events::{Passage, Program};
use rsz_scenery::Way as Runs;
use rsz_track::Network;
use rsz_track::wayside::RoutePlace;

use crate::load::Content;

/// How far along the route from the track of its event a signal is looked for \[m\].
const SEARCH: f64 = 150.0;
/// The most events of one name read at a place.
const MOST_CHAINED: usize = 64;
/// A signal no track reads belongs to the nearest one, not farther than this from its model \[m\].
const BESIDE: f64 = 12.0;

/// Where a signal stands, and the way of the trains it is for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SignalPlace {
    /// The track.
    pub track: TrackId,
    /// Its path.
    pub path: u8,
    /// From the start of the path \[m\].
    pub distance: f64,
    /// The trains go towards the end of the path.
    pub forwards: bool,
}

/// The signals of a scenery, and how the scenery itself throws its switches and sets its routes. All of it follows from the files, so
/// every machine which has read them has the same.
#[derive(Clone, Debug, Default)]
pub struct Signals {
    found: FoundSignals,
    places: Vec<Option<SignalPlace>>,
    /// The signals beside each track.
    beside: BTreeMap<TrackId, Vec<usize>>,
    switches: BTreeMap<TrackId, [Option<EventId>; 2]>,
    routes: Vec<SceneryRoute>,
}

/// The signalling system of the sceneries: the original has no other, and no scenery names one.
pub(crate) const SYSTEM: PolishSignals = PolishSignals;

impl Signals {
    /// Of a scenery which is read.
    pub fn of(content: &Content) -> Self {
        let model = |id: InstanceId| {
            let place = content.model(id)?;
            // the templates have a signal which isn't turned for trains to -z
            let way = DQuat::from_rotation_y(f64::from(place.angles.y).to_radians()) * DVec3::NEG_Z;
            Some((place.position(), way))
        };
        let named = |name: &str| content.model_names.get(name).copied();
        let model_of = |signal: &FoundSignal| {
            let lit = signal.events.iter().flat_map(|event| event.outcome.lights.keys());
            model(named(&signal.name).or_else(|| lit.copied().next())?)
        };
        content.with_network(|network| Self::new(&content.program, network, model_of))
    }

    /// `stands` gives the place and the way of the model of a signal which no track reads.
    pub(crate) fn new(
        program: &Program,
        network: &Network,
        stands: impl Fn(&FoundSignal) -> Option<(DVec3, DVec3)>,
    ) -> Self {
        let found = FoundSignals::of(program, &SYSTEM);
        let mut places = vec![None; found.all().len()];
        for track in (0..network.tracks().len()).map(TrackId::from) {
            let is_rail = network.track(track).is_some_and(|owner| owner.way == Runs::Rail);
            if !is_rail || !program.has_track_events(track) {
                continue;
            }
            for (passage, forwards) in [(Passage::ByStart, false), (Passage::ByEnd, true)] {
                for driven in [true, false] {
                    for first in program.track_events(track, passage, driven) {
                        let chain = std::iter::successors(Some(*first), |event| program.next_of_name(*event));
                        for cell in chain
                            .take(MOST_CHAINED)
                            .filter_map(|event| cell_read_at(program, event))
                        {
                            let own = found.of_cell(cell).filter(|own| places[*own].is_none());
                            if let (Some(own), Some(at)) = (own, program.cell_position(cell)) {
                                places[own] = place_of(network, track, at, forwards);
                            }
                        }
                    }
                }
            }
        }
        for (place, signal) in places.iter_mut().zip(found.all()) {
            if place.is_none()
                && let Some((at, way)) = stands(signal)
            {
                *place = beside(network, at, way);
            }
        }
        let mut by_track: BTreeMap<TrackId, Vec<usize>> = BTreeMap::new();
        for (own, place) in places.iter().enumerate() {
            if let Some(place) = place {
                by_track.entry(place.track).or_default().push(own);
            }
        }
        Self {
            routes: scenery_routes(program, &found),
            switches: switch_events(program),
            beside: by_track,
            places,
            found,
        }
    }

    /// All signals, those which aren't understood among them.
    pub fn all(&self) -> &[FoundSignal] {
        self.found.all()
    }

    /// One by its place in the list.
    pub fn get(&self, signal: usize) -> Option<&FoundSignal> {
        self.found.all().get(signal)
    }

    /// The place in the list of the one of a name.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.found.find(name)
    }

    /// The place in the list of the one drivers read from a cell.
    pub fn of_cell(&self, cell: MemCellId) -> Option<usize> {
        self.found.of_cell(cell)
    }

    /// Where a signal stands. Nothing for one no track reads and whose model stands beside none.
    pub fn place(&self, signal: usize) -> Option<SignalPlace> {
        *self.places.get(signal)?
    }

    /// The signalling system their aspects are of.
    pub fn system(&self) -> &'static dyn SignallingSystem {
        &SYSTEM
    }

    /// The routes the scenery sets by its own events.
    pub fn scenery_routes(&self) -> &[SceneryRoute] {
        &self.routes
    }

    /// The scenery's own event which throws a switch to a path and does nothing else.
    pub fn switch_event(&self, track: TrackId, path: u8) -> Option<EventId> {
        self.switches.get(&track)?[usize::from(path & 1)]
    }

    /// The signals beside a stretch of a track for one way, with how far along the stretch each is, the nearest first. One which stands at
    /// `from` itself is among them.
    pub(crate) fn on(
        &self,
        track: TrackId,
        path: u8,
        from: f64,
        to: f64,
    ) -> impl Iterator<Item = (f64, usize)> + use<> {
        let forwards = to >= from;
        let own = self.beside.get(&track).into_iter().flatten();
        let mut found: Vec<(f64, usize)> = own
            .filter_map(|signal| {
                let place = self.places[*signal]?;
                let (low, high) = (from.min(to), from.max(to));
                let is_here = place.path == path
                    && place.forwards == forwards
                    && (low - END..=high + END).contains(&place.distance);
                is_here.then_some(((place.distance - from).abs(), *signal))
            })
            .collect();
        found.sort_by(|one, other| one.0.total_cmp(&other.0).then(one.1.cmp(&other.1)));
        found.into_iter()
    }
}

/// A signal at the very end of a track is on it, however its place was rounded \[m\].
const END: f64 = 0.01;

/// Where a signal stands which an event of a track reads: on the track, or past its end along the route.
fn place_of(network: &Network, track: TrackId, sign: DVec3, forwards: bool) -> Option<SignalPlace> {
    if !sign.is_finite() {
        return None;
    }
    let owner = network.track(track)?;
    let away = |path: u8| {
        let segment = owner.path(path);
        segment.point(segment.nearest(sign)).distance(sign)
    };
    let paths = 0..owner.paths.len().min(2) as u8;
    let path = paths.min_by(|one, other| away(*one).total_cmp(&away(*other)))?;
    let at = RoutePlace {
        track,
        path: Some(path),
        distance: owner.path(path).nearest_distance(sign),
        forwards,
    };
    let place = network.nearest_on_route(at, sign, SEARCH).place;
    Some(SignalPlace {
        track: place.track,
        path: place.path.unwrap_or(network.state(place.track).set & 1),
        distance: place.distance,
        forwards: place.forwards,
    })
}

/// Where a model stands beside a railway track, for trains which go as it looks.
fn beside(network: &Network, at: DVec3, way: DVec3) -> Option<SignalPlace> {
    if !at.is_finite() {
        return None;
    }
    let spot = network.nearest(at, BESIDE, |track| track.way == Runs::Rail && !track.made)?;
    let segment = network.track(spot.track)?.path(spot.path);
    let (before, after) = (
        (spot.distance - 0.5).max(0.0),
        (spot.distance + 0.5).min(segment.length()),
    );
    let along = segment.point_at(after) - segment.point_at(before);
    Some(SignalPlace {
        track: spot.track,
        path: spot.path,
        distance: spot.distance,
        forwards: along.dot(way) >= 0.0,
    })
}
