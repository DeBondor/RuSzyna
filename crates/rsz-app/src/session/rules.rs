// SPDX-License-Identifier: MPL-2.0
//! How hard a drive is, by the settings of the player. In a session those of the host count for all: they go to the others with the terms.

use rsz_launcher_core::settings;
use rsz_physics::settings::{CouplerModel, DerailmentModel};
use rsz_sim::Rules;

/// Whether the picture has the animals. Nobody is to be struck by what can't be seen, so as long as it hasn't there are none.
pub const ANIMALS_ARE_DRAWN: bool = false;

/// The rules of a drive by the settings.
pub fn of(chosen: &settings::Rules) -> Rules {
    let mut rules = Rules::default();
    let physics = &mut rules.physics;
    physics.crash_damage = chosen.crash_damage;
    physics.run_through_damage = chosen.switch_damage;
    physics.weather.enabled = chosen.slippery_rails;
    if !chosen.derailments {
        physics.derailment = DerailmentModel::Off;
    }
    if chosen.couplers_break {
        physics.couplers = CouplerModel::Marked;
    }
    let vehicles = &mut rules.vehicles;
    vehicles.live_wires = chosen.wire_power;
    vehicles.wires_break = chosen.pantographs_break;
    vehicles.friction = chosen.friction as f32;
    vehicles.snow = chosen.slippery_rails;
    rules.animals = chosen.animals && ANIMALS_ARE_DRAWN;
    rules
}

/// The settings which make these rules: what a guest is shown of the host's choice, and who goes on of that of the saved drive.
pub fn told(rules: &Rules) -> settings::Rules {
    let (physics, vehicles) = (&rules.physics, &rules.vehicles);
    settings::Rules {
        crash_damage: physics.crash_damage,
        switch_damage: physics.run_through_damage,
        slippery_rails: physics.weather.enabled,
        derailments: physics.derailment != DerailmentModel::Off,
        couplers_break: physics.couplers == CouplerModel::Marked,
        wire_power: vehicles.live_wires,
        pantographs_break: vehicles.wires_break,
        // the settings have it in hundredths, and an `f32` a hair beside them
        friction: (f64::from(vehicles.friction) * 100.0).round() / 100.0,
        // as long as none are drawn, their absence says nothing of a choice
        animals: rules.animals || !ANIMALS_ARE_DRAWN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_launcher_core::settings::{Realism, Settings, set_realism};

    fn rules(of_set: Realism) -> Rules {
        let mut settings = Settings::default();
        set_realism(&mut settings, of_set);
        of(&settings.realism)
    }

    #[test]
    fn the_usual_settings_are_the_usual_rules() {
        let usual = Rules {
            animals: ANIMALS_ARE_DRAWN,
            ..Rules::default()
        };
        assert_eq!(rules(Realism::Usual), usual);
    }

    #[test]
    fn rules_tell_the_settings_they_were_made_of() {
        for set in [Realism::Easy, Realism::Usual, Realism::Full] {
            let mut settings = Settings::default();
            set_realism(&mut settings, set);
            let chosen = settings::Rules {
                animals: true,
                ..settings.realism
            };
            assert_eq!(told(&of(&chosen)), chosen, "{set:?}");
        }
    }

    #[test]
    fn each_setting_changes_something() {
        let easy = rules(Realism::Easy);
        assert!(!easy.vehicles.live_wires && !easy.vehicles.wires_break && !easy.physics.crash_damage);
        assert_eq!(easy.physics.derailment, DerailmentModel::Off);
        assert!(easy.vehicles.friction > 1.0);
        let full = rules(Realism::Full);
        assert!(full.physics.weather.enabled && full.physics.run_through_damage && full.vehicles.snow);
        assert_eq!(full.physics.couplers, CouplerModel::Marked);
    }
}
