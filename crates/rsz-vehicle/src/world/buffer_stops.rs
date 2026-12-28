// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/bufferstops.cpp, vehicle/dynamic/bufferstop.cpp
//! The buffer stops at the free ends of the tracks: those the scenery marks, or, if so set, those by the models which stand there.

use std::collections::BTreeMap;

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, TrackId, VehicleId};
use rsz_dynamics::bufferstop::{
    Definition, Installation, Placement, StopKind, StopState, default_rules, match_model,
};
use rsz_physics::settings::{BufferStops, CollisionModel};
use rsz_physics::types::Damage;
use rsz_scenery::{Entry, Item, TrackKind, Way};
use rsz_text::{Diagnostics, Location, Severity};
use rsz_track::{Network, Track};

use super::VehicleWorld;
use super::neighbours::Leg;
use super::report::Notice;
use crate::num::level_unit;

/// A model must stand about level with the end: not on a bridge over it, nor under it \[m\].
const MODEL_HEIGHT_REACH: f64 = 3.0;

/// A buffer stop in the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct StopPlace {
    /// Its number in the fleet.
    number: usize,
    /// The point its face goes through \[m\].
    face: DVec3,
    /// Level, out of the track.
    outward: DVec3,
}

/// Where the buffer stops are, by the track and its end.
#[derive(Clone, Debug, Default)]
pub(super) struct StopPlaces(BTreeMap<(TrackId, u8), StopPlace>);

/// The direction out of an end of a track, level (`outward`).
fn outward(track: &Track, end: u8) -> DVec3 {
    let path = track.path(0);
    // from a point a metre inside the track, or half of it for a shorter one, to the end
    let back = (0.5 * path.length()).min(1.0);
    let inner = path.point_at(if end == 0 { back } else { path.length() - back });
    level_unit(path.end(usize::from(end)) - inner, DVec3::Z)
}

/// A stop stands only at the free end of a plain rail track: not on a switch or a road, nor at the piece the vehicles running
/// off an end make past it.
fn takes_stop(track: &Track) -> bool {
    track.kind == TrackKind::Plain && track.way == Way::Rail && !track.made
}

fn is_free(network: &Network, track: TrackId, end: u8) -> bool {
    network.onward(track, 0, end).is_none()
}

/// A free end without the attribute, for the models.
struct FreeEnd {
    track: TrackId,
    end: u8,
    point: DVec3,
    outward: DVec3,
}

/// The nearest model of a stop to an end.
struct Pick {
    definition: Definition,
    distance: f64,
    model: String,
}

/// The stops the models make: each model counts for the nearest free end it stands at, the nearest model for an end.
fn picks(ends: &[FreeEnd], entries: &[Entry]) -> Vec<Option<Pick>> {
    let rules = default_rules();
    let mut picks: Vec<Option<Pick>> = ends.iter().map(|_| None).collect();
    for entry in entries {
        let Item::Model(model) = &entry.item else { continue };
        let Some(stop) = match_model(&model.model, &rules) else {
            continue;
        };
        let plan = |point: DVec3| [point.x, point.z];
        let nearest = ends
            .iter()
            .enumerate()
            .filter(|(_, end)| (model.position.y - end.point.y).abs() <= MODEL_HEIGHT_REACH)
            .map(|(index, end)| {
                (
                    index,
                    Placement::new(plan(end.point), plan(end.outward), plan(model.position)),
                )
            })
            .filter(|(_, placement)| placement.at_end())
            .min_by(|one, other| one.1.distance.total_cmp(&other.1.distance));
        let Some((index, placement)) = nearest else {
            continue;
        };
        if picks[index]
            .as_ref()
            .is_none_or(|pick| placement.distance < pick.distance)
        {
            picks[index] = Some(Pick {
                definition: Definition {
                    setback: placement.setback(&stop),
                    ..Definition::preset(stop.kind)
                },
                distance: placement.distance,
                model: model.model.to_string(),
            });
        }
    }
    picks
}

/// All stops of a scenery with where they stand (`InitBufferStops`).
fn find(
    network: &Network,
    entries: &[Entry],
    mode: BufferStops,
    diagnostics: &Diagnostics,
) -> (Vec<Installation>, StopPlaces) {
    let (mut stops, mut places) = (Vec::new(), StopPlaces::default());
    if mode == BufferStops::Off {
        return (stops, places);
    }
    let mut install = |id: TrackId, end: u8, stop: Definition, source: String| {
        let Some(track) = network.track(id) else { return };
        let outward = outward(track, end);
        let place = StopPlace {
            number: stops.len(),
            face: track.path(0).end(usize::from(end)) - stop.setback * outward,
            outward,
        };
        places.0.insert((id, end), place);
        stops.push(Installation {
            stop,
            now: StopState::default(),
            track: track.name.as_deref().unwrap_or_default().to_owned(),
            end,
            source,
        });
    };
    let mut free = Vec::new();
    let tracks = entries.iter().filter_map(|entry| match &entry.item {
        Item::Track(track) => Some((track, &entry.at)),
        _ => None,
    });
    for (index, (source, at)) in tracks.enumerate() {
        let id = TrackId::from(index);
        let Some(track) = network.track(id) else { break };
        for end in [0, 1] {
            let fault = |message: String| diagnostics.report(Severity::Error, Location::clone(at), message);
            let takes = takes_stop(track) && is_free(network, id, end);
            let name = track.name.as_deref().unwrap_or("none");
            let number = end + 1;
            let Some(attribute) = &source.buffer_stops[usize::from(end)] else {
                if takes && mode == BufferStops::Automatic {
                    free.push(FreeEnd {
                        track: id,
                        end,
                        point: track.path(0).end(usize::from(end)),
                        outward: outward(track, end),
                    });
                }
                continue;
            };
            match Definition::from_attribute(attribute) {
                Err(error) => fault(format!(
                    "bufferstop{number} \"{attribute}\" of the track {name} isn't a buffer stop ({error}), it is left out"
                )),
                // opted out of the models
                Ok(stop) if stop.kind == StopKind::None => {}
                Ok(_) if !takes => fault(format!(
                    "bufferstop{number} of the track {name} is at a joined end or not on a plain rail track, it is left out"
                )),
                Ok(stop) => install(id, end, stop, "the attribute".to_owned()),
            }
        }
    }
    let picks = picks(&free, entries);
    for (end, pick) in free.iter().zip(picks) {
        if let Some(Pick {
            definition,
            distance,
            model,
        }) = pick
        {
            install(
                end.track,
                end.end,
                definition,
                format!("model {model} at {distance:.2} m"),
            );
        }
    }
    (stops, places)
}

impl VehicleWorld {
    /// Puts up the buffer stops of a scenery, by [`rsz_physics::Settings::buffer_stops`]; the ids of the tracks have to be the
    /// places of the tracks among its entries, as [`Network::new`] gives them. Returns how many there are. What is wrong with
    /// their attributes goes to the diagnostics.
    pub fn install_buffer_stops(
        &mut self,
        network: &Network,
        entries: &[Entry],
        diagnostics: &Diagnostics,
    ) -> usize {
        let (stops, places) = find(network, entries, self.fleet.settings().buffer_stops, diagnostics);
        let count = stops.len();
        self.stops = places;
        self.fleet.set_buffer_stops(stops);
        count
    }

    /// The first stop on a way out of an end of a vehicle, if they are to be heeded at all.
    pub(super) fn stop_on_way(&self, way: &[Leg]) -> Option<StopPlace> {
        let settings = self.fleet.settings();
        let off = settings.buffer_stops == BufferStops::Off || settings.collisions == CollisionModel::Old;
        if self.stops.0.is_empty() || off {
            return None;
        }
        let mut stops = way
            .iter()
            .filter_map(|leg| self.stops.0.get(&(leg.track, u8::from(leg.forwards))));
        stops.next().copied()
    }

    /// The stop ahead of an end with nothing in between, and the gap to it \[m\] (`FindTrackEnds`). `place` is the first one on the
    /// way out of the end.
    fn stop_ahead(&self, id: VehicleId, end: End, place: StopPlace) -> Option<(usize, f64)> {
        let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
        let state = &body.state;
        let coupler = &state.couplers[end];
        // coupled, the vehicle there stands between this end and any stop
        if !vehicle.is_rail() || state.body.damage.has(Damage::DERAILED) || coupler.coupled.is_some() {
            return None;
        }
        // a wreck: the end is a free one
        if self.fleet.buffer_stops().get(place.number)?.now.is_spent() {
            return None;
        }
        // from the buffer face of the end to the face of the stop, along the track at the end
        let adapter = coupler.adapter.map_or(0.0, |adapter| adapter.length);
        let gap = (place.face - vehicle.end(end)).dot(place.outward) - adapter;
        // a vehicle in between is the obstacle
        let hidden = state.neighbours[end].is_some_and(|neighbour| f64::from(neighbour.distance) < gap);
        (!hidden).then_some((place.number, gap))
    }

    /// Tells of the stops hit in the frame before, and takes note of the ones ahead (`update_track_ends`): `stops` are the first ones on
    /// the ways out of the ends.
    pub(super) fn update_track_ends(&mut self, id: VehicleId, stops: &ByEnd<Option<StopPlace>>) {
        for end in End::BOTH {
            let found = stops[end].and_then(|place| self.stop_ahead(id, end, place));
            let Some(body) = self.fleet.vehicle(id) else {
                return;
            };
            let is_told = body.state.track_ends[end].pending.is_none();
            let notice = if is_told {
                None
            } else {
                self.fleet
                    .with_turn(id, |turn| turn.state_mut().track_ends[end].pending.take())
                    .flatten()
            };
            self.fleet.set_track_end(id, end, found);
            if let Some(notice) = notice {
                self.report.notices.push(Notice::BufferStop {
                    vehicle: id,
                    end,
                    notice,
                });
            }
        }
    }
}
