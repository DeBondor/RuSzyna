// SPDX-License-Identifier: MPL-2.0
//! Applying [`crate::PanelCommand`] actions to [`crate::Panels`] and to the world, by the rights of the player.
//!
//! What changes the world goes the way the same thing goes elsewhere in the game: as an [`Action`], which a session carries to whoever has
//! to know of it, or as the rules of the drive. A guest of a session changes nothing from here.

use rsz_core::{End, PlayerId, VehicleId};
use rsz_dynamics::coupler::EndParameters;
use rsz_dynamics::weather::Settings as WeatherPhysics;
use rsz_sim::action::Right;
use rsz_sim::{Action, Refusal, Rules, Simulation, Tending};
use rsz_weather::{Command as WeatherCommand, Date, RailPart};

use crate::Panels;
use crate::model::{CellField, CommandOutcome, Context, CouplerField, PanelCommand, RailheadField};
use crate::pages::clamp_search;

fn apply_coupler_field(
    params: &mut rsz_dynamics::coupler::EndParameters,
    field: CouplerField,
    value: f64,
) -> bool {
    if !value.is_finite() {
        return false;
    }
    match field {
        CouplerField::SlackMm => params.slack = value.clamp(-100.0, 300.0) * 0.001,
        CouplerField::DampingKnSPerM => params.damping = value.clamp(0.0, 1000.0) * 1000.0,
        CouplerField::BuffersStiffnessKnPerM => {
            params.buffers.stiffness = value.clamp(100.0, 50_000.0) * 1000.0;
        }
        CouplerField::BuffersTravelMm => {
            params.buffers.travel = value.clamp(5.0, 300.0) * 0.001;
        }
        CouplerField::BuffersProgression => {
            params.buffers.progression = value.clamp(0.0, 0.9);
        }
        CouplerField::BuffersUnloading => {
            params.buffers_unloading = value.clamp(0.05, 1.0);
        }
        CouplerField::DrawGearStiffnessKnPerM => {
            params.draw_gear.stiffness = value.clamp(100.0, 50_000.0) * 1000.0;
        }
        CouplerField::DrawGearTravelMm => {
            params.draw_gear.travel = value.clamp(5.0, 300.0) * 0.001;
        }
        CouplerField::DrawGearProgression => {
            params.draw_gear.progression = value.clamp(0.0, 0.9);
        }
        CouplerField::DrawGearUnloading => {
            params.draw_gear_unloading = value.clamp(0.05, 1.0);
        }
        CouplerField::LinkUltimateKn => {
            params.link.ultimate = value.clamp(10.0, 5000.0) * 1000.0;
            params.link.yield_force = params.link.yield_force.min(params.link.ultimate);
        }
        CouplerField::LinkYieldKn => {
            params.link.yield_force = (value.clamp(10.0, 5000.0) * 1000.0).min(params.link.ultimate);
        }
        CouplerField::LinkStretchToBreakMm => {
            let stretch_m = value.clamp(1.0, 200.0) * 0.001;
            params.link.hardening = ((params.link.ultimate - params.link.yield_force) / stretch_m).max(1.0);
        }
        CouplerField::LinkStiffnessKnPerM => {
            params.link_stiffness = value.clamp(1000.0, 2_000_000.0) * 1000.0;
        }
        CouplerField::CrushForceKn => {
            params.crush_force = value.clamp(100.0, 10_000.0) * 1000.0;
        }
        CouplerField::SolidRestitution => {
            params.solid_restitution = value.clamp(0.05, 0.95);
        }
    }
    true
}

/// The world a panel works on. A game with a session gives its own, so that the others hear of what is done.
pub trait Hands {
    /// The simulation, to look at and for what only this machine has.
    fn simulation(&mut self) -> &mut Simulation;

    /// Does what the player orders without being there. Only their right counts.
    fn order(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal>;

    /// Other rules for the drive which runs.
    fn rule(&mut self, rules: Rules) -> Result<(), Refusal>;
}

impl Hands for Simulation {
    fn simulation(&mut self) -> &mut Simulation {
        self
    }

    fn order(&mut self, player: PlayerId, action: &Action) -> Result<(), Refusal> {
        self.act_from_afar(player, action)
    }

    fn rule(&mut self, rules: Rules) -> Result<(), Refusal> {
        self.set_rules(rules);
        Ok(())
    }
}

impl PanelCommand {
    /// The right this needs. None: it changes only what the panels show, and everybody may.
    pub fn right(&self) -> Option<Right> {
        match self {
            Self::RepairConsist(_)
            | Self::RepairCoupler { .. }
            | Self::ResetPosition(_)
            | Self::FillMainReservoir(_)
            | Self::RefuelGenset(_)
            | Self::RuptureBrakePipe(_)
            | Self::ConsistReleaser { .. }
            | Self::ShiftConsist { .. } => Some(Right::Spawn),
            // as the events of the scenery which write into the cells
            Self::RadioStop(_) | Self::ApplyCellEdit => Some(Right::Events),
            Self::SetCouplerModel(_)
            | Self::SetCrashDamage(_)
            | Self::SetCouplerParameter { .. }
            | Self::SetCouplerBreakable { .. }
            | Self::ResetCouplerStretch { .. }
            | Self::SetWeatherPhysicsSwitch { .. }
            | Self::SetWeatherPhysicsNumber { .. }
            | Self::ResetWeatherPhysicsDefaults => Some(Right::Instruct),
            Self::SetSnowTimeScale(_)
            | Self::SetRailhead { .. }
            | Self::SetFogRange(_)
            | Self::SetAirTemperature(_)
            | Self::SetOvercast(_) => Some(Right::Weather),
            Self::SetDayOfYear(_) | Self::SetTimeOfDay(_) => Some(Right::Time),
            Self::SelectVehicle(_)
            | Self::FollowPlayer
            | Self::SetVehicleListAll(_)
            | Self::SetDebugTraction(_)
            | Self::SetCouplerBothEnds(_)
            | Self::SetEventSearch(_)
            | Self::SetEventActiveVehicleOnly(_)
            | Self::SetCellSearch(_)
            | Self::SetCellSearchInTexts(_)
            | Self::SelectCell(_)
            | Self::SetCellEditFlag { .. }
            | Self::SetCellEditText(_)
            | Self::SetCellEditValue { .. }
            | Self::SetCellAddMode(_)
            | Self::ReloadSelectedCell
            | Self::LogAllCells
            | Self::SelectTimer(_)
            | Self::SetTimerRange(_)
            | Self::SetAccRange(_)
            | Self::SetJerkRange(_) => None,
        }
    }

    /// Why a player may not do this. A guest may change nothing, whatever role they have in the session.
    pub fn refusal(
        &self,
        simulation: &Simulation,
        player: PlayerId,
        context: &Context,
    ) -> Option<CommandOutcome> {
        let right = self.right()?;
        if context.is_client || simulation.is_guest() {
            Some(CommandOutcome::NotAllowed)
        } else if simulation.has_right(player, right) {
            None
        } else {
            Some(CommandOutcome::Refused(Refusal::NotAllowed))
        }
    }

    /// The same with another number, for a slider or a field for one.
    pub fn with_number(&self, number: f64) -> Self {
        let mut new = self.clone();
        match &mut new {
            Self::SetCouplerParameter { value, .. } | Self::SetCellEditValue { value, .. } => *value = number,
            Self::SetWeatherPhysicsNumber { value, .. }
            | Self::SetRailhead { value, .. }
            | Self::SetSnowTimeScale(value)
            | Self::SetFogRange(value)
            | Self::SetAirTemperature(value)
            | Self::SetOvercast(value)
            | Self::SetTimerRange(value)
            | Self::SetAccRange(value)
            | Self::SetJerkRange(value) => *value = number as f32,
            Self::SetDayOfYear(value) | Self::SetTimeOfDay(value) => *value = number.round() as u16,
            _ => {}
        }
        new
    }

    /// The same with another text, for a field of text.
    pub fn with_text(&self, words: &str) -> Self {
        let mut new = self.clone();
        match &mut new {
            Self::SetEventSearch(text) | Self::SetCellSearch(text) | Self::SetCellEditText(text) => {
                words.clone_into(text);
            }
            _ => {}
        }
        new
    }

    /// The same with another one of several, for a choice: by the number of the option.
    pub fn with_choice(&self, number: usize) -> Self {
        match self {
            Self::SetCouplerModel(was) => {
                let models = crate::pages::couplers::MODELS;
                Self::SetCouplerModel(models.get(number).copied().unwrap_or(*was))
            }
            Self::SelectTimer(_) => Self::SelectTimer(number),
            _ => self.clone(),
        }
    }
}

fn outcome(done: Result<(), Refusal>) -> CommandOutcome {
    match done {
        Ok(()) => CommandOutcome::Applied,
        Err(refusal) => CommandOutcome::Refused(refusal),
    }
}

fn act(hands: &mut impl Hands, player: PlayerId, action: &Action) -> CommandOutcome {
    outcome(hands.order(player, action))
}

fn tend(hands: &mut impl Hands, player: PlayerId, vehicle: VehicleId, what: Tending) -> CommandOutcome {
    act(hands, player, &Action::Tend { vehicle, what })
}

fn weather(hands: &mut impl Hands, player: PlayerId, command: WeatherCommand) -> CommandOutcome {
    act(hands, player, &Action::Weather(Box::new(command)))
}

/// The rules with something changed. A `change` which returns false knows nothing of the kind.
fn rule(hands: &mut impl Hands, change: impl FnOnce(&mut Rules) -> bool) -> CommandOutcome {
    let mut rules = hands.simulation().rules().clone();
    if change(&mut rules) {
        outcome(hands.rule(rules))
    } else {
        CommandOutcome::NoChange
    }
}

/// Other settings of the weather in the physics, and what the weather itself has to know of them: the leaves, and the ice on the wires.
fn weather_physics(
    hands: &mut impl Hands,
    player: PlayerId,
    change: impl FnOnce(&mut WeatherPhysics) -> bool,
) -> CommandOutcome {
    let done = rule(hands, |rules| change(&mut rules.physics.weather));
    if done != CommandOutcome::Applied {
        return done;
    }
    let settings = hands.simulation().rules().physics.weather;
    let command = WeatherCommand::Physics {
        leaves: settings.leaves.clamp(0.0, 2.0),
        wire_ice: [
            settings.glaze,
            settings.rime_hard,
            settings.rime_soft,
            settings.wet_snow,
        ],
    };
    weather(hands, player, command)
}

/// The parameters of a coupler with something changed.
fn coupler(
    hands: &mut impl Hands,
    at: (VehicleId, End),
    both_ends: bool,
    change: impl FnOnce(&mut EndParameters) -> bool,
) -> CommandOutcome {
    let (vehicle, end) = at;
    let simulation = hands.simulation();
    let Some(body) = simulation.vehicles().fleet().vehicle(vehicle) else {
        return CommandOutcome::Refused(Refusal::NoSuchThing);
    };
    let mut parameters = body.state.couplers[end].parameters;
    if !change(&mut parameters) {
        return CommandOutcome::NoChange;
    }
    if simulation.set_coupler_parameters(vehicle, end, parameters, both_ends) {
        CommandOutcome::Applied
    } else {
        CommandOutcome::Refused(Refusal::Elsewhere)
    }
}

fn apply_cell(panels: &Panels, simulation: &mut Simulation) -> CommandOutcome {
    let cells = &panels.cells;
    let Some(cell) = cells.selected else {
        return CommandOutcome::NoChange;
    };
    let text = cells.set_text.then_some(cells.edit_text.as_str());
    let values = [
        cells.set_value1.then_some(cells.edit_values[0]),
        cells.set_value2.then_some(cells.edit_values[1]),
    ];
    if text.is_none() && values == [None; 2] {
        return CommandOutcome::NoChange;
    }
    if simulation.update_cell(cell, text, values, cells.add_mode) {
        CommandOutcome::Applied
    } else {
        CommandOutcome::NoChange
    }
}

/// Executes one [`PanelCommand`].
pub(crate) fn apply(
    panels: &mut Panels,
    hands: &mut impl Hands,
    player: PlayerId,
    context: &Context,
    command: &PanelCommand,
) -> CommandOutcome {
    if let Some(refused) = command.refusal(hands.simulation(), player, context) {
        return refused;
    }
    let both_ends = panels.coupler_both_ends;
    match command {
        PanelCommand::SelectVehicle(id) => panels.select_vehicle(Some(*id)),
        PanelCommand::FollowPlayer => panels.select_vehicle(None),
        PanelCommand::SetVehicleListAll(show_all) => panels.vehicle_list_all = *show_all,
        PanelCommand::RepairConsist(vehicle) => return act(hands, player, &Action::Repair(*vehicle)),
        PanelCommand::RepairCoupler { vehicle, end } => {
            let (vehicle, end) = (*vehicle, *end);
            return act(hands, player, &Action::RepairCoupler { vehicle, end });
        }
        PanelCommand::RadioStop(vehicle) => {
            let known = hands.simulation().vehicles().vehicle(*vehicle);
            let Some(place) = known.map(|known| known.state.frame.position) else {
                return CommandOutcome::Refused(Refusal::NoSuchThing);
            };
            return act(hands, player, &Action::RadioStop(place));
        }
        PanelCommand::ResetPosition(vehicle) => return tend(hands, player, *vehicle, Tending::ToStart),
        PanelCommand::FillMainReservoir(vehicle) => {
            return tend(hands, player, *vehicle, Tending::FillReservoir);
        }
        PanelCommand::RefuelGenset(vehicle) => return tend(hands, player, *vehicle, Tending::Refuel),
        PanelCommand::RuptureBrakePipe(vehicle) => return tend(hands, player, *vehicle, Tending::BreakPipe),
        PanelCommand::ConsistReleaser { vehicle, pull } => {
            return tend(hands, player, *vehicle, Tending::Releasers(*pull));
        }
        PanelCommand::ShiftConsist { vehicle, metres } => {
            return tend(hands, player, *vehicle, Tending::Shift(*metres));
        }
        PanelCommand::SetDebugTraction(on) => panels.debug_traction = *on,
        PanelCommand::SetCouplerModel(model) => {
            return rule(hands, |rules| {
                rules.physics.couplers = *model;
                true
            });
        }
        PanelCommand::SetCrashDamage(on) => {
            return rule(hands, |rules| {
                rules.physics.crash_damage = *on;
                true
            });
        }
        PanelCommand::SetCouplerBothEnds(both) => panels.coupler_both_ends = *both,
        PanelCommand::SetCouplerParameter {
            vehicle,
            end,
            field,
            value,
        } => {
            return coupler(hands, (*vehicle, *end), both_ends, |parameters| {
                apply_coupler_field(parameters, *field, *value)
            });
        }
        PanelCommand::SetCouplerBreakable {
            vehicle,
            end,
            breakable,
        } => {
            return coupler(hands, (*vehicle, *end), both_ends, |parameters| {
                parameters.link.breakable = *breakable;
                true
            });
        }
        PanelCommand::ResetCouplerStretch { vehicle, end } => {
            let simulation = hands.simulation();
            return if simulation.reset_coupler_stretch(*vehicle, *end, both_ends) {
                CommandOutcome::Applied
            } else {
                CommandOutcome::Refused(Refusal::Elsewhere)
            };
        }
        PanelCommand::SetWeatherPhysicsSwitch { key, value } => {
            return weather_physics(hands, player, |settings| settings.set_switch(key, *value));
        }
        PanelCommand::SetWeatherPhysicsNumber { key, value } => {
            return weather_physics(hands, player, |settings| settings.set_number(key, *value));
        }
        PanelCommand::ResetWeatherPhysicsDefaults => {
            return weather_physics(hands, player, |settings| {
                *settings = WeatherPhysics::default();
                true
            });
        }
        PanelCommand::SetSnowTimeScale(scale) => {
            return weather(hands, player, WeatherCommand::SnowSpeed(*scale));
        }
        PanelCommand::SetRailhead { field, value } => {
            let part = match field {
                RailheadField::Water => RailPart::Water,
                RailheadField::Dirt => RailPart::Dirt,
                RailheadField::Ice => RailPart::Ice,
                RailheadField::Leaves => RailPart::Leaves,
            };
            let share = *value;
            return weather(hands, player, WeatherCommand::Railhead { part, share });
        }
        PanelCommand::SetEventSearch(text) => panels.event_filter.search = clamp_search(text),
        PanelCommand::SetEventActiveVehicleOnly(only) => panels.event_filter.active_vehicle_only = *only,
        PanelCommand::SetCellSearch(text) => panels.cells.search = clamp_search(text),
        PanelCommand::SetCellSearchInTexts(in_texts) => panels.cells.search_in_texts = *in_texts,
        PanelCommand::SelectCell(cell) => panels.cells.select(hands.simulation(), *cell),
        PanelCommand::SetCellEditFlag { field, enabled } => match field {
            CellField::Text => panels.cells.set_text = *enabled,
            CellField::Value1 => panels.cells.set_value1 = *enabled,
            CellField::Value2 => panels.cells.set_value2 = *enabled,
        },
        PanelCommand::SetCellEditText(text) => panels.cells.edit_text = clamp_search(text),
        PanelCommand::SetCellEditValue { index, value } => {
            let place = panels.cells.edit_values.get_mut(usize::from(*index));
            let Some(place) = place.filter(|_| value.is_finite()) else {
                return CommandOutcome::NoChange;
            };
            *place = *value;
        }
        PanelCommand::SetCellAddMode(add) => panels.cells.add_mode = *add,
        PanelCommand::ApplyCellEdit => return apply_cell(panels, hands.simulation()),
        PanelCommand::ReloadSelectedCell => panels.cells.reload(hands.simulation()),
        PanelCommand::LogAllCells => hands.simulation().log_all_cells(),
        PanelCommand::SetFogRange(range) => return weather(hands, player, WeatherCommand::FogRange(*range)),
        PanelCommand::SetAirTemperature(degrees) => {
            let degrees = degrees.clamp(-35.0, 40.0);
            return weather(hands, player, WeatherCommand::Temperature(degrees));
        }
        PanelCommand::SetOvercast(overcast) => {
            return weather(hands, player, WeatherCommand::Overcast(*overcast));
        }
        PanelCommand::SetDayOfYear(day) => {
            let clock = hands.simulation().sky().world().clock();
            let date = Date::of_year_day(clock.date().year, (*day).clamp(1, 365));
            let seconds = clock.seconds();
            return weather(hands, player, WeatherCommand::Clock { date, seconds });
        }
        PanelCommand::SetTimeOfDay(minutes) => {
            let date = hands.simulation().sky().world().clock().date();
            let seconds = f64::from((*minutes).min(1439)) * 60.0;
            return weather(hands, player, WeatherCommand::Clock { date, seconds });
        }
        PanelCommand::SelectTimer(index) => panels.perf.select(*index),
        PanelCommand::SetTimerRange(range) => panels.perf.set_range(*range),
        PanelCommand::SetAccRange(range) => panels.motion_graphs.set_acc_range(*range),
        PanelCommand::SetJerkRange(range) => panels.motion_graphs.set_jerk_range(*range),
    }
    CommandOutcome::Applied
}
