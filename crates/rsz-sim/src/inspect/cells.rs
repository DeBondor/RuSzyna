// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/editoruipanels.cpp (memcells_panel)
//! Inspecting and editing memory cells from a debug panel.

use rsz_core::MemCellId;
use rsz_scenery::Name;

use crate::sim::Simulation;

/// Maximum text length accepted from a debug panel when writing to a memory cell, bytes.
const MAX_CELL_TEXT: usize = 4096;

impl Simulation {
    /// Updates a memory cell as `UpdateValues` (or `AddValues` when `add` is true) and settles any resulting effects.
    /// Returns false if the simulation is a network client, the cell does not exist, or any number is not finite.
    pub fn update_cell(
        &mut self,
        cell: MemCellId,
        text: Option<&str>,
        values: [Option<f64>; 2],
        add: bool,
    ) -> bool {
        if !self.rail.leads {
            return false;
        }
        if values.iter().flatten().any(|v| !v.is_finite()) {
            return false;
        }
        let text = text.map(|raw| {
            let mut end = raw.len().min(MAX_CELL_TEXT);
            while !raw.is_char_boundary(end) {
                end -= 1;
            }
            Name::from(&raw[..end])
        });
        let updated = self
            .events
            .update_cell(&mut self.rail, cell, text.as_ref(), values, add);
        if updated {
            self.settle_events();
        }
        updated
    }

    /// Logs the current content of all memory cells through the simulation's event log and tracing.
    pub fn log_all_cells(&mut self) {
        let count = self.events.program().cell_count();
        for index in 0..count {
            let id = MemCellId(index as u32);
            if self.events.program().is_hidden(id) {
                continue;
            }
            self.events.log_cell(&mut self.rail, id);
            if let Some(contents) = self.events.cell(id) {
                let name: &str = self
                    .events
                    .program()
                    .cell_name(id)
                    .map_or("(unnamed)", |name| &**name);
                let text: &str = &contents.text;
                tracing::info!(
                    cell = name,
                    text,
                    v1 = contents.values[0],
                    v2 = contents.values[1],
                    "memory cell"
                );
            }
        }
    }
}
