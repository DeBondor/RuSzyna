// SPDX-License-Identifier: MPL-2.0
//! The commands of a steam locomotive with the figures of its engine: fire, water, steam. The original has none.
//!
//! The regulator, the cut-off and the side of the reverser are the master controller, the second one and the reverser of every
//! other vehicle, and need nothing here.

use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::diesel::steam::SteamLever;
use rsz_vehicle_def::cab::Control;

use crate::cab::CabInput;
use crate::work::{Work, on};

/// A press of a key moves a lever by this share of its way.
const STEP: f64 = 0.1;
/// Raked for so long as it is held, the clinker comes off the grate at half of what a man can move \[kg/s\].
const RAKED: f64 = 0.5;

/// The lever a control is, those which go from shut to open.
pub(crate) fn lever_of(control: Control) -> Option<SteamLever> {
    Some(match control {
        Control::SteamRegulator => SteamLever::Regulator,
        Control::SteamReverser => SteamLever::Reverser,
        Control::SteamCocks => SteamLever::CylinderCocks,
        Control::SteamBlower => SteamLever::Blower,
        Control::SteamDampers => SteamLever::Dampers,
        Control::SteamFireDoor => SteamLever::FireDoor,
        Control::SteamFiring => SteamLever::Firing,
        Control::SteamLiveInjector => SteamLever::LiveInjector,
        Control::SteamExhaustInjector => SteamLever::ExhaustInjector,
        Control::SteamBlowdown => SteamLever::Blowdown,
        Control::SteamRake => SteamLever::Clinkering,
        _ => return None,
    })
}

/// What a command does to a lever.
enum Move {
    More,
    Less,
    To,
}

fn moved(command: C) -> Option<(SteamLever, Move)> {
    use Move::{Less, More, To};
    use SteamLever as L;
    Some(match command {
        C::SteamBlowerIncrease => (L::Blower, More),
        C::SteamBlowerDecrease => (L::Blower, Less),
        C::SteamBlowerSet => (L::Blower, To),
        C::SteamDampersIncrease => (L::Dampers, More),
        C::SteamDampersDecrease => (L::Dampers, Less),
        C::SteamDampersSet => (L::Dampers, To),
        C::SteamFireDoorIncrease => (L::FireDoor, More),
        C::SteamFireDoorDecrease => (L::FireDoor, Less),
        C::SteamFireDoorSet => (L::FireDoor, To),
        C::SteamFiringIncrease => (L::Firing, More),
        C::SteamFiringDecrease => (L::Firing, Less),
        C::SteamFiringSet => (L::Firing, To),
        C::SteamLiveInjectorIncrease => (L::LiveInjector, More),
        C::SteamLiveInjectorDecrease => (L::LiveInjector, Less),
        C::SteamLiveInjectorSet => (L::LiveInjector, To),
        C::SteamExhaustInjectorIncrease => (L::ExhaustInjector, More),
        C::SteamExhaustInjectorDecrease => (L::ExhaustInjector, Less),
        C::SteamExhaustInjectorSet => (L::ExhaustInjector, To),
        C::SteamBlowdownIncrease => (L::Blowdown, More),
        C::SteamBlowdownDecrease => (L::Blowdown, Less),
        C::SteamBlowdownSet => (L::Blowdown, To),
        _ => return None,
    })
}

/// Does a command of a steam locomotive. Whether it is one.
pub(super) fn handle(work: &mut Work, input: &CabInput) -> bool {
    if let Some((lever, how)) = moved(input.command) {
        if input.phase != Phase::Release {
            let (_, most) = lever.range();
            let now = lever.of(&work.controlled().diesel.steam_controls) / most;
            // in whole steps, so that ten of them there and back end where they began
            let stepped = |by: f64| ((now + by) / STEP).round() * STEP;
            let share = match how {
                Move::More => stepped(STEP),
                Move::Less => stepped(-STEP),
                Move::To => input.value[0],
            };
            let value = share.clamp(0.0, 1.0) * most;
            work.tell_controlled(V::SteamLever { lever, value });
        }
        return true;
    }
    let toggled = |is_on: bool, open: C, shut: C| match input.command {
        command if command == open => true,
        command if command == shut => false,
        _ => !is_on,
    };
    match input.command {
        C::SteamCocksToggle | C::SteamCocksEnable | C::SteamCocksDisable => {
            if input.is_press() {
                let are_open = work.controlled().diesel.steam_controls.cylinder_cocks;
                let open = toggled(are_open, C::SteamCocksEnable, C::SteamCocksDisable);
                work.tell_controlled(V::SteamLever {
                    lever: SteamLever::CylinderCocks,
                    value: on(open).into(),
                });
            }
        }
        C::SteamRakeActivate => {
            if input.phase != Phase::Repeat {
                work.tell_controlled(V::SteamLever {
                    lever: SteamLever::Clinkering,
                    value: if input.is_press() { RAKED } else { 0.0 },
                });
            }
        }
        C::SteamFiremanToggle | C::SteamFiremanEnable | C::SteamFiremanDisable => {
            if input.is_press() {
                let is_there = (work.controlled().diesel.steam.as_ref()).is_some_and(|steam| steam.fireman);
                let on = toggled(is_there, C::SteamFiremanEnable, C::SteamFiremanDisable);
                work.tell_controlled(V::SteamFireman { on });
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
pub(super) mod tests {
    use rsz_input::Command;
    use rsz_vehicle_def::cab::Control;

    use super::*;
    use crate::bench::{Bench, add, locomotive};

    /// The locomotive of our content with cylinders in place of its motors.
    pub(crate) fn steam() -> Bench {
        Bench::changed(|fiz, mmd| {
            let text = concat!(
                "Param. Category=train M=80000 Mred=4000 Vmax=100 PWR=1500\n",
                "Dimensions: L=16 H=4.25 W=2.9\nWheels: D=1.85 Tw=1.435 Axle=1'D1'\n",
                "Engine: EngineType=SteamEngine\nSteamLocomotive:\n"
            );
            let files = &rsz_text::NoFiles;
            let made = rsz_vehicle_def::fiz::read_fiz_text(files, "", "steam.fiz", text, &Default::default());
            (fiz.engine, fiz.steam) = (made.engine, made.steam);
            (fiz.control.main_positions, fiz.control.second_positions) = (20, 20);
            for control in Control::all() {
                if control.key().starts_with("steam") || control.key().contains("press") {
                    add(mmd, control, None);
                }
            }
            for control in [
                Control::WaterGlass,
                Control::TenderWater,
                Control::TenderCoal,
                Control::Superheat,
            ] {
                add(mmd, control, None);
            }
        })
    }

    fn controls(bench: &Bench) -> rsz_steam::Controls {
        bench.state().diesel.steam_controls
    }

    #[test]
    fn every_lever_has_its_keys_and_its_place() {
        let mut bench = steam();
        for (more, less, set, control) in [
            (
                C::SteamBlowerIncrease,
                C::SteamBlowerDecrease,
                C::SteamBlowerSet,
                Control::SteamBlower,
            ),
            (
                C::SteamFireDoorIncrease,
                C::SteamFireDoorDecrease,
                C::SteamFireDoorSet,
                Control::SteamFireDoor,
            ),
            (
                C::SteamFiringIncrease,
                C::SteamFiringDecrease,
                C::SteamFiringSet,
                Control::SteamFiring,
            ),
            (
                C::SteamLiveInjectorIncrease,
                C::SteamLiveInjectorDecrease,
                C::SteamLiveInjectorSet,
                Control::SteamLiveInjector,
            ),
            (
                C::SteamExhaustInjectorIncrease,
                C::SteamExhaustInjectorDecrease,
                C::SteamExhaustInjectorSet,
                Control::SteamExhaustInjector,
            ),
            (
                C::SteamBlowdownIncrease,
                C::SteamBlowdownDecrease,
                C::SteamBlowdownSet,
                Control::SteamBlowdown,
            ),
        ] {
            let lever = lever_of(control).unwrap();
            let share = |bench: &Bench| lever.of(&controls(bench)) / lever.range().1;
            for _ in 0..3 {
                bench.click(more);
            }
            bench.click(less);
            assert!(
                (share(&bench) - 0.2).abs() < 1e-9,
                "{control:?}: {}",
                share(&bench)
            );
            bench.send(CabInput::with(set, 0.75));
            bench.run(0.05);
            assert!((share(&bench) - 0.75).abs() < 1e-9, "{control:?}");
            assert!(
                (bench.target(control) - 0.75).abs() < 1e-3,
                "{control:?} shows it"
            );
            bench.send(CabInput::with(set, 0.0));
            assert_eq!(
                rsz_input::cab_control(&control.key()),
                Some([Some(more), Some(less)])
            );
        }
        // the dampers are open to begin with
        bench.click(C::SteamDampersDecrease);
        assert!((controls(&bench).ashpan_dampers - 0.9).abs() < 1e-9);
    }

    #[test]
    fn the_usual_controllers_are_the_regulator_and_the_cut_off() {
        let mut bench = steam();
        bench.click(Command::ReverserIncrease);
        bench.run(0.1);
        assert_eq!(controls(&bench).reverser, 1.0);
        for _ in 0..4 {
            bench.click(Command::SecondControllerDecrease);
            bench.click(Command::MasterControllerIncrease);
        }
        bench.run(0.1);
        assert!((controls(&bench).reverser - 0.8).abs() < 1e-9);
        assert!((controls(&bench).regulator - 0.2).abs() < 1e-9);
        assert!((bench.target(Control::SteamRegulator) - 0.2).abs() < 1e-3);
        assert!((bench.target(Control::SteamReverser) - 0.8).abs() < 1e-3);
        bench.send(CabInput::with(Command::MasterControllerSet, 10.0));
        bench.run(0.1);
        assert!((controls(&bench).regulator - 0.5).abs() < 1e-9);
        bench.click(Command::MasterControllerDecreaseFast);
        bench.run(0.1);
        assert_eq!(controls(&bench).regulator, 0.0);
    }

    #[test]
    fn cocks_rake_and_fireman() {
        let mut bench = steam();
        bench.click(C::SteamCocksToggle);
        assert!(controls(&bench).cylinder_cocks);
        bench.click(C::SteamCocksDisable);
        assert!(!controls(&bench).cylinder_cocks);
        bench.press(C::SteamRakeActivate);
        assert_eq!(controls(&bench).clinkering, RAKED);
        bench.release(C::SteamRakeActivate);
        assert_eq!(controls(&bench).clinkering, 0.0);
        let fireman = |bench: &Bench| bench.state().diesel.steam.as_ref().unwrap().fireman;
        bench.click(C::SteamFiremanToggle);
        assert!(!fireman(&bench));
        bench.click(C::SteamFiremanEnable);
        assert!(fireman(&bench));
    }

    #[test]
    fn the_gauges_show_the_boiler_and_the_tender() {
        let mut bench = steam();
        bench.run(1.0);
        assert!((14.0..15.0).contains(&bench.target(Control::BoilerPressure)));
        let glass = bench.target(Control::WaterGlass);
        assert!(
            (glass - 0.38).abs() < 0.05,
            "0.8 of 2.1 m3 over the lowest level: {glass}"
        );
        assert_eq!(bench.target(Control::TenderWater), 32_000.0);
        assert_eq!(bench.target(Control::TenderCoal), 10_000.0);
        assert!(
            bench.target(Control::SteamChestPressure).abs() < 0.5,
            "nothing in the chests yet"
        );
    }

    #[test]
    fn on_another_vehicle_they_do_nothing() {
        let mut bench = Bench::new();
        let before = controls(&bench);
        for command in Command::ALL
            .iter()
            .filter(|command| command.name().starts_with("steam"))
        {
            bench.click(*command);
        }
        assert_eq!(controls(&bench), before);
        assert!(bench.state().diesel.steam.is_none());
        assert_eq!(locomotive().fiz.steam, None);
    }
}
