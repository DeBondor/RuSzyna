// SPDX-License-Identifier: MPL-2.0
//! What the player chose of the difficulty, as the simulation goes by it.

use rsz_launcher_core::settings::Rules as Chosen;
use rsz_physics::settings::CouplerModel;
use rsz_physics::settings::DerailmentModel;
use rsz_sim::{Difficulty, Rules};

/// The rules a world runs by, for the player to see.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RulesFacts {
    /// As the settings have them.
    pub chosen: Chosen,
    /// Somebody else chose them: the host of the session.
    pub locked: bool,
}

/// The rules of a simulation for what was chosen in the settings.
pub fn rules(chosen: &Chosen) -> Rules {
    let mut rules = Rules::of(Difficulty::Usual);
    rules.vehicles.live_wires = chosen.wire_power;
    rules.vehicles.wires_break = chosen.pantographs_break;
    rules.vehicles.friction *= chosen.friction as f32;
    if chosen.couplers_break {
        rules.physics.couplers = CouplerModel::Marked;
    }
    if !chosen.crash_damage {
        rules.physics.crash_damage = false;
        rules.physics.derailment = DerailmentModel::Off;
    }
    rules
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_launcher_core::settings::{Realism, Settings, set_realism};

    #[test]
    fn the_usual_choice_is_the_usual_difficulty_and_each_choice_does_something() {
        let usual = rules(&Chosen::default());
        assert_eq!(usual, Rules::of(Difficulty::Usual));
        let mut settings = Settings::default();
        set_realism(&mut settings, Realism::Easy);
        let easy = rules(&settings.realism);
        assert!(!easy.vehicles.live_wires && !easy.vehicles.wires_break && !easy.physics.crash_damage);
        assert!(easy.vehicles.friction > usual.vehicles.friction);
        set_realism(&mut settings, Realism::Full);
        assert_ne!(rules(&settings.realism).physics.couplers, usual.physics.couplers);
    }
}
