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

/// Sets a number, brought between the two.
fn number(rule: &mut f32, word: &str, least: f32, most: f32) -> Set {
    let value = word.parse().ok().filter(|value: &f32| value.is_finite());
    put(rule, value.map(|value| value.clamp(least, most)))
}

/// Sets what the weather does, by what stands behind `physics.weather.`.
fn set_weather(weather: &mut rsz_dynamics::weather::Settings, key: &str, word: &str) -> Set {
    let on = parse_bool(word);
    match key {
        "adhesion" => put(&mut weather.adhesion, on),
        "airdensity" => put(&mut weather.air_density, on),
        "arcs" => put(&mut weather.arcs, on),
        "brakes" => put(&mut weather.brakes, on),
        "glaze" => put(&mut weather.glaze, on),
        "pantographs" => put(&mut weather.pantographs, on),
        "rimehard" => put(&mut weather.rime_hard, on),
        "rimesoft" => put(&mut weather.rime_soft, on),
        "wetsnow" => put(&mut weather.wet_snow, on),
        "wind" => put(&mut weather.wind, on),
        "wireshadows" => put(&mut weather.wire_shadows, on),
        "wirewind" => put(&mut weather.wire_wind, on),
        "arcbrightness" => number(&mut weather.arc_brightness, word, 0.0, 4.0),
        "brakeicecastiron" => number(&mut weather.brake_ice_cast_iron, word, 0.2, 1.0),
        "brakeicecomposite" => number(&mut weather.brake_ice_composite, word, 0.2, 1.0),
        "brakeicedisc" => number(&mut weather.brake_ice_disc, word, 0.2, 1.0),
        "brakewetcastiron" => number(&mut weather.brake_wet_cast_iron, word, 0.3, 1.0),
        "brakewetcomposite" => number(&mut weather.brake_wet_composite, word, 0.3, 1.0),
        "brakewetdisc" => number(&mut weather.brake_wet_disc, word, 0.3, 1.0),
        "breakglaze" => number(&mut weather.break_glaze, word, 0.0, 2.0),
        "breakrimehard" => number(&mut weather.break_rime_hard, word, 0.0, 2.0),
        "breakrimesoft" => number(&mut weather.break_rime_soft, word, 0.0, 2.0),
        "breaktime" => number(&mut weather.break_time, word, 0.01, 0.5),
        "breakwetsnow" => number(&mut weather.break_wet_snow, word, 0.0, 2.0),
        "emulsion" => number(&mut weather.emulsion, word, 0.3, 1.0),
        "ice" => number(&mut weather.ice, word, 0.1, 1.0),
        "leaves" => number(&mut weather.leaves, word, 0.0, 2.0),
        "leavesdry" => number(&mut weather.leaves_dry, word, 0.1, 1.0),
        "leaveswet" => number(&mut weather.leaves_wet, word, 0.05, 1.0),
        "minimum" => number(&mut weather.minimum, word, 0.05, 0.5),
        "passrecovery" => number(&mut weather.pass_recovery, word, 30.0, 7200.0),
        "sand" => number(&mut weather.sand, word, 0.0, 1.0),
        "snow" => number(&mut weather.snow, word, 0.1, 1.0),
        "trailingshare" => number(&mut weather.trailing_share, word, 0.0, 1.0),
        "wet" => number(&mut weather.wet, word, 0.3, 1.0),
        "windyaw" => number(&mut weather.wind_yaw, word, 0.0, 4.0),
        "wirediameter" => number(&mut weather.wire_diameter, word, 0.008, 0.02),
        "wireicebreaks" => number(&mut weather.wire_ice_breaks, word, 0.0, 4.0),
        "wiretension" => number(&mut weather.wire_tension, word, 3000.0, 30_000.0),
        _ => Set::Unknown,
    }
}

impl Rules {
    /// Sets the rule of a key of `eu07.ini`, which is in small letters. Whether there is such a rule and it can have the value.
    pub fn set(&mut self, key: &str, value: &str) -> bool {
        set_rule(self, key, value) == Set::Done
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
        "catenary.arcing" => put(&mut vehicles.wire_arcs, switch),
        "driverfigure.followsdirection" => put(&mut vehicles.figure_follows, switch),
        "physics.snow" => put(&mut vehicles.snow, switch),
        "physics.weather" => put(&mut physics.weather.enabled, switch),
        key => match key.strip_prefix("physics.weather.") {
            Some(key) => set_weather(&mut physics.weather, key, word),
            None => Set::Unknown,
        },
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
        for key in rsz_scenery::config::NUMBERS {
            let mut rules = Rules::default();
            assert_eq!(set_rule(&mut rules, key, "0.31"), Set::Done, "{key}");
            assert_ne!(rules, Rules::default(), "{key} changes nothing");
            assert_eq!(set_rule(&mut rules, key, "perhaps"), Set::WrongValue, "{key}");
        }
        assert_eq!(set_rule(&mut Rules::default(), "fullscreen", "yes"), Set::Unknown);
    }
}
