// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_diesel_electric_characterisation.cpp
//! Whole runs of a diesel-electric against those of the original: started up, notched up, the second controller up and down,
//! notched down, coasting and stopped. Once a second the revolutions, the power, the current, the voltage, the force and
//! the speed are rounded and joined into a text, whose length and hash the original has written down.

use super::bench::{Bench, Fiz, SM31_BOOK, sm31_regulated};
use crate::commands::VehicleCommand;

/// What the dice of the original give the delays of the brake, which decide how the air leaves it.
const DELAYS: [f64; 4] = [
    1.0,
    (2.5 + 0.025_624_889_554_461_3) / 3.0,
    (2.5 + 0.199_808_103_093_054_7) / 3.0,
    (2.5 + 0.047_217_795_259_633_8) / 3.0,
];

struct Run {
    bench: Bench,
    log: String,
}

impl Run {
    fn sample(&mut self) {
        let state = self.bench.state();
        let traction = &state.traction;
        for (value, end) in [
            (60.0 * traction.revolutions, ' '),
            (traction.engine_power, ' '),
            (traction.motor_current, ' '),
            (traction.engine_voltage, ' '),
            (traction.force / 10.0, ' '),
            (state.body.speed * 10.0, ';'),
        ] {
            self.log.push_str(&(value.round() as i64).to_string());
            self.log.push(end);
        }
    }

    fn drive(&mut self, seconds: u32) {
        for _ in 0..seconds {
            self.bench.drive(1);
            self.sample();
        }
    }

    fn whole(fiz: &Fiz) -> String {
        let mut run = Self {
            bench: Bench::new(fiz, 0.0),
            log: String::new(),
        };
        run.bench.state_mut().individual.brake_delay_factors = DELAYS;
        // a second at a time, with the engine seen cranking and firing
        for _ in 0..300 {
            let ready = run.bench.start_up(1);
            run.sample();
            if ready {
                break;
            }
        }
        run.bench.release_brakes();
        run.drive(5);
        run.bench.forward();
        run.drive(20);
        run.bench.notch(1);
        for _ in 0..90 {
            if run.bench.state().traction.main.contactors.closed {
                break;
            }
            run.drive(1);
        }
        for _ in 0..40 {
            if run.bench.is_max_power() {
                break;
            }
            run.bench.notch(1);
            run.drive(1);
        }
        run.drive(60);
        for _ in 0..20 {
            if !run.bench.command(VehicleCommand::IncScndCtrl { speed: 1 }) {
                break;
            }
            run.drive(2);
        }
        run.drive(10);
        for _ in 0..20 {
            if !run.bench.command(VehicleCommand::DecScndCtrl { speed: 1 }) {
                break;
            }
            run.drive(1);
        }
        for _ in 0..40 {
            if !run.bench.notch(-1) {
                break;
            }
            run.drive(2);
        }
        run.drive(20);
        run.bench.main_switch(false);
        run.drive(30);
        run.log
    }
}

fn fnv(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[track_caller]
fn check(fiz: &Fiz, length: usize, hash: u64) {
    let log = Run::whole(fiz);
    assert_eq!((log.len(), fnv(&log)), (length, hash), "the run: {log}");
}

#[test]
fn an_engine_by_its_ramp_runs_as_in_the_original() {
    check(&Fiz::of(SM31_BOOK), 4224, 15_403_870_702_352_304_584);
}

#[test]
fn an_engine_by_its_governor_runs_as_in_the_original() {
    check(
        &Fiz::of(SM31_BOOK).set("Engine", "DieselTorqueModel", "Yes"),
        4219,
        12_168_350_997_515_571_450,
    );
}

#[test]
fn an_engine_by_the_characteristic_of_its_generator_runs_as_in_the_original() {
    check(
        &sm31_regulated().set("Engine", "DieselTorqueModel", "Yes"),
        4118,
        13_800_001_013_802_298_335,
    );
}

/// The run of the ST44 as the original writes it, a second on a line: the revolutions a minute, kW, A, V, 10 N and 0.1 km/h.
const ST44_RUN: &str = include_str!("../fixtures/st44_run.txt");

#[test]
fn the_st44_with_the_main_circuit_of_its_own_runs_as_in_the_original() {
    let original = ST44_RUN.replace(['\r', '\n'], "");
    assert_eq!(
        (original.len(), fnv(&original)),
        (4695, 1_028_033_130_438_417_650)
    );
    let Some(fiz) = Fiz::proposed("st44_v2/st44.fiz.inc") else {
        return;
    };
    let ours = Run::whole(&fiz);
    let seconds = |text: &str| -> Vec<Vec<f64>> {
        text.split_terminator(';')
            .map(|second| second.split(' ').map(|value| value.parse().unwrap()).collect())
            .collect()
    };
    let (ours, original) = (seconds(&ours), seconds(&original));
    assert_eq!(ours.len(), original.len());
    // not to the last digit: a power of ours can differ from that of its library in the last bit, and then the locomotive may
    // break away from its brakes a step earlier
    for (second, (ours, original)) in (1..).zip(ours.iter().zip(&original)) {
        for (ours, original) in ours.iter().zip(original) {
            assert!(
                (ours - original).abs() <= 1.0 + 2e-4 * original.abs(),
                "{second} s: {ours}, not {original}"
            );
        }
    }
}
