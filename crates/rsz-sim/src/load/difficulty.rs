// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp (ConfigParseSimulation in the settings of the difficulty)
//! The rules one by one, by the keys of `eu07.ini`: a test case sets them, and so does the `config` block of a scenery.

use rsz_physics::settings::{BufferStops, CollisionModel, CouplerModel, DerailmentModel};

use crate::rules::Rules;

/// Whether a word switches something on or off; none for any other word.
pub(crate) fn parse_bool(word: &str) -> Option<bool> {
    match word.to_ascii_lowercase().as_str() {
        "yes" | "true" | "1" | "on" => Some(true),
        "no" | "false" | "0" | "off" => Some(false),
        _ => None,
    }
}

/// What became of a rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Set {
    /// It holds.
    Done,
    /// It can't have such a value, and is as it was.
    WrongValue,
    /// There is no such rule.
    Unknown,
}

fn put<T>(rule: &mut T, value: Option<T>) -> Set {
    match value {
        Some(value) => {
            *rule = value;
            Set::Done
        }
        None => Set::WrongValue,
    }
}

/// Sets the rule of a key, which is in small letters.
pub(crate) fn set_rule(rules: &mut Rules, key: &str, value: &str) -> Set {
    let word = value.to_ascii_lowercase();
    let word = word.as_str();
    let switch = parse_bool(word);
    let (physics, vehicles, drivers) = (&mut rules.physics, &mut rules.vehicles, &mut rules.drivers);
    match key {
        "crashdamage" => put(&mut physics.crash_damage, switch),
        "couplerphysics" => put(
            &mut physics.couplers,
            match word {
                "no" | "false" | "0" | "off" | "linear" => Some(CouplerModel::Linear),
                "yes" | "true" | "1" | "on" | "marked" => Some(CouplerModel::Marked),
                "all" => Some(CouplerModel::All),
                _ => None,
            },
        ),
        "controlcoupling.enginecheck" => put(&mut physics.control_coupling_check, switch),
        "physics.derailment" => put(
            &mut physics.derailment,
            match word {
                "off" | "no" | "0" | "false" => Some(DerailmentModel::Off),
                "old" => Some(DerailmentModel::Old),
                "new" | "yes" | "1" | "true" | "physical" => Some(DerailmentModel::Physical),
                "monitor" => Some(DerailmentModel::Monitor),
                _ => None,
            },
        ),
        "physics.derailment.runthrough" => put(&mut physics.run_through_damage, switch),
        "physics.derailment.trustlimits" => put(&mut physics.derailment_trust_limits, switch),
        "physics.collisions" => put(
            &mut physics.collisions,
            match word {
                "old" | "no" | "0" => Some(CollisionModel::Old),
                "new" | "yes" | "1" | "physical" => Some(CollisionModel::Physical),
                "monitor" => Some(CollisionModel::Monitor),
                _ => None,
            },
        ),
        "physics.collisions.flank" => put(&mut physics.flank_collisions, switch),
        "physics.collisions.road" => put(&mut physics.road_collisions, switch),
        "physics.collisions.road.junctions" => put(&mut vehicles.road_junctions, switch),
        "physics.collisions.road.yield" => put(&mut vehicles.road_yield, switch),
        "physics.bufferstops" => put(
            &mut physics.buffer_stops,
            match word {
                "off" | "no" | "0" => Some(BufferStops::Off),
                "marked" => Some(BufferStops::Marked),
                "auto" | "yes" | "1" => Some(BufferStops::Automatic),
                _ => None,
            },
        ),
        "ai.trainman" => put(&mut drivers.trainman, switch),
        "ai.brakesetting.cw1" => put(&mut drivers.brakes_by_the_rules, switch),
        "ai.signalscope" => put(&mut drivers.signal_scope, switch),
        "ai.powerlessahead" => put(&mut drivers.powerless_ahead, switch),
        "livetraction" => put(&mut vehicles.live_wires, switch),
        "enabletraction" => put(&mut vehicles.wires_break, switch),
        _ => Set::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_rule_a_scenery_may_set_is_known_here() {
        for key in rsz_scenery::config::RULES {
            let (mut on, mut off) = (Rules::default(), Rules::default());
            assert_eq!(set_rule(&mut on, key, "Yes"), Set::Done, "{key}");
            assert_eq!(set_rule(&mut off, key, "no"), Set::Done, "{key}");
            assert_ne!(on, off, "{key} changes nothing");
            assert_eq!(set_rule(&mut on, key, "perhaps"), Set::WrongValue, "{key}");
        }
        assert_eq!(set_rule(&mut Rules::default(), "fullscreen", "yes"), Set::Unknown);
    }
}
