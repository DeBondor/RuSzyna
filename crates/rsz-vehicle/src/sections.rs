// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp (path_table::init_isolated)
//! The memory cells of the insulated sections.

use std::collections::HashSet;

use rsz_scenery::{Entry, Item, Name};

/// The insulated sections and areas of a scenery which have no memory cell of their name, in the order the scenery first names them.
///
/// Each needs one, empty, before [`rsz_track::Network::new`] looks for it by [`rsz_track::Names::cell`]: signal boxes and events ask it
/// whether the section is taken. The program of `rsz-events` makes them itself; this is for a simulation which has its cells
/// elsewhere, and for checks.
pub fn sections_without_cells(entries: &[Entry]) -> Vec<Name> {
    let mut known: HashSet<&Name> = entries
        .iter()
        .filter_map(|entry| match &entry.item {
            Item::MemoryCell(cell) => cell.node.name.as_ref(),
            _ => None,
        })
        .collect();
    let mut missing = Vec::new();
    let mut need = |name| {
        if known.insert(name) {
            missing.push(name.clone());
        }
    };
    for entry in entries {
        match &entry.item {
            Item::Track(track) => track.sections.iter().for_each(&mut need),
            Item::Isolated(section) => need(&section.name),
            Item::Area(area) => {
                need(&area.name);
                area.members.iter().for_each(&mut need);
            }
            _ => {}
        }
    }
    missing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{Layout, at};
    use rsz_scenery::Node;

    #[test]
    fn a_section_gets_a_cell_once_unless_it_has_one() {
        let mut layout = Layout::default();
        let names = |names: &[&str]| names.iter().map(|name| Name::from(*name)).collect();
        layout.plain("one", at(0.0, 0.0), at(0.0, 10.0)).sections = names(&["it1", "it2"]);
        layout.plain("two", at(0.0, 10.0), at(0.0, 20.0)).sections = names(&["it2", "own"]);
        layout.item(Item::Isolated(rsz_scenery::Section {
            name: Name::from("it3"),
            members: names(&["one"]),
        }));
        layout.item(Item::Area(rsz_scenery::Section {
            name: Name::from("station"),
            members: names(&["it1", "it4"]),
        }));
        // wherever it is written
        layout.item(Item::MemoryCell(rsz_scenery::MemoryCell {
            node: Node {
                name: Some(Name::from("own")),
                ..Node::default()
            },
            ..rsz_scenery::MemoryCell::default()
        }));
        let missing: Vec<String> = sections_without_cells(&layout.entries)
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(missing, ["it1", "it2", "it3", "station", "it4"]);
    }
}
