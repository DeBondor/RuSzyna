// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_scenario, render_section_scenario, update_section_camera, update_section_renderer)
//! Scenario environment, vehicle counts, weather/clock controls, camera and non-OpenGL renderer statistics.

use rsz_sim::Simulation;
use rsz_weather::clock::Season;
use rsz_weather::world::SkyName;

use crate::model::{
    CommandItem, Context, ControlKind, Page, PageKind, PanelCommand, Row, Section, State, Value,
};
use crate::pages::{compass_8, word};
use crate::text::number;

fn sky_key(sky: SkyName) -> &'static str {
    match sky {
        SkyName::Clear => "panels.sky.clear",
        SkyName::Scattered => "panels.sky.scattered",
        SkyName::Broken => "panels.sky.broken",
        SkyName::Overcast => "panels.sky.overcast",
        SkyName::Rain => "panels.sky.rain",
        SkyName::Snow => "panels.sky.snow",
    }
}

fn season_key(season: Season) -> &'static str {
    match season {
        Season::Winter => "panels.season.winter",
        Season::Spring => "panels.season.spring",
        Season::Summer => "panels.season.summer",
        Season::Autumn => "panels.season.autumn",
    }
}

/// Builds the [`PageKind::Scenario`] page.
pub fn build(sim: &Simulation, context: &Context) -> Page {
    let mut sections = Vec::new();
    let world = sim.sky().world();
    let view = world.view();
    let told = world.told();
    let (active, enabled) = sim.vehicle_counts();

    // 1. Simulation summary
    let mut sim_sec = Section::new("panels.scenario.sim_section");
    sim_sec.rows.push(Row::new(
        "panels.scenario.vehicles_active",
        Value::Pair([active as f64, enabled as f64], 0),
        "",
    ));
    if let Some(r) = context.renderer {
        for (key, time) in [
            ("panels.scenario.time_dynamics", r.sim_dynamics_ms),
            ("panels.scenario.time_ai", r.sim_ai_ms),
            ("panels.scenario.time_events", r.sim_events_ms),
            ("panels.scenario.time_total", r.sim_total_ms),
        ] {
            let row = |ms: f32| Row::number(key, f64::from(ms), 2, "ms");
            sim_sec.rows.extend(time.map(row));
        }
    }
    sections.push(sim_sec);

    // 2. Environment & scenario sliders
    let mut env = Section::new("panels.scenario.env_section");
    env.rows.push(Row::number(
        "panels.scenario.light_level",
        f64::from(world.light().level),
        3,
        "",
    ));
    env.rows.push(Row::number(
        "panels.scenario.sun_angle",
        f64::from(view.sun.height),
        2,
        "°",
    ));
    let wind_vec = world.around().wind;
    let wind_speed = f64::from(wind_vec.x).hypot(f64::from(wind_vec.y));
    // Wind vector points TO (x west, z north); meteorological azimuth is FROM, 0 = N, 90 = E.
    let wind_az = if wind_speed > 1e-4 {
        (f64::from(wind_vec.x).atan2(-f64::from(wind_vec.y)).to_degrees()).rem_euclid(360.0)
    } else {
        0.0
    };
    env.rows.push(Row::text(
        "panels.scenario.wind",
        format!(
            "{wind_az:.0}° {}, {} m/s",
            compass_8(wind_az),
            number(wind_speed, 1, context.language)
        ),
        "",
    ));
    env.rows.push(Row::number(
        "panels.scenario.temperature",
        f64::from(world.temperature()),
        1,
        "°C",
    ));
    env.rows.push(Row::text(
        "panels.scenario.overcast",
        format!(
            "{} ({})",
            number(world.overcast().into(), 2, context.language),
            word(context, sky_key(told.sky))
        ),
        "",
    ));
    env.rows.push(Row::number(
        "panels.scenario.fog_range",
        f64::from(world.fog_range()),
        0,
        "m",
    ));
    env.rows.push(Row::new(
        "panels.scenario.day_of_year",
        Value::Integer(i64::from(told.year_day)),
        "",
    ));
    env.rows.push(Row::translated(
        "panels.scenario.season",
        season_key(told.season),
        State::Fine,
    ));
    env.rows.push(Row::text(
        "panels.scenario.time_of_day",
        format!(
            "{:02}:{:02} ({})",
            told.hour,
            told.minute,
            word(
                context,
                if told.day {
                    "panels.common.day"
                } else {
                    "panels.common.night"
                }
            )
        ),
        "",
    ));

    let editable = !context.is_client;
    if !editable {
        env.notice = Some("panels.common.client_readonly");
    }
    env.commands.push(CommandItem {
        key: "panels.scenario.cmd_fog",
        detail: None,
        kind: ControlKind::Slider {
            value: f64::from(world.fog_range()),
            min: 10.0,
            max: 25_000.0,
            decimals: 0,
            logarithmic: true,
            unit: "m",
        },
        command: PanelCommand::SetFogRange(world.fog_range()),
        enabled: editable,
    });
    env.commands.push(CommandItem {
        key: "panels.scenario.cmd_temp",
        detail: None,
        kind: ControlKind::Slider {
            value: f64::from(world.temperature()),
            min: -35.0,
            max: 40.0,
            decimals: 1,
            logarithmic: false,
            unit: "°C",
        },
        command: PanelCommand::SetAirTemperature(world.temperature()),
        enabled: editable,
    });
    env.commands.push(CommandItem {
        key: "panels.scenario.cmd_overcast",
        detail: None,
        kind: ControlKind::Slider {
            value: f64::from(world.overcast()),
            min: 0.0,
            max: 2.0,
            decimals: 2,
            logarithmic: false,
            unit: "",
        },
        command: PanelCommand::SetOvercast(world.overcast()),
        enabled: editable,
    });
    env.commands.push(CommandItem {
        key: "panels.scenario.cmd_day",
        detail: None,
        kind: ControlKind::Slider {
            value: f64::from(told.year_day),
            min: 1.0,
            max: 365.0,
            decimals: 0,
            logarithmic: false,
            unit: "",
        },
        command: PanelCommand::SetDayOfYear(told.year_day),
        enabled: editable,
    });
    if context.debug_mode {
        let minutes = u16::from(told.hour) * 60 + u16::from(told.minute);
        env.commands.push(CommandItem {
            key: "panels.scenario.cmd_time",
            detail: None,
            kind: ControlKind::Slider {
                value: f64::from(minutes),
                min: 0.0,
                max: 1439.0,
                decimals: 0,
                logarithmic: false,
                unit: "min",
            },
            command: PanelCommand::SetTimeOfDay(minutes),
            enabled: editable,
        });
    }
    sections.push(env);

    // 3. Camera (when provided by the app)
    if let Some(pos) = context.camera_position {
        let mut cam = Section::new("panels.scenario.camera_section");
        cam.rows.push(Row::new(
            "panels.scenario.camera_pos",
            Value::Vec3(pos.to_array(), 2),
            "m",
        ));
        if let Some(yaw) = context.camera_yaw {
            // north is along z and east against x; the original counts its angle from the south; + 0.0 takes the sign from a zero
            let azimuth = (-yaw.to_degrees()).round().rem_euclid(360.0) + 0.0;
            cam.rows.push(Row::text(
                "panels.scenario.camera_azimuth",
                format!("{azimuth:.0}° {}", compass_8(azimuth)),
                "",
            ));
        }
        sections.push(cam);
    }

    // 4. Non-OpenGL renderer statistics (when provided by the app)
    if let Some(r) = context.renderer {
        let mut ren = Section::new("panels.scenario.renderer_section");
        ren.rows
            .push(Row::number("panels.scenario.fov", f64::from(r.fov_deg), 1, "°"));
        ren.rows.push(Row::number(
            "panels.scenario.draw_range",
            f64::from(r.draw_range_m),
            0,
            "m",
        ));
        ren.rows
            .push(Row::number("panels.scenario.fps", f64::from(r.fps), 0, ""));
        ren.rows
            .push(Row::new("panels.scenario.vsync", Value::Flag(r.vsync), ""));
        if r.slow_motion > 0 {
            ren.rows.push(Row::new(
                "panels.scenario.slow_motion",
                Value::Integer(i64::from(r.slow_motion)),
                "",
            ));
        }
        let threads = |count: usize| Row::new("panels.scenario.threads", Value::Integer(count as i64), "");
        ren.rows.extend(r.threads.map(threads));
        sections.push(ren);
    }

    Page {
        kind: PageKind::Scenario,
        title_key: PageKind::Scenario.title_key(),
        subtitle: Some(sim.content().scenery.clone()),
        sections,
    }
}
