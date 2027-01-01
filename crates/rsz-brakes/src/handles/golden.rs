// SPDX-License-Identifier: MPL-2.0
//! Every valve against the C++ one, bit for bit. A small program linked with `physics/brakes.cpp` ran the scenarios of
//! [`Scenario`] on the classes themselves and printed the numbers of [`ORIGINAL`].

use super::*;
use crate::flags::UniversalButtons;
use crate::original::{Digest, Random};
use crate::{HandlePosition, Reservoir};

const SOUNDS: [HandleSound; 5] = [
    HandleSound::Braking,
    HandleSound::Releasing,
    HandleSound::Emergency,
    HandleSound::Wave,
    HandleSound::Timed,
];

/// What a scenario ended with: the pressure in the pipe, the one the valve shows and the last flow.
type End = (f64, f64, f64);

/// A valve worked at random, on a pipe of a random size, from a main pipe of a random pressure.
struct Scenario {
    make: fn() -> AnyHandle,
    /// The positions it is put to.
    positions: (i32, i32),
    /// It is of the independent brake.
    independent: bool,
}

impl Scenario {
    fn run(&self, seed: u64, steps: usize, digest: &mut Digest) -> End {
        let mut random = Random(seed);
        let mut handle = (self.make)();
        if random.below(4) != 0 {
            let (automatic_overload, manual_overload) = (random.coin(), random.coin());
            handle.set_params(&HandleParams {
                automatic_overload,
                manual_overload,
                overpressure: match random.below(4) {
                    0 => 0.0,
                    1 => 0.005,
                    2 => 0.4,
                    _ => random.unit() * 2.0,
                },
                filling_stroke: random.unit() * 2.0,
                overload_max: random.unit() * 1.5,
                overload_decrease: match random.below(3) {
                    0 => 0.002,
                    1 => 0.045,
                    _ => random.unit() * 0.1,
                },
                ..HandleParams::default()
            });
        }
        let start = random.unit() * 6.0;
        handle.init(start);
        if random.coin()
            && let AnyHandle::Fd1(valve) = &mut handle
        {
            valve.set_speed(Fd1::MULTIPLE_UNIT_SPEED);
        }
        let mut pipe = Reservoir::new(2.0 + random.unit() * 60.0);
        pipe.fill(if random.coin() { start } else { random.unit() * 6.0 });
        let mut supply = 5.0 + random.unit() * 5.0;
        let (mut dt, mut position, mut wait, mut flow) = (0.01, 0.0, 0, 0.0);
        let (low, high) = self.positions;
        for _ in 0..steps {
            if wait == 0 {
                wait = 1 + random.below(900);
                match random.below(10) {
                    0..=5 if !self.independent => {
                        position = f64::from(low) + random.below((high - low + 1) as u64) as f64;
                    }
                    0..=7 if self.independent => position = random.unit(),
                    6..=7 => position = f64::from(low) - 0.4 + random.unit() * (f64::from(high - low) + 0.8),
                    8 => {
                        let (overload, high) = (UniversalButtons::OVERLOAD, UniversalButtons::HIGH_PRESSURE);
                        let buttons = [UniversalButtons::NONE, overload, high, overload | high];
                        handle.base_mut().buttons = buttons[random.below(4) as usize];
                    }
                    _ => match random.below(3) {
                        0 => handle.set_reductor((random.unit() - 0.5) * 0.6),
                        1 => supply = random.unit() * 10.0,
                        _ => dt = [0.01, 0.02, 0.005][random.below(3) as usize],
                    },
                }
            }
            wait -= 1;
            flow = handle.step(&HandleInput {
                position,
                pipe: pipe.pressure(),
                supply,
                dt,
                train_pipe: pipe.pressure(),
            });
            pipe.flow(if self.independent { flow } else { -flow });
            pipe.flow(-1e-5 * pipe.volume());
            pipe.act();
            for value in [
                flow,
                handle.control_pressure(),
                handle.running_pressure(),
                handle.ep(),
                handle.ep_at(position),
            ] {
                digest.add(value);
            }
            for sound in SOUNDS {
                digest.add(handle.sound(sound));
            }
        }
        digest.add(f64::from(u8::from(handle.base().timed)));
        digest.add(f64::from(u8::from(handle.base().timed_ep)));
        for purpose in HandlePosition::ALL {
            digest.add(handle.position(purpose));
        }
        (pipe.pressure(), handle.control_pressure(), flow)
    }
}

const fn train(make: fn() -> AnyHandle, low: i32, high: i32) -> Scenario {
    Scenario {
        make,
        positions: (low, high),
        independent: false,
    }
}

const fn independent(make: fn() -> AnyHandle) -> Scenario {
    Scenario {
        make,
        positions: (0, 1),
        independent: true,
    }
}

/// The end of the first scenario of each valve and the digest of all, as the C++ gave them.
#[rustfmt::skip]
#[allow(clippy::excessive_precision)]
const ORIGINAL: [(Scenario, End, u64); 14] = [
    (train(|| Fv4a::default().into(), -2, 6), (3.7485038261129824, 0.0, 0.16901488746231949), 0xa878b2fd0b4486e5),
    (train(|| Fv4aM::default().into(), -3, 7), (2.0698347565136817, 4.9702000000002045, 0.48754105901548783), 0x8a8ff8c17110350e),
    (train(|| MhzEn57::default().into(), -2, 11), (4.3956259082334341, 1.0, 0.084448220949037506), 0xec8927907575a3ae),
    (train(|| MhzTimed::new(MhzLayout::K5P).into(), -2, 4), (2.0000990573178905, 3.4438026113862663, 0.47646582855975561), 0x65389cf536aa7f73),
    (train(|| MhzTimed::new(MhzLayout::SixPositions).into(), -2, 5), (2.0561477024797803, 4.3058725788493515, 0.48536731903103725), 0xfb61b9913729377c),
    (train(|| M394::default().into(), -1, 5), (0.017161252171825625, 0.0032065445080664895, 0.0076068564364293913), 0xd2dc2c2718847b86),
    (train(|| H14K1::default().into(), -1, 4), (0.010103411820767268, 0.3894121687360268, 0.010964425224817132), 0xa9eab98b70a71805),
    (train(|| St113::default().into(), -1, 5), (4.6369994243500674, 4.6351868303155603, 0.010530276479943774), 0xc4e7444a8fa8e73e),
    (train(|| KnorrD2::default().into(), -2, 12), (3.6413395057440274, 3.6051447272399457, 0.03468073832567934), 0x96e69ed7d8c73b92),
    (train(|| FVel6::default().into(), -1, 6), (3.2015666549808515, 3.2177408303643302, 0.33235797743270923), 0xa671c214e920e87b),
    (train(|| FVE408::default().into(), 0, 10), (3.1525519726303206, 3.1685373460338027, 0.3284807428674637), 0xdbec1354abdf380b),
    (train(|| TestHandle::default().into(), -2, 6), (3.8118988070390434, 0.0, 0.12727774584509485), 0x1c199f78a0bc0516),
    (independent(|| Fd1::default().into()), (4.1824680241840078, 4.1826593979639908, 0.0010171311606883709), 0x5890e5eab4da7597),
    (independent(|| H1405::default().into()), (3.6813893400272306, 4.1555556861377028, 0.0053578858288583758), 0x76b19e11d4c90069),
];

#[test]
fn every_valve_gives_the_bits_of_the_original() {
    for (scenario, end, expected) in &ORIGINAL {
        let name = format!("{:?}", (scenario.make)());
        let mut digest = Digest::default();
        for seed in 0..40 {
            let ours = scenario.run(1000 + seed, 20_000, &mut digest);
            if seed == 0 {
                assert_eq!(ours, *end, "{name}");
            }
        }
        assert_eq!(digest.0, *expected, "{name}");
    }
}
