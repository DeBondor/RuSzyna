# rsz-dynamics

The mechanics of vehicles which need no whole vehicle: couplers, collisions, derailment, buffer stops, the jolt of rail
joints, road vehicles, the weather in the physics, the adhesion of wheelsets, the cooling of a diesel engine and the motors.
Ported from `physics/` of MaSzyna with its numbers and its order of calculation.

Everything is a pure function or a small state struct: what it goes by comes in as arguments, there's no global state and
no input or output. The states can be cloned, compared and serialised, and a step is the same wherever it's run. Units are
SI unless a comment says otherwise.

```rust
use rsz_core::PHYSICS_DT;
use rsz_dynamics::coupler::{CouplerType, EndOverrides, EndParameters, PairInput, PairState, Rating};

// what the definition of a vehicle says of its coupler
let rating = Rating {
    kind: CouplerType::Screw,
    buffer_stiffness: 8.0e6,
    buffer_travel: 0.1,
    buffer_force: 8.0e5,
    draw_stiffness: 4.0e6,
    draw_travel: 0.1,
    draw_force: 8.5e5,
    beta: 0.55,
};
let end = EndParameters::from_rating(&rating, &EndOverrides::default());

// two wagons of 40 t on it, the front one pulled away at 0.2 m/s
let (mut gap, mut front, mut rear) = (0.0, 0.2, 0.0);
let mut joint = PairState::default();
for _ in 0..100 {
    let pair = joint.update(
        &end,
        &end,
        &PairInput { gap, gap_rate: front - rear, coupled: true, ..Default::default() },
    );
    // positive: it pulls the two together
    front -= pair.force / 40.0e3 * PHYSICS_DT;
    rear += pair.force / 40.0e3 * PHYSICS_DT;
    gap += (front - rear) * PHYSICS_DT;
    assert!(!pair.broken);
}
assert!((front + rear - 0.2).abs() < 1e-12);
```

`tests/train/mod.rs` is a whole train on these parts, in the order the original steps its vehicles: the forces of all of
them, then their movement, then the hits. It's the pattern for the vehicle code.

## What is where

| Module | What | From |
|---|---|---|
| `coupler` | the springs of the buffers and the draw gear with their hysteresis, two ends in series, the strength and the breaking of the coupling, `PairState` for the pair; the parameters from the figures of a definition (`rating.rs`) | `couplerphysics`, `fizsections.cpp` |
| `collision` | the elastic hit, the crush of the ends (`hit`), what the ends of the kinds of vehicles take, the energy of a contact over many steps, an end riding up the other, a vehicle pushed off the rails | `collision` |
| `derailment` | the wheel unloading, Y/Q of the flange, the criteria over the distance (`Monitor`), the speeds a curve takes, trusted speed limits, what's told of a derailment | `derailment` |
| `bufferstop` | the kinds of stops, the attribute of a track, the contact with a vehicle, the models that are stops | `bufferstop` |
| `joint_jolt` | the jolt of a rail joint and the shake it gives | `jointjolt` |
| `road_motion` | the acceleration of a road vehicle | `roadmotion` |
| `weather` | the keys `physics.weather.*`, the state of the rail and the brakes, the drag in the wind, the wires in the wind and the ice, the breaks of the contact | `weatherphysics` |
| `diesel_cooling` | the two water circuits, the oil and the fan | `components/dieselcooling` |
| `adhesion` | the creep of each wheelset | `components/wheelsetadhesion` |
| `series_motor` | the flux, the moment, the losses and the heat of a series motor | `components/seriesmotor.h` |
| `induction_motor` | the settings of the drive, and its force, currents and inverters | `components/inductionmotor.h`, three functions of `traction.cpp` |

The crush curve of a vehicle with a crash zone, and of the frame of a buffer stop, has an infinite ceiling, and many stops an
infinite stiffness. JSON has no way to write that: save the states and
the definitions in a binary format (postcard, as the tests do).

## Against the original

`tests/reference.rs` holds the port against what the C++ itself gives for random inputs: twelve cases to a section are in
`tests/reference/expected.txt`, to 1e-11 of the value (trains of 40 wagons over 30 s to 1e-6). How to make the file, and a
larger one, is at the top of `tests/reference/generate.cpp`; `RSZ_DYNAMICS_REFERENCE` names the larger one.

What differs on purpose:

- limits on what comes from outside: 64 wheelsets, 255 inverters, an end to the search for the lowest speed;
- a number of a buffer stop too large to calculate with is refused, and faulty lines of the stop models are told of with
  their numbers instead of being dropped in silence;
- the labels of the weather settings are left out: a player's text belongs to the translations, under the key.

Kept though it looks like a fault: past the last row of the table of the switching frequency the inverter reads an empty row.

## Speed

`cargo test -p rsz-dynamics --test long_train -- --ignored --nocapture` measures the couplings, the movement and the hits,
nothing else of a vehicle, on one core at the step of 0.01 s. On the machine this was written on, with other builds running:
about 370 000 vehicles in real time when all the ends are alike, 13 000 when no two are and the train is pulled, 6 600 when
it's braked. Two unlike springs in series are the dear part. The original halves the range of the force sixty times; here the
range the force lies in is found first and the halvings outside it aren't calculated, which gives the same force to the bit
(a test compares them).

## Missing

- **What the C++ does around these parts with whole vehicles**: which end meets which, when a hit is taken and shared
  (`components/collisions.cpp`), coupling and uncoupling and repairs (`components/couplers.cpp`). It belongs to rsz-physics.
- **The control of an induction drive**: the speed control, the blending with the air brake, the energy given back to the
  line, sanding, the couplings between the inverters of a consist. Only the motors and their inverters are here.
- **The circuits of series motors**: groups, resistors, the diesel-electric transmission. `series_motor` is the one motor.
- **The state of the weather itself**: how wet, icy or covered with leaves a rail is, comes in as `Railhead` and `WireIce`.
- The friction of brake blocks (`friction.cpp`) is in rsz-brakes.
