# rsz-brakes

Air brakes: the distributors of the vehicles, the driver's valves, the friction of the blocks, the blending with the
electrodynamic brake. Ported from `physics/brakes.*`, `physics/oerlikonest.*`, `physics/friction.*` and
`physics/consistbraking.*` of MaSzyna, with its numbers and its order of calculation. The crate knows no vehicle.

Pressures are in bar over the atmosphere, volumes in litres, speeds in km/h, forces in kN, masses in kg.

```rust
use rsz_brakes::{
    AnyDistributor, BrakeDelays, DistributorConfig, DistributorInput, DistributorKind, DistributorSetup, InitialState,
    Reservoir,
};

let config = DistributorConfig {
    max_pressure: 3.8,
    cylinder_radius: 0.2,
    cylinder_stroke: 0.14,
    cylinder_count: 1,
    auxiliary_volume: 100.0,
    delays: BrakeDelays::G | BrakeDelays::P,
    ..Default::default()
};
let setup = DistributorSetup { config, size: 16, parameters: "ESt3".into(), ..Default::default() };
let mut valve = AnyDistributor::new(DistributorKind::from_fiz(&setup.parameters), &setup);
valve.init(&InitialState { pipe: 5.0, pipe_high: 5.0, pipe_low: 3.5, cylinder: 0.0, delay: BrakeDelays::P });
let mut pipe = Reservoir::new(7.3);
pipe.fill(5.0);

let snapshot = valve.clone(); // also comparable and serialisable
let flow = valve.step(&DistributorInput { pipe: pipe.pressure(), dt: 0.01, speed: 60.0 });
pipe.flow(flow);
pipe.act();
let force = valve.base().piston_force();
```

## What is where

| File | What |
|---|---|
| `flow.rs` | the flows through openings (`PF`, `PF1`, `PFVa`, `PFVd`, `PR`, `d2A`), and `min`, `max`, `clamp`, `lround` as of the C++ library |
| `reservoir.rs` | `Reservoir`, `BrakeCylinder` with its pressure curve |
| `friction.rs` | `FrictionPair` and its curves |
| `load.rs` | the load weighing |
| `flags.rs`, `kinds.rs`, `positions.rs` | the bits, the models and their names in a .fiz, the positions and the tables of the handles |
| `relay.rs` | the relays of the ESt valves |
| `distributors/base.rs`, `handles/base.rs` | the traits `Distributor` and `DriverHandle`, what goes in, what all models have |
| `distributors/mod.rs` | `AnyDistributor`, and its maker `new` |
| `distributors/setup.rs` | `DistributorSetup`: a new distributor told what the definition says |
| `distributors/west.rs` | the Westinghouse triple valve: `W`, `K` |
| `distributors/nest3.rs` | the Oerlikon ESt with its nozzles and relays: `NESt3`, `ESt3`, `ESt3AL2`, `ESt4` and their variants |
| `distributors/ke.rs` | the Knorr KE |
| `distributors/lst.rs`, `ested.rs`, `ep.rs` | the Oerlikon `LSt`, `EStED`, `EP2` and `EP1` |
| `distributors/cv1.rs` | the DAKO `CV1` and `CV1-L-TR` |
| `distributors/est.rs` | the ESt the last ones are made of, and three older ones the game doesn't make |
| `distributors/charger.rs` | the nozzles and the filling the EStED and the ESt3 have the same |
| `handles/mod.rs` | `AnyHandle` and its makers, `new` for the train brake and `independent` for the other one |
| `handles/fv4a.rs`, `m394.rs`, `knorr.rs`, `mhz.rs`, `fvel.rs`, `fd1.rs` | the driver's valves |
| `consist/` | `ConsistBlending`: the brakes of a consist driven by induction motors, with what it is told and what it tells |

The vehicle and the AI use a valve only through what the base classes of the C++ declare, and the models are a closed set
made once. So each model is a struct with the common trait, and `AnyDistributor` and `AnyHandle` are enums over them
which act as the trait object of what they hold. The lists `reservoirs()`, `latches()` and `pressures()`, from which the
C++ makes its snapshots, are not needed: the value itself is the snapshot.

## The distributors

- A model is made by `AnyDistributor::new` and put into its state by `init`; then `weigh` tells it the load. A definition
  without `BVV=` gets its reservoir from `DistributorConfig::with_auxiliary_reservoir`: with none the flows are not
  numbers.
- In a step the vehicle tells it what has changed (`set_local_pressure`, `weigh`, `set_ep`, `set_electrodynamic`, the
  releaser, the anti-slip protection), then calls `step` with the pressure of the brake pipe and `main_pipe_flow` with that
  of the main pipe. Both give what flows into the pipe, so what the valve takes has a minus.
- The speed is given without a sign, and the steps are of 0.01 s and shorter, as in the original. The small chambers swing
  with longer ones.
- The LSt fills its auxiliary reservoir from the main pipe alone, the others from the brake pipe, some from both.

What looks like a mistake in the original and stays, because the times of the trains come from it:

- While the control reservoir of an ESt, KE, LSt, EP or CV1 fills, the pipe gets 0.96 of that air instead of losing it. The
  ESt3 and ESt4 of the game, the EStED and the Westinghouse valve have the sign right.
- The releaser of the LSt and the EStED changes the control reservoir but not the impulse chamber it is evened out with.
- The nozzle of the release of an ESt3 or ESt4 lets air in, which comes from nowhere, while the cylinders are less than
  0.08 bar over the pressure asked for. The pressure settles at those 0.08 bar, so a vehicle gained about two litres at most in the random test.
- The pressure of the electropneumatic brakes comes from nowhere; the air in the cylinders is taken from a reservoir.
- The relays of an ESt3 or ESt4 go by the speed, the load and the independent brake of the step before.
- The CV1 lets nothing out by the releaser. The chamber of the CV1-L-TR never gets the air of the pipe, so it doesn't brake
  by the pipe. No vehicle of the game has either of them.

## The driver's valves and the blending

```rust
use rsz_brakes::{AnyHandle, HandleInput, HandleKind, HandleParams, HandlePosition};

let mut handle = AnyHandle::new(HandleKind::FV4a, &HandleParams::default());
handle.init(5.0); // the pressure in the pipe
let position = handle.position(HandlePosition::FullService);
let input = HandleInput { position, pipe: 5.0, supply: 8.0, dt: 0.01, train_pipe: 5.0 };
let let_out = handle.step(&input); // under zero it fills the pipe
```

- Before a step the vehicle sets the buttons (`base_mut().buttons`) and the cap of the reductor (`set_reductor`).
- A valve of the independent brake gives what flows into the cylinders, so the other way round.
- `control_pressure` is what the original shows and not always a pressure: with the FV4a the time reservoir, with the
  EN57 the electropneumatic brake asked for, 0 to 1.
- `ep` is 1 for applying and -1 for releasing with the FVel6 and the St113, but bar with the FVE408. The EN57 answers
  `ep_at` instead, with 0 to 1.
- A sound can be a flow under zero, when the pipe has more than what fills it.
- A position out of reach, for which the original reads past its tables, is the nearest one.

`ConsistBlending` is held by the vehicle with the driver. The documentation of `consist` says what the vehicle does before
and after its `update`. Two things of the original look like mistakes and stay, because the braking of every consist comes
from them: the friction is worked out with the force on a block in place of the speed, and a drive set by the share of its
force (`ScndS`) demands no air over its full speed.

## Tests on an installation

`every_vehicle_brakes_and_releases` takes the brakes of all the vehicles of an installation through charging, braking in
steps, the release and emergency braking:

```text
RSZ_MASZYNA_DIR=D:/SteamLibrary/steamapps/common/MaSzyna cargo test -p rsz-brakes -- --ignored --nocapture
```

## Comparing with the C++

`brakes.cpp`, `friction.cpp` and `oerlikonest.cpp` compile alone with g++ (C++20), when stubs of `stdafx.h`,
`physics/vehicle.h` and `utilities/utilities.h` (`Sign`, `contains`) come first on the include path. The stub of
`stdafx.h` has to include `<math.h>` and `<stdlib.h>`, or the unqualified `abs` of a `double` becomes the one of an `int`.
A small program linked with them and printing with `%.17g` gave the numbers of the tests here, which hold to the last bit;
only the friction, for its exponential, is allowed 1e-15.

The distributors went through random courses in both: 100 000 steps in which the pipe and everything a vehicle tells a
valve change. `distributors/tests/reference.rs` holds the digests of the bits, for 25 valves which between them run every
line of the C++ classes a course can get to. The `sqrt` of mingw rounds twice when the compiler calls it instead of the
instruction, so compile with `-O2`.

The driver's valves and the blending went through the same random scenarios in both, and `handles/golden.rs` and
`consist/tests.rs` hold a digest of the bits of everything they gave. For the blending the program needs a stand-in of
`physics/vehicle.h` with what `consistbraking.cpp` reads.

## Missing

- The distributors the original only names (`W_Lu_VI`, `W_Lu_L`, `W_Lu_XR`, `Kg` and the like, `Hikg1`, `SW`, `M483`,
  `CV1_R`): it has no model for them either, and like there they do nothing.
- The second auxiliary reservoir of the KE (`Brak2Res`), which the C++ makes and never uses.
- `PF_old`, `TFricMat` itself, `TPrzekZalamany` and `EStParams`, which nothing in the C++ uses, and the dead branch of
  `PF1`.
- The numbers of the axles and of the blocks on them, and `BCM`, which the C++ gives the valves and none reads.
- The log of the blending in `MEDLOGS/`: `ConsistBlending::figures` has what goes into it. Here nothing writes files.
- `CheckEIMIC`, `CheckSpeedCtrl` and the controller taken over from the vehicle ahead, with which the original begins the
  blending: the vehicle does it before (`followed_position` helps).
- `MED_Ncor`, which the original reads and never uses, and the `Fala` of the EN57 handle, which it sets and never reads.
- The tests of the original on whole vehicles: the traces of `test_brake_handles.cpp` and the numbers of
  `test_consist_braking.cpp` need a definition, a distributor and the pipes. They belong to the crate of the vehicle.
- The water and the ice on the brakes (`update_brakes`, `brake_factor` of `physics/weatherphysics.cpp`): the vehicle works
  them out and sets `DistributorBase::weather_factor`.
- The pipes, the hoses, the spring brake and the emergency valve (`physics/components/pneumatics.cpp`), which are the
  vehicle's.
