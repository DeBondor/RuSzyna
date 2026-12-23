// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp
//! Insulated sections: they count the axles on their tracks, and tell when they are taken and when they are free.

use rsz_core::{EventId, MemCellId, VehicleId};
use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

use crate::effect::Effect;
use crate::network::Network;
use crate::settings::Names;

/// An insulated section.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SectionId(pub u32);

impl SectionId {
    /// Its place in [`Network::sections`].
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

/// What the scenery says of an insulated section.
#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    /// Its name.
    pub name: Name,
    /// `<name>:busy`: set off when the first axle comes.
    pub busy: Option<EventId>,
    /// `<name>:free`: set off when the last axle leaves.
    pub free: Option<EventId>,
    /// `<name>:inc`: set off by every axle which comes.
    pub enter: Option<EventId>,
    /// `<name>:dec`: set off by every axle which leaves.
    pub leave: Option<EventId>,
    /// The memory cell of the same name, whose second value tells whether the section is taken. The original makes one where
    /// there is none.
    pub cell: Option<MemCellId>,
    /// The section it is a part of.
    pub parent: Option<SectionId>,
}

impl Section {
    pub(crate) fn new(name: Name) -> Self {
        Self {
            name,
            busy: None,
            free: None,
            enter: None,
            leave: None,
            cell: None,
            parent: None,
        }
    }

    pub(crate) fn bind(&mut self, names: &dyn Names) {
        let event = |what: &str| names.event(&format!("{}:{what}", self.name));
        (self.busy, self.free) = (event("busy"), event("free"));
        (self.enter, self.leave) = (event("inc"), event("dec"));
        self.cell = names.cell(&self.name);
    }
}

impl Network {
    /// The insulated sections; a [`SectionId`] is a place in the list.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The section with a name.
    pub fn find_section(&self, name: &str) -> Option<SectionId> {
        let index = self.sections.iter().position(|section| &*section.name == name)?;
        Some(SectionId(index as u32))
    }

    /// The axles counted on a section.
    pub fn axles(&self, section: SectionId) -> i32 {
        self.axles.get(section.index()).copied().unwrap_or_default()
    }

    /// Whether there is an axle on a section.
    pub fn is_busy(&self, section: SectionId) -> bool {
        self.axles(section) > 0
    }

    /// Counts an axle in or out of the sections of a track.
    pub(crate) fn count_axle(
        &mut self,
        track: usize,
        change: i32,
        vehicle: VehicleId,
        effects: &mut Vec<Effect>,
    ) {
        for index in 0..self.tracks[track].sections.len() {
            let mut section = Some(self.tracks[track].sections[index]);
            while let Some(id) = section {
                self.modify(id, change, vehicle, effects);
                section = self.sections[id.index()].parent;
            }
        }
    }

    fn modify(&mut self, id: SectionId, change: i32, vehicle: VehicleId, effects: &mut Vec<Effect>) {
        let section = &self.sections[id.index()];
        let axles = &mut self.axles[id.index()];
        let mut fire = |event: Option<EventId>, behind| {
            effects.extend(event.map(|event| Effect::Event {
                event,
                vehicle: Some(vehicle),
                behind,
            }));
        };
        let before = *axles;
        *axles = before.saturating_add(change);
        let taken = *axles != 0;
        let changed = taken != (before != 0);
        if changed {
            if taken {
                fire(section.busy, None);
            } else {
                // a section left in the step it was entered in: its busy event may still wait in the queue
                fire(section.free, section.busy);
            }
        }
        // the original sets the value of the cell after it has queued the event, and before the two below
        if changed {
            effects.push(Effect::Section {
                section: id,
                busy: taken,
            });
        }
        let event = match change {
            1.. => section.enter,
            0 => None,
            _ => section.leave,
        };
        effects.extend(event.map(|event| Effect::Event {
            event,
            vehicle: Some(vehicle),
            behind: None,
        }));
    }
}
