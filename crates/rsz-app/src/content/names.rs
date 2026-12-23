// SPDX-License-Identifier: MPL-2.0
//! Where the names of a scenery lead: events, memory cells and models by their numbers among those of their kind.

use std::collections::HashMap;

use rsz_core::{EventId, InstanceId, MemCellId};
use rsz_scenery::{Entry, Item, Name};
use rsz_track::Names;

/// The names of a scenery.
#[derive(Debug, Default)]
pub struct SceneryNames {
    events: HashMap<Name, EventId>,
    /// Whether an event is one for standing vehicles too.
    standing: Vec<bool>,
    cells: HashMap<Name, MemCellId>,
    models: HashMap<Name, InstanceId>,
}

impl SceneryNames {
    /// Of the entries of a scenery. Of two things with one name the later one is found.
    pub fn new(entries: &[Entry]) -> Self {
        let mut names = Self::default();
        let (mut cells, mut models) = (0_usize, 0_usize);
        for entry in entries {
            match &entry.item {
                Item::Event(event) => {
                    let id = EventId::from(names.standing.len());
                    names.standing.push(event.delay <= -1.0);
                    names.events.insert(event.name.clone(), id);
                }
                Item::MemoryCell(cell) => {
                    if let Some(name) = &cell.node.name {
                        names.cells.insert(name.clone(), cells.into());
                    }
                    cells += 1;
                }
                Item::Model(model) => {
                    if let Some(name) = &model.node.name {
                        names.models.insert(name.clone(), models.into());
                    }
                    models += 1;
                }
                _ => {}
            }
        }
        names
    }
}

impl Names for SceneryNames {
    fn event(&self, name: &str) -> Option<EventId> {
        self.events.get(name).copied()
    }

    fn for_standing(&self, event: EventId) -> bool {
        self.standing.get(event.index()).copied().unwrap_or(false)
    }

    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.cells.get(name).copied()
    }

    fn model(&self, name: &str) -> Option<InstanceId> {
        self.models.get(name).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_scenery::{Options, Scenery};
    use rsz_text::{Diagnostics, MemoryFiles};

    #[test]
    fn things_are_numbered_by_their_kind() {
        let mut files = MemoryFiles::default();
        files.insert(
            "scenery/a.scn",
            "node -1 0 lamp model 0 0 0 0 a.t3d none endmodel
             event first lights 0 lamp 1 endevent
             node -1 0 cell memcell 0 0 0 x 1 2 none endmemcell
             event waits lights -5 lamp 1 endevent
             node -1 0 other model 0 0 0 0 a.t3d none endmodel",
        );
        let scenery =
            Scenery::read(&files, "a.scn", &Options::default(), &Diagnostics::default()).expect("a scenery");
        let names = SceneryNames::new(&scenery.entries);
        assert_eq!(
            (names.event("first"), names.event("waits")),
            (Some(EventId(0)), Some(EventId(1)))
        );
        assert!(names.for_standing(EventId(1)) && !names.for_standing(EventId(0)));
        assert_eq!(
            (names.cell("cell"), names.model("other")),
            (Some(MemCellId(0)), Some(InstanceId(1)))
        );
        assert_eq!(names.event("nothing"), None);
    }
}
