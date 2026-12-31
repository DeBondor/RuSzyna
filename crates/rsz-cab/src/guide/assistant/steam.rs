// SPDX-License-Identifier: MPL-2.0
//! The steps of a steam locomotive with the figures of its engine: steam in the boiler, the start, and the cut-off on the way.

use rsz_input::Command;
use rsz_physics::diesel::steam::SteamState;
use rsz_steam::BAR;
use rsz_vehicle_def::cab::Control;

use super::Advice;
use crate::guide::{Obstacle, Step};
use crate::work::Work;

/// A start of a train wants this share of the working pressure.
const ENOUGH_STEAM: f64 = 0.7;
/// Under this share of the glass the boiler needs water before anything else.
const LITTLE_WATER: f64 = 0.05;
/// A bed of coal thinner than this \[m\] gives little heat: the fire of the document is 0.12 m deep.
const THIN_FIRE: f64 = 0.08;
/// Up to this speed \[km/h\] the cylinder cocks stay open.
const COCKS_SPEED: f64 = 10.0;
/// From this speed on \[km/h\] full gear wastes the steam.
const FULL_GEAR_SPEED: f64 = 20.0;
/// The share of the screw left out at the speeds a train runs at.
const RUNNING_GEAR: f64 = 0.5;

impl Work<'_> {
    /// The steam engine of the vehicle, of one with the figures of it.
    pub(in crate::guide) fn steam_engine(&self) -> Option<&SteamState> {
        self.controlled_kind().steam.as_ref()?;
        self.controlled().diesel.steam.as_deref()
    }

    /// The pressure of its boiler is enough for a start.
    pub(in crate::guide) fn has_steam(&self) -> bool {
        let engine = self.controlled_kind().steam.as_ref();
        let least = engine.map_or(0.0, |engine| engine.parameters().boiler.working_pressure / BAR);
        self.steam_engine()
            .is_none_or(|steam| steam.readings.boiler_pressure >= ENOUGH_STEAM * least)
    }

    fn turn_up(&self, step: Step, command: Command, control: Control) -> Advice {
        let control = Some(control).filter(|control| self.is_present(*control));
        Advice::press(step, command, control)
    }

    /// Water, fire and steam. The fireman sees to all three, if he is there.
    pub(super) fn steam(&mut self) -> Option<Advice> {
        let steam = self.steam_engine()?;
        let has_water = steam.readings.water_glass > LITTLE_WATER;
        if has_water && self.has_steam() {
            return None;
        }
        let waits = |obstacle| Some(Advice::wait(Step::RaiseSteam).because(vec![obstacle]));
        if steam.fireman {
            return waits(if has_water {
                Obstacle::NoSteam
            } else {
                Obstacle::NoWater
            });
        }
        let controls = &self.controlled().diesel.steam_controls;
        if !has_water {
            return if controls.live_steam_injector >= 1.0 {
                waits(Obstacle::NoWater)
            } else {
                Some(self.turn_up(
                    Step::FeedBoiler,
                    Command::SteamLiveInjectorIncrease,
                    Control::SteamLiveInjector,
                ))
            };
        }
        let layer = (steam.locomotive.as_ref()).map_or(0.0, |own| own.boiler.last.fire.layer);
        if layer < THIN_FIRE && controls.firing < 0.5 {
            return Some(self.turn_up(
                Step::PutCoalOn,
                Command::SteamFiringIncrease,
                Control::SteamFiring,
            ));
        }
        if controls.ashpan_dampers < 1.0 {
            let command = Command::SteamDampersIncrease;
            return Some(self.turn_up(Step::OpenDampers, command, Control::SteamDampers));
        }
        if controls.blower < 1.0 {
            return Some(self.turn_up(
                Step::OpenBlower,
                Command::SteamBlowerIncrease,
                Control::SteamBlower,
            ));
        }
        waits(Obstacle::NoSteam)
    }

    /// The controls a click on which moves the regulator or the screw.
    fn lever(&self, own: Control, usual: Control) -> Option<Control> {
        [own, usual].into_iter().find(|control| self.is_present(*control))
    }

    /// The start: the cocks open, the screw all the way out, and then the regulator.
    pub(super) fn start_with_steam(&mut self, pulls: bool, settles: bool) -> Option<Advice> {
        self.steam_engine()?;
        let controls = &self.controlled().diesel.steam_controls;
        if !controls.cylinder_cocks {
            return Some(self.turn_up(Step::OpenCocks, Command::SteamCocksEnable, Control::SteamCocks));
        }
        if controls.reverser.abs() < 1.0 {
            let control = self.lever(Control::SteamReverser, Control::ScndCtrl);
            let command = Command::SecondControllerIncrease;
            return Some(Advice::press(Step::SetFullGear, command, control));
        }
        let control = self.lever(Control::SteamRegulator, Control::MainCtrl);
        if pulls || settles || controls.regulator >= 1.0 {
            let is_stuck = !pulls && !settles;
            let obstacles = if is_stuck {
                self.traction_obstacles()
            } else {
                Vec::new()
            };
            return Some(
                Advice {
                    control,
                    ..Advice::wait(Step::WaitForMovement)
                }
                .because(obstacles),
            );
        }
        Some(Advice::press(
            Step::OpenRegulator,
            Command::MasterControllerIncrease,
            control,
        ))
    }

    /// What is still to be done of the start once the train rolls.
    pub(super) fn run_with_steam(&mut self) -> Option<Advice> {
        self.steam_engine()?;
        let speed = self.occupied().body.speed;
        let controls = &self.controlled().diesel.steam_controls;
        if controls.cylinder_cocks && speed > COCKS_SPEED {
            return Some(self.turn_up(Step::ShutCocks, Command::SteamCocksDisable, Control::SteamCocks));
        }
        if controls.regulator > 0.0 && controls.reverser.abs() > RUNNING_GEAR && speed > FULL_GEAR_SPEED {
            let control = self.lever(Control::SteamReverser, Control::ScndCtrl);
            let command = Command::SecondControllerDecrease;
            return Some(Advice::press(Step::ShortenCutOff, command, control));
        }
        None
    }

    /// Of what keeps a vehicle from pulling, a steam locomotive knows nothing electric, but it needs steam. For any other vehicle
    /// nothing changes.
    pub(in crate::guide) fn keep_to_steam(&self, found: &mut Vec<Obstacle>) {
        use Obstacle as O;
        if self.steam_engine().is_none() {
            return;
        }
        found.retain(|obstacle| {
            !matches!(
                obstacle,
                O::NoBattery
                    | O::LineBreakerOpen
                    | O::MotorRelay
                    | O::GroundRelay
                    | O::PressureSwitch
                    | O::ContactorsOff
                    | O::WaitsForConverter
            )
        });
        if !self.has_steam() {
            found.insert(0, O::NoSteam);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{advise, do_step};
    use super::{COCKS_SPEED, FULL_GEAR_SPEED};
    use crate::bench::Bench;
    use crate::commands::steam_bench;
    use crate::guide::{Obstacle, Step};
    use rsz_input::Command;
    use rsz_vehicle_def::cab::Control;

    fn boiler(bench: &mut Bench, pressure: f64, water: f64) {
        let engine = bench
            .rig
            .fleet
            .vehicle(bench.vehicles[0])
            .unwrap()
            .definition()
            .steam
            .clone();
        let figures = std::sync::Arc::new(engine.unwrap().parameters().clone());
        let tables = std::sync::Arc::new(rsz_steam::SteamTables::new());
        let mut boiler = rsz_steam::Boiler::new(figures, tables).unwrap();
        boiler.set_state((pressure + 1.01325) * rsz_steam::BAR, water);
        let steam = bench.state_mut().diesel.steam.as_mut().unwrap();
        steam.locomotive.as_mut().unwrap().boiler = boiler.state;
    }

    #[test]
    fn from_a_boiler_in_steam_to_a_train_on_its_way() {
        let mut bench = steam_bench();
        let mut seen = Vec::new();
        for _ in 0..60 {
            let advice = advise(&mut bench);
            if advice.step == Step::Drive {
                break;
            }
            seen.push(advice.step);
            do_step(&mut bench, advice.step);
        }
        let at = |step| seen.iter().position(|known| *known == step);
        let order = [
            Step::SetDirection,
            Step::OpenCocks,
            Step::OpenRegulator,
            Step::WaitForMovement,
        ]
        .map(|step| at(step).unwrap_or_else(|| panic!("{step:?} isn't in {seen:?}")));
        assert!(order.is_sorted(), "{seen:?}");
        assert!(!seen.contains(&Step::CloseLineBreaker), "{seen:?}");
        // once it rolls the cocks are shut, and at speed the screw comes in
        let mut seen = Vec::new();
        for _ in 0..60 {
            bench.run(1.0);
            let step = advise(&mut bench).step;
            if seen.last() != Some(&step) {
                seen.push(step);
            }
            if step == Step::ShutCocks {
                assert!(bench.state().body.speed > COCKS_SPEED);
                do_step(&mut bench, Step::ShutCocks);
            }
            if bench.state().body.speed > FULL_GEAR_SPEED {
                break;
            }
        }
        assert_eq!(seen.first(), Some(&Step::Drive));
        assert!(seen.contains(&Step::ShutCocks), "{seen:?}");
        let speed = bench.state().body.speed;
        assert!(speed > FULL_GEAR_SPEED, "{speed} km/h");
        assert_eq!(advise(&mut bench).step, Step::ShortenCutOff);
        do_step(&mut bench, Step::ShortenCutOff);
        assert!(bench.state().diesel.steam_controls.reverser <= 0.5);
    }

    #[test]
    fn alone_the_driver_is_led_through_the_fire() {
        let mut bench = steam_bench();
        boiler(&mut bench, 5.0, 9.0);
        bench.run(0.1);
        // the fireman does it
        let advice = advise(&mut bench);
        assert_eq!(
            (advice.step, &advice.obstacles[..]),
            (Step::RaiseSteam, &[Obstacle::NoSteam][..])
        );
        bench.click(Command::SteamFiremanDisable);
        bench
            .state_mut()
            .diesel
            .steam
            .as_mut()
            .unwrap()
            .locomotive
            .as_mut()
            .unwrap()
            .boiler
            .fuel_mass = 100.0;
        bench.run(0.1);
        assert_eq!(advise(&mut bench).step, Step::PutCoalOn);
        assert_eq!(advise(&mut bench).control, Some(Control::SteamFiring));
        assert_eq!(do_step(&mut bench, Step::PutCoalOn), Step::OpenBlower);
        assert_eq!(do_step(&mut bench, Step::OpenBlower), Step::RaiseSteam);
        let why = bench.cab.obstacles(Control::MainCtrl, &mut bench.rig.fleet);
        assert_eq!(why[0], Obstacle::NoSteam);
        // nothing electric is in its way, and its brakes are told of as those of any other
        assert!(
            !why.contains(&Obstacle::LineBreakerOpen) && !why.contains(&Obstacle::NoBattery),
            "{why:?}"
        );
        // water comes before all of it
        boiler(&mut bench, 14.0, 8.4);
        bench.run(0.1);
        assert_eq!(advise(&mut bench).step, Step::FeedBoiler);
    }
}
