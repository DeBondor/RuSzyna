// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/railsinging.cpp in what it asks of the tracks and the trains
//! The tracks and the trains as the singing of the rails needs them, and what the rails beside the listener give.

use rsz_audio::rail_singing::{
    Joint, NextTrack, RailLine, RailPoint, RailVehicle, Rails, Surroundings as Around, TrainVehicle, Tuning,
    listen,
};
use rsz_core::glam::DVec3;
use rsz_core::{End, TrackId, VehicleId};
use rsz_scenery::{Surroundings, TrackKind, Way};
use rsz_sim::Simulation;
use rsz_track::Track;
use rsz_vehicle_def::fiz::Couplings;

/// The direction of a track is taken over this part of it.
const REACH: f64 = 0.01;
/// The listener is in the tunnel of a track which passes this near, metres.
const TUNNEL: f64 = 6.0;

/// What the rails beside the listener give.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RailNoise {
    /// Another number for each look at them.
    pub number: u64,
    /// The lines of rails, the nearest first.
    pub lines: Vec<RailLine>,
    /// The paths of the tracks they are on, as the switches are set.
    pub paths: Vec<(TrackId, u8)>,
    /// The listener is in a tunnel.
    pub in_tunnel: bool,
}

/// The point of a path of a track nearest to a place.
pub fn nearest_on(track: &Track, id: TrackId, path: u8, place: DVec3) -> RailPoint {
    let segment = track.path(path);
    let t = segment.nearest(place);
    RailPoint {
        track: id,
        position: segment.nearest_distance(place),
        point: segment.point(t),
        direction: segment.direction(t, REACH),
    }
}

/// The tracks and the trains of a simulation.
struct OnTracks<'s>(&'s Simulation);

impl OnTracks<'_> {
    fn track(&self, id: TrackId) -> Option<(&Track, u8)> {
        let network = self.0.network();
        let track = network.track(id)?;
        let path = match track.kind {
            TrackKind::Switch => network.state(id).set & 1,
            _ => 0,
        };
        Some((track, path))
    }
}

impl Rails for OnTracks<'_> {
    fn near(&self, listener: DVec3, reach: f64, found: &mut Vec<RailPoint>) {
        for id in self.0.network().near(listener, reach) {
            let Some((track, path)) = self.track(id) else {
                continue;
            };
            let is_rail =
                track.way == Way::Rail && matches!(track.kind, TrackKind::Plain | TrackKind::Switch);
            if !is_rail {
                continue;
            }
            let (low, high) = track.path(path).bounds();
            if listener.distance(listener.clamp(low.min(high), high.max(low))) > reach {
                continue;
            }
            let point = nearest_on(track, id, path, listener);
            if point.point.distance(listener) <= reach {
                found.push(point);
            }
        }
    }

    fn nearest_on(&self, track: TrackId, listener: DVec3) -> Option<RailPoint> {
        let (own, path) = self.track(track)?;
        Some(nearest_on(own, track, path, listener))
    }

    fn length(&self, track: TrackId) -> f64 {
        self.track(track)
            .map_or(0.0, |(own, path)| own.path(path).length())
    }

    fn joints(&self, track: TrackId) -> Option<Joint> {
        let spacing = f64::from(self.track(track)?.0.joint_distance);
        (spacing > 0.0).then_some(Joint { spacing })
    }

    fn surroundings(&self, track: TrackId) -> Around {
        match self.track(track).map(|(own, _)| own.surroundings) {
            Some(Surroundings::Tunnel) => Around::Tunnel,
            Some(Surroundings::Bridge) => Around::Bridge,
            _ => Around::Open,
        }
    }

    fn next(&self, track: TrackId, forward: bool) -> Option<NextTrack> {
        let (_, path) = self.track(track)?;
        let (link, _) = self.0.network().onward(track, path, u8::from(forward))?;
        let next = self.0.network().track(link.track)?;
        Some(NextTrack {
            track: link.track,
            forward: link.end == 0,
            switch: matches!(next.kind, TrackKind::Switch | TrackKind::Cross),
        })
    }

    fn vehicles(&self, track: TrackId, found: &mut Vec<RailVehicle>) {
        let world = self.0.vehicles();
        for id in &self.0.network().state(track).vehicles {
            let (Some(vehicle), Some(body)) = (world.vehicle(*id), world.fleet().vehicle(*id)) else {
                continue;
            };
            found.push(RailVehicle {
                vehicle: *id,
                position: vehicle.axle().distance(),
                speed: body.state.body.velocity * 3.6,
            });
        }
    }

    fn train(&self, vehicle: VehicleId, found: &mut Vec<TrainVehicle>) {
        let world = self.0.vehicles();
        for (id, _) in world.train(vehicle, End::Front, Couplings::COUPLER) {
            let (Some(own), Some(body)) = (world.vehicle(id), world.fleet().vehicle(id)) else {
                continue;
            };
            found.push(TrainVehicle {
                vehicle: id,
                position: own.state.frame.position,
                mass: body.state.body.mass.total,
                axles: u32::try_from(body.definition().fiz.wheels.axles).unwrap_or_default(),
            });
        }
    }
}

/// Looks at the rails beside a listener.
pub(super) fn look(simulation: &Simulation, listener: DVec3, number: u64) -> RailNoise {
    let rails = OnTracks(simulation);
    let lines = listen(&rails, listener, &Tuning::default());
    let paths = lines
        .iter()
        .filter_map(|line| Some((line.track(), rails.track(line.track())?.1)))
        .collect();
    let in_tunnel = lines.first().is_some_and(|line| {
        rails.surroundings(line.track()) == Around::Tunnel
            && rails
                .nearest_on(line.track(), listener)
                .is_some_and(|rail| rail.point.distance(listener) < TUNNEL)
    });
    RailNoise {
        number,
        lines,
        paths,
        in_tunnel,
    }
}
