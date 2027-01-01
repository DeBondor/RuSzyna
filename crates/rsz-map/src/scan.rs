// SPDX-License-Identifier: MPL-2.0
//! The entries of a scenery sorted for making the map: the events with their numbers, and what belongs together.

use std::collections::HashMap;

use rsz_core::{EventId, InstanceId, MemCellId};
use rsz_events::Program;
use rsz_scenery::signal::Signal;
use rsz_scenery::{Action, Entry, Event, Item, Launcher, MemoryCell, Model};

/// The most events followed from one event, so that a ring of them ends.
const MOST_FOLLOWED: usize = 256;

/// What the entries of one signal have in common.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Belongs {
    /// To a use of a template.
    Template(u32),
    /// To a `group` of the text.
    Group(u32),
    /// To nothing.
    Loose,
}

fn belongs(entry: &Entry) -> [Option<Belongs>; 2] {
    let both = [
        entry.template.map(Belongs::Template),
        entry.group.map(Belongs::Group),
    ];
    if both == [None, None] {
        [Some(Belongs::Loose), None]
    } else {
        both
    }
}

/// The named things of a group, sorted by their names.
#[derive(Default)]
struct Names<'e> {
    events: Vec<(&'e str, usize)>,
    models: Vec<(&'e str, usize)>,
}

fn starting_with<'n>(names: &'n [(&str, usize)], start: &'n str) -> impl Iterator<Item = usize> + 'n {
    let from = names.partition_point(|(name, _)| *name < start);
    names[from..]
        .iter()
        .take_while(move |(name, _)| name.starts_with(start))
        .map(|(_, place)| *place)
}

/// An event with its number.
pub(crate) struct ScanEvent<'e> {
    pub event: &'e Event,
    /// None for one the program left out.
    pub id: Option<EventId>,
}

/// A memory cell with its number.
pub(crate) struct ScanCell<'e> {
    pub cell: &'e MemoryCell,
    pub id: MemCellId,
    belongs: [Option<Belongs>; 2],
}

/// A signal written as a statement.
pub(crate) struct ScanSignal<'e> {
    pub signal: &'e Signal,
    belongs: [Option<Belongs>; 2],
}

/// A model with its number.
pub(crate) struct ScanModel<'e> {
    pub model: &'e Model,
    pub id: InstanceId,
    pub template: Option<u32>,
}

/// The entries the map is made of.
#[derive(Default)]
pub(crate) struct Scan<'e> {
    pub events: Vec<ScanEvent<'e>>,
    pub cells: Vec<ScanCell<'e>>,
    pub models: Vec<ScanModel<'e>>,
    pub signals: Vec<ScanSignal<'e>>,
    pub launchers: Vec<&'e Launcher>,
    names: HashMap<Belongs, Names<'e>>,
    by_name: HashMap<&'e str, usize>,
}

impl<'e> Scan<'e> {
    /// The program has to be that of the same entries.
    pub fn new(entries: &'e [Entry], program: &Program) -> Self {
        let mut scan = Self::default();
        // the next event of each name: events of one name are numbered in their order
        let mut next: HashMap<&str, Option<EventId>> = HashMap::new();
        let mut cell_id = 0;
        for entry in entries {
            match &entry.item {
                Item::Event(event) => {
                    let id = next
                        .entry(&event.name)
                        .or_insert_with(|| program.event(&event.name));
                    let own = *id;
                    *id = own.and_then(|id| program.next_of_name(id));
                    let place = scan.events.len();
                    scan.events.push(ScanEvent { event, id: own });
                    scan.by_name.entry(&event.name).or_insert(place);
                    for key in belongs(entry).into_iter().flatten() {
                        scan.names
                            .entry(key)
                            .or_default()
                            .events
                            .push((&event.name, place));
                    }
                }
                Item::MemoryCell(cell) => {
                    // the program has cells of its own before those of the scenery
                    let is_it = |id: usize| {
                        let id = MemCellId::from(id);
                        program.cell_name(id) == cell.node.name.as_ref()
                            && program
                                .cell_position(id)
                                .is_some_and(|at| at == cell.position || at.is_nan())
                    };
                    if let Some(found) = (cell_id..program.cell_count()).find(|id| is_it(*id)) {
                        cell_id = found + 1;
                        let id = MemCellId::from(found);
                        scan.cells.push(ScanCell {
                            cell,
                            id,
                            belongs: belongs(entry),
                        });
                    }
                }
                Item::Model(model) => {
                    let place = scan.models.len();
                    scan.models.push(ScanModel {
                        model,
                        id: InstanceId::from(place),
                        template: entry.template,
                    });
                    if let Some(name) = &model.node.name {
                        for key in belongs(entry).into_iter().flatten() {
                            scan.names.entry(key).or_default().models.push((name, place));
                        }
                    }
                }
                Item::Signal(signal) => scan.signals.push(ScanSignal {
                    signal,
                    belongs: belongs(entry),
                }),
                Item::Launcher(launcher) => scan.launchers.push(launcher),
                _ => {}
            }
        }
        for names in scan.names.values_mut() {
            names.events.sort_unstable();
            names.models.sort_unstable();
        }
        scan
    }

    /// The first event of a name, the one the name calls.
    pub fn named(&self, name: &str) -> Option<&ScanEvent<'e>> {
        self.by_name.get(name).map(|place| &self.events[*place])
    }

    /// The events which belong together with a cell and whose names start so.
    pub fn events_with(&self, cell: &ScanCell<'e>, start: &str) -> Vec<&ScanEvent<'e>> {
        self.with(cell.belongs, start, |names| &names.events)
            .into_iter()
            .map(|place| &self.events[place])
            .collect()
    }

    /// The models which belong together with a cell and whose names start so.
    pub fn models_with(&self, cell: &ScanCell<'e>, start: &str) -> Vec<&ScanModel<'e>> {
        self.with(cell.belongs, start, |names| &names.models)
            .into_iter()
            .map(|place| &self.models[place])
            .collect()
    }

    /// The models a signal written as a statement lights, and those which belong together with it and whose names start with its own.
    pub fn models_of(&self, signal: &ScanSignal<'e>, name: &str) -> Vec<&ScanModel<'e>> {
        let mut places = self.with(signal.belongs, name, |names| &names.models);
        let lit = |model: &ScanModel<'_>| {
            let own = model.model.node.name.as_deref();
            own.is_some_and(|own| signal.signal.models.iter().any(|(_, model)| model == own))
        };
        places.extend((0..self.models.len()).filter(|place| lit(&self.models[*place])));
        places.sort_unstable();
        places.dedup();
        places.into_iter().map(|place| &self.models[place]).collect()
    }

    fn with(
        &self,
        belongs: [Option<Belongs>; 2],
        start: &str,
        pick: impl for<'n> Fn(&'n Names<'e>) -> &'n [(&'e str, usize)],
    ) -> Vec<usize> {
        let groups = belongs.iter().flatten().filter_map(|key| self.names.get(key));
        let mut found: Vec<usize> = groups
            .flat_map(|names| starting_with(pick(names), start))
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// An event and all it sets off, itself first, those after `else` last.
    pub fn follow(&self, event: &'e Event) -> Vec<&'e Event> {
        let mut all: Vec<&Event> = vec![event];
        let mut next = 0;
        while next < all.len() && all.len() < MOST_FOLLOWED {
            if let Action::Multiple { children, .. } = &all[next].action {
                for otherwise in [false, true] {
                    for child in children.iter().filter(|child| child.otherwise == otherwise) {
                        if let Some(child) = self.named(&child.event)
                            && !all.iter().any(|known| std::ptr::eq(*known, child.event))
                        {
                            all.push(child.event);
                        }
                    }
                }
            }
            next += 1;
        }
        all
    }
}

#[cfg(test)]
mod tests {
    use crate::testing::World;

    use super::*;

    #[test]
    fn events_and_cells_have_the_numbers_of_the_program() {
        let world = World::read(
            "event a lights 0 x 1 endevent
             event #shp putvalues 0 none 0 0 0 CabSignal 0 0 endevent
             event a multiple 0 none b a endevent
             event #shp putvalues 0 none 0 0 0 CabSignal 1 0 endevent
             event b lights 0 x 0 endevent
             node -1 0 c memcell 1 2 3 text 0 0 none endmemcell
             node -1 0 c memcell 4 5 6 text 0 0 none endmemcell",
        );
        let program = world.events.program();
        let scan = Scan::new(&world.entries, program);
        let ids: Vec<_> = scan.events.iter().map(|event| event.id.map(|id| id.0)).collect();
        assert_eq!(ids, [Some(0), Some(1), Some(2), None, Some(3)]);
        for event in &scan.events {
            assert!(
                event
                    .id
                    .is_none_or(|id| program.event_name(id) == Some(&event.event.name))
            );
        }
        for (cell, x) in scan.cells.iter().zip([1.0, 4.0]) {
            assert_eq!(program.cell_position(cell.id).unwrap().x, x);
        }
        // a ring of events ends
        assert_eq!(scan.follow(scan.events[2].event).len(), 3);
    }
}
