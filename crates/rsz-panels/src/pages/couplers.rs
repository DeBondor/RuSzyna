// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (update_section_coupler, render_section_coupler)
//! Nearest coupler state and live physical coupler parameter tuning.

use rsz_core::{End, VehicleId};
use rsz_dynamics::coupler::Stop;
use rsz_physics::couplers;
use rsz_physics::settings::CouplerModel;
use rsz_sim::Simulation;

use crate::model::{
    CommandItem, Context, ControlKind, CouplerField, Page, PageKind, PanelCommand, Row, Section, State, Value,
};
use crate::pages::{coupler_type_key, resolve_vehicle, word};
use crate::text::number;

/// Distance from the camera within which a coupler is picked \[m\] (`coupler_pick_radius`).
pub const COUPLER_PICK_RADIUS: f64 = 10.0;

/// The models of the couplers in the order of the choice.
pub const MODELS: [CouplerModel; 3] = [CouplerModel::Linear, CouplerModel::Marked, CouplerModel::All];

fn end_word(context: &Context, end: End) -> &'static str {
    word(
        context,
        match end {
            End::Front => "panels.common.front",
            End::Rear => "panels.common.rear",
        },
    )
}

fn pick_coupler(
    sim: &Simulation,
    context: &Context,
    selected: Option<VehicleId>,
) -> Option<(VehicleId, End)> {
    if let Some(camera) = context.camera_position
        && let Some(pick) = sim.nearest_coupler(camera, COUPLER_PICK_RADIUS)
    {
        return Some((pick.vehicle, pick.end));
    }
    let id = resolve_vehicle(sim, context, selected)?;
    Some((id, End::Front))
}

/// Builds the [`PageKind::Couplers`] page.
pub fn build(sim: &Simulation, context: &Context, selected: Option<VehicleId>, both_ends: bool) -> Page {
    let Some((id, end)) = pick_coupler(sim, context, selected) else {
        return Page::only_notice(
            PageKind::Couplers,
            "panels.coupler.state_section",
            "panels.coupler.none_nearby",
            None,
        );
    };
    let (Some(world_vehicle), Some(physics)) =
        (sim.vehicles().vehicle(id), sim.vehicles().fleet().vehicle(id))
    else {
        return Page::only_notice(
            PageKind::Couplers,
            "panels.coupler.state_section",
            "panels.coupler.none_nearby",
            None,
        );
    };

    let (def, state) = (physics.definition(), &physics.state);
    let coupler = &state.couplers[end];
    let neighbour = state.neighbours[end];
    let pair = &coupler.pair;
    let params = &coupler.parameters;
    let settings = sim.vehicles().fleet().settings();
    let end_label = end_word(context, end);

    let mut sections = Vec::new();

    // 1. State section
    let mut sec = Section::new("panels.coupler.state_section");
    let is_elsewhere = world_vehicle.is_replica();
    if is_elsewhere {
        // the forces and the stretch of it are zeros here
        sec.notice = Some("panels.common.elsewhere");
    }
    sec.rows.push(Row::text(
        "panels.coupler.vehicle_end",
        format!("{}, {end_label}", world_vehicle.name()),
        "",
    ));
    let kind = couplers::kind(def, coupler, end);
    sec.rows.push(Row::translated(
        "panels.coupler.type",
        coupler_type_key(kind),
        State::Fine,
    ));
    sec.rows.push(Row::new(
        "panels.coupler.adapter",
        Value::Flag(coupler.adapter.is_some()),
        "",
    ));
    let physical = sim.coupler_physical_at(id, end);
    sec.rows.push(Row::translated(
        "panels.coupler.model",
        if physical {
            "panels.coupler.model_physical"
        } else {
            "panels.coupler.model_legacy"
        },
        State::Fine,
    ));
    let setting_key = match settings.couplers {
        CouplerModel::Linear => "panels.coupler.setting_no",
        CouplerModel::Marked => "panels.coupler.setting_yes",
        CouplerModel::All => "panels.coupler.setting_all",
    };
    sec.rows.push(Row::translated(
        "panels.coupler.setting",
        setting_key,
        State::Fine,
    ));
    sec.rows.push(Row::new(
        "panels.coupler.vehicle_covered",
        Value::Flag(state.body.coupler_physics),
        "",
    ));
    sec.rows.push(Row::new(
        "panels.coupler.crash_damage",
        Value::Flag(settings.crash_damage),
        "",
    ));

    if let Some(nb) = neighbour {
        let nb_name = sim.vehicles().vehicle(nb.vehicle).map_or("?", |v| v.name());
        let nb_end = end_word(context, nb.end);
        sec.rows.push(Row::text(
            "panels.coupler.neighbour",
            format!("{nb_name} ({nb_end})"),
            "",
        ));
        sec.rows.push(Row::new(
            "panels.coupler.coupling_flags",
            Value::Integer(i64::from(coupler.couplings.0)),
            "",
        ));
        sec.rows.push(Row::number(
            "panels.coupler.gap",
            f64::from(nb.distance) * 1000.0,
            1,
            "mm",
        ));
    } else {
        sec.rows.push(Row::translated(
            "panels.coupler.neighbour",
            "panels.common.none",
            State::Fine,
        ));
    }

    sec.rows.push(Row::number(
        "panels.coupler.force",
        coupler.force / 1000.0,
        1,
        "kN",
    ));
    sec.rows.push(Row::text(
        "panels.coupler.draw_gear",
        format!(
            "{} mm, {} kN",
            number(pair.draw_gear.deflection * 1000.0, 1, context.language),
            number(pair.draw_gear.force / 1000.0, 1, context.language)
        ),
        "",
    ));
    sec.rows.push(Row::text(
        "panels.coupler.buffers",
        format!(
            "{} mm, {} kN",
            number(pair.buffers.deflection * 1000.0, 1, context.language),
            number(pair.buffers.force / 1000.0, 1, context.language)
        ),
        "",
    ));
    sec.rows.push(
        Row::number("panels.coupler.stretch", pair.elongation * 1000.0, 1, "mm").with_state(
            if pair.elongation > 0.001 {
                State::Warning
            } else {
                State::Fine
            },
        ),
    );
    let (stop_key, stop_state) = match pair.stop {
        Stop::None => ("panels.coupler.stop_none", State::Fine),
        Stop::DrawGear => ("panels.coupler.stop_draw_gear", State::Warning),
        Stop::Buffers => ("panels.coupler.stop_buffers", State::Warning),
    };
    sec.rows
        .push(Row::translated("panels.coupler.stop", stop_key, stop_state));
    sec.rows.push(
        Row::number(
            "panels.coupler.overloaded",
            f64::from(coupler.stretch_duration),
            1,
            "s",
        )
        .with_state(if coupler.stretch_duration > 0.0 {
            State::Warning
        } else {
            State::Fine
        }),
    );
    sec.rows.push(
        Row::new("panels.coupler.broken", Value::Flag(coupler.broken), "").with_state(if coupler.broken {
            State::Fault
        } else {
            State::Fine
        }),
    );
    if coupler.broken {
        sec.commands.push(CommandItem {
            key: "panels.coupler.cmd_repair",
            detail: None,
            kind: ControlKind::Button,
            command: PanelCommand::RepairCoupler { vehicle: id, end },
            enabled: true,
        });
    }
    sections.push(sec);

    // 2. Debug tuning parameters (matching driveruipanels.cpp::render_section_coupler)
    if context.debug_mode && !context.is_client && !is_elsewhere {
        let mut tuning = Section::new("panels.coupler.tuning_section");
        let model_idx = MODELS.iter().position(|model| *model == settings.couplers);
        tuning.commands.push(CommandItem {
            key: "panels.coupler.cmd_model",
            detail: None,
            kind: ControlKind::Choice {
                selected: model_idx.unwrap_or_default(),
                options: vec![
                    "panels.coupler.setting_no".to_owned(),
                    "panels.coupler.setting_yes".to_owned(),
                    "panels.coupler.setting_all".to_owned(),
                ],
            },
            command: PanelCommand::SetCouplerModel(settings.couplers),
            enabled: true,
        });
        tuning.commands.push(CommandItem {
            key: "panels.coupler.cmd_crash",
            detail: None,
            kind: ControlKind::Toggle {
                value: settings.crash_damage,
            },
            command: PanelCommand::SetCrashDamage(!settings.crash_damage),
            enabled: true,
        });
        tuning.commands.push(CommandItem {
            key: "panels.coupler.cmd_both_ends",
            detail: None,
            kind: ControlKind::Toggle { value: both_ends },
            command: PanelCommand::SetCouplerBothEnds(!both_ends),
            enabled: true,
        });

        let slider = |key: &'static str,
                      field: CouplerField,
                      value: f64,
                      min: f64,
                      max: f64,
                      decimals: u8,
                      unit: &'static str| CommandItem {
            key,
            detail: None,
            kind: ControlKind::Slider {
                value: value.clamp(min, max),
                min,
                max,
                decimals,
                logarithmic: false,
                unit,
            },
            command: PanelCommand::SetCouplerParameter {
                vehicle: id,
                end,
                field,
                value,
            },
            enabled: true,
        };

        tuning.commands.push(slider(
            "panels.coupler.cmd_slack",
            CouplerField::SlackMm,
            params.slack / 0.001,
            -100.0,
            300.0,
            1,
            "mm",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_damping",
            CouplerField::DampingKnSPerM,
            params.damping / 1000.0,
            0.0,
            1000.0,
            1,
            "kN·s/m",
        ));
        // Buffers
        tuning.commands.push(slider(
            "panels.coupler.cmd_buf_stiffness",
            CouplerField::BuffersStiffnessKnPerM,
            params.buffers.stiffness / 1000.0,
            100.0,
            50_000.0,
            0,
            "kN/m",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_buf_travel",
            CouplerField::BuffersTravelMm,
            params.buffers.travel / 0.001,
            5.0,
            300.0,
            0,
            "mm",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_buf_prog",
            CouplerField::BuffersProgression,
            params.buffers.progression,
            0.0,
            0.9,
            2,
            "",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_buf_unload",
            CouplerField::BuffersUnloading,
            params.buffers_unloading,
            0.05,
            1.0,
            2,
            "",
        ));
        tuning.rows.push(Row::number(
            "panels.coupler.buf_end_force",
            params.buffers.end_force() / 1000.0,
            0,
            "kN",
        ));
        // Draw gear
        tuning.commands.push(slider(
            "panels.coupler.cmd_dg_stiffness",
            CouplerField::DrawGearStiffnessKnPerM,
            params.draw_gear.stiffness / 1000.0,
            100.0,
            50_000.0,
            0,
            "kN/m",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_dg_travel",
            CouplerField::DrawGearTravelMm,
            params.draw_gear.travel / 0.001,
            5.0,
            300.0,
            0,
            "mm",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_dg_prog",
            CouplerField::DrawGearProgression,
            params.draw_gear.progression,
            0.0,
            0.9,
            2,
            "",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_dg_unload",
            CouplerField::DrawGearUnloading,
            params.draw_gear_unloading,
            0.05,
            1.0,
            2,
            "",
        ));
        tuning.rows.push(Row::number(
            "panels.coupler.dg_end_force",
            params.draw_gear.end_force() / 1000.0,
            0,
            "kN",
        ));
        // Link
        tuning.commands.push(CommandItem {
            key: "panels.coupler.cmd_breakable",
            detail: None,
            kind: ControlKind::Toggle {
                value: params.link.breakable,
            },
            command: PanelCommand::SetCouplerBreakable {
                vehicle: id,
                end,
                breakable: !params.link.breakable,
            },
            enabled: true,
        });
        let ultimate_kn = (params.link.ultimate / 1000.0).clamp(10.0, 5000.0);
        let yield_kn = (params.link.yield_force / 1000.0).clamp(10.0, 5000.0);
        let stretch_mm = if params.link.hardening > 0.0 && params.link.ultimate.is_finite() {
            ((params.link.ultimate - params.link.yield_force) / params.link.hardening / 0.001)
                .clamp(1.0, 200.0)
        } else {
            1.0
        };
        tuning.commands.push(slider(
            "panels.coupler.cmd_ultimate",
            CouplerField::LinkUltimateKn,
            ultimate_kn,
            10.0,
            5000.0,
            0,
            "kN",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_yield",
            CouplerField::LinkYieldKn,
            yield_kn,
            10.0,
            5000.0,
            0,
            "kN",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_stretch_break",
            CouplerField::LinkStretchToBreakMm,
            stretch_mm,
            1.0,
            200.0,
            1,
            "mm",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_link_stiffness",
            CouplerField::LinkStiffnessKnPerM,
            (params.link_stiffness / 1000.0).clamp(1000.0, 2_000_000.0),
            1000.0,
            2_000_000.0,
            0,
            "kN/m",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_crush_force",
            CouplerField::CrushForceKn,
            (params.crush_force / 1000.0).clamp(100.0, 10_000.0),
            100.0,
            10_000.0,
            0,
            "kN",
        ));
        tuning.commands.push(slider(
            "panels.coupler.cmd_restitution",
            CouplerField::SolidRestitution,
            params.solid_restitution,
            0.05,
            0.95,
            2,
            "",
        ));
        tuning.commands.push(CommandItem {
            key: "panels.coupler.cmd_reset_stretch",
            detail: None,
            kind: ControlKind::Button,
            command: PanelCommand::ResetCouplerStretch { vehicle: id, end },
            enabled: true,
        });
        sections.push(tuning);
    }

    Page {
        kind: PageKind::Couplers,
        title_key: PageKind::Couplers.title_key(),
        subtitle: Some(format!("{} ({end_label})", world_vehicle.name())),
        sections,
    }
}
