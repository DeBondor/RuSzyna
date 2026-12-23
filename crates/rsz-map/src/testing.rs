// SPDX-License-Identifier: MPL-2.0
//! Small sceneries for the tests, read from their text.

use std::sync::Arc;

use rsz_core::{EventId, TrackId};
use rsz_events::{Events, Linker};
use rsz_scenery::{Entry, Scenery};
use rsz_text::{Diagnostics, MemoryFiles};
use rsz_track::{Names, Network, Settings, Wires};

use crate::Map;

pub(crate) struct World {
    pub entries: Vec<Entry>,
    pub network: Network,
    pub wires: Wires,
    pub events: Events,
}

struct Named<'e>(&'e rsz_events::Program);

impl Names for Named<'_> {
    fn event(&self, name: &str) -> Option<EventId> {
        self.0.event(name)
    }
}

impl World {
    pub fn read(text: &str) -> Self {
        Self::with_files(&[], text)
    }

    pub fn with_files(includes: &[(&str, &str)], text: &str) -> Self {
        let mut files = MemoryFiles::default();
        files.insert("scenery/test.scn", text.to_owned());
        for (name, text) in includes {
            files.insert(&format!("scenery/{name}"), (*text).to_owned());
        }
        let diagnostics = Diagnostics::default();
        let scenery = Scenery::read(&files, "test.scn", &Default::default(), &diagnostics).unwrap();
        let entries = scenery.entries;
        let program = Linker::link(&entries, &Default::default(), &|_, _| true);
        let network = Network::new(&entries, &Named(&program), Settings::default(), &diagnostics);
        let wires = Wires::new(&entries, &diagnostics);
        Self {
            entries,
            network,
            wires,
            events: Events::new(Arc::new(program), 1),
        }
    }

    pub fn name(&self, track: TrackId) -> &str {
        self.network
            .track(track)
            .and_then(|track| track.name.as_deref())
            .unwrap_or_default()
    }

    pub fn track(&self, name: &str) -> TrackId {
        self.network.find(name).expect("the track is there")
    }

    pub fn map(&self) -> Map {
        Map::new(
            &self.entries,
            &self.network,
            &self.wires,
            &self.events,
            &Default::default(),
        )
    }
}

/// A straight track over the plan, `x` and `z`, with more words behind its shape.
pub(crate) fn track(name: &str, from: [f64; 2], to: [f64; 2], more: &str) -> String {
    let [[x1, z1], [x2, z2]] = [from, to];
    format!(
        "node -1 0 {name} track normal 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
        {x1} 0 {z1} 0 0 0 0 0 0 0 {x2} 0 {z2} 0 0 {more} endtrack\n"
    )
}

/// A switch along `+z` of 30 m, its branch 3 m to the side of `+x`, which is west.
pub(crate) fn switch(name: &str, x: f64, z: f64) -> String {
    format!(
        "node -1 0 {name} track switch 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
        {x} 0 {z} 0 0 0 0 0 0 0 {x} 0 {zf} 0 0
        {x} 0 {z} 0 0 0 10 -1 0 -10 {xb} 0 {zf} 0 0 endtrack\n",
        zf = z + 30.0,
        xb = x + 3.0,
    )
}

/// 300 m of track with a signal, a stop and a limit for trains the other way.
pub(crate) const LINE: &str = "
    node -1 0 t1 track normal 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
        0 0 0 0 0 0 0 0 0 0 0 0 100 0 0 velocity 60 event2 sem_info endtrack
    node -1 0 t2 track normal 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
        0 0 100 0 0 0 0 0 0 0 0 0 200 0 0 velocity 100 event2 w4 event1 w21 endtrack
    node -1 0 t3 track normal 0 1.435 0.15 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1
        0 0 200 0 0 0 0 0 0 0 0 2 300 0 0 endtrack
    node -1 0 a_sem_mem memcell 2.5 0 120 SetVelocity 0 0 none endmemcell
    event sem_info getvalues 0 a_sem_mem endevent
    event a_s5 updatevalues 0 a_sem_mem SetVelocity -1 0 endevent
    event w4 putvalues 0 none 2.5 0 180 PassengerStopPoint:Górna_Łąka#1 0 102 endevent
    event w21 putvalues 0 none -2.5 0 150 RoadVelocity 40 0 endevent
";

impl World {
    pub fn live<'a>(&'a self, vehicles: &'a [crate::VehicleMark]) -> crate::Live<'a> {
        crate::Live {
            network: &self.network,
            wires: &self.wires,
            events: &self.events,
            vehicles,
        }
    }
}
