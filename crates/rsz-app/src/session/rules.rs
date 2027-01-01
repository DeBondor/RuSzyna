// SPDX-License-Identifier: MPL-2.0
//! How hard a drive is, by the settings of the player. In a session those of the host count for all: they go to the others with the terms.

use rsz_launcher_core::settings::{self, fine};
use rsz_physics::settings::{CouplerModel, DerailmentModel};
use rsz_sim::Rules;

/// Whether the picture has the animals. Nobody is to be struck by what can't be seen, so without them there would be none.
pub const ANIMALS_ARE_DRAWN: bool = true;

/// The finer rule which is settled when the tracks are laid: it goes with what is loaded.
pub const BUCKLING: &str = "physics.trackbuckling";

/// The rules of a drive by the settings.
pub fn of(chosen: &settings::Rules) -> Rules {
    let mut rules = Rules::default();
    change(&mut rules, chosen);
    rules
}

/// Makes the rules of a drive those of the settings. What the settings have no say in stays as it was.
pub fn change(rules: &mut Rules, chosen: &settings::Rules) {
    let physics = &mut rules.physics;
    physics.crash_damage = chosen.crash_damage;
    physics.run_through_damage = chosen.switch_damage;
    physics.weather.enabled = chosen.slippery_rails;
    if !chosen.derailments {
        physics.derailment = DerailmentModel::Off;
    } else if physics.derailment == DerailmentModel::Off {
        physics.derailment = DerailmentModel::default();
    }
    physics.couplers = match (chosen.couplers_break, physics.couplers) {
        (true, CouplerModel::Linear) => CouplerModel::Marked,
        (false, _) => CouplerModel::Linear,
        (true, other) => other,
    };
    let vehicles = &mut rules.vehicles;
    vehicles.live_wires = chosen.wire_power;
    vehicles.wires_break = chosen.pantographs_break;
    vehicles.friction = chosen.friction as f32;
    vehicles.snow = chosen.slippery_rails;
    rules.animals = chosen.animals && ANIMALS_ARE_DRAWN;
    rules.drivers.trainman = chosen.shunter;
    // the finer ones say how, and not whether: what has a switch of its own stays off with it
    for (key, words) in fine::pairs(&chosen.fine) {
        let off = match key {
            "physics.derailment" => !chosen.derailments,
            "couplerphysics" => !chosen.couplers_break,
            BUCKLING => true,
            _ => false,
        };
        if !off && !rules.set(key, &words.join(" ")) {
            tracing::warn!("the rule `{key} {}` can't be set", words.join(" "));
        }
    }
}

/// The settings which make these rules: what a guest is shown of the host's choice, and who goes on of that of the saved drive.
pub fn told(rules: &Rules) -> settings::Rules {
    let (physics, vehicles) = (&rules.physics, &rules.vehicles);
    settings::Rules {
        crash_damage: physics.crash_damage,
        switch_damage: physics.run_through_damage,
        slippery_rails: physics.weather.enabled,
        derailments: physics.derailment != DerailmentModel::Off,
        couplers_break: physics.couplers != CouplerModel::Linear,
        wire_power: vehicles.live_wires,
        pantographs_break: vehicles.wires_break,
        // the settings have it in hundredths, and an `f32` a hair beside them
        friction: (f64::from(vehicles.friction) * 100.0).round() / 100.0,
        // as long as none are drawn, their absence says nothing of a choice
        animals: rules.animals || !ANIMALS_ARE_DRAWN,
        shunter: rules.drivers.trainman,
        // what isn't named there stays as it is, so none of them is lost on the way back
        fine: String::new(),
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
    fn rules_of_a_drive_are_changed_there_and_back() {
        let sets = [Realism::Easy, Realism::Usual, Realism::Full];
        for (from, to) in sets.into_iter().flat_map(|from| sets.map(|to| (from, to))) {
            let mut settings = Settings::default();
            set_realism(&mut settings, to);
            let mut changed = rules(from).for_session();
            change(&mut changed, &settings.realism);
            assert_eq!(changed, rules(to).for_session(), "{from:?} to {to:?}");
        }
    }

    #[test]
    fn the_finer_rules_reach_the_drive() {
        let of_fine = |text: &str| {
            let mut settings = Settings::default();
            settings.set("realism.couplers_break", &true.into()).unwrap();
            settings.set("realism.fine", &text.into()).unwrap();
            of(&settings.realism)
        };
        let usual = of_fine("");
        for (key, takes) in fine::RULES.iter().filter(|(key, _)| *key != BUCKLING) {
            let values: Vec<String> = match takes {
                fine::Takes::Switch => vec!["yes".into(), "no".into()],
                fine::Takes::Number(least, most) => vec![least.to_string(), most.to_string()],
                fine::Takes::Two(..) => unreachable!("no rule has two numbers"),
                fine::Takes::Word(words) => words.iter().map(|word| (*word).to_owned()).collect(),
            };
            for value in &values {
                assert!(Rules::default().set(key, value), "{key} {value}");
            }
            let changed = values
                .iter()
                .any(|value| of_fine(&format!("{key} {value}")) != usual);
            assert!(changed, "{key} changes nothing");
        }
        // what has a switch of its own stays off with it
        let mut off = settings::Rules {
            derailments: false,
            fine: "physics.derailment old; couplerphysics all".to_owned(),
            ..settings::Rules::default()
        };
        assert_eq!(of(&off).physics.derailment, DerailmentModel::Off);
        assert_eq!(of(&off).physics.couplers, CouplerModel::Linear);
        (off.derailments, off.couplers_break) = (true, true);
        let on = of(&off);
        assert_eq!(on.physics.derailment, DerailmentModel::Old);
        assert_eq!(on.physics.couplers, CouplerModel::All);
        // and a guest who is told of them and goes on with them loses none
        let mut again = on.clone();
        change(&mut again, &told(&on));
        assert_eq!(again, on);
    }

    #[test]
    fn each_setting_changes_something() {
        let alone = settings::Rules {
            shunter: false,
            ..settings::Rules::default()
        };
        assert!(!of(&alone).drivers.trainman && Rules::default().drivers.trainman);
        let easy = rules(Realism::Easy);
        assert!(!easy.vehicles.live_wires && !easy.vehicles.wires_break && !easy.physics.crash_damage);
        assert_eq!(easy.physics.derailment, DerailmentModel::Off);
        assert!(easy.vehicles.friction > 1.0);
        let full = rules(Realism::Full);
        assert!(full.physics.weather.enabled && full.physics.run_through_damage && full.vehicles.snow);
        assert_eq!(full.physics.couplers, CouplerModel::Marked);
    }
}
