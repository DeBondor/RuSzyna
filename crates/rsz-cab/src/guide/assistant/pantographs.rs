// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/engine.cpp (PrepareEngine), application/driverhints.cpp
//! The steps which raise the pantographs: their air, their valves, and the engine room where some of that is.

use rsz_core::End;
use rsz_input::Command;
use rsz_physics::electrics::sources::genset_selected;
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::Start;

use super::Advice;
use crate::guide::{Obstacle, Step};
use crate::units::has_pantographs;
use crate::work::Work;

/// The small compressor may stop at this pressure \[bar\]: it wouldn't start over 4.8.
const PUMPED: f64 = 4.6;
/// The air of the main pipe \[bar\] the pantographs can be fed with again.
const FEEDS_PANTOGRAPHS: f64 = 4.3;

impl Work<'_> {
    pub(super) fn pantographs(&mut self) -> Option<Advice> {
        let vehicle = self.vehicle(self.cab.units.pantographs);
        if !has_pantographs(vehicle) || genset_selected(self.controlled()) || self.has_wire_voltage() {
            return None;
        }
        self.pantograph_air()
            .or_else(|| self.pantograph_valves())
            .or_else(|| {
                let is_up = self
                    .collecting()
                    .electrics
                    .pantographs
                    .0
                    .iter()
                    .any(|pantograph| pantograph.active);
                let reason = if is_up {
                    Obstacle::DeadWire
                } else {
                    Obstacle::NoHighVoltage
                };
                Some(Advice::wait(Step::WaitForVoltage).because(vec![reason]))
            })
    }

    /// A device of the engine room which the cab may have too: where it is worked.
    fn in_engine_room(&mut self, control: Control) -> Result<(), Advice> {
        let is_here = self.is_present(control)
            || (self.cab.units.occupied == self.cab.units.pantographs && self.is_engine_room());
        if is_here {
            return Ok(());
        }
        let cabs = &self.cab.kit.cabs;
        // a unit has these devices in its motor car, and the keys don't reach there
        if cabs.middle.is_none() || self.cab.units.occupied != self.cab.units.pantographs {
            return Err(Advice::wait(Step::Stuck).because(vec![Obstacle::DeviceElsewhere]));
        }
        Err(self.walk(Step::GoToEngineRoom, 0))
    }

    fn pantograph_air(&mut self) -> Option<Advice> {
        let air = &self.collecting().electrics.pantograph_air;
        let target = if air.compressor_running {
            PUMPED
        } else {
            self.least_pantograph_air()
        };
        if air.pressure >= target {
            return None;
        }
        let kind = self.vehicle(self.cab.units.pantographs).definition();
        let starts = &kind.fiz.control.starts;
        let is_joined = air.connected_to_main && !starts.pantograph_auto_valve;
        if is_joined {
            if let Err(advice) = self.in_engine_room(Control::PantCompressorValveSwitch) {
                return Some(advice);
            }
            let control =
                Some(Control::PantCompressorValveSwitch).filter(|control| self.is_present(*control));
            return Some(Advice::press(
                Step::SetPantographsToSmallCompressor,
                Command::PantographCompressorValveDisable,
                control,
            ));
        }
        if let Err(advice) = self.in_engine_room(Control::PantCompressorSwitch) {
            return Some(advice);
        }
        let control = Some(Control::PantCompressorSwitch).filter(|control| self.is_present(*control));
        Some(Advice::hold(
            Step::PumpPantographs,
            Command::PantographCompressorActivate,
            control,
        ))
    }

    fn pantograph_valves(&mut self) -> Option<Advice> {
        let electrics = &self.collecting().electrics;
        let kind = self.vehicle(self.cab.units.pantographs).definition();
        let starts = &kind.fiz.control.starts;
        if electrics.pantograph_circuit.all_down {
            let controls = [Control::PantAllOffSwitch];
            return Some(self.press_first(Step::OpenPantographValve, &controls, Command::PantographLowerAll));
        }
        if !electrics.pantograph_air.valve.active && starts.pantograph_ep_valve.start == Start::Manual {
            let controls = [Control::PantSelectedSwitch];
            return Some(self.press_first(
                Step::OpenPantographValve,
                &controls,
                Command::PantographRaiseSelected,
            ));
        }
        let is_open = electrics
            .pantographs
            .0
            .iter()
            .any(|pantograph| pantograph.valve.active);
        if is_open || starts.pantograph_valve.start != Start::Manual {
            return None;
        }
        // the one behind the cab, unless the vehicle hasn't got it
        let layout = kind
            .fiz
            .power
            .engine
            .collector()
            .map_or(0, |collector| collector.layout);
        let behind = if self.occupied().cab.active < 0 {
            End::Front
        } else {
            End::Rear
        };
        let has = |end: End| layout & (1 << end.index()) != 0;
        let end = if has(behind) { behind } else { behind.other() };
        if self.has(Control::PantSelectSwitch) {
            return Some(self.select_pantograph(end));
        }
        let (control, key) = match end {
            End::Front => (Control::PantFrontSwitch, Command::PantographToggleFront),
            End::Rear => (Control::PantRearSwitch, Command::PantographToggleRear),
        };
        if self.is_engine_room() || self.is_present(control) {
            let control = Some(control).filter(|control| self.is_present(*control));
            return Some(Advice::press(Step::RaisePantograph, key, control));
        }
        Some(match self.in_engine_room(control) {
            Ok(()) => Advice::press(Step::RaisePantograph, key, None),
            Err(advice) => advice,
        })
    }

    /// With a selector: to a preset which raises the pantograph, and that carried out.
    fn select_pantograph(&self, end: End) -> Advice {
        let presets = self
            .occupied_kind()
            .fiz
            .control
            .switches
            .pantograph_presets
            .as_bytes();
        let bit = if end == self.end() { 1 } else { 2 };
        let raises = |digit: &u8| digit.wrapping_sub(b'0') & bit != 0;
        let now =
            usize::try_from(self.occupied().electrics.pantograph_circuit.presets[self.end()]).unwrap_or(0);
        let wanted = presets
            .iter()
            .position(raises)
            .or_else(|| presets.iter().position(|digit| *digit != b'0'));
        let selector = Some(Control::PantSelectSwitch).filter(|control| self.is_present(*control));
        match wanted {
            Some(wanted) if !presets.get(now).is_some_and(raises) && wanted != now => {
                let command = if wanted > now {
                    Command::PantographSelectNext
                } else {
                    Command::PantographSelectPrevious
                };
                Advice::press(Step::RaisePantograph, command, selector)
            }
            // the preset is right, and is carried out by its button, or by the switch of the common valve
            _ => {
                let controls = [Control::PantValvesUpdateButton, Control::PantValvesSwitch];
                self.press_first(Step::RaisePantograph, &controls, Command::PantographValvesUpdate)
            }
        }
    }

    /// The cock of the pantographs back to the main reservoir, once that is full.
    pub(super) fn pantographs_on_main_air(&mut self) -> Option<Advice> {
        let vehicle = self.vehicle(self.cab.units.pantographs);
        let is_automatic = vehicle.definition().fiz.control.starts.pantograph_auto_valve;
        let is_joined = vehicle.state.electrics.pantograph_air.connected_to_main;
        let has_air = vehicle.state.air.main_pipe.pressure > FEEDS_PANTOGRAPHS;
        if !has_pantographs(vehicle) || is_automatic || is_joined || !has_air {
            return None;
        }
        if let Err(advice) = self.in_engine_room(Control::PantCompressorValveSwitch) {
            return Some(advice).filter(|advice| advice.step != Step::Stuck);
        }
        let control = Some(Control::PantCompressorValveSwitch).filter(|control| self.is_present(*control));
        Some(Advice::press(
            Step::SetPantographsToMainReservoir,
            Command::PantographCompressorValveEnable,
            control,
        ))
    }
}
