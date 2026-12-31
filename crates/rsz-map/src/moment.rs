// SPDX-License-Identifier: MPL-2.0
//! What of the world a map shows, taken at a moment as plain data: for a window whose thread isn't that of the simulation.
//!
//! [`Moment::of`] is made where the simulation runs, from its [`Live`]. The window has the scenery as it was read, which never
//! changes, and [`Live::at`] joins the two. Drawing, pointing and orders work on it as on the running world; only
//! [`Map::strip`] needs the world itself.

use std::collections::{BTreeMap, BTreeSet};

use rsz_core::{MemCellId, TrackId};
use rsz_events::Events;
use rsz_track::{MapMarks, Network, SourceId, Wires};

use crate::dispatch::Dispatched;
use crate::map::{Live, Map, VehicleMark};
use crate::signals::Aspect;
use crate::switches::SwitchState;

/// How a track is, where it isn't as the scenery has it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TrackNow {
    velocity: f64,
    shut: bool,
}

/// The world at a moment, as far as a map shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moment {
    marks: MapMarks,
    vehicles: Vec<VehicleMark>,
    aspects: BTreeMap<MemCellId, Aspect>,
    /// The switches which aren't at rest on their main path.
    switches: BTreeMap<TrackId, SwitchState>,
    occupied: BTreeSet<TrackId>,
    tracks: BTreeMap<TrackId, TrackNow>,
    /// The sources without power.
    dead: BTreeSet<SourceId>,
    dispatched: Dispatched,
}

/// A switch nobody has touched.
const AT_REST: SwitchState = SwitchState {
    set: 0,
    moving: false,
    run_through: false,
    occupied: false,
};

impl Moment {
    /// Takes the world as it is. `usual` are the tracks as the scenery has them.
    pub fn of(map: &Map, live: &Live<'_>, usual: &Network) -> Self {
        let marks = live.marks();
        let occupied: BTreeSet<TrackId> = marks.occupied.iter().map(|path| path.track).collect();
        let switches = map.switches().iter().filter_map(|switch| {
            let state = live.switch(switch.track);
            (state != AT_REST).then_some((switch.track, state))
        });
        // the four of a slip switch are among them
        let switches = switches.collect();
        let tracks = (0..live.network.tracks().len()).filter_map(|number| {
            let track = TrackId::from(number);
            let now = TrackNow {
                velocity: live.velocity(track),
                shut: live.is_shut(track),
            };
            let was = TrackNow {
                velocity: usual.velocity(track),
                shut: usual.state(track).damage & SHUT != 0,
            };
            (now != was).then_some((track, now))
        });
        Self {
            switches,
            tracks: tracks.collect(),
            aspects: (map.signals().iter())
                .map(|signal| (signal.cell, live.aspect(signal)))
                .collect(),
            dead: (map.sources())
                .filter(|source| !live.has_power(Some(*source)))
                .collect(),
            vehicles: live.vehicles.to_vec(),
            occupied,
            marks,
            dispatched: Dispatched::default(),
        }
    }

    /// The same with the routes and the obstacles there are.
    pub fn with(mut self, dispatched: Dispatched) -> Self {
        self.dispatched = dispatched;
        self
    }

    /// The routes and the obstacles.
    pub fn dispatched(&self) -> &Dispatched {
        &self.dispatched
    }

    /// Which tracks are set, taken and ahead of the trains.
    pub fn marks(&self) -> &MapMarks {
        &self.marks
    }

    /// The vehicles.
    pub fn vehicles(&self) -> &[VehicleMark] {
        &self.vehicles
    }

    pub(crate) fn aspect(&self, cell: MemCellId) -> Aspect {
        self.aspects.get(&cell).copied().unwrap_or(Aspect::Unknown)
    }

    pub(crate) fn switch(&self, track: TrackId) -> SwitchState {
        self.switches.get(&track).copied().unwrap_or(AT_REST)
    }

    pub(crate) fn has_power(&self, source: SourceId) -> bool {
        !self.dead.contains(&source)
    }

    pub(crate) fn is_occupied(&self, track: TrackId) -> bool {
        self.occupied.contains(&track)
    }

    pub(crate) fn velocity(&self, track: TrackId) -> Option<f64> {
        self.tracks.get(&track).map(|now| now.velocity)
    }

    pub(crate) fn is_shut(&self, track: TrackId) -> Option<bool> {
        self.tracks.get(&track).map(|now| now.shut)
    }
}

/// The bit of the damage of a track no train passes.
const SHUT: i32 = 128;

impl<'a> Live<'a> {
    /// The world as it runs.
    pub fn new(
        network: &'a Network,
        wires: &'a Wires,
        events: &'a Events,
        vehicles: &'a [VehicleMark],
    ) -> Self {
        Self {
            network,
            wires,
            events,
            vehicles,
            moment: None,
        }
    }

    /// The world at a moment over the scenery as it was read.
    pub fn at(network: &'a Network, wires: &'a Wires, events: &'a Events, moment: &'a Moment) -> Self {
        Self {
            moment: Some(moment),
            ..Self::new(network, wires, events, &moment.vehicles)
        }
    }

    /// How a switch stands.
    pub fn switch(&self, track: TrackId) -> SwitchState {
        match self.moment {
            Some(moment) => moment.switch(track),
            None => SwitchState::of(self.network, track),
        }
    }

    /// The speed limit of a track, km/h, as [`Network::velocity`].
    pub fn velocity(&self, track: TrackId) -> f64 {
        self.moment
            .and_then(|moment| moment.velocity(track))
            .unwrap_or_else(|| self.network.velocity(track))
    }

    /// Whether a track can't be passed.
    pub fn is_shut(&self, track: TrackId) -> bool {
        self.moment
            .and_then(|moment| moment.is_shut(track))
            .unwrap_or_else(|| self.network.state(track).damage & SHUT != 0)
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::VehicleId;
    use rsz_core::glam::{DVec2, DVec3};
    use rsz_track::Train;

    use super::*;
    use crate::draw::DrawOptions;
    use crate::plan::View;
    use crate::testing::{LINE, World, switch};

    #[test]
    fn a_moment_shows_what_the_running_world_does() {
        let text = LINE.to_owned()
            + &switch("zw1", 0.0, 300.0)
            + "event zw1+ switch 0 zw1 0 endevent event zw1- switch 0 zw1 1 endevent";
        let read = World::read(&text);
        let mut world = World::read(&text);
        let map = world.map();
        let points = world.track("zw1");
        world.network.throw(points, 1, 0.1, 0.05, &mut Vec::new());
        for _ in 0..200 {
            world.network.update(0.1, &mut Vec::new());
        }
        let taken = world.track("t2");
        world
            .network
            .add_vehicle(taken, VehicleId(3), &Train::default(), &mut Vec::new());
        let limited = world.track("t1");
        world.network.set_velocity(limited, 20.0);
        let vehicles = [VehicleMark {
            id: VehicleId(3),
            position: DVec3::new(0.0, 0.0, 150.0),
            front: DVec3::Z,
            length: 15.0,
            label: Some("os101".into()),
            speed: 10.0,
        }];
        let live = world.live(&vehicles);
        let moment = Moment::of(&map, &live, &read.network);
        let kept = Live::at(&read.network, &read.wires, &read.events, &moment);

        assert_eq!(kept.switch(points), live.switch(points));
        assert_eq!(kept.switch(points).set, 1);
        assert!(kept.is_occupied(taken) && !kept.is_occupied(limited));
        assert_eq!(kept.velocity(limited), 20.0);
        for signal in map.signals() {
            assert_eq!(kept.aspect(signal), live.aspect(signal));
        }
        let view = View::new(DVec2::new(0.0, 200.0), 0.3, [800.0, 1200.0]);
        let options = DrawOptions::default();
        assert_eq!(
            map.draw(&view, &kept, moment.marks(), &options),
            map.draw(&view, &live, &live.marks(), &options)
        );
        for z in [100.0, 150.0, 250.0, 300.0] {
            let point = DVec2::new(0.0, z);
            assert_eq!(
                map.under(point, 40.0, &kept),
                map.under(point, 40.0, &live),
                "{z}"
            );
        }
        assert_eq!(Moment::of(&map, &live, &read.network), moment);
    }
}
