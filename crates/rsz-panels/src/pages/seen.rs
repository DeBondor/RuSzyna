// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_vehicle) in the values
//! The pages of a vehicle another machine moves. Here only what is seen and heard of it is known, and everything else would be a zero:
//! the pages show what that machine told, and say what nobody here can know.

use rsz_brakes::BrakeDelays;
use rsz_core::{End, VehicleId};
use rsz_sim::Simulation;
use rsz_sim::inspect::{AirState, EngineState, Inspection};

use crate::model::{Context, Page, PageKind, Row, Section, State, Value};
use crate::pages::vehicle::{Handling, actions};
use crate::pages::{brake_delay_text, describe, resolve_vehicle};
use crate::text::number;

/// The page of a vehicle moved elsewhere. None: the page isn't of a vehicle, or this machine moves it.
pub fn build(
    page: PageKind,
    sim: &mut Simulation,
    context: &Context,
    selected: Option<VehicleId>,
) -> Option<Page> {
    let (first, told) = match page {
        PageKind::Vehicle => ("panels.vehicle.summary", true),
        PageKind::Brakes => ("panels.brakes.controls", true),
        PageKind::Engine => ("panels.engine.induction_section", false),
        PageKind::Driver => ("panels.driver.orders_section", false),
        _ => return None,
    };
    let id = resolve_vehicle(sim, context, selected)?;
    let vehicle = sim.vehicles().vehicle(id).filter(|known| known.is_replica())?;
    let name = vehicle.name().to_owned();
    if !told {
        let notice = "panels.common.elsewhere";
        return Some(Page::only_notice(page, first, notice, Some(name)));
    }
    let Some(seen) = sim.inspect(id) else {
        return Some(Page::only_notice(page, first, "panels.common.asked", Some(name)));
    };
    let mut sections = match page {
        PageKind::Vehicle => vehicle_sections(sim, id, context, &seen),
        _ => brake_sections(&seen.air, seen.releaser),
    };
    if let Some(first) = sections.first_mut() {
        first.notice = Some("panels.common.elsewhere");
    }
    Some(Page {
        kind: page,
        title_key: page.title_key(),
        subtitle: Some(name),
        sections,
    })
}

fn flag(key: &'static str, on: bool, state: State) -> Row {
    Row::new(key, Value::Flag(on), "").with_state(if on { state } else { State::Fine })
}

fn engine_rows(section: &mut Section, engine: &EngineState) {
    let pair = |values: [i32; 2]| Value::Pair(values.map(f64::from), 0);
    let rows = &mut section.rows;
    rows.push(Row::new("panels.vehicle.master_ctrl", pair(engine.main), ""));
    rows.push(match engine.shunting {
        Some(analog) => Row::number("panels.vehicle.shunt_ctrl", analog, 2, ""),
        None => Row::new("panels.vehicle.second_ctrl", pair(engine.second), ""),
    });
    for (key, value, decimals, unit) in [
        ("panels.vehicle.engine_output", engine.power, 1, "kW"),
        ("panels.vehicle.motor_current", engine.current, 0, "A"),
        ("panels.vehicle.rpm_engine", engine.revolutions, 0, "1/min"),
        ("panels.vehicle.rpm_motors", engine.motors, 0, "1/min"),
        ("panels.vehicle.rpm_resistor_fans", engine.fans, 0, "1/min"),
    ] {
        rows.push(Row::number(key, value, decimals, unit));
    }
    rows.push(Row::new(
        "panels.vehicle.rpm_motor_blowers",
        Value::Pair(engine.blowers, 0),
        "1/min",
    ));
    rows.push(Row::new(
        "panels.vehicle.rpm_cooling_fans",
        Value::Pair(engine.coolers, 0),
        "1/min",
    ));
    if let Some(diesel) = &engine.diesel {
        for (key, value, unit) in [
            ("panels.vehicle.oil_pressure", diesel.oil_pressure, "MPa"),
            ("panels.vehicle.temp_engine", diesel.engine, "°C"),
            ("panels.vehicle.temp_oil", diesel.oil, "°C"),
        ] {
            rows.push(Row::number(key, value, 2, unit));
        }
        rows.push(Row::new(
            "panels.vehicle.temp_water",
            Value::Pair(diesel.water, 2),
            "°C",
        ));
    }
}

fn vehicle_sections(sim: &Simulation, id: VehicleId, context: &Context, seen: &Inspection) -> Vec<Section> {
    let power = sim
        .vehicles()
        .fleet()
        .vehicle(id)
        .map_or(0.0, |body| body.definition().power());
    let mut summary = Section::new("panels.vehicle.summary");
    let (status, state) = describe(power, seen.damage, 0.0);
    let amount = number(seen.stores.amount[0].into(), 0, context.language);
    let load = format!("{amount} {}", seen.stores.load);
    summary
        .rows
        .push(Row::text("panels.vehicle.load", load.trim_end(), ""));
    summary
        .rows
        .push(Row::translated("panels.vehicle.status", status, state));

    let mut devices = Section::new("panels.vehicle.mini_section");
    let working = |mark| mark == rsz_sim::inspect::Mark::Working;
    let own = &seen.devices;
    for (key, on) in [
        (
            "panels.vehicle.mini_panto_rear",
            working(own.pantographs[End::Rear]),
        ),
        (
            "panels.vehicle.mini_panto_front",
            working(own.pantographs[End::Front]),
        ),
        ("panels.vehicle.mini_battery", own.battery),
        ("panels.vehicle.mini_main", own.line_breaker),
        ("panels.vehicle.mini_conv", working(own.converter)),
        ("panels.vehicle.mini_comp", working(own.compressor)),
    ] {
        devices.rows.push(flag(key, on, State::Fine));
    }

    let mut sections = vec![summary, devices];
    if let Some(engine) = &seen.engine {
        let mut section = Section::new("panels.vehicle.controllers_section");
        engine_rows(&mut section, engine);
        sections.push(section);
    }

    let moves = &seen.motion;
    let mut motion = Section::new("panels.vehicle.motion_section");
    for (key, value, decimals, unit) in [
        ("panels.vehicle.tractive_force", moves.traction, 1, "kN"),
        ("panels.vehicle.braking_force", moves.braking, 1, "kN"),
        ("panels.vehicle.adhesion", moves.adhesion, 2, ""),
        ("panels.vehicle.acc_tangential", moves.acceleration, 2, "m/s²"),
        ("panels.vehicle.acc_normal", moves.lateral, 2, "m/s²"),
        ("panels.vehicle.velocity", moves.speed, 2, "km/h"),
        ("panels.vehicle.distance", moves.distance, 2, "km"),
        ("panels.vehicle.mass", moves.mass * 0.001, 1, "t"),
    ] {
        motion.rows.push(Row::number(key, value, decimals, unit));
    }
    motion
        .rows
        .push(flag("panels.vehicle.wheelslip", moves.slips, State::Fault));
    motion.rows.push(Row::new(
        "panels.vehicle.position",
        Value::Vec3(moves.position, 2),
        "m",
    ));
    sections.push(motion);
    let handling = Handling {
        has_reservoir: seen.air.main_reservoir.is_some(),
        has_tank: seen.stores.fuel.is_some(),
        alarm_chain: seen.air.alarm_chain,
        releaser: seen.releaser,
        velocity: moves.speed / 3.6,
    };
    sections.push(actions(sim, id, &handling));
    sections
}

fn brake_sections(air: &AirState, releaser: bool) -> Vec<Section> {
    let bar = |key, value| Row::number(key, value, 2, "bar");
    let mut controls = Section::new("panels.brakes.controls");
    controls.rows = vec![
        Row::number("panels.brakes.train_handle", air.handle, 2, ""),
        Row::new("panels.brakes.mode", Value::Integer(air.mode.into()), ""),
        Row::text(
            "panels.brakes.delay",
            brake_delay_text(BrakeDelays::from_bits(air.delay).unwrap_or(BrakeDelays::NONE)),
            "",
        ),
        Row::new(
            "panels.brakes.load_flag",
            Value::Integer(air.load_setting.into()),
            "",
        ),
        Row::number("panels.brakes.independent", air.independent, 2, ""),
        flag("panels.brakes.alarm_chain", air.alarm_chain, State::Fault),
        flag("panels.brakes.releaser", releaser, State::Fine),
    ];
    let mut cylinders = Section::new("panels.brakes.cylinders");
    cylinders.rows = vec![
        bar("panels.brakes.cyl_train", air.cylinder),
        bar("panels.brakes.cyl_independent", air.independent_cylinder),
        Row::new("panels.brakes.status", Value::Hex(air.status.into(), 2), ""),
    ];
    let mut pipes = Section::new("panels.brakes.pipes");
    pipes.rows = vec![
        bar("panels.brakes.pipe_brake", air.brake_pipe),
        bar("panels.brakes.pipe_cap", air.cap),
        bar("panels.brakes.pipe_main", air.main_pipe),
        bar("panels.brakes.pipe_control", air.control_pipe),
    ];
    let mut tanks = Section::new("panels.brakes.tanks");
    tanks.rows = vec![bar("panels.brakes.tank_aux", air.auxiliary)];
    tanks.rows.extend(
        air.main_reservoir
            .map(|main| bar("panels.brakes.tank_main", main)),
    );
    tanks.rows.push(bar("panels.brakes.tank_control", air.control));
    tanks.rows.extend(
        air.pantograph
            .map(|(own, _)| bar("panels.brakes.tank_panto", own)),
    );
    vec![controls, cylinders, pipes, tanks]
}
