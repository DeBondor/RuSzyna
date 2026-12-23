// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp (Init), vehicle/pulleemode.h
//! The settings a scenery puts a vehicle down with, written after its coupling and split by dots: `3.BPX.WF20P50.TA.L45.H`.
//!
//! Each is told by its first letter, in either case: B the brake, W the wheels, T the temperature, L the most load, H hauled
//! dead. What the letter isn't known for is left out, as in the original.

use rsz_brakes::{BrakeDelays, BrakeStatus};
use rsz_core::VehicleId;
use rsz_physics::{Fleet, VehicleCommand};

/// The settings of the brake. A scenery may give any number of them at once; they are done in the order of the fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BrakeSettings {
    /// `G`: the setting of a goods train.
    pub goods: bool,
    /// `P`: that of a passenger train.
    pub passenger: bool,
    /// `R`: that of a fast train.
    pub rapid: bool,
    /// `M`: that with the magnetic brake.
    pub magnetic: bool,
    /// `<>`: cut out with the air left in it, which the test of the brake of the train is to find.
    pub cut_out: bool,
    /// `0`: cut out and empty.
    pub cut_out_empty: bool,
    /// `E`: the distributor and the pipes empty.
    pub drained: bool,
    /// `Q`: the reservoirs too.
    pub drained_whole: bool,
    /// `1`: one in ten cut out.
    pub tenth_cut_out: bool,
    /// `X`: a worn wagon: one in five cut out, and the levers of the setting by the load out of order.
    pub worn: bool,
    /// `T`: set to empty.
    pub empty: bool,
    /// `H`: set to loaded, the first step.
    pub half_loaded: bool,
    /// `F`: set to fully loaded.
    pub loaded: bool,
}

impl BrakeSettings {
    fn read(text: &str) -> Self {
        let has = |letter| text.contains(letter);
        Self {
            goods: has('G'),
            passenger: has('P'),
            rapid: has('R'),
            magnetic: has('M'),
            cut_out: text.contains("<>"),
            cut_out_empty: has('0'),
            drained: has('E'),
            drained_whole: has('Q'),
            tenth_cut_out: has('1'),
            worn: has('X'),
            empty: has('T'),
            half_loaded: has('H'),
            loaded: has('F'),
        }
    }
}

/// The settings of the wheels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WheelSettings {
    /// `F`: flats of a size.
    pub flat: u32,
    /// `R`: and up to so much more of them by chance.
    pub random_flat: u32,
    /// `P`: how likely the wheels have the flats at all \[%\].
    pub flat_chance: u32,
    /// `H`: how likely the bogies sway \[%\].
    pub hunting_chance: Option<u32>,
}

/// A setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parameter {
    /// `B`
    Brakes(BrakeSettings),
    /// `W`
    Wheels(WheelSettings),
    /// `TA`: the engine as cold as the air.
    Cold,
    /// `L`: the most it can carry.
    MaxLoad(u32),
}

/// The settings of a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parameters {
    /// In the order they are given.
    pub list: Vec<Parameter>,
    /// `H`: prepared for being hauled dead. Nobody drives such a vehicle, whatever its crew entry says.
    pub hauled: bool,
}

/// The number at the start of the text, and what follows it. None is 0; one past the range is the most.
fn number(text: &str) -> (u32, &str) {
    let end = text
        .find(|letter: char| !letter.is_ascii_digit())
        .unwrap_or(text.len());
    let (digits, rest) = text.split_at(end);
    let value = if digits.is_empty() {
        0
    } else {
        digits.parse().unwrap_or(u32::MAX)
    };
    (value.min(1_000_000), rest)
}

fn wheels(mut text: &str) -> WheelSettings {
    let mut wheels = WheelSettings {
        flat: 0,
        random_flat: 0,
        flat_chance: 100,
        hunting_chance: None,
    };
    while let Some(key) = text.chars().next() {
        text = &text[key.len_utf8()..];
        if matches!(key, 'F' | 'R' | 'P' | 'H') {
            let value;
            (value, text) = number(text);
            match key {
                'F' => wheels.flat = value,
                'R' => wheels.random_flat = value,
                'P' => wheels.flat_chance = value,
                _ => wheels.hunting_chance = Some(value),
            }
        }
    }
    wheels
}

impl Parameters {
    /// Reads the text after the first dot of the coupling of a vehicle.
    pub fn read(text: &str) -> Self {
        let mut read = Self::default();
        for parameter in text.split('.') {
            let parameter = parameter.to_ascii_uppercase();
            let mut letters = parameter.chars();
            let Some(first) = letters.next() else { continue };
            let rest = letters.as_str();
            match first {
                'B' => read.list.push(Parameter::Brakes(BrakeSettings::read(rest))),
                // a single letter after it sets nothing
                'W' if parameter.len() >= 3 => read.list.push(Parameter::Wheels(wheels(rest))),
                'T' if rest.contains('A') => read.list.push(Parameter::Cold),
                'L' if !rest.is_empty() => read.list.push(Parameter::MaxLoad(number(rest).0)),
                'H' => read.hauled = true,
                _ => {}
            }
        }
        read
    }

    /// Sets a vehicle just put down up by them. `air_temperature` is that of the scenery \[degrees C\].
    pub fn apply(&self, fleet: &mut Fleet, id: VehicleId, air_temperature: f32) {
        // the commands go to a vehicle there is, and are within their ranges, so they can't fail
        let command = |fleet: &mut Fleet, command| {
            let _ = fleet.command(id, command);
        };
        for parameter in &self.list {
            match parameter {
                Parameter::Brakes(brakes) => brakes.apply(fleet, id),
                Parameter::Wheels(wheels) => {
                    if let Some(chance) = wheels.hunting_chance {
                        let on = draw(fleet, id, 100.0) < f64::from(chance);
                        command(fleet, VehicleCommand::SetTruckHunting { on });
                    }
                    if draw(fleet, id, 100.0) <= f64::from(wheels.flat_chance) {
                        let flat = f64::from(wheels.flat) + draw(fleet, id, f64::from(wheels.random_flat));
                        fleet
                            .vehicle_mut(id)
                            .into_iter()
                            .for_each(|vehicle| vehicle.state.body.wheels.flat += flat);
                    }
                }
                Parameter::Cold => command(
                    fleet,
                    VehicleCommand::DieselHeatSet {
                        value: air_temperature,
                    },
                ),
                Parameter::MaxLoad(most) => {
                    if let Some(vehicle) = fleet.vehicle_mut(id) {
                        vehicle.state.load.capacity = *most as f32;
                    }
                }
            }
        }
        if self.hauled {
            // once the rest is set: the hand brake and the spring brake let go, the battery is off
            command(fleet, VehicleCommand::PulleeModeSwitch { on: true });
        }
    }
}

/// A number from 0 to another by the dice of the vehicle.
fn draw(fleet: &mut Fleet, id: VehicleId, most: f64) -> f64 {
    fleet
        .vehicle_mut(id)
        .map_or(0.0, |vehicle| vehicle.state.rng.range(0.0, most))
}

impl BrakeSettings {
    fn apply(&self, fleet: &mut Fleet, id: VehicleId) {
        let command = |fleet: &mut Fleet, command| {
            let _ = fleet.command(id, command);
        };
        for (given, setting) in [
            (self.goods, BrakeDelays::G),
            (self.passenger, BrakeDelays::P),
            (self.rapid || self.magnetic, BrakeDelays::R),
            (self.magnetic, BrakeDelays::R | BrakeDelays::M),
        ] {
            if given {
                command(fleet, VehicleCommand::BrakeDelaySwitch { setting });
            }
        }
        let cut_out = |fleet: &mut Fleet| {
            command(
                fleet,
                VehicleCommand::CutOutBrake {
                    on: true,
                    by_inspector: false,
                },
            );
        };
        if self.cut_out
            && let Some(vehicle) = fleet.vehicle_mut(id)
        {
            vehicle
                .state
                .air
                .brakes
                .distributor
                .base_mut()
                .status
                .insert(BrakeStatus::CUT_OUT);
        }
        if self.cut_out_empty {
            cut_out(fleet);
        }
        for (given, whole) in [(self.drained, false), (self.drained_whole, true)] {
            if given && let Some(vehicle) = fleet.vehicle_mut(id) {
                vehicle.drain(whole);
            }
        }
        if self.tenth_cut_out && draw(fleet, id, 10.0) < 1.0 {
            cut_out(fleet);
        }
        if self.worn {
            if draw(fleet, id, 100.0) < 20.0 {
                cut_out(fleet);
            }
            let has_levers = |vehicle: &rsz_physics::Vehicle| {
                let [empty, loaded] = vehicle.state.individual.lever_ratios;
                loaded * empty > 0.01
            };
            if fleet.vehicle(id).is_some_and(has_levers) {
                let chance = draw(fleet, id, 100.0);
                if let Some(vehicle) = fleet.vehicle_mut(id) {
                    let ratios = &mut vehicle.state.individual.lever_ratios;
                    *ratios = worn_levers(*ratios, chance);
                }
            }
        }
        let (up, down) = (VehicleCommand::IncBrakeMult, VehicleCommand::DecBrakeMult);
        for (given, steps) in [
            (self.empty, [Some(&down), Some(&down), None]),
            // on a wagon with only two settings it stays at empty
            (self.half_loaded, [Some(&up), Some(&up), Some(&down)]),
            (self.loaded, [Some(&up), Some(&up), None]),
        ] {
            for step in steps.into_iter().flatten().filter(|_| given) {
                command(fleet, step.clone());
            }
        }
    }
}

/// The levers of a worn wagon, by a number from 0 to 100: both the same, both weaker, or stuck on empty or on loaded.
fn worn_levers([empty, loaded]: [f64; 2], chance: f64) -> [f64; 2] {
    if chance < 20.0 {
        [(loaded + empty) / 2.0; 2]
    } else if chance < 70.0 {
        [empty * 0.50, loaded * 0.75]
    } else if chance < 80.0 {
        [empty; 2]
    } else {
        [loaded; 2]
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_physics::rig::Rig;

    use super::*;

    #[test]
    fn hauled_dead_is_asked_for_by_the_first_letter() {
        // tests/unit/test_pullee.cpp
        for (text, expected) in [
            ("H", true),
            ("h", true),
            ("BG.H", true),
            ("H.BG", true),
            ("BP.WF10.h.TA", true),
            // the letters after it are for later
            ("HX", true),
            ("", false),
            ("BG", false),
            // the H of the wheels is the swaying of the bogies
            ("WH25", false),
            ("BR.WF5R10P50H25.TA.L50", false),
            ("0", false),
        ] {
            assert_eq!(Parameters::read(text).hauled, expected, "{text}");
        }
    }

    #[test]
    fn the_settings_are_told_by_their_letters() {
        let read = Parameters::read("bpx<>.wf20r5p50h30.TA.L45t.Z.W1.L.T.TX");
        let brakes = BrakeSettings {
            passenger: true,
            worn: true,
            cut_out: true,
            ..BrakeSettings::default()
        };
        let wheels = WheelSettings {
            flat: 20,
            random_flat: 5,
            flat_chance: 50,
            hunting_chance: Some(30),
        };
        assert_eq!(
            read.list,
            [
                Parameter::Brakes(brakes),
                Parameter::Wheels(wheels),
                Parameter::Cold,
                Parameter::MaxLoad(45),
            ]
        );
        assert!(!read.hauled);
        // without a number a key is 0, letters without a meaning are passed over
        let only = |text| match Parameters::read(text).list[..] {
            [Parameter::Wheels(wheels)] => wheels,
            _ => panic!("{text}"),
        };
        assert_eq!(
            only("WXFP"),
            WheelSettings {
                flat: 0,
                random_flat: 0,
                flat_chance: 0,
                hunting_chance: None
            }
        );
        assert_eq!(only("WF99999999999").flat, 1_000_000);
    }

    fn put(text: &str, change: impl FnOnce(&mut rsz_vehicle_def::fiz::FizDef)) -> (Rig, VehicleId) {
        let mut rig = Rig::new();
        let id = rig.add_with("wagon", |fiz| {
            fiz.brakes.distributor = rsz_vehicle_def::fiz::DistributorKind::K;
            fiz.brakes.distributor_size = 14;
            fiz.brakes.valve_volume = 14.0;
            fiz.brakes.pipe_section = 0.507;
            fiz.brakes.max_cylinder_pressure.loaded = 3.8;
            change(fiz);
        });
        Parameters::read(text).apply(&mut rig.fleet, id, -12.0);
        (rig, id)
    }

    #[test]
    fn a_wagon_is_put_down_by_its_settings() {
        let (rig, id) = put("BE.L45.WF20P100H100", |_| {});
        let state = rig.state(id);
        assert_eq!(state.load.capacity, 45.0);
        assert_eq!(state.body.wheels.flat, 20.0);
        assert!(state.body.wheels.hunting);
        assert_eq!(state.air.brake_pipe.reservoir.pressure(), 0.0);
        assert!(
            !state
                .air
                .brakes
                .distributor
                .base()
                .status
                .contains(BrakeStatus::CUT_OUT)
        );
        let (rig, id) = put("B<>", |_| {});
        let state = rig.state(id);
        assert!(
            state
                .air
                .brakes
                .distributor
                .base()
                .status
                .contains(BrakeStatus::CUT_OUT)
        );
        assert!(state.air.brake_pipe.reservoir.pressure() > 4.0);
        let (rig, id) = put("WF20P0.H", |_| {});
        assert_eq!(rig.state(id).body.wheels.flat, 0.0);
        assert!(rig.state(id).cab.pullee_mode);
    }

    #[test]
    fn a_worn_wagon_has_its_levers_out_of_order() {
        assert_eq!(worn_levers([2.0, 4.0], 0.0), [3.0, 3.0]);
        assert_eq!(worn_levers([2.0, 4.0], 20.0), [1.0, 3.0]);
        assert_eq!(worn_levers([2.0, 4.0], 70.0), [2.0, 2.0]);
        assert_eq!(worn_levers([2.0, 4.0], 80.0), [4.0, 4.0]);
        // one without a setting by the load has none to wear
        let (rig, id) = put("BX", |fiz| fiz.brakes.cylinders.lever_ratio = [6.0, 6.0, 0.0]);
        assert_eq!(rig.state(id).individual.lever_ratios, [6.0, 0.0]);
        let (rig, id) = put("BX", |fiz| fiz.brakes.cylinders.lever_ratio = [6.0, 6.0, 11.0]);
        assert_ne!(rig.state(id).individual.lever_ratios, [6.0, 11.0]);
    }

    proptest! {
        #[test]
        fn garbage_is_read(text in ".{0,60}") {
            let _ = Parameters::read(&text);
        }

        #[test]
        fn garbage_of_known_letters_is_read(text in "[BWTLHF0-9.<>PRXéł]{0,60}") {
            let read = Parameters::read(&text);
            prop_assert!(read.list.len() <= text.len());
        }
    }
}
