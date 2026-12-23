// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp (TIsolated), world/Event.h (QueueDelayBehind)
//! The insulated sections: they count the axles on their tracks and set events off when that changes.

use std::sync::Arc;

use rsz_core::{TrackId, VehicleId};

use crate::events::Events;
use crate::ids::SectionId;
use crate::program::LinkedSection;
use crate::world::World;

/// The bits of the second number of the cell which tell whether the section is taken.
const TAKEN_BITS: i32 = 0xff;

/// The seconds to add to an event for it to run no sooner than one which waits already.
pub fn delay_behind(waiting: f64, now: f64) -> f64 {
    (waiting - now).max(0.0)
}

impl Events {
    /// Axles of a vehicle come onto the track (more than 0) or leave it (less than 0).
    pub fn count_axles(&mut self, world: &mut dyn World, track: TrackId, axles: i32, vehicle: VehicleId) {
        let program = Arc::clone(&self.program);
        for section in program.sections_of(track) {
            self.count_axles_in(world, *section, axles, vehicle);
        }
    }

    /// The same for one section, and the areas it is inside of.
    pub fn count_axles_in(
        &mut self,
        world: &mut dyn World,
        section: SectionId,
        axles: i32,
        vehicle: VehicleId,
    ) {
        let program = Arc::clone(&self.program);
        // no section is inside of itself, so this ends
        let mut current = Some(section);
        while let Some(id) = current {
            let Some(section) = program.sections.get(id.index()) else {
                return;
            };
            self.count_in(world, id, section, axles, vehicle);
            current = section.parent;
        }
    }

    fn count_in(
        &mut self,
        world: &mut dyn World,
        id: SectionId,
        section: &LinkedSection,
        axles: i32,
        vehicle: VehicleId,
    ) {
        let before = self.axles_in(id);
        let after = before.saturating_add(axles);
        if after == 0 {
            self.state.axles.remove(&id);
        } else {
            self.state.axles.insert(id, after);
        }
        // the numbers change after the event was set off, which may be one that runs at once
        let bits: Option<fn(i32) -> i32> = if before != 0 && after == 0 {
            if let Some(free) = section.free {
                // a fast train may leave the section in the step it came in, with the event for that, which may have a
                // delay, still in the queue. This one goes behind it, or a signal would see the section freed and then
                // taken for good
                let busy = section.busy.and_then(|busy| self.queued_time(busy));
                let delay = busy.map_or(0.0, |time| delay_behind(time, self.state.moment.now));
                self.launch_later(world, free, Some(vehicle), delay);
            }
            Some(|value| value & !TAKEN_BITS)
        } else if before == 0 && after != 0 {
            if let Some(busy) = section.busy {
                self.launch(world, busy, Some(vehicle));
            }
            Some(|value| value | 1)
        } else {
            None
        };
        if let Some(bits) = bits {
            self.change_cell(section.cell, |cell| {
                let value = bits(cell.contents.values[1] as i32);
                cell.update(None, [None, Some(f64::from(value))], false);
            });
        }
        let changed = if axles > 0 { section.more } else { section.fewer };
        if let Some(event) = changed.filter(|_| axles != 0) {
            self.launch(world, event, Some(vehicle));
        }
    }

    /// The axles on a section now.
    pub fn axles_in(&self, section: SectionId) -> i32 {
        self.state.axles.get(&section).copied().unwrap_or_default()
    }

    /// Whether there is something on the section.
    pub fn is_occupied(&self, section: SectionId) -> bool {
        self.axles_in(section) != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Yard, start, step_to};

    const YARD: &str = "node -1 0 t1 track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0 isolated s1 endtrack
        node -1 0 t2 track normal 10 1 1 1 0 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 0 10 0 0 0 0 endtrack
        isolated s2 t2 endisolated
        area all s1 s2 endarea
        event s1:busy updatevalues 2 log busy1 * * endevent
        event s1:free updatevalues 0 log free1 * * endevent
        event s1:inc addvalues 0 count * 1 * endevent
        event s1:dec addvalues 0 count * * 1 endevent
        event all:busy updatevalues 0 log busyall * * endevent
        event all:free updatevalues 0 log freeall * * endevent
        node -1 0 log memcell 0 0 0 - 0 0 none endmemcell
        node -1 0 count memcell 0 0 0 - 0 0 none endmemcell";
    const TRAIN: VehicleId = VehicleId(4);

    #[test]
    fn a_section_counts_axles_and_tells_the_area_around_it() {
        let (mut events, mut world) = (start(YARD), Yard::default());
        let [s1, all] = ["s1", "all"].map(|name| events.program().section(name).expect("it is there"));
        step_to(&mut events, &mut world, 1.0);
        for _ in 0..4 {
            events.count_axles(&mut world, TrackId(0), 1, TRAIN);
        }
        events.count_axles(&mut world, TrackId(1), 2, TRAIN);
        assert_eq!((events.axles_in(s1), events.axles_in(all)), (4, 6));
        let value = |events: &Events, name: &str| {
            let cell = events.program().cell(name).expect("sections have cells");
            events.cell(cell).expect("it is there").values
        };
        assert_eq!(value(&events, "s1"), [0.0, 1.0]);
        assert_eq!(value(&events, "count"), [4.0, 0.0]);
        for _ in 0..4 {
            events.count_axles(&mut world, TrackId(0), -1, TRAIN);
        }
        assert_eq!(value(&events, "s1"), [0.0, 0.0]);
        assert_eq!(value(&events, "count"), [4.0, 4.0]);
        // the area is taken by the other track still
        assert!(!events.is_occupied(s1) && events.is_occupied(all));
        step_to(&mut events, &mut world, 10.0);
        assert_eq!(world.texts_of("log"), ["busyall", "busy1", "free1"]);
    }

    #[test]
    fn the_upper_bits_of_the_number_of_the_cell_stay() {
        let mut events = start("node -1 0 s1 memcell 0 0 0 x 7 770 none endmemcell isolated s1 endisolated");
        let mut world = Yard::default();
        let (section, cell) = (SectionId(0), events.program().cell("s1").expect("it is there"));
        events.count_axles_in(&mut world, section, 2, TRAIN);
        assert_eq!(events.cell(cell).expect("it is there").values, [7.0, 771.0]);
        events.count_axles_in(&mut world, section, -2, TRAIN);
        assert_eq!(events.cell(cell).expect("it is there").values, [7.0, 768.0]);
    }

    /// The time the queue gives the event which frees a section, by the numbers of the tests of the original.
    #[test]
    fn the_free_event_goes_behind_the_busy_one() {
        assert_eq!(delay_behind(99.5, 100.0), 0.0);
        assert_eq!(delay_behind(100.0, 100.0), 0.0);
        assert_eq!(delay_behind(102.0, 100.0), 2.0);
    }
}
