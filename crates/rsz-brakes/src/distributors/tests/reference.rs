// SPDX-License-Identifier: MPL-2.0
//! The valves against the C++, bit for bit. A program linked with `physics/brakes.cpp` and `physics/oerlikonest.cpp` went
//! through the same courses as here.

use super::super::{Distributor, DistributorConfig, DistributorInput, InitialState, west::West};
use super::valves::REFERENCES;
use crate::flags::{BrakeDelays, BrakeStatus, UniversalButtons};
use crate::flow::clamp;

/// The hash of the C++ test: FNV-1a over whole numbers.
struct Print(u64);

impl Print {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn int(&mut self, value: u64) {
        self.0 = (self.0 ^ value).wrapping_mul(0x0100_0000_01b3);
    }

    fn real(&mut self, value: f64) {
        assert!(value.is_finite());
        self.int(value.to_bits());
    }
}

/// SplitMix64, the same as in the program.
struct Dice(u64);

impl Dice {
    fn below(&mut self, count: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % count
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// A valve through 100 000 steps, with something of what a vehicle does to it changed every 25 of them.
fn course(valve: &mut dyn Distributor, start: f64, dt: f64, seed: u64) -> u64 {
    let mut dice = Dice(seed);
    let mut print = Print::new();
    let (mut pipe, mut target, mut rate) = (start, start, 0.01);
    let (mut speed, mut main) = (0.0, 8.0);
    for step in 0..100_000 {
        if step % 25 == 0 {
            match dice.below(24) {
                0..9 => {
                    target = dice.one(&[5.0, 5.0, 4.7, 4.5, 4.2, 3.8, 3.5, 3.0, 0.0, 5.4]);
                    rate = dice.one(&[0.002, 0.01, 0.05, 10.0]);
                }
                9 => valve.set_local_pressure(dice.one(&[0.0, 0.1, 0.4, 1.5, 3.8])),
                10 => valve.set_ep(dice.one(&[0.0, 1.0, -1.0, 0.5, 0.75, 1.25, -0.5, 2.9])),
                11 => valve.weigh(dice.one(&[1.5, 2.6, 10.0, 20.0, 35.0, 60.0, 80.0])),
                12 => valve.base_mut().set_releaser(dice.below(2) == 1),
                13 => {
                    let state = dice.below(4);
                    valve.base_mut().set_anti_slip(state / 2 == 1, state % 2 == 1);
                }
                14 => {
                    valve.base_mut().buttons = dice.one(&[
                        UniversalButtons::NONE,
                        UniversalButtons::RELEASE,
                        UniversalButtons::ANTI_SLIP_BRAKE,
                        UniversalButtons::RELEASE | UniversalButtons::ANTI_SLIP_BRAKE,
                    ]);
                }
                15 => valve.set_electrodynamic(dice.one(&[0.0, 0.1, 0.5, 1.0, 1.5])),
                16 => {
                    let delay = dice.one(&[
                        BrakeDelays::G,
                        BrakeDelays::P,
                        BrakeDelays::R,
                        BrakeDelays::R | BrakeDelays::M,
                    ]);
                    print.int(valve.base_mut().set_delay(delay).into());
                }
                17..20 => speed = dice.one(&[0.0, 30.0, 49.0, 52.0, 60.0, 72.0, 80.0, 120.0]),
                20 => valve.leak(0.05),
                21 => {
                    if dice.below(8) == 0 {
                        valve.empty();
                    }
                }
                22 => main = dice.one(&[0.0, 5.0, 8.0, 10.0]),
                _ => {}
            }
            print.real(valve.electrodynamic_pressure());
            print.real(valve.brake_ratio(0.3));
            print.real(valve.rapid_ratio(speed));
            print.int(valve.base_mut().take_sounds().bits().into());
        }
        pipe += clamp(target - pipe, -rate, rate);
        print.real(valve.step(&DistributorInput { pipe, dt, speed }));
        print.real(valve.main_pipe_flow(main, dt));
        print.real(valve.base().cylinder_pressure());
        print.real(valve.base().auxiliary_pressure());
        print.real(valve.base().chamber_pressure());
        print.real(valve.control_pressure());
        print.int(valve.base().status.bits().into());
    }
    print.0
}

#[test]
fn random_courses_give_the_bits_of_the_original() {
    let mut wrong = Vec::new();
    for reference in REFERENCES {
        for (seed, expected) in [1, 2].into_iter().zip(reference.courses) {
            let mut valve = reference.make();
            if course(&mut *valve, reference.start.0, reference.dt, seed) != expected {
                wrong.push((reference.name, seed));
            }
        }
    }
    assert!(wrong.is_empty(), "not as the C++: {wrong:?}");
}

/// tests/unit/test_west_getpf_characterisation.cpp: a grid of start states through a schedule of pipe pressures.
#[test]
fn the_westinghouse_grid_of_the_original() {
    const SCHEDULE: [f64; 24] = [
        5.0, 5.0, 4.9, 4.6, 4.2, 3.8, 3.5, 3.4, 3.4, 3.6, 4.0, 4.5, 5.0, 5.2, 5.4, 5.4, 4.0, 2.0, 0.5, 0.0,
        1.0, 3.0, 5.0, 5.4,
    ];
    let config = DistributorConfig {
        max_pressure: 3.8,
        cylinder_radius: 0.2032,
        cylinder_stroke: 0.14,
        auxiliary_volume: 100.0,
        cylinder_count: 1,
        delays: BrakeDelays::G | BrakeDelays::P,
        friction: crate::FrictionPair::P10Bgu,
    };
    let statuses = [
        BrakeStatus::NONE,
        BrakeStatus::HOLD,
        BrakeStatus::HOLD | BrakeStatus::APPLY,
        BrakeStatus::RELEASER,
        BrakeStatus::HOLD | BrakeStatus::RELEASER,
        BrakeStatus::APPLY,
    ];
    let mut print = Print::new();
    let mut cases = 0;
    let mut run = |status, (pipe, pipe_high), cylinder, local, ep, mass| {
        let mut valve = West::new(&config);
        valve.init(&InitialState {
            pipe,
            pipe_high,
            pipe_low: 0.0,
            cylinder,
            delay: BrakeDelays::G,
        });
        valve.set_load_weighing(20.0, 60.0, 1.5);
        valve.weigh(mass);
        valve.base.status = status;
        valve.set_local_pressure(local);
        valve.set_ep(ep);
        for pipe in SCHEDULE {
            let input = DistributorInput {
                pipe,
                dt: 0.1,
                speed: 10.0,
            };
            print.real(valve.step(&input));
            print.int(valve.base.status.bits().into());
            print.real(valve.main_pipe_flow(5.0, 0.1));
            print.real(valve.base.cylinder_pressure());
            print.real(valve.base.auxiliary_pressure());
            print.real(valve.base.chamber_pressure());
        }
        cases += 1;
    };
    for status in statuses {
        for pressures in [(5.0, 5.4), (4.0, 5.0), (3.0, 5.4), (5.4, 5.0)] {
            for cylinder in [0.0, 1.0, 3.0] {
                for local in [0.0, 0.5, 2.0, 5.0] {
                    for ep in [0.0, 0.5, 1.0] {
                        for mass in [10.0, 40.0, 90.0] {
                            run(status, pressures, cylinder, local, ep, mass);
                        }
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2592);
    assert_eq!(print.0, 0x0930_d9a8_6689_23ed);
}
