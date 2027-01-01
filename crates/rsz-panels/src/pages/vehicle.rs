// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_vehicle), widgets/vehicleparams.cpp (render_contents, draw_mini)
//! Vehicle overview, devices, transfers, controllers, forces, motion, energy, mini indicators, acceleration graphs and vehicle actions.

use rsz_core::{End, VehicleId};
use rsz_physics::body;
use rsz_physics::types::LampSet;
use rsz_physics::{VehicleDefinition, VehicleState};
use rsz_sim::Simulation;
use rsz_vehicle_def::fiz::{Couplings, EngineKind, Start};

use crate::model::{
    CommandItem, Context, ControlKind, Page, PageKind, PanelCommand, Row, Section, State, Value,
};
use crate::pages::{engine_description, resolve_vehicle, word};
use crate::perf::MotionGraphs;
use crate::text::{Language, number};

/// Threshold for standing shift commands \[m/s\] (`widgets/vehicleparams.cpp:331`).
const AT_REST: f64 = 0.01;
/// Distance shifted by Move +500m / -500m buttons \[m\].
const SHIFT_M: f64 = 500.0;

/// Builds the 18-character devices status string exactly as in `driveruipanels.cpp:855-907`.
pub fn devices_code(definition: &VehicleDefinition, state: &VehicleState) -> String {
    let e = &state.electrics;
    let d = &state.diesel;
    let t = &state.traction;
    let comp = &state.air.supply.compressor;
    let comp_cfg = &definition.fiz.air.compressor;
    let conv = &e.converter;

    let chars = [
        if e.low_voltage.battery_on { 'B' } else { '.' },
        if e.pantograph_air.valve.active { '+' } else { '.' },
        if e.pantographs[End::Rear].valve.active {
            'O'
        } else if e.pantographs[End::Rear].valve.enabled {
            'o'
        } else {
            '.'
        },
        if e.pantographs[End::Front].valve.active {
            'P'
        } else if e.pantographs[End::Front].valve.enabled {
            'p'
        } else {
            '.'
        },
        if e.pantograph_air.pressure_lock {
            '!'
        } else if e.pantograph_air.pressure_switch {
            '*'
        } else {
            '.'
        },
        if d.water_pump.active {
            'W'
        } else if !d.water_pump_breaker {
            '-'
        } else if d.water_pump.enabled {
            'w'
        } else {
            '.'
        },
        if d.water_heater.damaged {
            '!'
        } else if d.water_heater.active {
            'H'
        } else if !d.water_heater.breaker {
            '-'
        } else if d.water_heater.enabled {
            'h'
        } else {
            '.'
        },
        if d.fuel_pump.active {
            'F'
        } else if d.fuel_pump.enabled {
            'f'
        } else {
            '.'
        },
        if d.oil_pump.active {
            'O'
        } else if d.oil_pump.enabled {
            'o'
        } else {
            '.'
        },
        if t.main.line_breaker.closed { 'M' } else { '.' },
        if t.fuse_blown { '!' } else { '.' },
        if conv.running {
            'X'
        } else if !conv.allowed_locally {
            '-'
        } else if conv.allowed {
            'x'
        } else {
            '.'
        },
        if conv.overloaded { '!' } else { '.' },
        if comp.running {
            'C'
        } else if !comp.allowed_locally {
            '-'
        } else if comp.allowed || (comp_cfg.start == Start::Automatic && comp_cfg.speed > 0.0) {
            'c'
        } else {
            '.'
        },
        if comp.governor_locked { '!' } else { '.' },
        if t.main.contactors.forced_open {
            '-'
        } else if t.main.relays.pressure_switch {
            '!'
        } else if t.main.contactors.closed {
            '+'
        } else {
            '.'
        },
        if e.heating.on {
            'H'
        } else if e.heating.allowed {
            'h'
        } else {
            '.'
        },
        if state.air.brakes.distributor.base().releaser() {
            '^'
        } else {
            '.'
        },
    ];
    chars.into_iter().collect()
}

fn coupler_summary(sim: &Simulation, id: VehicleId, end: End, context: &Context) -> String {
    let fleet = sim.vehicles().fleet();
    let Some(body) = fleet.vehicle(id) else {
        return String::new();
    };
    let def = body.definition();
    let state = &body.state;
    let ctrl = &def.fiz.couplers[end].control_type;
    let ctrl_tag = if ctrl.is_empty() {
        "[*]".to_owned()
    } else {
        format!("[{ctrl}]")
    };
    let coupler = &state.couplers[end];
    let adapter_tag = if coupler.adapter.is_some() { "[A]" } else { "" };
    let Some(neighbour) = state.neighbours[end] else {
        return format!("{ctrl_tag} {} {adapter_tag}", word(context, "panels.common.none"))
            .trim_end()
            .to_owned();
    };
    let neighbour_name = sim
        .vehicles()
        .vehicle(neighbour.vehicle)
        .map_or("?", |v| v.name());
    format!(
        "{ctrl_tag} {neighbour_name} {adapter_tag}[{}] ({} m)",
        coupler.couplings.0,
        number(neighbour.distance.into(), 1, context.language)
    )
}

/// The power which goes through the vehicle: what comes at its front, what it has, and what comes at its rear.
pub(crate) fn transfer(
    front: &rsz_physics::couplers::state::PowerCoupling,
    middle: f64,
    rear: &rsz_physics::couplers::state::PowerCoupling,
) -> String {
    let left = if front.local { ":" } else { ":=" };
    let right = if rear.local { ":" } else { "=:" };
    let whole = |value: f64| number(value, 0, Language::English);
    format!(
        "{}@{}{left}[{}]{right}{}@{}",
        whole(front.voltage),
        whole(front.current),
        whole(middle),
        whole(rear.voltage),
        whole(rear.current)
    )
}

/// The wires the pantographs touch, with the substations at both their ends.
pub(crate) fn wire_rows(sim: &Simulation, id: VehicleId, context: &Context) -> Vec<Row> {
    let none = word(context, "panels.common.none");
    let row = |wire: rsz_sim::inspect::events::PantographWire| {
        let place = wire
            .point1?
            .map(|value| number(value, 2, context.language))
            .join("; ");
        let [first, second] = &wire.power_sources;
        let name = |source: &Option<String>| source.clone().unwrap_or_else(|| none.to_owned());
        let text = format!("[{}, {}] @ [{place}]", name(first), name(second));
        Some(Row::text("panels.vehicle.pantograph_wire", text, "").with_label(format!("#{}", wire.index)))
    };
    sim.vehicle_pantograph_wires(id)
        .into_iter()
        .filter_map(row)
        .collect()
}

/// What decides which of the actions a vehicle has.
pub(crate) struct Handling {
    pub has_reservoir: bool,
    pub has_tank: bool,
    pub alarm_chain: bool,
    pub releaser: bool,
    /// \[m/s\]
    pub velocity: f64,
}

/// What can be done to a vehicle (`widgets/vehicleparams.cpp`, `driveruipanels.cpp`).
pub(crate) fn actions(sim: &Simulation, id: VehicleId, of: &Handling) -> Section {
    let mut section = Section::new("panels.vehicle.actions_section");
    let mut button = |key: &'static str, command: PanelCommand, enabled: bool| {
        section.commands.push(CommandItem {
            key,
            detail: None,
            kind: ControlKind::Button,
            command,
            enabled,
        });
    };
    button("panels.vehicle.cmd_radiostop", PanelCommand::RadioStop(id), true);
    button("panels.vehicle.cmd_repair", PanelCommand::RepairConsist(id), true);
    button(
        "panels.vehicle.cmd_reset_pos",
        PanelCommand::ResetPosition(id),
        sim.first_track(id).is_some(),
    );
    if of.has_reservoir {
        button(
            "panels.vehicle.cmd_fill_tank",
            PanelCommand::FillMainReservoir(id),
            true,
        );
    }
    if of.has_tank {
        button("panels.vehicle.cmd_refuel", PanelCommand::RefuelGenset(id), true);
    }
    button(
        "panels.vehicle.cmd_rupture_pipe",
        PanelCommand::RuptureBrakePipe(id),
        !of.alarm_chain,
    );
    button(
        if of.releaser {
            "panels.vehicle.cmd_releaser_release"
        } else {
            "panels.vehicle.cmd_releaser_pull"
        },
        PanelCommand::ConsistReleaser {
            vehicle: id,
            pull: !of.releaser,
        },
        true,
    );
    if of.velocity.abs() < AT_REST {
        for (key, metres) in [
            ("panels.vehicle.cmd_move_fwd", SHIFT_M),
            ("panels.vehicle.cmd_move_back", -SHIFT_M),
        ] {
            button(key, PanelCommand::ShiftConsist { vehicle: id, metres }, true);
        }
    }
    section
}

/// Builds the [`PageKind::Vehicle`] page.
pub fn build(
    sim: &mut Simulation,
    context: &Context,
    selected: Option<VehicleId>,
    debug_traction: bool,
    graphs: &MotionGraphs,
) -> Page {
    let Some(id) = resolve_vehicle(sim, context, selected) else {
        return Page::only_notice(
            PageKind::Vehicle,
            "panels.vehicle.summary",
            "panels.common.no_vehicle",
            None,
        );
    };
    let motor_current = sim.shown_current(id).unwrap_or_default();
    let sim = &*sim;
    let Some(world_vehicle) = sim.vehicles().vehicle(id) else {
        return Page::only_notice(
            PageKind::Vehicle,
            "panels.vehicle.summary",
            "panels.common.no_vehicle",
            None,
        );
    };
    let fleet = sim.vehicles().fleet();
    let Some(physics) = fleet.vehicle(id) else {
        return Page::only_notice(
            PageKind::Vehicle,
            "panels.vehicle.summary",
            "panels.common.no_vehicle",
            None,
        );
    };
    let (def, state) = (physics.definition(), &physics.state);
    let fiz = &def.fiz;
    let engine_kind = def.engine();
    let is_diesel = matches!(engine_kind, EngineKind::DieselElectric | EngineKind::DieselEngine);
    let is_diesel_shunt = state.controllers.shunt_mode && engine_kind == EngineKind::DieselElectric;
    let driver = sim.driver(id);

    let mut sections = Vec::new();

    // 1. Summary
    let mut summary = Section::new("panels.vehicle.summary");
    summary
        .rows
        .push(Row::text("panels.vehicle.name", world_vehicle.name(), ""));
    if let Some(owner_id) = world_vehicle.state.owner
        && owner_id != id
        && let Some(owner_v) = sim.vehicles().vehicle(owner_id)
    {
        summary
            .rows
            .push(Row::text("panels.vehicle.owner", owner_v.name(), ""));
    }
    let load_name = state.load.kind.as_ref().map_or("", |k| k.name.as_str());
    let load_text = if load_name.is_empty() {
        format!("{:.0}", state.load.amount)
    } else {
        format!("{:.0} {load_name}", state.load.amount)
    };
    summary.rows.push(Row::text("panels.vehicle.load", load_text, ""));
    let (status_key, status_state) = engine_description(def, state);
    summary
        .rows
        .push(Row::translated("panels.vehicle.status", status_key, status_state));
    if state.body.wheels.flat > 0.01 {
        let flat_state = if state.body.wheels.flat > 5.0 {
            State::Fault
        } else {
            State::Warning
        };
        summary.rows.push(
            Row::number("panels.vehicle.wheel_flat", state.body.wheels.flat, 1, "mm").with_state(flat_state),
        );
    }
    summary.rows.push(
        Row::text(
            "panels.vehicle.coupler_front",
            coupler_summary(sim, id, End::Front, context),
            "",
        )
        .with_state(if state.couplers[End::Front].broken {
            State::Fault
        } else {
            State::Fine
        }),
    );
    summary.rows.push(
        Row::text(
            "panels.vehicle.coupler_rear",
            coupler_summary(sim, id, End::Rear, context),
            "",
        )
        .with_state(if state.couplers[End::Rear].broken {
            State::Fault
        } else {
            State::Fine
        }),
    );
    sections.push(summary);

    // 2. Devices & power transfers
    let mut devices = Section::new("panels.vehicle.devices_section");
    let code = devices_code(def, state);
    let dev_state = if state.traction.fuse_blown
        || state.electrics.converter.overloaded
        || state.diesel.water_heater.damaged
    {
        State::Fault
    } else if state.electrics.pantograph_air.pressure_lock
        || state.air.supply.compressor.governor_locked
        || state.traction.main.relays.pressure_switch
    {
        State::Warning
    } else {
        State::Fine
    };
    devices
        .rows
        .push(Row::text("panels.vehicle.devices_code", code, "").with_state(dev_state));
    if let Some(drv) = driver {
        let radio = if state.cab.radio && state.cab.radio_fuse {
            format!("R{}", drv.service.radio_channel)
        } else {
            "R-".to_owned()
        };
        devices.rows.push(Row::text("panels.vehicle.radio", radio, ""));
    }
    if is_diesel {
        devices.rows.push(Row::number(
            "panels.vehicle.oil_pressure",
            f64::from(state.diesel.oil_pump.pressure),
            2,
            "MPa",
        ));
    }
    devices.rows.push(Row::text(
        "panels.vehicle.transfer_hv",
        transfer(
            &state.couplers[End::Front].power.high,
            state.traction.engine_voltage,
            &state.couplers[End::Rear].power.high,
        ),
        "V@A",
    ));
    devices.rows.push(Row::text(
        "panels.vehicle.transfer_110v",
        transfer(
            &state.couplers[End::Front].power.v110,
            state.electrics.circuits.v110.voltage,
            &state.couplers[End::Rear].power.v110,
        ),
        "V@A",
    ));
    sections.push(devices);

    // 3. Controllers, engine & revolutions
    let mut ctrl = Section::new("panels.vehicle.controllers_section");
    ctrl.rows.push(Row::new(
        "panels.vehicle.master_ctrl",
        Value::Pair(
            [
                f64::from(state.controllers.main),
                f64::from(state.controllers.main_actual),
            ],
            0,
        ),
        "",
    ));
    if is_diesel_shunt {
        ctrl.rows.push(Row::number(
            "panels.vehicle.shunt_ctrl",
            state.controllers.analog,
            2,
            "",
        ));
    } else {
        ctrl.rows.push(Row::new(
            "panels.vehicle.second_ctrl",
            Value::Pair(
                [
                    f64::from(state.controllers.second),
                    f64::from(state.controllers.second_actual),
                ],
                0,
            ),
            "",
        ));
    }
    ctrl.rows.push(Row::number(
        "panels.vehicle.engine_output",
        state.traction.engine_power,
        1,
        "kW",
    ));
    ctrl.rows
        .push(Row::number("panels.vehicle.motor_current", motor_current, 0, "A"));
    ctrl.rows.push(Row::number(
        "panels.vehicle.rpm_engine",
        state.traction.revolutions.abs() * 60.0,
        0,
        "1/min",
    ));
    ctrl.rows.push(Row::number(
        "panels.vehicle.rpm_motors",
        state.body.wheels.revolutions.abs() * fiz.engine.transmission.ratio * 60.0,
        0,
        "1/min",
    ));
    ctrl.rows.push(Row::number(
        "panels.vehicle.rpm_resistor_fans",
        state.traction.resistor_fan_revolutions * 60.0,
        0,
        "1/min",
    ));
    ctrl.rows.push(Row::new(
        "panels.vehicle.rpm_motor_blowers",
        Value::Pair(
            [
                f64::from(state.traction.blowers[End::Front].revolutions.abs()),
                f64::from(state.traction.blowers[End::Rear].revolutions.abs()),
            ],
            0,
        ),
        "1/min",
    ));
    ctrl.rows.push(Row::new(
        "panels.vehicle.rpm_cooling_fans",
        Value::Pair(
            [
                f64::from(state.diesel.heat.fan),
                f64::from(state.diesel.heat.auxiliary_fan),
            ],
            0,
        ),
        "1/min",
    ));
    if is_diesel {
        let heat = &state.diesel.heat;
        ctrl.rows.push(
            Row::number(
                "panels.vehicle.temp_engine",
                f64::from(heat.engine_temperature),
                2,
                "°C",
            )
            .with_state(if heat.engine_is_hot {
                State::Fault
            } else {
                State::Fine
            }),
        );
        ctrl.rows.push(Row::number(
            "panels.vehicle.temp_oil",
            f64::from(heat.oil_temperature),
            2,
            "°C",
        ));
        ctrl.rows.push(Row::new(
            "panels.vehicle.temp_water",
            Value::Pair([f64::from(heat.gauge), f64::from(heat.auxiliary_gauge)], 2),
            "°C",
        ));
        ctrl.rows.push(Row::translated(
            "panels.vehicle.water_linked",
            if state.diesel.water_circuits_link {
                "panels.vehicle.water_joined"
            } else {
                "panels.vehicle.water_apart"
            },
            State::Fine,
        ));
    }
    sections.push(ctrl);

    // 4. Forces & motion
    let mut motion = Section::new("panels.vehicle.motion_section");
    let tractive = state.traction.force * 0.001 * f64::from(sim.cab_of(id, state.cab.active));
    let braking = state.body.forces.braking * 0.001;
    let drag = body::resistance::friction_force(state) * 0.001;
    let adhesion = body::adhesion::adhesive(def, state, fleet.settings(), state.body.track.friction);
    motion
        .rows
        .push(Row::number("panels.vehicle.tractive_force", tractive, 1, "kN"));
    motion
        .rows
        .push(Row::number("panels.vehicle.braking_force", braking, 1, "kN"));
    motion
        .rows
        .push(Row::number("panels.vehicle.drag_force", drag, 2, "kN"));
    motion
        .rows
        .push(Row::number("panels.vehicle.adhesion", adhesion, 2, ""));
    motion.rows.push(
        Row::new(
            "panels.vehicle.wheelslip",
            Value::Flag(state.body.wheels.slipping),
            "",
        )
        .with_state(if state.body.wheels.slipping {
            State::Fault
        } else {
            State::Fine
        }),
    );
    motion.rows.push(Row::number(
        "panels.vehicle.acc_tangential",
        state.body.smooth_acceleration,
        2,
        "m/s²",
    ));
    motion.rows.push(Row::number(
        "panels.vehicle.acc_normal",
        state.body.lateral,
        2,
        "m/s²",
    ));
    let radius = state.body.shape.radius;
    if radius == 0.0 || radius.abs() > 15_000.0 {
        motion.rows.push(Row::translated(
            "panels.vehicle.path_radius",
            "panels.common.straight",
            State::Fine,
        ));
    } else {
        motion
            .rows
            .push(Row::number("panels.vehicle.path_radius", radius, 0, "m"));
    }
    motion.rows.push(Row::number(
        "panels.vehicle.velocity",
        state.body.speed,
        2,
        "km/h",
    ));
    motion.rows.push(Row::number(
        "panels.vehicle.distance",
        state.body.distance,
        2,
        "km",
    ));
    motion.rows.push(Row::number(
        "panels.vehicle.mass",
        state.body.mass.total * 0.001,
        1,
        "t",
    ));
    motion.rows.push(Row::new(
        "panels.vehicle.position",
        Value::Vec3(world_vehicle.state.frame.position.to_array(), 2),
        "m",
    ));
    sections.push(motion);

    // 5. Energy & pantograph wires
    let consist = sim.vehicles().train(id, End::Front, Couplings::COUPLER);
    let (mut consist_drawn, mut consist_returned) = (0.0, 0.0);
    for (member_id, _) in &consist {
        if let Some(m) = fleet.vehicle(*member_id) {
            consist_drawn += m.state.electrics.energy.drawn;
            consist_returned += m.state.electrics.energy.returned;
        }
    }
    if def.has_collectors() || consist_drawn != 0.0 || consist_returned != 0.0 {
        let mut energy = Section::new("panels.vehicle.energy_section");
        if def.has_collectors() {
            let meter = &state.electrics.energy;
            energy
                .rows
                .push(Row::number("panels.vehicle.energy_drawn", meter.drawn, 1, "kWh"));
            energy.rows.push(Row::number(
                "panels.vehicle.energy_returned",
                -meter.returned,
                1,
                "kWh",
            ));
            energy.rows.push(Row::number(
                "panels.vehicle.energy_balance",
                meter.drawn + meter.returned,
                1,
                "kWh",
            ));
        }
        if consist.len() > 1 && (consist_drawn != 0.0 || consist_returned != 0.0) {
            energy.rows.push(Row::number(
                "panels.vehicle.consist_drawn",
                consist_drawn,
                1,
                "kWh",
            ));
            energy.rows.push(Row::number(
                "panels.vehicle.consist_returned",
                -consist_returned,
                1,
                "kWh",
            ));
            energy.rows.push(Row::number(
                "panels.vehicle.consist_balance",
                consist_drawn + consist_returned,
                1,
                "kWh",
            ));
        }
        if debug_traction {
            energy.rows.extend(wire_rows(sim, id, context));
        }
        sections.push(energy);
    }

    // 6. Vehicle mini indicators (from widgets/vehicleparams.cpp::draw_mini)
    let mut mini = Section::new("panels.vehicle.mini_section");
    mini.rows.push(Row::new(
        "panels.vehicle.mini_panto_rear",
        Value::Flag(state.electrics.pantographs[End::Rear].active),
        "",
    ));
    mini.rows.push(Row::new(
        "panels.vehicle.mini_panto_front",
        Value::Flag(state.electrics.pantographs[End::Front].active),
        "",
    ));
    mini.rows.push(Row::new(
        "panels.vehicle.mini_battery",
        Value::Flag(state.electrics.low_voltage.battery_on),
        "",
    ));
    mini.rows.push(Row::new(
        "panels.vehicle.mini_main",
        Value::Flag(state.traction.main.line_breaker.closed),
        "",
    ));
    mini.rows.push(Row::new(
        "panels.vehicle.mini_conv",
        Value::Flag(state.electrics.converter.running),
        "",
    ));
    mini.rows.push(Row::new(
        "panels.vehicle.mini_comp",
        Value::Flag(state.air.supply.compressor.running),
        "",
    ));
    mini.rows.push(
        Row::new(
            "panels.vehicle.mini_horn",
            Value::Flag(!state.cab.horns.is_none()),
            "",
        )
        .with_state(if state.cab.horns.is_none() {
            State::Fine
        } else {
            State::Warning
        }),
    );
    let front_lamps = state.electrics.lights.lit[End::Front];
    let lamp_val = |red: LampSet, white: LampSet| -> (&'static str, State) {
        if front_lamps.has(red) {
            ("panels.vehicle.lamp_red", State::Fault)
        } else if front_lamps.has(white) {
            ("panels.vehicle.lamp_white", State::Fine)
        } else {
            ("panels.common.off", State::Fine)
        }
    };
    let (l_key, l_st) = lamp_val(LampSet::RED_LEFT, LampSet::HEADLIGHT_LEFT);
    let (r_key, r_st) = lamp_val(LampSet::RED_RIGHT, LampSet::HEADLIGHT_RIGHT);
    mini.rows
        .push(Row::translated("panels.vehicle.mini_lamp_left", l_key, l_st));
    mini.rows
        .push(Row::translated("panels.vehicle.mini_lamp_right", r_key, r_st));
    mini.rows.push(Row::translated(
        "panels.vehicle.mini_lamp_upper",
        if front_lamps.has(LampSet::HEADLIGHT_UPPER) {
            "panels.vehicle.lamp_white"
        } else {
            "panels.common.off"
        },
        State::Fine,
    ));
    sections.push(mini);

    // 7. AccN & jerk graphs
    let mut graph_sec = Section::new("panels.vehicle.graphs_section");
    graph_sec
        .graphs
        .push(graphs.acc.to_graph("panels.vehicle.graph_acc_n", None, "m/s²"));
    graph_sec
        .graphs
        .push(graphs.jerk.to_graph("panels.vehicle.graph_jerk_n", None, "m/s³"));
    graph_sec.commands.push(CommandItem {
        key: "panels.vehicle.acc_range",
        detail: None,
        kind: ControlKind::Slider {
            value: f64::from(graphs.acc.range),
            min: 0.5,
            max: 60.0,
            decimals: 1,
            logarithmic: false,
            unit: "m/s²",
        },
        command: PanelCommand::SetAccRange(graphs.acc.range),
        enabled: true,
    });
    graph_sec.commands.push(CommandItem {
        key: "panels.vehicle.jerk_range",
        detail: None,
        kind: ControlKind::Slider {
            value: f64::from(graphs.jerk.range),
            min: 0.5,
            max: 60.0,
            decimals: 1,
            logarithmic: false,
            unit: "m/s³",
        },
        command: PanelCommand::SetJerkRange(graphs.jerk.range),
        enabled: true,
    });
    sections.push(graph_sec);

    sections.push(actions(
        sim,
        id,
        &Handling {
            has_reservoir: fiz.air.main_reservoir_volume > 0.0,
            has_tank: fiz.power.genset.as_ref().is_some_and(|g| g.fuel_capacity > 0.0),
            alarm_chain: state.air.brakes.alarm_chain,
            releaser: state.air.brakes.distributor.base().releaser(),
            velocity: state.body.velocity,
        },
    ));

    Page {
        kind: PageKind::Vehicle,
        title_key: PageKind::Vehicle.title_key(),
        subtitle: Some(world_vehicle.name().to_owned()),
        sections,
    }
}
