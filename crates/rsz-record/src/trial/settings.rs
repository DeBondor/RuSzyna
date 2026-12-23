// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationtestrules.cpp, utilities/Globals.cpp (ConfigParseTest)
//! The settings of a test run.

use rsz_text::{FromToken, Parsed};
use serde::{Deserialize, Serialize};

/// The time a scenery gets to load, on top of the time of the simulation, when no limit in real time is given \[s\].
const LOADING: f64 = 600.0;
/// The time of a frame: three steps of the physics \[s\].
const FRAME: f64 = 0.03;
/// All keys of a test run.
const KEYS: [&str; 11] = [
    "test.timeout",
    "test.wall_timeout",
    "test.standstill",
    "test.pass_on_standstill",
    "test.fail_if_stop_overran",
    "test.no_movement_before_pass",
    "test.fail_on_derailment",
    "test.vehicle",
    "test.step",
    "test.noassets",
    "test.roadtraffic",
];
/// The longest frame: twenty steps.
const LONGEST_FRAME: f64 = 0.2;

/// What is wrong with the settings or the options of a test run.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SettingFault {
    /// Not a key of a test run.
    #[error("{0} is no setting of a test run")]
    UnknownKey(String),
    /// A key the scenery may not set.
    #[error("{0} can't be set by a scenery, which is being loaded by it already")]
    NotFromScenery(String),
    /// A key without its value, or with a wrong one.
    #[error("{key} needs a value, found \"{found}\"")]
    BadValue {
        /// The key.
        key: String,
        /// What stood there.
        found: String,
    },
    /// An option of the command line without a number of seconds.
    #[error("{0} needs a number of seconds")]
    SecondsNeeded(String),
    /// `--test-no-assets` without `--test`: a game can't do without its assets.
    #[error("--test-no-assets needs --test")]
    TestNeeded,
}

/// Where settings come from: some may not be changed by a scenery, which is being loaded by them already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The settings files.
    Settings,
    /// The `config` block of a scenery.
    Scenery,
}

/// The settings of a test run, the keys `test.*`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TestSettings {
    /// `test.timeout`: the time of the simulation \[s\] after which the run ends, 0 for never.
    pub timeout: f64,
    /// `test.wall_timeout`: the same in real time since the start of the program, loading included. For the default see
    /// [`wall_clock_limit`].
    pub wall_timeout: Option<f64>,
    /// `test.standstill`: how long the tested trains may stand without a result \[s\], 0 for ever.
    pub standstill: f64,
    /// `test.pass_on_standstill`: that end is a pass.
    pub pass_on_standstill: bool,
    /// `test.fail_if_stop_overran`: a signal passed at stop ends the run.
    pub fail_if_stop_overran: bool,
    /// `test.no_movement_before_pass`: a pass waits until the tested trains stand.
    pub no_movement_before_pass: bool,
    /// `test.fail_on_derailment`: a derailment of a tested train ends the run.
    pub fail_on_derailment: bool,
    /// `test.vehicle`, once for each train under test: the trains of these vehicles, as they are at the moment. None for all
    /// vehicles.
    pub vehicles: Vec<String>,
    /// `test.step`: the time of a frame \[s\], see [`frame_step`](Self::frame_step).
    pub step: f64,
    /// `test.noassets`: without pictures, sounds, terrain and the models of the scenery. Not from a scenery.
    pub no_assets: bool,
    /// `test.roadtraffic`: with the road vehicles, which are left out along with the assets. Not from a scenery.
    pub road_traffic: bool,
    /// The two limits were given on the command line, which wins.
    pub(super) fixed: [bool; 2],
}

impl Default for TestSettings {
    fn default() -> Self {
        Self {
            timeout: 3600.0,
            wall_timeout: None,
            standstill: 300.0,
            pass_on_standstill: false,
            fail_if_stop_overran: true,
            no_movement_before_pass: true,
            fail_on_derailment: false,
            vehicles: Vec::new(),
            step: 0.0,
            no_assets: false,
            road_traffic: false,
            fixed: [false; 2],
        }
    }
}

impl TestSettings {
    /// Takes the options of the command line, which win over what is read afterwards.
    pub fn apply(&mut self, options: &TestOptions) {
        if let Some(timeout) = options.timeout {
            self.timeout = timeout;
            self.fixed[0] = true;
        }
        if options.wall_timeout.is_some() {
            self.wall_timeout = options.wall_timeout;
            self.fixed[1] = true;
        }
        self.no_assets |= options.no_assets;
    }

    /// Reads the `test.*` keys of the words of a `config` block or of a settings file; the others are passed over. A key without
    /// its value, or with a wrong one, keeps what it was and is told of.
    pub fn read<'w>(
        &mut self,
        words: impl IntoIterator<Item = &'w str>,
        source: Source,
    ) -> Vec<SettingFault> {
        let mut faults = Vec::new();
        let mut words = words.into_iter().peekable();
        while let Some(word) = words.next() {
            let key = word.to_ascii_lowercase();
            if !key.starts_with("test.") {
                continue;
            }
            if !KEYS.contains(&key.as_str()) {
                faults.push(SettingFault::UnknownKey(key));
                words.next_if(|word| !KEYS.contains(&word.to_ascii_lowercase().as_str()));
                continue;
            }
            let old = (self.no_assets, self.road_traffic, self.timeout, self.wall_timeout);
            // the value which follows, but not the key of the next setting
            let value = words.next_if(|word| !KEYS.contains(&word.to_ascii_lowercase().as_str()));
            let [timeout_fixed, wall_fixed] = self.fixed;
            let read = match key.as_str() {
                "test.timeout" => seconds(value).map(|value| self.timeout = value),
                "test.wall_timeout" => seconds(value).map(|value| self.wall_timeout = Some(value)),
                "test.standstill" => seconds(value).map(|value| self.standstill = value),
                "test.step" => seconds(value).map(|value| self.step = value),
                "test.pass_on_standstill" => switch(value).map(|value| self.pass_on_standstill = value),
                "test.fail_if_stop_overran" => switch(value).map(|value| self.fail_if_stop_overran = value),
                "test.no_movement_before_pass" => {
                    switch(value).map(|value| self.no_movement_before_pass = value)
                }
                "test.fail_on_derailment" => switch(value).map(|value| self.fail_on_derailment = value),
                "test.noassets" => switch(value).map(|value| self.no_assets = value),
                "test.roadtraffic" => switch(value).map(|value| self.road_traffic = value),
                "test.vehicle" => value.filter(|name| !name.is_empty()).map(|name| {
                    // names are told apart without regard to the case
                    let name = name.to_lowercase();
                    if !self.vehicles.contains(&name) {
                        self.vehicles.push(name);
                    }
                }),
                _ => None,
            };
            if timeout_fixed {
                self.timeout = old.2;
            }
            if wall_fixed {
                self.wall_timeout = old.3;
            }
            if source == Source::Scenery && (self.no_assets, self.road_traffic) != (old.0, old.1) {
                (self.no_assets, self.road_traffic) = (old.0, old.1);
                faults.push(SettingFault::NotFromScenery(key.clone()));
            }
            if read.is_none() {
                let found = value.unwrap_or_default().to_owned();
                faults.push(SettingFault::BadValue { key, found });
            }
        }
        faults
    }

    /// The time of the simulation in a frame \[s\]: between one step of the physics and twenty, three if it isn't set.
    pub fn frame_step(&self) -> f64 {
        if self.step > 0.0 {
            self.step.clamp(rsz_core::PHYSICS_DT, LONGEST_FRAME)
        } else {
            FRAME
        }
    }

    /// The limit in real time \[s\] of this run, 0 for none.
    pub fn wall_clock_limit(&self) -> f64 {
        wall_clock_limit(self.wall_timeout, self.timeout)
    }
}

fn value<T: FromToken>(word: Option<&str>) -> Option<T> {
    match T::from_token(word?) {
        Parsed::Exact(value) | Parsed::Loose(value) => Some(value),
        Parsed::Bad => None,
    }
}

fn seconds(word: Option<&str>) -> Option<f64> {
    value::<f64>(word).map(|seconds| seconds.max(0.0))
}

fn switch(word: Option<&str>) -> Option<bool> {
    value(word)
}

/// The limit in real time \[s\], 0 for none: the one given, or the time of the simulation and ten minutes for the loading, so that
/// a run at least as fast as real time is never cut short. Without a limit for the simulation there is none either.
pub fn wall_clock_limit(given: Option<f64>, timeout: f64) -> f64 {
    given.unwrap_or(if timeout > 0.0 { timeout + LOADING } else { 0.0 })
}

/// Seconds on a command line: a number which isn't negative, and nothing else.
pub fn parse_seconds(text: &str) -> Option<f64> {
    let number = text.starts_with(|first: char| first.is_ascii_digit() || first == '.');
    text.parse::<f64>()
        .ok()
        .filter(|value| number && value.is_finite())
}

/// The options of a test run on a command line written as for the original.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestOptions {
    /// `--test`.
    pub enabled: bool,
    /// `--test-timeout SECONDS` of the simulation.
    pub timeout: Option<f64>,
    /// `--test-wall-timeout SECONDS` of real time.
    pub wall_timeout: Option<f64>,
    /// `--test-no-assets`.
    pub no_assets: bool,
}

impl TestOptions {
    /// Picks them out of the arguments, without the name of the program. The values of other options are passed over, so a
    /// scenery named like an option isn't one; options which aren't known are left to others.
    pub fn parse<'a>(arguments: impl IntoIterator<Item = &'a str>) -> Result<Self, SettingFault> {
        let mut found = Self::default();
        let mut arguments = arguments.into_iter();
        let mut fault = None;
        while let Some(option) = arguments.next() {
            match option {
                "--test" => found.enabled = true,
                "--test-no-assets" => found.no_assets = true,
                "--test-timeout" | "--test-wall-timeout" => {
                    let seconds = arguments.next().and_then(parse_seconds);
                    if seconds.is_none() {
                        // a typo mustn't turn a limit off
                        fault.get_or_insert_with(|| SettingFault::SecondsNeeded(option.to_owned()));
                    } else if option == "--test-timeout" {
                        found.timeout = seconds;
                    } else {
                        found.wall_timeout = seconds;
                    }
                }
                "-s" | "-v" | "-seed" | "-ini" | "--load-snapshot" => _ = arguments.next(),
                "--snapshot-at" => _ = arguments.nth(1),
                _ => {}
            }
        }
        if found.no_assets && !found.enabled {
            fault.get_or_insert(SettingFault::TestNeeded);
        }
        fault.map_or(Ok(found), Err)
    }
}
