// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_eventqueue, render_section_eventqueue)
//! Queued scenery events with text search and active-vehicle filters.

use rsz_core::VehicleId;
use rsz_sim::Simulation;

use crate::model::{
    CommandItem, Context, ControlKind, Page, PageKind, PanelCommand, Row, Section, State, Table, TableRow,
    Value,
};
use crate::pages::{resolve_vehicle, word};
use crate::text::number;

/// Maximum number of queued events shown (matches C++ `Output.size() < 30`).
pub const MAX_EVENT_ROWS: usize = 30;

/// Filter state for the event queue page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventFilter {
    /// Substring search query (clamped to 128 bytes).
    pub search: String,
    /// Show only events activated by the focused vehicle.
    pub active_vehicle_only: bool,
}

/// Builds the [`PageKind::Events`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>, filter: &EventFilter) -> Page {
    let mut sec = Section::new("panels.events.section");
    let queued_total = sim.events().state().queued();
    sec.rows.push(Row::new(
        "panels.events.queued_total",
        Value::Integer(queued_total as i64),
        "",
    ));

    sec.commands.push(CommandItem {
        key: "panels.events.search",
        detail: None,
        kind: ControlKind::TextInput {
            value: filter.search.clone(),
            placeholder_key: "panels.events.search_placeholder",
        },
        command: PanelCommand::SetEventSearch(filter.search.clone()),
        enabled: true,
    });
    sec.commands.push(CommandItem {
        key: "panels.events.by_vehicle",
        detail: None,
        kind: ControlKind::Toggle {
            value: filter.active_vehicle_only,
        },
        command: PanelCommand::SetEventActiveVehicleOnly(!filter.active_vehicle_only),
        enabled: true,
    });

    let vehicle = resolve_vehicle(sim, context, selected);
    let entries = if filter.active_vehicle_only && vehicle.is_none() {
        Vec::new()
    } else {
        let of = vehicle.filter(|_| filter.active_vehicle_only);
        sim.queued_events(&filter.search, of, MAX_EVENT_ROWS)
    };
    if entries.is_empty() {
        sec.notice = Some(if sim.is_guest() {
            "panels.common.host_keeps"
        } else if queued_total == 0 {
            "panels.events.empty"
        } else {
            "panels.events.no_match"
        });
    } else {
        let rows = entries
            .into_iter()
            .map(|ev| TableRow {
                cells: vec![
                    number(ev.delay, 1, context.language),
                    ev.name,
                    ev.activator.map(|(_, name)| name).unwrap_or_default(),
                    if ev.joint {
                        word(context, "panels.common.yes").to_owned()
                    } else {
                        String::new()
                    },
                ],
                state: State::Fine,
                id: Some(u64::from(ev.id.0)),
            })
            .collect();
        sec.tables.push(Table {
            key: "panels.events.section",
            columns: vec![
                "panels.events.col_delay",
                "panels.events.col_event",
                "panels.events.col_by",
                "panels.events.col_joint",
            ],
            rows,
        });
    }

    Page {
        kind: PageKind::Events,
        title_key: PageKind::Events.title_key(),
        subtitle: None,
        sections: vec![sec],
    }
}
