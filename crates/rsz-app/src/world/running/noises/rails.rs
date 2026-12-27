// SPDX-License-Identifier: MPL-2.0
//! Whether one listens in a tunnel, by the track beside the listener: there everything echoes.

use rsz_core::glam::DVec3;
use rsz_scenery::{Surroundings, TrackKind, Way};
use rsz_sim::Simulation;

/// The listener is in the tunnel of a track which passes this near, metres.
const TUNNEL: f64 = 6.0;

/// Whether the nearest rails beside a listener lie in a tunnel.
pub(super) fn in_tunnel(simulation: &Simulation, listener: DVec3) -> bool {
    let network = simulation.network();
    let near = network.near(listener, TUNNEL).into_iter().filter_map(|id| {
        let track = network.track(id)?;
        let path = match track.kind {
            TrackKind::Switch => network.state(id).set & 1,
            TrackKind::Plain => 0,
            _ => return None,
        };
        let segment = track.path(path);
        let away = segment.point(segment.nearest(listener)).distance(listener);
        (track.way == Way::Rail && away < TUNNEL).then_some((away, track.surroundings))
    });
    let nearest = near.min_by(|one, other| one.0.total_cmp(&other.0));
    nearest.is_some_and(|(_, around)| around == Surroundings::Tunnel)
}
