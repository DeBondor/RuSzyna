// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_powergrid, update_section_vehicle power/pantographs)
//! Power grid substations, DC catenary feeders/breakers and active vehicle power draw.

use rsz_core::{End, VehicleId};
use rsz_scenery::PowerSourceKind;
use rsz_sim::Simulation;
use rsz_track::SourceId;

use crate::model::{
    CommandItem, Context, ControlKind, Page, PageKind, PanelCommand, Row, Section, State, Table, TableRow,
};
use crate::pages::vehicle::{transfer, wire_rows};
use crate::pages::{resolve_vehicle, word};
use crate::text::number;

/// Hard cap on rows per power table.
const MAX_POWER_ROWS: usize = 500;

/// How often a breaker opened, with what else there is to say of it.
fn trips(count: i64, words: &[&str]) -> String {
    let count = (count != 0).then(|| format!("(x{count})"));
    let words = words.iter().map(|word| (*word).to_owned());
    words.chain(count).collect::<Vec<_>>().join(" ")
}

/// Builds the [`PageKind::Power`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>, debug_traction: bool) -> Page {
    let mut sections = Vec::new();
    let wires = sim.wires();
    let supply = sim.supply();

    // 1. Power grid (classic sources overlaid with new catenary DC circuit feeds when present)
    let mut grid = Section::new("panels.power.grid_section");
    let mut rows = Vec::new();
    let whole = |value: f64| number(value, 0, context.language);
    let one = |value: f64| number(value, 1, context.language);
    let locked = [word(context, "panels.power.locked")];

    for (index, source) in wires.sources().iter().enumerate() {
        if rows.len() >= MAX_POWER_ROWS {
            break;
        }
        if source.made_up || source.kind == PowerSourceKind::Section {
            continue;
        }
        let name = source
            .name
            .as_deref()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| word(context, "panels.common.unnamed"));

        if let Some(feed) = supply.and_then(|s| s.feed(name)) {
            let row_state = if feed.breaker.open {
                State::Fault
            } else if feed.output < 0.8 * source.nominal_voltage {
                State::Warning
            } else {
                State::Fine
            };
            rows.push(TableRow {
                cells: vec![
                    name.to_owned(),
                    whole(feed.output),
                    one(feed.current),
                    one(feed.breaker.timer),
                    trips(
                        feed.breaker.trips.into(),
                        if feed.breaker.locked { &locked } else { &[] },
                    ),
                ],
                state: row_state,
                id: Some(index as u64),
            });
            continue;
        }

        let Some(live) = wires.source_state(SourceId(index as u32)) else {
            continue;
        };
        let row_state = if live.fast_open || live.slow_open {
            State::Fault
        } else if live.voltage < 0.8 * live.nominal_voltage {
            State::Warning
        } else {
            State::Fine
        };
        let status = match (live.fast_open, live.slow_open) {
            (_, true) => "panels.power.slow_open",
            (true, false) => "panels.power.fast_open",
            (false, false) => "panels.power.closed",
        };
        rows.push(TableRow {
            cells: vec![
                name.to_owned(),
                whole(live.voltage),
                one(live.current),
                one(live.timer()),
                trips(live.openings().into(), &[word(context, status)]),
            ],
            state: row_state,
            id: Some(index as u64),
        });
    }

    if rows.is_empty() {
        grid.notice = Some("panels.power.empty");
    } else {
        grid.tables.push(Table {
            key: "panels.power.grid_section",
            columns: vec![
                "panels.power.col_name",
                "panels.power.col_output",
                "panels.power.col_current",
                "panels.power.col_timeout",
                "panels.power.col_trips",
            ],
            rows,
        });
    }
    grid.commands.push(CommandItem {
        key: "panels.power.debug_traction",
        detail: None,
        kind: ControlKind::Toggle {
            value: debug_traction,
        },
        command: PanelCommand::SetDebugTraction(!debug_traction),
        enabled: true,
    });
    sections.push(grid);

    // 2. New catenary outlet breakers (if the scenery has a DC catenary circuit)
    if let Some(supply) = supply {
        let breakers = supply.circuit().breakers();
        if !breakers.is_empty() {
            let mut bsec = Section::new("panels.power.breakers_section");
            let mut brows = Vec::with_capacity(breakers.len().min(MAX_POWER_ROWS));
            for (idx, breaker) in breakers.iter().take(MAX_POWER_ROWS).enumerate() {
                let st = if breaker.state.open || breaker.shorted {
                    State::Fault
                } else if breaker.state.trips > 0 {
                    State::Warning
                } else {
                    State::Fine
                };
                let words: Vec<&str> = [
                    (breaker.state.locked, "panels.power.locked"),
                    (breaker.shorted, "panels.power.shorted"),
                ]
                .into_iter()
                .filter(|(is_so, _)| *is_so)
                .map(|(_, key)| word(context, key))
                .collect();
                brows.push(TableRow {
                    cells: vec![
                        breaker.name.clone(),
                        "-".to_owned(),
                        one(breaker.current),
                        one(breaker.state.timer),
                        trips(breaker.state.trips.into(), &words),
                    ],
                    state: st,
                    id: Some(idx as u64),
                });
            }
            bsec.tables.push(Table {
                key: "panels.power.breakers_section",
                columns: vec![
                    "panels.power.col_name",
                    "panels.power.col_output",
                    "panels.power.col_current",
                    "panels.power.col_timeout",
                    "panels.power.col_trips",
                ],
                rows: brows,
            });
            sections.push(bsec);
        }
    }

    // 3. Active vehicle power transfers & pantograph contacts
    let vehicle = resolve_vehicle(sim, context, selected);
    if vehicle.is_some_and(|id| sim.vehicles().vehicle(id).is_some_and(|known| known.is_replica())) {
        let mut vsec = Section::new("panels.power.vehicle_section");
        vsec.notice = Some("panels.common.elsewhere");
        sections.push(vsec);
    } else if let Some(id) = vehicle
        && let Some(physics) = sim.vehicles().fleet().vehicle(id)
    {
        let state = &physics.state;
        let mut vsec = Section::new("panels.power.vehicle_section");
        vsec.rows.push(Row::text(
            "panels.vehicle.transfer_hv",
            transfer(
                &state.couplers[End::Front].power.high,
                state.traction.engine_voltage,
                &state.couplers[End::Rear].power.high,
            ),
            "V@A",
        ));
        vsec.rows.push(Row::text(
            "panels.vehicle.transfer_110v",
            transfer(
                &state.couplers[End::Front].power.v110,
                state.electrics.circuits.v110.voltage,
                &state.couplers[End::Rear].power.v110,
            ),
            "V@A",
        ));
        let meter = &state.electrics.energy;
        vsec.rows
            .push(Row::number("panels.vehicle.energy_drawn", meter.drawn, 1, "kWh"));
        vsec.rows.push(Row::number(
            "panels.vehicle.energy_returned",
            -meter.returned,
            1,
            "kWh",
        ));
        vsec.rows.push(Row::number(
            "panels.vehicle.energy_balance",
            meter.drawn + meter.returned,
            1,
            "kWh",
        ));
        vsec.rows.extend(wire_rows(sim, id, context));
        sections.push(vsec);
    }

    Page {
        kind: PageKind::Power,
        title_key: PageKind::Power.title_key(),
        subtitle: None,
        sections,
    }
}
