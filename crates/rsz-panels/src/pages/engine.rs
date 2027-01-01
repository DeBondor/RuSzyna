// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_engine), physics/components/inductionmotor.h
//! Detailed engine telemetry: induction motor tables, generator set, diesel engine and hydraulic transmission.

use rsz_core::VehicleId;
use rsz_physics::electrics::state::GensetFault;
use rsz_physics::types::TractionMode;
use rsz_sim::Simulation;
use rsz_vehicle_def::fiz::EngineKind;

use crate::model::{Context, Page, PageKind, Row, Section, State, Table, TableRow, Value};
use crate::pages::resolve_vehicle;

const PRESS_LABELS: [&str; 10] = [
    "ch1:", "ch2:", "ch3:", "ch4:", "ch5:", "ch6:", "ch7:", "ch8:", "ch9:", "ch0:",
];

/// Builds the [`PageKind::Engine`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>) -> Page {
    let Some(id) = resolve_vehicle(sim, context, selected) else {
        return Page::only_notice(
            PageKind::Engine,
            "panels.engine.induction_section",
            "panels.common.no_vehicle",
            None,
        );
    };
    let Some(world_vehicle) = sim.vehicles().vehicle(id) else {
        return Page::only_notice(
            PageKind::Engine,
            "panels.engine.induction_section",
            "panels.common.no_vehicle",
            None,
        );
    };
    let Some(physics) = sim.vehicles().fleet().vehicle(id) else {
        return Page::only_notice(
            PageKind::Engine,
            "panels.engine.induction_section",
            "panels.common.no_vehicle",
            None,
        );
    };

    let (def, state) = (physics.definition(), &physics.state);
    let mut sections = Vec::new();

    // 1. Induction motor (ElectricInductionMotor)
    if def.engine() == EngineKind::ElectricInductionMotor
        && let (Some(cfg), Some(motor)) = (&def.induction, &state.traction.induction)
    {
        let mut sec = Section::new("panels.engine.induction_section");
        let eimc: [(&str, f64); 21] = [
            ("dfic:", cfg.winding.current_per_slip),
            ("dfmax:", cfg.winding.max_slip_frequency),
            ("p:", cfg.winding.pole_pairs),
            ("scfu:", cfg.winding.volts_per_hertz),
            ("cim:", cfg.winding.torque_per_current),
            ("icif:", cfg.winding.field_current_ratio),
            ("Uzmax:", cfg.converter.max_link_voltage),
            ("Uzh:", cfg.converter.braking_link_voltage),
            ("DU:", cfg.converter.voltage_drop),
            ("I0:", cfg.converter.no_load_current),
            ("fcfu:", cfg.converter.volts_per_hertz),
            ("F0:", cfg.traction.starting_force),
            ("a1:", cfg.traction.force_drop_per_speed),
            ("Pmax:", cfg.traction.max_power),
            ("Fh:", cfg.braking.max_force),
            ("Ph:", cfg.braking.max_power),
            ("Vh0:", cfg.braking.off_speed),
            ("Vh1:", cfg.braking.full_speed),
            ("Imax:", cfg.traction.max_current),
            ("abed:", cfg.braking.cylinder_pressure_gain),
            ("eped:", cfg.braking.max_ep_deceleration),
        ];
        let st = &motor.state;
        let eimv: [(&str, f64); 21] = [
            ("Fkrt:", st.absolute_max_force),
            ("Fmax:", st.max_force),
            ("ks:", st.slip_share),
            ("df:", st.slip_frequency),
            ("fp:", st.supply_frequency),
            ("Us:", st.voltage),
            ("pole:", st.flux),
            ("Ic:", st.torque_current),
            ("If:", st.field_current),
            ("M:", st.torque),
            ("Fr:", st.force),
            ("Ipoj:", st.line_current),
            ("Pm:", st.mechanical_power),
            ("Pe:", st.electrical_power),
            ("eta:", st.efficiency),
            ("fkr:", st.critical_frequency),
            ("Uzsm:", st.link_voltage),
            ("Pmax:", st.power_limit),
            ("Fzad:", st.force_demand),
            ("Imax:", 0.0), // never set in C++, kept for parity
            ("Fful:", st.full_force),
        ];
        let pressures = sim.vehicle_consist_pressures(id);
        let fig = state.air.brakes.consist_blending.figures();
        let med: [(&str, f64); 8] = [
            ("masa:", fig.mass),
            ("amax:", fig.max_deceleration),
            ("Fzad:", fig.demand),
            ("FmPN:", fig.max_pneumatic),
            ("FmED:", fig.max_ed),
            ("FrED:", fig.ed),
            ("FzPN:", fig.pneumatic_demand),
            ("nPrF:", f64::from(fig.saturated)),
        ];
        let mut rows = Vec::with_capacity(21);
        for i in 0..21 {
            let extra = if i < 10 {
                pressures
                    .get(i)
                    .map(|p| format!("{} {:>8.2}", PRESS_LABELS[i], p))
                    .unwrap_or_default()
            } else if i == 12 {
                "med:".to_owned()
            } else if i >= 13 {
                let (k, v) = med[i - 13];
                format!("{k} {v:>8.2}")
            } else {
                String::new()
            };
            rows.push(TableRow {
                cells: vec![
                    format!("{:<6} {:>9.2}", eimc[i].0, eimc[i].1),
                    format!("{:<6} {:>9.2}", eimv[i].0, eimv[i].1),
                    extra,
                ],
                state: State::Fine,
                id: None,
            });
        }
        sec.tables.push(Table {
            key: "panels.engine.induction_table",
            columns: vec![
                "panels.engine.col_eimc",
                "panels.engine.col_eimv",
                "panels.engine.col_extra",
            ],
            rows,
        });
        sec.rows.push(Row::number(
            "panels.engine.inverter_freq",
            motor.switching_frequency,
            2,
            "Hz",
        ));
        let active = motor.active_inverters();
        let total = motor.inverters.len();
        sec.rows.push(
            Row::text(
                "panels.engine.inverters_active",
                format!("{active} / {total}"),
                "",
            )
            .with_state(if total > 0 && active == 0 {
                State::Fault
            } else if active < total {
                State::Warning
            } else {
                State::Fine
            }),
        );
        sections.push(sec);
    }

    // 2. Generator set (dual-mode vehicles)
    if let Some(genset_cfg) = &def.fiz.power.genset {
        let g = &state.electrics.genset;
        let mut sec = Section::new("panels.engine.genset_section");
        let (st_key, st_sev) = if g.fault != GensetFault::None {
            ("panels.engine.genset_fault", State::Fault)
        } else if g.cranking {
            ("panels.engine.genset_starting", State::Warning)
        } else if g.active {
            ("panels.engine.genset_running", State::Fine)
        } else {
            ("panels.engine.genset_stopped", State::Fine)
        };
        sec.rows
            .push(Row::translated("panels.engine.genset_state", st_key, st_sev));
        sec.rows.push(Row::new(
            "panels.engine.genset_traction",
            Value::Flag(state.electrics.traction_mode == TractionMode::Genset),
            "",
        ));
        sec.rows
            .push(Row::number("panels.engine.genset_rpm", g.sound_rpm(), 2, "1/min"));
        sec.rows
            .push(Row::number("panels.engine.genset_voltage", g.voltage, 2, "V"));
        sec.rows
            .push(Row::number("panels.engine.genset_power", g.output, 2, "kW"));
        sec.rows.push(Row::number(
            "panels.engine.genset_fuel_flow",
            g.fuel_flow,
            2,
            "l/h",
        ));
        sec.rows
            .push(Row::number("panels.engine.genset_fuel_used", g.fuel_used, 2, "l"));
        if genset_cfg.fuel_capacity > 0.0 {
            sec.rows.push(Row::number(
                "panels.engine.genset_fuel_level",
                g.fuel_level,
                2,
                "l",
            ));
        } else {
            sec.rows
                .push(Row::new("panels.engine.genset_fuel_level", Value::None, "l"));
        }
        sections.push(sec);
    }

    // 3. Diesel mechanical/hydraulic engine
    if def.engine() == EngineKind::DieselEngine {
        let d = &state.diesel.engine;
        let dist = state.body.distance;
        let fuel_mean = if dist > 0.5 {
            100.0 * d.fuel_used / dist
        } else {
            0.0
        };
        let mut sec = Section::new("panels.engine.diesel_section");
        sec.rows.push(Row::number(
            "panels.engine.diesel_rpm",
            state.traction.revolutions * 60.0,
            2,
            "1/min",
        ));
        sec.rows
            .push(Row::number("panels.engine.diesel_fill", d.fill, 2, ""));
        sec.rows
            .push(Row::number("panels.engine.diesel_torque", d.torque, 2, "N·m"));
        sec.rows
            .push(Row::number("panels.engine.diesel_power", d.power, 2, "kW"));
        sec.rows.push(Row::number(
            "panels.engine.diesel_fuel_flow",
            d.fuel_flow,
            2,
            "l/h",
        ));
        sec.rows.push(Row::number(
            "panels.engine.diesel_fuel_total",
            d.fuel_used,
            2,
            "l",
        ));
        sec.rows.push(Row::number(
            "panels.engine.diesel_fuel_mean",
            fuel_mean,
            2,
            "l/100km",
        ));
        sec.rows.push(Row::number(
            "panels.engine.diesel_clutch_press",
            d.clutch_pressure,
            2,
            "",
        ));
        sec.rows
            .push(Row::number("panels.engine.diesel_clutch_state", d.clutch, 2, ""));
        sec.rows.push(Row::number(
            "panels.engine.diesel_clutch_slip",
            d.clutch_slip,
            2,
            "rad/s",
        ));
        sec.rows
            .push(Row::number("panels.engine.diesel_gears", d.gear_shift, 0, ""));
        sections.push(sec);

        let tc = &state.diesel.converter;
        let rt = &state.diesel.retarder;
        let mut hydro = Section::new("panels.engine.hydro_section");
        hydro.rows.push(Row::number(
            "panels.engine.hydro_tc_ni",
            tc.revolutions_in,
            2,
            "1/s",
        ));
        hydro.rows.push(Row::number(
            "panels.engine.hydro_tc_no",
            tc.revolutions_out,
            2,
            "1/s",
        ));
        hydro
            .rows
            .push(Row::number("panels.engine.hydro_tc_tm", tc.torque_ratio, 2, ""));
        hydro
            .rows
            .push(Row::number("panels.engine.hydro_tc_ti", tc.torque_in, 2, "N·m"));
        hydro
            .rows
            .push(Row::number("panels.engine.hydro_tc_to", tc.torque_out, 2, "N·m"));
        hydro
            .rows
            .push(Row::number("panels.engine.hydro_tc_fl", tc.fill, 2, ""));
        hydro
            .rows
            .push(Row::number("panels.engine.hydro_rt_fl", rt.fill, 2, ""));
        hydro.rows.push(Row::number(
            "panels.engine.hydro_rt_n",
            rt.revolutions,
            2,
            "1/min",
        ));
        hydro
            .rows
            .push(Row::number("panels.engine.hydro_rt_tq", rt.torque, 2, "N·m"));
        sections.push(hydro);
    }

    if sections.is_empty() {
        let mut empty = Section::new("panels.engine.induction_section");
        empty.notice = Some("panels.engine.none");
        sections.push(empty);
    }

    Page {
        kind: PageKind::Engine,
        title_key: PageKind::Engine.title_key(),
        subtitle: Some(world_vehicle.name().to_owned()),
        sections,
    }
}
