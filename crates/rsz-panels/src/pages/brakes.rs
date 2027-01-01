// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_vehicle brakes block), widgets/vehicleparams.cpp, widgets/weatherphysics.cpp
//! Brakes, air pipes, reservoirs, consist cylinder pressures, blending and brake weather state.

use rsz_brakes::HAND_BRAKE_POSITIONS;
use rsz_core::VehicleId;
use rsz_sim::Simulation;
use rsz_vehicle_def::fiz::EngineKind;

use crate::model::{Context, Page, PageKind, Row, Section, State, Table, TableRow, Value};
use crate::pages::{brake_delay_text, resolve_vehicle};
use crate::text::number;

/// Builds the [`PageKind::Brakes`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>) -> Page {
    let Some(id) = resolve_vehicle(sim, context, selected) else {
        return Page::only_notice(
            PageKind::Brakes,
            "panels.brakes.controls",
            "panels.common.no_vehicle",
            None,
        );
    };
    let Some(world_vehicle) = sim.vehicles().vehicle(id) else {
        return Page::only_notice(
            PageKind::Brakes,
            "panels.brakes.controls",
            "panels.common.no_vehicle",
            None,
        );
    };
    let Some(physics) = sim.vehicles().fleet().vehicle(id) else {
        return Page::only_notice(
            PageKind::Brakes,
            "panels.brakes.controls",
            "panels.common.no_vehicle",
            None,
        );
    };

    let (def, state) = (physics.definition(), &physics.state);
    let air = &state.air;
    let brakes = &air.brakes;
    let dist = &brakes.distributor;
    let mut sections = Vec::new();

    // 1. Controls & settings
    let mut controls = Section::new("panels.brakes.controls");
    controls.rows.push(Row::number(
        "panels.brakes.train_handle",
        brakes.levers.handle_smooth,
        2,
        "",
    ));
    controls.rows.push(Row::new(
        "panels.brakes.mode",
        Value::Integer(i64::from(brakes.operating_mode.bits())),
        "",
    ));
    controls.rows.push(Row::text(
        "panels.brakes.delay",
        brake_delay_text(brakes.delay_setting),
        "",
    ));
    controls.rows.push(Row::new(
        "panels.brakes.load_flag",
        Value::Integer(i64::from(brakes.load_setting)),
        "",
    ));
    controls.rows.push(Row::number(
        "panels.brakes.independent",
        brakes.levers.independent,
        2,
        "",
    ));
    controls.rows.push(Row::number(
        "panels.brakes.independent_eim",
        brakes.levers.independent_eim,
        2,
        "",
    ));
    let manual = f64::from(brakes.levers.hand_brake) / f64::from(HAND_BRAKE_POSITIONS);
    controls
        .rows
        .push(Row::number("panels.brakes.manual", manual, 2, ""));
    controls.rows.push(
        Row::new("panels.brakes.spring", Value::Flag(brakes.spring.activate), "").with_state(
            if brakes.spring.active {
                State::Warning
            } else {
                State::Fine
            },
        ),
    );
    controls.rows.push(Row::number(
        "panels.brakes.spring_pressure",
        brakes.spring.pressure,
        2,
        "bar",
    ));
    controls.rows.push(
        Row::new("panels.brakes.alarm_chain", Value::Flag(brakes.alarm_chain), "").with_state(
            if brakes.alarm_chain {
                State::Fault
            } else {
                State::Fine
            },
        ),
    );
    controls.rows.push(Row::new(
        "panels.brakes.releaser",
        Value::Flag(dist.base().releaser()),
        "",
    ));
    sections.push(controls);

    // 2. Cylinders
    let mut cyls = Section::new("panels.brakes.cylinders");
    cyls.rows.push(Row::number(
        "panels.brakes.cyl_train",
        brakes.cylinder_pressure,
        2,
        "bar",
    ));
    cyls.rows.push(Row::number(
        "panels.brakes.cyl_independent",
        brakes.independent_cylinder_pressure,
        2,
        "bar",
    ));
    let status_bits = dist.base().status.bits();
    cyls.rows.push(Row::new(
        "panels.brakes.status",
        Value::Hex(u32::from(status_bits), 2),
        "",
    ));
    sections.push(cyls);

    // 3. Pipes
    let mut pipes = Section::new("panels.brakes.pipes");
    pipes.rows.push(Row::number(
        "panels.brakes.pipe_brake",
        air.brake_pipe.pressure,
        2,
        "bar",
    ));
    pipes.rows.push(Row::number(
        "panels.brakes.pipe_cap",
        brakes.levers.handle_cap,
        2,
        "bar",
    ));
    pipes.rows.push(Row::number(
        "panels.brakes.pipe_main",
        air.main_pipe.pressure,
        2,
        "bar",
    ));
    pipes.rows.push(Row::number(
        "panels.brakes.pipe_control",
        brakes.control_reservoir_pressure,
        2,
        "bar",
    ));
    sections.push(pipes);

    // 4. Tanks
    let mut tanks = Section::new("panels.brakes.tanks");
    tanks.rows.push(Row::number(
        "panels.brakes.tank_aux",
        dist.base().auxiliary_pressure(),
        2,
        "bar",
    ));
    tanks.rows.push(Row::number(
        "panels.brakes.tank_main",
        air.supply.main_reservoir_pressure,
        2,
        "bar",
    ));
    tanks.rows.push(Row::number(
        "panels.brakes.tank_control",
        dist.control_pressure(),
        2,
        "bar",
    ));
    if def.has_collectors() {
        let p_air = &state.electrics.pantograph_air;
        tanks
            .rows
            .push(Row::number("panels.brakes.tank_panto", p_air.pressure, 2, "bar"));
        tanks.rows.push(Row::translated(
            "panels.brakes.panto_mt",
            if p_air.connected_to_main {
                "panels.brakes.panto_from_main"
            } else {
                "panels.brakes.panto_isolated"
            },
            State::Fine,
        ));
    }
    sections.push(tanks);

    // 5. Consist cylinder pressures (ch1..ch0)
    let consist_p = sim.vehicle_consist_pressures(id);
    if !consist_p.is_empty() {
        let mut csec = Section::new("panels.brakes.consist_pressures");
        let rows = consist_p
            .iter()
            .enumerate()
            .map(|(idx, p)| TableRow {
                cells: vec![format!("ch{}", (idx + 1) % 10), number(*p, 2, context.language)],
                state: State::Fine,
                id: None,
            })
            .collect();
        csec.tables.push(Table {
            key: "panels.brakes.consist_pressures",
            columns: vec!["panels.brakes.col_car", "panels.brakes.col_cylinder"],
            rows,
        });
        sections.push(csec);
    }

    // 6. Consist brake blending (MED)
    let fig = brakes.consist_blending.figures();
    if def.engine() == EngineKind::ElectricInductionMotor || fig.mass > 0.0 {
        let mut med = Section::new("panels.brakes.blending");
        med.rows
            .push(Row::number("panels.brakes.med_mass", fig.mass, 2, "t"));
        med.rows.push(Row::number(
            "panels.brakes.med_amax",
            fig.max_deceleration,
            2,
            "m/s²",
        ));
        med.rows
            .push(Row::number("panels.brakes.med_fzad", fig.demand, 2, "kN"));
        med.rows
            .push(Row::number("panels.brakes.med_fmpn", fig.max_pneumatic, 2, "kN"));
        med.rows
            .push(Row::number("panels.brakes.med_fmed", fig.max_ed, 2, "kN"));
        med.rows
            .push(Row::number("panels.brakes.med_fred", fig.ed, 2, "kN"));
        med.rows.push(Row::number(
            "panels.brakes.med_fzpn",
            fig.pneumatic_demand,
            2,
            "kN",
        ));
        med.rows.push(Row::new(
            "panels.brakes.med_nprf",
            Value::Integer(i64::from(fig.saturated)),
            "",
        ));
        sections.push(med);
    }

    // 7. Brake weather state
    let mut bw = Section::new("panels.brakes.weather");
    let wf = dist.base().weather_factor;
    bw.rows.push(Row::number(
        "panels.brakes.weather_water",
        state.body.brake_weather.water,
        2,
        "",
    ));
    bw.rows.push(Row::number(
        "panels.brakes.weather_ice",
        state.body.brake_weather.ice,
        2,
        "",
    ));
    bw.rows.push(
        Row::number("panels.brakes.weather_factor", wf * 100.0, 0, "%").with_state(if wf < 0.7 {
            State::Warning
        } else {
            State::Fine
        }),
    );
    sections.push(bw);

    Page {
        kind: PageKind::Brakes,
        title_key: PageKind::Brakes.title_key(),
        subtitle: Some(world_vehicle.name().to_owned()),
        sections,
    }
}
