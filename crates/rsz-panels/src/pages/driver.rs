// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_ai, update_section_scantable), vehicle/ai/driver.cpp (BrakeAccFactor, ActiveNames), vehicle/ai/speedpos.cpp (TableText)
//! Driver (AI) status, orders, distances, velocity restrictions, braking parameters, driving flags and scan table.

use rsz_ai::Driver;
use rsz_ai::scene::SignId;
use rsz_ai::state::{BEYOND_SIGHT, DrivingFlags, StopReason};
use rsz_ai::table::{PointFlags, Source, SpeedPoint};
use rsz_core::VehicleId;
use rsz_sim::Simulation;

use crate::model::{Context, Page, PageKind, Row, Section, State, Table, TableRow, Value};
use crate::pages::resolve_vehicle;
use crate::text::number;

/// Maximum rows shown in the scan table (`driveruipanels.cpp:1395`).
const MAX_SCAN_ROWS: usize = 30;

/// Port of `TController::BrakeAccFactor()` (`vehicle/ai/driver.cpp:271`).
pub fn brake_acc_factor(driver: &Driver, speed_kmh: f64) -> f64 {
    let mut factor = 1.0;
    let threshold = driver.braking.threshold;
    let acc_desired = driver.speeds.acceleration;
    let prox = driver.speeds.distance;
    if threshold != 0.0
        && acc_desired < 0.0
        && (prox > driver.margins.nearest || speed_kmh > driver.speeds.desired + driver.margins.over)
    {
        let mult = if driver.braking.handle < 0.5 { 1.5 } else { 1.0 };
        factor += driver.braking.reaction * mult * speed_kmh / (prox.max(0.0) + 1.0)
            * ((acc_desired - driver.train.acceleration) / threshold);
    }
    factor
}

/// Port of `DrivingFlags::ActiveNames()` (`vehicle/ai/driver.cpp:524`).
pub fn active_flag_names(f: &DrivingFlags) -> Vec<&'static str> {
    let pairs: [(bool, &'static str); 23] = [
        (f.stop_closer, "StopCloser"),
        (f.stop_points, "StopPoint"),
        (f.active, "Active"),
        (f.press, "Press"),
        (f.connect, "Connect"),
        (f.primary, "Primary"),
        (f.late, "Late"),
        (f.stop_here, "StopHere"),
        (f.start_horn, "StartHorn"),
        (f.start_horn_now, "StartHornNow"),
        (f.start_horn_done, "StartHornDone"),
        (f.oerlikons, "Oerlikons"),
        (f.power_on, "IncSpeed"),
        (f.track_end, "TrackEnd"),
        (f.switch_found, "SwitchFound"),
        (f.guard_signal, "GuardSignal"),
        (f.by_sight, "Visibility"),
        (f.door_opened, "DoorOpened"),
        (f.push_pull, "PushPull"),
        (f.signal_found, "SignalFound"),
        (f.stop_point_found, "StopPointFound"),
        (f.guard_open_door, "GuardOpenDoor"),
        (f.departure_warned, "DepartureWarned"),
    ];
    pairs
        .into_iter()
        .filter_map(|(set, name)| set.then_some(name))
        .collect()
}

fn reason_key(reason: StopReason) -> &'static str {
    match reason {
        StopReason::None => "panels.stop.none",
        StopReason::Asleep => "panels.stop.asleep",
        StopReason::Signal => "panels.stop.signal",
        StopReason::Departure => "panels.stop.departure",
        StopReason::TurnRound => "panels.stop.turn_round",
        StopReason::Coupling => "panels.stop.coupling",
        StopReason::Blocked => "panels.stop.blocked",
        StopReason::Command => "panels.stop.command",
        StopReason::RadioStop => "panels.stop.radio",
    }
}

/// The flags of a point with the way over a crossing in their four highest bits (`TSpeedPos::LegacyFlagsValue`).
pub fn point_bits(point: &SpeedPoint) -> u32 {
    (i32::from(point.route) as u32) << 28 | point.flags.0
}

fn sign_name(sim: &Simulation, sign: SignId) -> String {
    match sign {
        SignId::Event(event_id) => sim
            .events()
            .program()
            .event_name(event_id)
            .map_or_else(|| format!("event#{}", event_id.0), |n| n.to_string()),
        SignId::Road(track_id, order_id) => format!("road#{}:{order_id:?}", track_id.0),
    }
}

fn source_name(sim: &Simulation, source: Option<Source>) -> String {
    match source {
        Some(Source::Track(track_id)) => sim
            .network()
            .track(track_id)
            .and_then(|t| t.name.as_ref())
            .map_or_else(|| format!("track#{}", track_id.0), |n| n.to_string()),
        Some(Source::Event(sign)) => {
            let name = sign_name(sim, sign);
            let values = match sign {
                SignId::Event(event) => sim.events().sign(event).map(|sign| sign.values),
                SignId::Road(..) => None,
            };
            match values {
                Some([first, second]) => format!(
                    "{name} [{first:.0}, {second:.0}]",
                    first = first.trunc(),
                    second = second.trunc()
                ),
                None => name,
            }
        }
        None => String::new(),
    }
}

/// Builds the [`PageKind::Driver`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>) -> Page {
    let Some(id) = resolve_vehicle(sim, context, selected) else {
        return Page::only_notice(
            PageKind::Driver,
            "panels.driver.orders_section",
            "panels.common.no_vehicle",
            None,
        );
    };
    let vehicle_name = sim.vehicles().vehicle(id).map(|v| v.name().to_owned());
    let (Some(physics), Some(driver)) = (sim.vehicles().fleet().vehicle(id), sim.driver(id)) else {
        return Page::only_notice(
            PageKind::Driver,
            "panels.driver.orders_section",
            "panels.common.no_driver",
            vehicle_name,
        );
    };
    let state = &physics.state;
    let mut sections = Vec::new();

    // 1. Orders & status
    let mut orders = Section::new("panels.driver.orders_section");
    orders.rows.push(Row::translated(
        "panels.driver.control_mode",
        if driver.person {
            "panels.driver.mode_person"
        } else {
            "panels.driver.mode_ai"
        },
        State::Fine,
    ));
    let pos = driver.assignment.list.position();
    let current_order = driver.assignment.list.current();
    orders.rows.push(Row::text(
        "panels.driver.current_order",
        format!("[{pos}] {current_order}"),
        "",
    ));
    orders.rows.push(Row::translated(
        "panels.driver.stop_reason",
        reason_key(driver.stop_reason),
        State::Fine,
    ));
    if driver.timers.stop < 0.0 {
        orders.rows.push(Row::number(
            "panels.driver.stop_time",
            driver.timers.stop.abs(),
            1,
            "s",
        ));
    }
    if driver.timers.action < 0.0 {
        orders.rows.push(Row::number(
            "panels.driver.action_time",
            driver.timers.action.abs(),
            1,
            "s",
        ));
    }
    if driver.speeds.next == 0.0
        && let Some(sign) = driver.table.sign
    {
        orders.rows.push(
            Row::text("panels.driver.current_signal", sign_name(sim, sign), "").with_state(State::Warning),
        );
    }
    sections.push(orders);

    // 2. Distances
    let mut dist = Section::new("panels.driver.distances_section");
    dist.rows.push(Row::number(
        "panels.driver.dist_proximity",
        driver.speeds.distance,
        0,
        "m",
    ));
    dist.rows.push(Row::number(
        "panels.driver.dist_braking",
        driver.braking.distance,
        0,
        "m",
    ));
    if driver.speeds.limit_end.distance > 0.0 {
        if driver.speeds.limit_end.distance < BEYOND_SIGHT {
            dist.rows.push(Row::number(
                "panels.driver.dist_last_limit",
                driver.speeds.limit_end.distance,
                0,
                "m",
            ));
        } else {
            dist.rows
                .push(Row::text("panels.driver.dist_last_limit", "???", "m"));
        }
    }
    if driver.speeds.switch_clear > 0.0 {
        dist.rows.push(Row::number(
            "panels.driver.dist_switches",
            driver.speeds.switch_clear,
            0,
            "m",
        ));
    }
    if driver.obstacle.distance < 5000.0 {
        let obs_name = driver
            .obstacle
            .vehicle
            .and_then(|vid| sim.vehicles().vehicle(vid))
            .map_or("?", |v| v.name());
        dist.rows.push(
            Row::text(
                "panels.driver.dist_obstacle",
                format!("{:.0} ({obs_name})", driver.obstacle.distance),
                "m",
            )
            .with_state(if driver.obstacle.distance < 100.0 {
                State::Fault
            } else {
                State::Warning
            }),
        );
    }
    sections.push(dist);

    // 3. Velocity & restrictions
    let mut vel = Section::new("panels.driver.velocity_section");
    vel.rows.push(Row::number(
        "panels.driver.vel_desired",
        driver.speeds.desired,
        0,
        "km/h",
    ));
    vel.rows.push(Row::number(
        "panels.driver.vel_next",
        driver.speeds.next,
        0,
        "km/h",
    ));
    vel.rows.push(Row::number(
        "panels.driver.vel_current",
        state.body.speed,
        2,
        "km/h",
    ));
    let restrictions = [
        (driver.speeds.signal_last, "panels.driver.vel_signal"),
        (driver.speeds.limit_last, "panels.driver.vel_limit"),
        (driver.speeds.road, "panels.driver.vel_road"),
        (driver.speeds.restricted, "panels.driver.vel_restricted"),
        (state.body.track.max_speed, "panels.driver.vel_track"),
    ];
    for (speed, key) in restrictions {
        if speed >= 0.0 {
            vel.rows.push(Row::number(key, speed, 0, "km/h"));
        }
    }
    sections.push(vel);

    // 4. Acceleration
    let mut accel = Section::new("panels.driver.accel_section");
    let baf = brake_acc_factor(driver, state.body.speed);
    accel.rows.push(Row::number(
        "panels.driver.acc_desired",
        driver.speeds.acceleration,
        2,
        "m/s²",
    ));
    accel.rows.push(Row::number(
        "panels.driver.acc_corrected",
        driver.speeds.acceleration * baf,
        2,
        "m/s²",
    ));
    accel.rows.push(Row::number(
        "panels.driver.acc_current",
        driver.train.acceleration,
        2,
        "m/s²",
    ));
    let slope = driver.train.gravity;
    let slope_glyph = if slope > 0.01 {
        "\\"
    } else if slope < -0.01 {
        "/"
    } else {
        "-"
    };
    accel.rows.push(Row::text(
        "panels.driver.acc_slope",
        format!("{} ({slope_glyph})", number(slope, 2, context.language)),
        "m/s²",
    ));
    let eim_eff = sim
        .vehicles()
        .fleet()
        .vehicle(driver.controlling)
        .map_or(0.0, |c| 100.4 * c.state.controllers.integrated.effective);
    accel.rows.push(Row::text(
        "panels.driver.diesel_pct",
        format!(
            "{}/{}/{:.0}",
            driver.power.diesel_percent, driver.power.diesel_percent_for_speed, eim_eff
        ),
        "%",
    ));
    sections.push(accel);

    // 5. AI brakes
    let mut brakes = Section::new("panels.driver.brakes_section");
    brakes.rows.push(Row::number(
        "panels.driver.highest_pressure",
        driver.train.brake_pressure,
        2,
        "bar",
    ));
    brakes.rows.push(Row::new(
        "panels.driver.all_released",
        Value::Flag(driver.train.ready),
        "",
    ));
    brakes.rows.push(Row::number(
        "panels.driver.acc_threshold",
        driver.braking.threshold,
        2,
        "m/s²",
    ));
    brakes.rows.push(Row::new(
        "panels.driver.brake_delays",
        Value::Pair(
            [driver.braking.table.first[0], driver.braking.table.quarter[0]],
            2,
        ),
        "m/s²",
    ));
    brakes.rows.push(Row::number(
        "panels.driver.virtual_brake",
        driver.braking.handle,
        2,
        "",
    ));
    let bt = &driver.braking.test;
    brakes.rows.push(Row::new(
        "panels.driver.brake_test_stage",
        Value::Integer(i64::from(bt.stage as u8)),
        "",
    ));
    brakes.rows.push(Row::number(
        "panels.driver.brake_test_applied",
        bt.brake_speed,
        0,
        "km/h",
    ));
    brakes.rows.push(Row::number(
        "panels.driver.brake_test_release",
        bt.release_speed,
        0,
        "km/h",
    ));
    brakes.rows.push(Row::number(
        "panels.driver.brake_test_finish",
        bt.final_speed,
        0,
        "km/h",
    ));
    sections.push(brakes);

    // 6. Driving flags
    let mut flags_sec = Section::new("panels.driver.flags_section");
    let names = active_flag_names(&driver.flags);
    flags_sec.rows.push(Row::text(
        "panels.driver.active_flags",
        if names.is_empty() {
            "-".to_owned()
        } else {
            names.join(", ")
        },
        "",
    ));
    sections.push(flags_sec);

    // 7. Scan table (what lies ahead)
    let mut scan = Section::new("panels.driver.scantable_section");
    // the original leaves the last one out, unless it is the only one
    let count = driver.table.points.len().min(MAX_SCAN_ROWS);
    let mut rows = Vec::with_capacity(count);
    for point in driver.table.points.iter().take(count) {
        if !point.flags.has(PointFlags::ENABLED) {
            continue;
        }
        let vel_text = if point.velocity == -1.0 {
            "-".to_owned()
        } else {
            format!("{:.0}", point.velocity.trunc())
        };
        let row_state =
            if point.flags.any(PointFlags::SIGNAL.with(PointFlags::TRACK_END)) && point.velocity == 0.0 {
                State::Fault
            } else if point
                .flags
                .any(PointFlags::SECTION_SPEED.with(PointFlags::SHUNT_SIGNAL))
            {
                State::Warning
            } else {
                State::Fine
            };
        rows.push(TableRow {
            cells: vec![
                format!("{:08x}", point_bits(point)),
                number(point.distance, 1, context.language),
                vel_text,
                source_name(sim, point.source),
            ],
            state: row_state,
            id: None,
        });
    }
    if rows.is_empty() {
        scan.notice = Some("panels.driver.scantable_empty");
    } else {
        scan.tables.push(Table {
            key: "panels.driver.scantable_section",
            columns: vec![
                "panels.driver.col_flags",
                "panels.driver.col_dist",
                "panels.driver.col_vel",
                "panels.driver.col_name",
            ],
            rows,
        });
    }
    sections.push(scan);

    Page {
        kind: PageKind::Driver,
        title_key: PageKind::Driver.title_key(),
        subtitle: vehicle_name,
        sections,
    }
}
