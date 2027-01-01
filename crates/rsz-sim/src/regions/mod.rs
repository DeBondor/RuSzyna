// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp (update_regions, release_regions, keeps_regions), simulation/regionrelease.cpp
//! The logic by regions, for very long lines: what the scenery says of the tracks, the wires and the models is kept ready only near
//! trains, in squares of 8192 m. The rest is packed.
//!
//! What changes while the simulation runs (the switches, the limits, the damage, the vehicles on a track, the memory cells, the queue of
//! the events) is never let go of, and a part which was let go of comes back by itself when anybody looks at a thing of it, so a drive
//! goes the same way, to the last bit, with the regions and without. The original lets go of the objects themselves, and so has a list
//! of reasons to keep a region: a driver who reads a signal in it, an event in the queue, a launcher outside. Here whoever needs a thing
//! of a region looks at it, and a region looked at stays.

mod layout;
mod reader;
#[cfg(test)]
mod tests;

pub(crate) use layout::Layout;
pub(crate) use reader::Reader;

use rsz_core::glam::DVec3;
use rsz_track::parted::Presence;
use rsz_track::{Network, Wires};
use rsz_vehicle::world::WorldVehicle;

use crate::load::Content;
use crate::people::walker_of;
use crate::sim::Simulation;

/// A region is let go of after so long without anybody needing it \[s\].
pub const RELEASE_AFTER: f64 = 300.0;
/// So often it is looked which regions are needed \[s\].
const LOOK_EVERY: f64 = 1.0;
/// A vehicle without a driver faster than this needs the regions around it \[m/s\].
pub(crate) const MOVES: f64 = 0.01;

/// Whether the logic of a scenery is kept by regions. Each machine of a session chooses for itself, for nothing else depends on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// It is (`world.regions`).
    pub on: bool,
    /// Regions nobody needs any more are let go of (`world.regions.release`). Else those far from every train are only left out at the
    /// start.
    pub release: bool,
    /// After how long \[s\].
    pub after: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            on: false,
            release: true,
            after: RELEASE_AFTER,
        }
    }
}

/// How much of the logic is here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// The regions of the scenery.
    pub regions: usize,
    /// Those whose tracks are let go of now.
    pub released: usize,
    /// How often a region was let go of so far.
    pub let_go: u64,
    /// How often one came back, for a train which came near or for somebody who looked there.
    pub came_back: u64,
    /// The bytes what is packed takes.
    pub packed: usize,
}

/// What one look did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Look {
    let_go: u64,
    came_back: u64,
}

/// The regions of a running simulation. No part of its state: a saved drive says nothing of them.
#[derive(Debug)]
pub(crate) struct Regions {
    settings: Settings,
    /// When each region was needed last \[s\].
    needed: Vec<f64>,
    /// Whether each was here at the last look.
    here: Vec<bool>,
    next_look: f64,
    /// When the copy of the tracks the other threads read was made.
    renewed: f64,
    total: Look,
}

impl Regions {
    pub(crate) fn new(layout: &Layout) -> Self {
        Self {
            settings: layout.settings(),
            needed: vec![0.0; layout.count()],
            here: vec![true; layout.count()],
            next_look: f64::NEG_INFINITY,
            renewed: 0.0,
            total: Look::default(),
        }
    }

    /// Whether it is time to look again.
    pub(crate) fn is_due(&self, now: f64) -> bool {
        // a drive which was read may stand earlier
        now >= self.next_look || now < self.next_look - 2.0 * LOOK_EVERY
    }

    /// Lets go of every region but those near these places, at the start and after a saved drive was read: both look at every track.
    pub(crate) fn begin(
        &mut self,
        layout: &Layout,
        network: &mut Network,
        wires: &mut Wires,
        now: f64,
        places: &[DVec3],
    ) {
        let near = layout.near(places);
        for region in Layout::RELEASABLE..layout.count() {
            self.needed[region] = now;
            network.take_asked(region);
            wires.take_asked(region);
            if near.contains(&region) {
                bring(network, wires, region);
            } else {
                network.release_part(region);
                wires.release_part(region);
            }
            self.here[region] = is_here(network, wires, region);
        }
        self.next_look = now + LOOK_EVERY;
        self.renewed = now;
    }

    /// Brings the regions near these places back, and lets go of those nobody needed for long.
    pub(crate) fn look(
        &mut self,
        layout: &Layout,
        reader: &Reader,
        (network, wires): (&mut Network, &mut Wires),
        now: f64,
        places: &[DVec3],
    ) {
        self.next_look = now + LOOK_EVERY;
        let near = layout.near(places);
        let mut did = Look::default();
        for region in Layout::RELEASABLE..layout.count() {
            let is_near = near.contains(&region);
            if is_near {
                bring(network, wires, region);
            }
            let is_asked = network.take_asked(region) | wires.take_asked(region);
            let was_here = self.here[region];
            self.here[region] = is_here(network, wires, region);
            did.came_back += u64::from(self.here[region] && !was_here);
            let needed = &mut self.needed[region];
            if is_near || is_asked || *needed > now {
                *needed = now;
            } else if self.settings.release && self.here[region] && now - *needed >= self.settings.after {
                // not `|`: both go
                let gone = [network.release_part(region), wires.release_part(region)];
                self.here[region] = is_here(network, wires, region);
                did.let_go += u64::from(gone.contains(&true));
            }
        }
        if did.let_go > 0 {
            tracing::info!(
                "regions of the logic: {} let go of, as no train needs them",
                did.let_go
            );
        }
        if did.came_back > 0 {
            tracing::info!("regions of the logic: {} came back", did.came_back);
        }
        self.total.let_go += did.let_go;
        self.total.came_back += did.came_back;
        if self.settings.release && (now - self.renewed).abs() >= self.settings.after {
            self.renewed = now;
            reader.renew();
        }
    }

    /// How much is here.
    pub(crate) fn count(&self, network: &Network, wires: &Wires) -> Count {
        let Presence {
            parts,
            released,
            packed,
        } = network.tracks().presence();
        Count {
            regions: parts,
            released,
            let_go: self.total.let_go,
            came_back: self.total.came_back,
            packed: packed + wires.wires().presence().packed,
        }
    }
}

impl Content {
    /// Divides the tracks, the wires and the models into regions and packs them all. The last thing done with a scenery which is read: the
    /// entries it was made of are gone by then, so this adds nothing to the most memory a start takes.
    pub(crate) fn go_by_regions(&mut self, settings: Settings) {
        // each of these looks all over the scenery, so before it goes
        self.footing.ballast_of(&self.network);
        self.signals();
        self.platforms();
        let (network, wires, models) = (&mut self.network, &mut self.wires, &mut self.places.models);
        let layout = Layout::divide(settings, network, wires, models);
        layout.pack(network, wires, models);
        let reader = Reader::new(network, wires, models);
        self.regions = Some((layout, reader));
    }
}

impl Simulation {
    /// The vehicles around which the logic is needed: those with a driver and those which move, and the players.
    fn needing(&self) -> Vec<DVec3> {
        let vehicles = &self.rail.vehicles;
        let is_needing = |vehicle: &&WorldVehicle| {
            let body = vehicles.fleet().vehicle(vehicle.id());
            vehicles.has_driver(vehicle.id())
                || body.is_some_and(|body| body.state.body.velocity.abs() > MOVES)
        };
        let places = vehicles.vehicles().filter(is_needing);
        let places = places.map(|vehicle| vehicle.state.frame.position);
        let players = self.folk.players();
        let feet = players.filter_map(|player| self.folk.feet(walker_of(player.id)));
        places.chain(feet).collect()
    }

    /// Lets go of what isn't needed, once everything is in its place.
    pub(crate) fn begin_regions(&mut self) {
        let (now, places) = (self.time(), self.needing());
        if let (Some(regions), Some((layout, reader))) = (&mut self.regions, &self.content.regions) {
            regions.begin(layout, &mut self.rail.network, &mut self.rail.wires, now, &places);
            reader.renew();
        }
    }

    /// Looks once a second which regions are needed.
    pub(crate) fn follow_regions(&mut self) {
        let now = self.time();
        if !self.regions.as_ref().is_some_and(|regions| regions.is_due(now)) {
            return;
        }
        let places = self.needing();
        if let (Some(regions), Some((layout, reader))) = (&mut self.regions, &self.content.regions) {
            let rail = &mut self.rail;
            regions.look(layout, reader, (&mut rail.network, &mut rail.wires), now, &places);
        }
    }

    /// How much of the logic is here, if the scenery was read by regions.
    pub fn regions(&self) -> Option<Count> {
        let regions = self.regions.as_ref()?;
        let mut count = regions.count(&self.rail.network, &self.rail.wires);
        count.packed += self.content.places.models.presence().packed;
        Some(count)
    }
}

fn is_here(network: &Network, wires: &Wires, region: usize) -> bool {
    network.tracks().is_here(region) || wires.wires().is_here(region)
}

fn bring(network: &Network, wires: &Wires, region: usize) {
    network.tracks().bring(region);
    wires.wires().bring(region);
}
