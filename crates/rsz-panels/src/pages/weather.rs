// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/weatherphysics.cpp
//! Weather acting on the train: physics.weather switches & sliders, open-air railhead & wire ice, and per-vehicle effects.

use rsz_core::VehicleId;
use rsz_dynamics::weather::{self, NUMBERS, SWITCHES};
use rsz_physics::body::resistance::weather_drag_force;
use rsz_sim::Simulation;
use rsz_weather::snow::IceKind;

use crate::model::{
    CommandItem, Context, ControlKind, Page, PageKind, PanelCommand, RailheadField, Row, Section, State,
};
use crate::pages::resolve_vehicle;
use crate::text::weather_physics_key;

/// Reference span length for wind-sway preview \[m\] (`widgets/weatherphysics.cpp:89`).
const REFERENCE_SPAN_M: f64 = 65.0;

/// Builds the [`PageKind::WeatherPhysics`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>) -> Page {
    let mut sections = Vec::new();
    let wp = sim.vehicles().fleet().settings().weather;
    let world = sim.sky().world();
    let is_guest = context.is_client;

    // 1. Settings (physics.weather in eu07.ini)
    let mut settings_sec = Section::new("panels.wp.settings_section");
    if is_guest {
        settings_sec.notice = Some("panels.common.client_readonly");
    }
    for sw in SWITCHES {
        let value = (sw.get)(&wp);
        settings_sec.commands.push(CommandItem {
            key: weather_physics_key(sw.key),
            detail: Some(sw.key.to_owned()),
            kind: ControlKind::Toggle { value },
            command: PanelCommand::SetWeatherPhysicsSwitch {
                key: sw.key.to_owned(),
                value: !value,
            },
            enabled: !is_guest,
        });
    }
    for num in NUMBERS {
        let value = (num.get)(&wp);
        settings_sec.commands.push(CommandItem {
            key: weather_physics_key(num.key),
            detail: Some(num.key.to_owned()),
            kind: ControlKind::Slider {
                value: f64::from(value),
                min: f64::from(num.minimum),
                max: f64::from(num.maximum),
                decimals: num.decimals as u8,
                logarithmic: false,
                unit: match num.key {
                    "physics.weather.passrecovery" | "physics.weather.breaktime" => "s",
                    "physics.weather.wiretension" => "N",
                    "physics.weather.wirediameter" => "m",
                    _ => "",
                },
            },
            command: PanelCommand::SetWeatherPhysicsNumber {
                key: num.key.to_owned(),
                value,
            },
            enabled: !is_guest,
        });
    }
    settings_sec.commands.push(CommandItem {
        key: "panels.wp.defaults",
        detail: None,
        kind: ControlKind::Button,
        command: PanelCommand::ResetWeatherPhysicsDefaults,
        enabled: !is_guest,
    });
    sections.push(settings_sec);

    // 2. Rails in the open
    let mut rails_sec = Section::new("panels.wp.rails_section");
    let rails = world.railhead();
    let snow = world.snow();
    let rail_sliders = [
        ("panels.wp.rail_water", RailheadField::Water, rails.water),
        ("panels.wp.rail_dirt", RailheadField::Dirt, rails.dirt),
        ("panels.wp.rail_ice", RailheadField::Ice, rails.ice),
        ("panels.wp.rail_leaves", RailheadField::Leaves, rails.leaves),
    ];
    for (key, field, value) in rail_sliders {
        rails_sec.rows.push(Row::number(key, f64::from(value), 2, ""));
        rails_sec.commands.push(CommandItem {
            key,
            detail: None,
            kind: ControlKind::Slider {
                value: f64::from(value),
                min: 0.0,
                max: 1.0,
                decimals: 2,
                logarithmic: false,
                unit: "",
            },
            command: PanelCommand::SetRailhead { field, value },
            // rsz-weather does not expose direct Railhead mutation yet
            enabled: false,
        });
    }
    rails_sec.commands.push(CommandItem {
        key: "panels.wp.time_scale",
        detail: None,
        kind: ControlKind::Slider {
            value: f64::from(snow.time_scale),
            min: 1.0,
            max: 600.0,
            decimals: 0,
            logarithmic: true,
            unit: "x",
        },
        command: PanelCommand::SetSnowTimeScale(snow.time_scale),
        enabled: !is_guest,
    });

    let adhesion = weather::adhesion_factor(&wp, rails, 0.0, None);
    let ai_friction = f64::from(world.friction(&wp));
    rails_sec.rows.push(
        Row::number("panels.wp.adhesion_uncleaned", adhesion * 100.0, 0, "%").with_state(if adhesion < 0.4 {
            State::Fault
        } else if adhesion < 0.75 {
            State::Warning
        } else {
            State::Fine
        }),
    );
    rails_sec
        .rows
        .push(Row::number("panels.wp.ai_friction", ai_friction * 100.0, 0, "%"));

    let wire_ice_total = f64::from(snow.wire_ice_total());
    rails_sec.rows.push(
        Row::number("panels.wp.wire_ice_total", wire_ice_total * 1000.0, 1, "mm").with_state(
            if wire_ice_total > 0.002 {
                State::Warning
            } else {
                State::Fine
            },
        ),
    );
    rails_sec.rows.push(Row::number(
        "panels.wp.wire_ice_glaze",
        f64::from(snow.wire_ice_of(IceKind::Glaze)) * 1000.0,
        1,
        "mm",
    ));
    rails_sec.rows.push(Row::number(
        "panels.wp.wire_ice_rime_hard",
        f64::from(snow.wire_ice_of(IceKind::RimeHard)) * 1000.0,
        1,
        "mm",
    ));
    rails_sec.rows.push(Row::number(
        "panels.wp.wire_ice_rime_soft",
        f64::from(snow.wire_ice_of(IceKind::RimeSoft)) * 1000.0,
        1,
        "mm",
    ));
    rails_sec.rows.push(Row::number(
        "panels.wp.wire_ice_wet_snow",
        f64::from(snow.wire_ice_of(IceKind::WetSnow)) * 1000.0,
        1,
        "mm",
    ));

    let wind = world.around().wind;
    let across = f64::from(wind.x).hypot(f64::from(wind.y));
    let density = if wp.air_density {
        weather::air_density(f64::from(world.temperature()))
    } else {
        1.0
    };
    let sway = if wp.enabled && wp.wire_wind {
        weather::wire_sway(&wp, REFERENCE_SPAN_M, across, wire_ice_total, density)
    } else {
        0.0
    };
    rails_sec
        .rows
        .push(Row::number("panels.wp.wind_across_span", across, 1, "m/s"));
    rails_sec
        .rows
        .push(
            Row::number("panels.wp.wire_sway_65m", sway, 2, "m").with_state(if sway.abs() > 0.4 {
                State::Warning
            } else {
                State::Fine
            }),
        );
    sections.push(rails_sec);

    // 3. Vehicle driven
    let mut veh_sec = Section::new("panels.wp.vehicle_section");
    let vehicle = resolve_vehicle(sim, context, selected);
    if vehicle.is_some_and(|id| sim.vehicles().vehicle(id).is_some_and(|known| known.is_replica())) {
        veh_sec.notice = Some("panels.common.elsewhere");
    } else if let Some(id) = vehicle
        && let (Some(world_vehicle), Some(physics)) =
            (sim.vehicles().vehicle(id), sim.vehicles().fleet().vehicle(id))
    {
        let state = &physics.state;
        let rw = &state.body.weather;
        let track = &state.body.track;
        veh_sec
            .rows
            .push(Row::text("panels.vehicle.name", world_vehicle.name(), ""));
        if track.friction_dry > 0.0 {
            let ratio = track.friction / track.friction_dry;
            veh_sec.rows.push(
                Row::number("panels.wp.vehicle_adhesion", ratio * 100.0, 0, "%").with_state(if ratio < 0.4 {
                    State::Fault
                } else if ratio < 0.75 {
                    State::Warning
                } else {
                    State::Fine
                }),
            );
        }
        veh_sec
            .rows
            .push(Row::number("panels.wp.vehicle_rain", rw.rain, 2, ""));
        veh_sec
            .rows
            .push(Row::number("panels.wp.vehicle_snow", rw.snow, 2, ""));
        veh_sec
            .rows
            .push(Row::number("panels.wp.vehicle_temp", rw.temperature, 1, "°C"));
        veh_sec.rows.push(Row::number(
            "panels.wp.vehicle_wind_front",
            -rw.wind_along,
            1,
            "m/s",
        ));
        veh_sec.rows.push(Row::number(
            "panels.wp.vehicle_wind_across",
            rw.wind_across,
            1,
            "m/s",
        ));
        veh_sec.rows.push(Row::number(
            "panels.wp.vehicle_air_density",
            rw.air_density * 100.0,
            0,
            "%",
        ));
        let drag_kn = weather_drag_force(state, sim.vehicles().fleet().settings()) * 0.001;
        veh_sec
            .rows
            .push(Row::number("panels.wp.vehicle_drag", drag_kn, 2, "kN"));
        let bw = &state.body.brake_weather;
        let bf = state.air.brakes.distributor.base().weather_factor;
        veh_sec
            .rows
            .push(Row::number("panels.wp.vehicle_brake_water", bw.water, 2, ""));
        veh_sec
            .rows
            .push(Row::number("panels.wp.vehicle_brake_ice", bw.ice, 2, ""));
        veh_sec.rows.push(
            Row::number("panels.wp.vehicle_brake_friction", bf * 100.0, 0, "%").with_state(if bf < 0.7 {
                State::Warning
            } else {
                State::Fine
            }),
        );
        for (idx, contact) in world_vehicle.state.contacts.iter().enumerate() {
            if contact.arc > 0.0 {
                veh_sec.rows.push(
                    Row::number("panels.wp.vehicle_arc", f64::from(contact.arc) * 100.0, 0, "%")
                        .with_label(format!("#{}", idx + 1))
                        .with_state(State::Warning),
                );
            }
        }
    } else {
        veh_sec.notice = Some("panels.common.no_vehicle");
    }
    sections.push(veh_sec);

    Page {
        kind: PageKind::WeatherPhysics,
        title_key: PageKind::WeatherPhysics.title_key(),
        subtitle: None,
        sections,
    }
}
