// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/Globals.cpp (ConfigParseTest), utilities/utilities.cpp (seed_of)
//! Parsing `eu07.ini` / case `ini` lines and seeds for test runs.

use rsz_ai::PhysicsLog;
use rsz_record::trial::{Source, TestOptions, TestSettings};

use super::tidings::TELLS_ROUTES;
use crate::load::difficulty::{Set, parse_bool, set_rule};
use crate::rules::Rules;

/// Deterministic 32-bit seed of a number or a word, matching MaSzyna's `seed_of`.
pub fn seed_of(text: &str) -> u64 {
    if let Ok(number) = text.parse::<u32>() {
        return u64::from(number);
    }
    let mut hash = 0_u32;
    for byte in text.bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(byte));
    }
    u64::from(hash)
}

/// Default seed of a test run (`seed_of("test")`), used when neither `-seed` nor `randomseed` is given.
pub fn default_test_seed() -> u64 {
    seed_of("test")
}

/// `debuglog` where nothing else is said: the log in a file and in the window.
const USUAL_LOG: u32 = 3;

/// Settings gathered from `ini` lines and test command-line options.
#[derive(Clone, Debug)]
pub struct ParsedIni {
    /// Simulation rules.
    pub rules: Rules,
    /// Test-mode rules (`test.*`).
    pub test: TestSettings,
    /// Seed from `randomseed`, if given.
    pub seed: Option<u64>,
    /// Physics log mode (`physicslog` / `physicslog.trains`).
    pub physics_log: PhysicsLog,
    /// What the log has beside the usual: the bits of `debuglog`.
    pub debug_log: u32,
    /// Explicit `blackbox yes/no`, if set.
    pub black_box: Option<bool>,
    /// Setting warnings.
    pub faults: Vec<String>,
}

/// Splits `ini` lines into whitespace-separated tokens, stripping `//` comments.
fn tokenize(lines: &[String]) -> Vec<String> {
    let mut tokens = Vec::new();
    for line in lines {
        let active = line.split("//").next().unwrap_or_default();
        for word in active.split_whitespace() {
            tokens.push(word.to_owned());
        }
    }
    tokens
}

/// Parses test-mode settings and simulation rules from `ini` lines and command-line [`TestOptions`].
pub fn parse_ini(lines: &[String], options: &TestOptions, default_physics_log: bool) -> ParsedIni {
    // a test goes the same way every time, and nobody watches: no animals, and the weather doesn't change the braking
    let mut rules = Rules {
        animals: false,
        ..Rules::default()
    };
    rules.physics.weather.enabled = false;
    // and nobody is near: every train would go without its forces, which is what the tests are about. The
    // newer original has 5000 m by default, and its harness writes `physics.lod 0` into the settings of each test for the same reason
    rules.vehicles.kinematic_radius = 0.0;

    let mut test = TestSettings::default();
    test.apply(options);

    let tokens = tokenize(lines);
    let refs: Vec<&str> = tokens.iter().map(String::as_str).collect();
    let mut faults: Vec<String> = test
        .read(refs.iter().copied(), Source::Settings)
        .into_iter()
        .map(|fault| fault.to_string())
        .collect();

    let mut seed = None;
    // two switches, as in the original: `physicslog yes` writes them all whatever the other says
    let (mut every_log, mut train_logs) = (default_physics_log, false);
    let mut black_box = None;
    let mut debug_log = USUAL_LOG;

    let mut iter = refs.into_iter();
    while let Some(word) = iter.next() {
        let key = word.to_ascii_lowercase();
        if key.starts_with("test.") {
            // Consumed above by TestSettings::read; skip its value token if present.
            let _ = iter.next();
            continue;
        }
        match key.as_str() {
            "randomseed" => {
                if let Some(val) = iter.next() {
                    seed = Some(seed_of(val));
                }
            }
            "physicslog" => {
                if let Some(val) = iter.next().and_then(parse_bool) {
                    every_log = val;
                }
            }
            "physicslog.trains" => {
                if let Some(val) = iter.next().and_then(parse_bool) {
                    train_logs = val;
                }
            }
            "blackbox" => {
                if let Some(val) = iter.next().and_then(parse_bool) {
                    black_box = Some(val);
                }
            }
            "friction" => {
                if let Some(val) = iter.next().and_then(|word| word.parse::<f32>().ok())
                    && val.is_finite()
                    && val >= 0.0
                {
                    rules.vehicles.friction = val;
                }
            }
            "physics.lod" => {
                if let Some(val) = iter.next().and_then(|word| word.parse::<f64>().ok())
                    && val.is_finite()
                    && val >= 0.0
                {
                    rules.vehicles.kinematic_radius = val;
                }
            }
            "world.planet" => {
                if let Some(val) = iter.next().and_then(parse_bool) {
                    rules.physics.curved_world = val;
                }
            }
            // Known harmless / ignored display or cache settings in case ini blocks.
            "debuglog" => {
                debug_log = match iter.next().unwrap_or_default() {
                    "no" => 0,
                    word => word.parse().unwrap_or(USUAL_LOG),
                };
            }
            "file.binary.terrain"
            | "gfxrenderer"
            | "convertmodels"
            | "multiplelogs"
            | "fullscreen"
            | "fullscreenwindowed"
            | "width"
            | "height"
            | "inactivepause"
            | "soundenabled"
            | "timespeed" => {
                let _ = iter.next();
            }
            _ => {
                let value = iter.next().unwrap_or_default();
                match set_rule(&mut rules, &key, value) {
                    Set::Done => {}
                    Set::WrongValue => faults.push(format!("{key}: unknown value {value}")),
                    Set::Unknown => faults.push(format!("{key}: not known to the test mode, left out")),
                }
            }
        }
    }
    let physics_log = match (every_log, train_logs) {
        (true, _) => PhysicsLog::All,
        (false, true) => PhysicsLog::Trains,
        (false, false) => PhysicsLog::Off,
    };

    rules.drivers.physics_log = physics_log;
    rules.drivers.tells_route = debug_log & TELLS_ROUTES != 0;

    ParsedIni {
        rules,
        test,
        seed,
        physics_log,
        debug_log,
        black_box,
        faults,
    }
}

#[cfg(test)]
mod tests {
    use rsz_physics::settings::{BufferStops, CollisionModel, CouplerModel, DerailmentModel};

    use super::*;

    #[test]
    fn seed_matches_cpp_rule() {
        assert_eq!(seed_of("42"), 42);
        assert_eq!(seed_of("0"), 0);
        // "test": ((('t'*31 + 'e')*31 + 's')*31 + 't')
        let expected = ((116_u32 * 31 + 101) * 31 + 115) * 31 + 116;
        assert_eq!(default_test_seed(), u64::from(expected));
    }

    #[test]
    fn ini_keys_set_rules_and_test_options() {
        let lines = vec![
            "crashdamage no // comment".to_owned(),
            "couplerphysics all".to_owned(),
            "physics.derailment new".to_owned(),
            "physics.derailment.runthrough yes".to_owned(),
            "physics.derailment.trustlimits no".to_owned(),
            "physics.collisions old".to_owned(),
            "physics.collisions.road.junctions yes".to_owned(),
            "physics.bufferstops off".to_owned(),
            "ai.brakesetting.cw1 no".to_owned(),
            "friction 0.5".to_owned(),
            "randomseed hello".to_owned(),
            "test.timeout 120".to_owned(),
            "test.fail_on_derailment yes".to_owned(),
        ];
        let parsed = parse_ini(&lines, &TestOptions::default(), true);
        assert!(parsed.faults.is_empty(), "{:?}", parsed.faults);
        assert!(!parsed.rules.physics.crash_damage);
        assert_eq!(parsed.rules.physics.couplers, CouplerModel::All);
        assert_eq!(parsed.rules.physics.derailment, DerailmentModel::Physical);
        assert!(parsed.rules.physics.run_through_damage);
        assert!(!parsed.rules.physics.derailment_trust_limits);
        assert_eq!(parsed.rules.physics.collisions, CollisionModel::Old);
        assert!(parsed.rules.vehicles.road_junctions);
        assert_eq!(parsed.rules.physics.buffer_stops, BufferStops::Off);
        assert!(!parsed.rules.drivers.brakes_by_the_rules);
        assert_eq!(parsed.rules.vehicles.friction, 0.5);
        assert_eq!(parsed.seed, Some(seed_of("hello")));
        assert_eq!(parsed.test.timeout, 120.0);
        assert!(parsed.test.fail_on_derailment);
    }

    #[test]
    fn logs_of_all_win_over_those_of_trains_and_unknown_keys_are_told() {
        let read = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
            parse_ini(&lines, &TestOptions::default(), false)
        };
        assert_eq!(
            read(&["physicslog yes", "physicslog.trains no"]).physics_log,
            PhysicsLog::All
        );
        assert_eq!(read(&["physicslog.trains yes"]).physics_log, PhysicsLog::Trains);
        assert_eq!(read(&[]).physics_log, PhysicsLog::Off);
        let odd = read(&["physics.colisions new", "friction 0.5"]);
        assert_eq!(odd.faults.len(), 1, "{:?}", odd.faults);
        assert_eq!(odd.rules.vehicles.friction, 0.5);
    }

    #[test]
    fn trains_go_by_their_forces_though_no_player_is_near() {
        let radius = |lines: &[&str]| {
            let lines: Vec<String> = lines.iter().map(|line| (*line).to_owned()).collect();
            let read = parse_ini(&lines, &TestOptions::default(), false);
            assert!(read.faults.is_empty(), "{:?}", read.faults);
            read.rules.vehicles.kinematic_radius
        };
        assert_eq!(radius(&[]), 0.0);
        assert_eq!(radius(&["physics.lod 5000"]), 5000.0);
    }
}
