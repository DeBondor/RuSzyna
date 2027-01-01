// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/vehiclelist.cpp
//! Vehicle list page: driven trains (or all vehicles) with timetable name, speed and status.

use rsz_core::VehicleId;
use rsz_sim::Simulation;

use crate::model::{
    CommandItem, Context, ControlKind, Page, PageKind, PanelCommand, Row, Section, State, Table, TableRow,
    Value,
};
use crate::pages::{engine_description, word};
use crate::text::number;

/// Hard upper bound on rows in the vehicle list, avoiding hostile-count allocations.
pub const MAX_VEHICLE_ROWS: usize = 512;

/// Builds the [`PageKind::VehicleList`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>, show_all: bool) -> Page {
    let mut sec = Section::new("panels.vlist.section");
    let vehicles = sim.vehicles();
    let fleet = vehicles.fleet();
    let mut total_matching = 0usize;
    let mut rows = Vec::new();

    for vehicle in vehicles.vehicles() {
        if !vehicle.state.enabled || vehicle.state.waiting {
            continue;
        }
        let id = vehicle.id();
        let driver = sim.driver(id);
        if !show_all && driver.is_none() {
            continue;
        }
        total_matching += 1;
        if rows.len() >= MAX_VEHICLE_ROWS {
            continue;
        }
        let (speed, status_text, row_state) = if let Some(body) = fleet.vehicle(id) {
            let (status_key, severity) = engine_description(body.definition(), &body.state);
            let st = if severity != State::Fine {
                severity
            } else if body.state.body.wheels.slipping || body.state.air.brakes.alarm_chain {
                State::Warning
            } else {
                State::Fine
            };
            // what moves elsewhere has no speed of its own here but that of the view
            let speed = sim
                .view()
                .vehicle(id)
                .map_or(body.state.body.speed, |seen| seen.velocity().abs() * 3.6);
            (speed, word(context, status_key), st)
        } else {
            (0.0, word(context, "panels.status.ok"), State::Fine)
        };
        let train = driver
            .map(|d| d.service.run.name().to_owned())
            .filter(|n| !n.is_empty() && n != "none")
            .unwrap_or_default();
        rows.push(TableRow {
            cells: vec![
                vehicle.name().to_owned(),
                train,
                number(speed, 1, context.language),
                status_text.to_owned(),
            ],
            state: row_state,
            id: Some(u64::from(id.0)),
        });
    }

    sec.rows.push(Row::new(
        "panels.vlist.count",
        Value::Pair([rows.len() as f64, total_matching as f64], 0),
        "",
    ));
    sec.commands.push(CommandItem {
        key: "panels.vlist.show_all",
        detail: None,
        kind: ControlKind::Toggle { value: show_all },
        command: PanelCommand::SetVehicleListAll(!show_all),
        enabled: true,
    });

    sec.commands.push(CommandItem {
        key: "panels.vlist.own",
        detail: None,
        kind: ControlKind::Button,
        command: PanelCommand::FollowPlayer,
        enabled: selected.is_some(),
    });

    if rows.is_empty() {
        sec.notice = Some("panels.vlist.empty");
    } else {
        sec.tables.push(Table {
            key: "panels.vlist.section",
            columns: vec![
                "panels.vlist.col_name",
                "panels.vlist.col_train",
                "panels.vlist.col_speed",
                "panels.vlist.col_status",
            ],
            rows,
        });
    }

    Page {
        kind: PageKind::VehicleList,
        title_key: PageKind::VehicleList.title_key(),
        subtitle: selected.and_then(|id| Some(vehicles.vehicle(id)?.name().to_owned())),
        sections: vec![sec],
    }
}
