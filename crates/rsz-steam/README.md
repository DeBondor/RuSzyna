# rsz-steam

Steam locomotives: a model of a two-cylinder simple-expansion locomotive with a superheater, followed round the crank.
A port of `physics/steam/` of MaSzyna (described there in `docs/steam_detailed.md`). The default figures are those of
the Pt31.

What it works out, each step of the wheels by half a degree and 0.3 ms at most:

- the regulator, the superheater, the steam chests, the four ends of the cylinders, the exhaust passages and the blast
  pipe, each a space with a mass and an energy of steam (tables made from IAPWS-IF97);
- the Heusinger valve gear, solved from its rods, so the cut-off and the lead come from the drawing;
- the fire bed, the firebox, the tubes and the flues, the draught of the blast and the blower;
- the water and steam of the boiler, priming, the safety valves, the injectors, the blowdown, the fusible plug, and the
  coal, water and sand left.

Adhesion, slip, resistances and brakes stay with the vehicle.

## Use

```rust
let tables = Arc::new(SteamTables::new()); // one for all the locomotives
let mut pt31 = Locomotive::new(Arc::new(Parameters::default()), tables)?;
let controls = Controls { regulator: 0.4, reverser: 1.0, firing: 0.3, ..Controls::default() };
let output = pt31.step(0.01, wheel_speed, &controls, &Environment { relative_speed });
vehicle.push(output.rim_force);        // N at the rims of the coupled wheels
let saved = pt31.state();              // serde; restore() goes on from it to the bit
```

- `Controls` is what the driver and the fireman do. Every control is held to its range, a NaN is the default.
- `LocomotiveOutput` has the forces, pressures, temperatures, flows and stores, `gears` (where the rods are, for the
  animation) and `effects` (beats of the exhaust, blowing off, cocks, smoke, glow, for the sounds and the smoke).
- `Parameters` and `SteamTables` don't change and are shared; `LocomotiveState` is everything that does.
- A step longer than a second is cut to a second: split longer times.
- `Engine`, `Boiler`, `ValveGear`, `valve_timing` can be used by themselves.

## In a vehicle

- `SteamLocomotive:` and the sections after it in a `.fiz` (`rsz-vehicle-def`, see its README.md) give a vehicle these figures.
- `rsz_physics::diesel::steam` makes it the engine of the vehicle, with its levers, its tender and its weight.
- `rsz_ai::steam` has the fireman and the computer driver, `rsz-cab` the levers and gauges of the cab.
- `Engine::rods_at` tells where the rods are at an angle of the crank, for a machine which only shows the locomotive.

## Checked against the C++

`tests/cpp/figures.cpp` is a program against the C++ library; `tests/data/cpp_figures.txt` is what it printed (g++ 14.1,
-O2). `tests/against_cpp.rs` compares the port with it. All the cases of `tests/unit/test_steam_detailed.cpp` are in
`tests/ported.rs`, with their numbers.

With the maths of the C library all the 3365 figures were the same to the bit. The crate uses the maths of the `libm`
crate instead: on windows-gnu `f64::powf` and `f64::exp` give other last bits in the main thread than in other threads,
which would let a server and a client drift apart. The figures now agree within 1e-9, those of a whole locomotive driven
for a time within 1e-4 of the greatest value of each.

Different on purpose, all outside ordinary running and said in the code:

- the vacuum the engine sees is held to half the pressure of the air: dampers shut on a fire in full draught give the
  C++ hundreds of bar of it for a moment, and then no numbers;
- the search for the state of steam stops at the edge of the tables where the C++ divides by nothing;
- a drained boiler keeps 1 kg, and `Boiler::set_state` holds to 0.6 to 24.5 bar;
- gases which are down to the walls of the firebox before they leave it give the heat they have. The C++ gives the water the
  radiation of their flame all the same: 580 kW of a fire of 9 kW with the dampers shut, so its boiler blows off for ever;
- controls, figures, air and restored states are checked; a valve event which doesn't come is `None`, not NaN.

Kept as it is there: a boiler overfilled is not stopped, only primes; the pressure never falls under 0.6 bar absolute.

## Cost

A step of 10 ms takes 0.4 to 0.7 ms standing and 0.75 to 1.2 ms at 60 to 100 km/h (release build, on a machine busy with
other work), so 4 to 12% of a core for a locomotive. The tables take 6 to 70 ms to make, once.

## Missing

- Lighting up a cold boiler: under 0.6 bar absolute there is no model, as in the C++.
- Three and four cylinders, compounds, saturated-steam locomotives, oil firing, other valve gears than Heusinger's.
- Content: the model was compared with the C++ and its reference states only, and driven with vehicles made up for the tests.
  No steam locomotive of the game has the figures of its engine.
- The limit of the black smoke in `Effects::smoke_darkness` is a judgement, not a measurement.
