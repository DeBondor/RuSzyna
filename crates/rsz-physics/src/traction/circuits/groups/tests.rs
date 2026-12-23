// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_series_motor_groups_characterisation.cpp
use rsz_dynamics::series_motor::SeriesMotor;
use rsz_vehicle_def::fiz;

use super::*;

struct LinearSource;

impl VoltageSource for LinearSource {
    fn voltage(&self, current: f64) -> f64 {
        620.0 - 0.05 * current
    }
    fn slope(&self, _: f64) -> f64 {
        -0.05
    }
    fn open_voltage(&self) -> f64 {
        620.0
    }
}

/// The hash of the original: the values rounded, so that the last bits of its library don't matter.
struct Fingerprint(u64);

impl Fingerprint {
    fn add(&mut self, value: f64) {
        self.0 ^= (value * 1e4).round() as i64 as u64;
        self.0 = self.0.wrapping_mul(1_099_511_628_211);
    }

    fn add_flag(&mut self, value: bool) {
        self.add(if value { 1.0 } else { 2.0 });
    }
}

fn motor() -> SeriesMotor {
    SeriesMotor {
        flux_saturation: 0.9,
        flux_knee: 300.0,
        flux_slope: 0.0004,
        armature_reaction: 0.05,
        resistance: 0.12,
        idle_loss: 6000.0,
        load_loss: 4000.0,
        rated_speed: 600.0,
        rated_current: 800.0,
        ..SeriesMotor::default()
    }
}

/// One case of the grid: 8 steps, each printed.
fn run_case(
    config: &fiz::MotorGroups,
    closed: usize,
    stage: i32,
    speed: f64,
    blowers: bool,
    print: &mut Fingerprint,
) {
    let motor = motor();
    let mut input = MotorGroupsInputs {
        closed: std::array::from_fn(|group| (closed >> group) & 1 != 0),
        stage,
        blowers,
        dt: 0.1,
        ..MotorGroupsInputs::default()
    };
    for (index, omega) in input.omega.iter_mut().enumerate().take(config.motors()) {
        *omega = speed * (1.0 + 0.04 * (index % 3) as f64);
    }
    let mut state = MotorGroupsState::default();
    for step in 0..8 {
        input.ambient = 15.0 + f64::from(step);
        let result = state.update(config, &motor, &input, &LinearSource);
        print.add(result.current);
        print.add(result.voltage);
        result.moments.iter().for_each(|moment| print.add(*moment));
        print.add_flag(state.slipping);
        print.add_flag(state.is_any_tripped());
        for group in 0..MAX_GROUPS {
            print.add(state.currents[group]);
            print.add(state.slip_voltages[group]);
            print.add_flag(state.tripped[group]);
        }
        state
            .temperatures
            .iter()
            .for_each(|temperature| print.add(*temperature));
        print.add(state.voltage);
    }
}

#[test]
fn a_grid_of_groups_gives_what_the_original_gives() {
    let mut print = Fingerprint(14_695_981_039_346_656_037);
    let mut cases = 0;
    for groups in [2, 3] {
        for by_bogie in [false, true] {
            for overcurrent in [0.0, 1500.0] {
                for slip_voltage in [0.0, 20.0] {
                    let config = fiz::MotorGroups {
                        groups,
                        in_series: 2,
                        by_bogie,
                        overcurrent,
                        slip_voltage,
                        field_shares: vec![1.0, 0.6, 0.4],
                        ..Default::default()
                    };
                    for closed in 0..1_usize << groups {
                        for stage in 0..3 {
                            for speed in [0.0, 60.0, 180.0] {
                                for blowers in [false, true] {
                                    run_case(&config, closed, stage, speed, blowers, &mut print);
                                    cases += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 1728);
    assert_eq!(format!("{:016x}", print.0), "bec382af7bfeca6d");
}

#[test]
fn no_groups_or_no_time_does_nothing() {
    let mut state = MotorGroupsState::default();
    let input = MotorGroupsInputs {
        dt: 0.1,
        ..MotorGroupsInputs::default()
    };
    let none = fiz::MotorGroups::default();
    let two = fiz::MotorGroups {
        groups: 2,
        in_series: 2,
        ..Default::default()
    };
    assert_eq!(
        state.update(&none, &motor(), &input, &LinearSource),
        MotorGroupsResult::default()
    );
    let still = MotorGroupsInputs { dt: 0.0, ..input };
    assert_eq!(
        state.update(&two, &motor(), &still, &LinearSource),
        MotorGroupsResult::default()
    );
    assert_eq!(state, MotorGroupsState::default());
}

fn two_by_bogie() -> fiz::MotorGroups {
    fiz::MotorGroups {
        groups: 2,
        in_series: 2,
        by_bogie: true,
        field_shunt_resistance: 0.05,
        bridge_resistance: 0.5,
        bridge_current: 20.0,
        bridge_delay: 0.25,
        ..Default::default()
    }
}

#[test]
fn a_bogie_slipping_drives_a_current_through_the_bridge_and_its_relay_picks_up_after_its_delay() {
    let config = two_by_bogie();
    let mut state = MotorGroupsState::default();
    let mut input = MotorGroupsInputs {
        omega: [40.0; MAX_MOTORS],
        closed: [true, true, false, false],
        dt: 0.1,
        ..MotorGroupsInputs::default()
    };
    let even = state.update(&config, &motor(), &input, &LinearSource);
    assert!(state.bridge_current.abs() < 0.1 && !state.slipping);
    assert!((state.currents[0] - state.currents[1]).abs() < 0.1);
    assert!((even.voltage - LinearSource.voltage(even.current)).abs() < 1e-9);
    // the first bogie runs away: more voltage on its armatures, so the bridge carries it to the second one
    input.omega[0] = 60.0;
    input.omega[1] = 60.0;
    for slipping in [false, false, true] {
        state.update(&config, &motor(), &input, &LinearSource);
        assert_eq!(state.slipping, slipping);
    }
    assert!(state.bridge_current > 20.0);
    assert!((state.armature_currents[0] - (state.currents[0] - state.bridge_current)).abs() < 1e-9);
    assert!((state.armature_currents[1] - (state.currents[1] + state.bridge_current)).abs() < 1e-9);
    // taken out of the circuit by the disconnector, it carries nothing
    input.bridge_in = false;
    state.update(&config, &motor(), &input, &LinearSource);
    assert!(state.bridge_current == 0.0 && !state.slipping && state.bridge_timer == 0.0);
}

#[test]
fn the_resistor_across_the_fields_leaves_them_its_share_of_the_current() {
    let config = two_by_bogie();
    let mut state = MotorGroupsState::default();
    let input = MotorGroupsInputs {
        omega: [40.0; MAX_MOTORS],
        closed: [true, true, false, false],
        shunted: [true, false, false, false],
        dt: 0.1,
        ..MotorGroupsInputs::default()
    };
    state.update(&config, &motor(), &input, &LinearSource);
    let fields = 2.0 * motor().field_resistance(20.0);
    assert_eq!(state.group_field_shares[0], 0.05 / (0.05 + fields));
    assert_eq!(state.group_field_shares[1], 1.0);
    // the weaker field gives less voltage against the generator, so the group takes more
    assert!(state.currents[0] > state.currents[1]);
    assert_eq!(stages(&config), 1);
}

#[test]
fn the_groups_take_a_motor_of_each_bogie_in_turn_unless_told_otherwise() {
    let mut config = fiz::MotorGroups {
        groups: 3,
        in_series: 2,
        field_shares: vec![1.0, 0.6, 0.4],
        ..Default::default()
    };
    let all = |config: &fiz::MotorGroups| {
        [0, 1, 2].map(|group| [0, 1].map(|place| motor_index(config, group, place)))
    };
    assert_eq!(all(&config), [[0, 3], [1, 4], [2, 5]]);
    config.by_bogie = true;
    assert_eq!(all(&config), [[0, 1], [2, 3], [4, 5]]);
    assert_eq!(
        [-1, 0, 1, 2, 5].map(|stage| field_share(&config, stage)),
        [1.0, 1.0, 0.6, 0.4, 0.4]
    );
}
