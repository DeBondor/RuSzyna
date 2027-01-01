# rsz-physics

The vehicles: the circuits, the motors, the diesel engine, the air, the body on its wheels, the couplers, the commands,
and the trains they make. Ported from `physics/` and the physics of `vehicle/dynamic/` of MaSzyna, with its numbers and its
order of calculation.

The models which stand alone are in other crates (`rsz-dynamics`, `rsz-brakes`, `rsz-steam`, `rsz-protection`); here they
become a vehicle. It knows no scenery, no files, no clock and no sound: the world gives plain values and gets distances and
events back.

All of the original is written, but for what [Missing](#missing) lists, and gives the same bits as the original where both use the
same math functions: see [Comparing with the original](#comparing-with-the-original).

## How to use it

```rust
use std::sync::Arc;

use rsz_core::ByEnd;
use rsz_physics::{
    Fleet, FrameTime, Neighbour, Placement, Settings, VehicleCommand, VehicleDefinition, VehicleInput, rig,
};
use rsz_vehicle_def::fiz::Couplings;

# fn main() -> Result<(), Box<dyn std::error::Error>> {
// a definition is made once of a .fiz (`rsz_vehicle_def::fiz::read_fiz`); this one is made in code
let kind: Arc<VehicleDefinition> = VehicleDefinition::new("a wagon", rig::wagon())?;

let mut fleet = Fleet::new(Settings::default(), 7); // the seed of all chances
let rolling = Placement { velocity: 10.0, ready: true, ..Default::default() };
let first = fleet.add("first", kind.clone(), &rolling);
let second = fleet.add("second", kind, &rolling);
fleet.join_line(&[first, second], Couplings::COUPLER);

// a frame: what the world gives, the step, what comes out
for id in fleet.ids() {
    fleet.set_input(id, VehicleInput::default()); // the track under it, the weather, the wire
    fleet.set_neighbours(id, ByEnd::<Option<Neighbour>>::default()); // who is near its ends
}
for movement in fleet.step(FrameTime::of_steps(2)) {
    assert!(movement.distance > 0.19); // [m] along the track, for the caller to move the vehicle by
}
for happened in fleet.take_events() {
    println!("{:?}: {:?}", happened.vehicle, happened.event);
}

// the one way in for the cab, the driver, the events and the network
let changed = fleet.command(second, VehicleCommand::IncManualBrakeLevel { speed: 5 })?;
assert!(changed);

// a saved game, or a player who joins: exactly the same from here on
let snapshot = fleet.snapshot();
fleet.step(FrameTime::of_steps(100));
fleet.restore(&snapshot)?;
# Ok(())
# }
```

`rig::Rig` is a straight line with vehicles on it, for tests and experiments without a world. The game takes a frame in its
parts (`begin_frame`, `run_steps`, `prepare_movement` for each vehicle with its driver after it, `finish_frame`), because
the drivers act in the middle of it: see the documentation of `fleet`.

## The design

**Definition and state.** `physics::Vehicle` is one class with everything in it. Here `VehicleDefinition` never changes after
loading and is shared by all vehicles of a kind, and `VehicleState` is all that changes. The state is made of one struct for
each subsystem, in the `state.rs` of its module, with all fields declared, their units and their names in the C++. It is
cloned, compared and written down whole. Two things aren't in it: the input, which comes anew before every frame, and the
events nobody took yet. The snapshot has infinities in it, so write it in a binary format, not in JSON.

**Fleet.** The vehicles are in an arena by `VehicleId`. Couplers and neighbours are named by id and end. A function which looks
at other vehicles gets a `Turn`: its own vehicle, and `coupled(end)`, `neighbour(end)`, `on(id, ...)` for those of its
group.

**Order.** The original steps the vehicles one after another in the order of its table, and each reads and writes its
neighbours as they are at that moment: those before it are already stepped, those after it not yet. The numbers depend on it,
so there is no copy of the neighbours; a `Turn` shows them as they are. The exchange of air through the hoses is a phase of
its own after all vehicles, as in the original. Add the vehicles in the order of the scenery.

**Threads.** Vehicles which can touch one another (coupled, or neighbours) make a group. Groups are stepped side by side, the
vehicles of a group in order. Each vehicle has its own dice, by its name and the seed, so the result is the same to the bit on
one thread and on many. In the original it isn't: the dice are shared there.

**Commands.** Everything the cab, the driver, an event or another computer can do to a vehicle is one `VehicleCommand`, with
the name of the C++. `Fleet::command` does it at once, along the train where it goes there, and tells whether it changed
anything. A number which isn't finite or an index past the end is an error, not a panic. The commands of the control cable
(`SendCtrlToNext`), which the scenery files know by names too, are `commands::wire`; one of them goes along the whole train
in one call, after 256 vehicles in the next step.

**Events.** Bits of sounds and flags polled by others are `Event`s here: a sound to start, a coupler which broke, a derailment,
a message with the key of its text. An event which already waits isn't added again, as a bit can be set only once.

## Where what is

| Files | What | From the C++ |
|---|---|---|
| `src/traction/` | the circuits, the motors, the gauges | `traction.cpp`, `drive.*`, `seriesmotor.h`, `inductionmotor.h`, `maincircuit.h`, `excitationprotection.h`, `shunt*relay.h`, `dieselelectriccircuits.cpp`, `dieselelectricmaincircuit.h`, `groupedmotors/`, `sm41/`, `sp32/`, `st43/`, `st44/` |
| `src/controllers/`, `src/electrics/` | the controllers, the speed control, the supply, the lights | `controllers.cpp`, `electrics.cpp`, `lowvoltage.h`, `pantographs.h`, `motordisconnector.h`, `vehicle/fieldshunting.*` |
| `src/diesel/` | the engines which burn something, their heat, their protections | `diesel.cpp`, `selective.cpp`, `dieselengine.h`, `dieselgenerator.*`, `dieselgovernor.*`; links `rsz_dynamics::diesel_cooling` and `rsz-steam` |
| `src/air/` | the compressor, the pipes, the hoses, the brakes | `pneumatics.cpp`, `airsupply.h`, `braking.h`, `hosetrains.h`; links `rsz-brakes` with its `ConsistBlending` |
| `src/doors/`, `src/cab/`, `src/collisions/`, `src/security/`, `src/load/`, `src/road/`, `src/offtrack/` | the rest of the vehicle | `doors.cpp`, `cab.cpp`, `wipers.*`, `collisions.cpp`, `bufferstops.cpp`, `securitysystem.cpp`, `atp.cpp`, `roadsimple.cpp`, `vehicle/derailmotion.*` |
| `src/commands/` | what can be done to a vehicle, and the control cable | `commands.cpp`, `vehiclecommand.h` |
| `src/body/`, `src/couplers/` | the body on its wheels, the couplers | `body.cpp`, `couplers.cpp` |
| `src/step.rs`, `src/fleet/`, `src/vehicle.rs`, `src/definition/` | the order of a step and of a frame, a vehicle put down | `vehicle.h`, `setup.cpp`, the frame of `vehicletable.cpp` and `update.cpp` |
| `src/numbers.rs` | the arithmetic of the C++ library, to the bit | `internal.h`, `utilities.h` |

`state.rs` in a folder has everything of it that changes, with the names of the C++; the first lines of each `mod.rs` list the
C++ functions of that part. A method of the C++ called on a neighbour is `turn.on(id, |turn| ...)`, a look at one is
`turn.coupled(end)`; a write to a neighbour stays where the original has it, or the numbers change. `Random()` is `turn.random()`,
`FuzzyLogic` is `turn.chance()`, a log or a hint is `turn.message()` with the key of a text.

### The traction and the motors

`src/traction/` makes the force of the step from the position of the controllers, for every kind of engine the original has:

- **series motors** (`series`): the rows of `RList:` with their resistors, groups and branches, the field shunting, the
  electrodynamic brake with or without its own excitation, flashovers and motors which burn out; the camshaft of the ET22, the
  pairs of the EP09, the two sections of the ET42;
- **induction motors** with their inverters (`induction`), the speed control by the second controller, the force of their brake;
- **a generator with motors** by the table of `WWList:` (`drive`, `field_shunting`: the relays of `RelayType` 0 to 4, 41, 45 and
  46), or by the parts of its real circuit (`circuits`): the exciter and the pile regulator of the SM41, the compound
  generator of the ST43, the alternator of the SP32, the amplistat of the ST44 with a branch for each motor;
- a dumb diesel, a diesel with gears, a rail bicycle; the steam engine is that of `rsz-steam`, through `src/diesel/`.

Around them: the relays and the fuses (`relays`), the switches of the thresholds, the source and the levers of the
electrodynamic brake (`switches`), the blowers of the motors (`blowers`), what the ammeters and the lamps show (`gauges`).
Wheel slip belongs to the body; a circuit with a branch for each motor gives it the share of the force of each wheelset.

```rust
use rsz_physics::rig::Rig;
use rsz_physics::traction::{self, gauges};
use rsz_vehicle_def::fiz::{EngineKind, MotorCurve, ResistorPosition};

let mut rig = Rig::new();
let engine = rig.add_with("engine", |fiz| {
    fiz.body.power = 2000.0; // [kW]
    fiz.engine.kind = EngineKind::ElectricSeriesMotor;
    fiz.control.main_positions = 1;
    let series = &mut fiz.series;
    (series.circuit_resistance, series.winding_resistance) = (0.2, 0.1);
    let starting = ResistorPosition { resistance: 10.0, branches: 1, motors: 4, ..Default::default() };
    series.resistors = vec![ResistorPosition::default(), starting];
    series.motor = vec![MotorCurve { mfi: 24.0, m_isat: 250.0, fi: 160.0, isat: 200.0, ..Default::default() }];
});
let state = &mut rig.vehicle_mut(engine).state;
state.electrics.low_voltage.power_110v = true;
state.traction.main.line_breaker.closed = true;
state.traction.main.contactors.closed = true;
state.controllers.main_actual = 1;

// four motors in series with the starting resistor, standing: 10 + 0.2 + 4 * 0.1 ohm on 3 kV
let current = rig.fleet.with_turn(engine, |turn| {
    traction::current(turn, 0.0, 3000.0);
    gauges::show_current(turn, 1)
});
assert!((current.unwrap() - 3000.0 / 10.6).abs() < 1.0);
```

A diesel-electric with a circuit by its parts is asked through `circuits::CircuitView::in_charge(definition, state)`, which gives
nothing for the others.

Ten scenarios `tests/reference/traction_*.txt` are compared with the original: series motors, relays, the
electrodynamic brake, units, inverters, the speed control, generators, the circuits of the SM41, SP32 and ST43, shafts and the
emergency excitation of the SM31. The tests in `src/traction/tests/` drive the locomotives of the tests of the original; they need its
sources in `RSZ_CPP_DIR` and are ignored like those which need the installation.

### The air and the brakes

`src/air/` has the way of the air: the compressor fills the main reservoir, the driver's valve lets it from the main pipe into
the brake pipe or out of it, the hoses carry it along the train, and the distributor of each vehicle fills the cylinders. The
models of the valves are those of `rsz-brakes`; the force of the cylinders on the wheels is in `body/braking.rs`, the sand in
`body/sand.rs`.

```rust
use rsz_physics::{VehicleCommand, rig::Rig};
use rsz_vehicle_def::fiz::Couplings;

let mut rig = Rig::new();
let wagons = [(); 3].map(|()| rig.wagon("wagon")); // they have no brakes, but a pipe
rig.join_all(Couplings::COUPLER.with(Couplings::BRAKE_HOSE));
rig.push(20.0);
rig.fleet.command(wagons[0], VehicleCommand::AlarmChainSwitch { on: true }).unwrap();
rig.run(5.0);
// the alarm chain of the first one has let the air out of the pipe of the last one too
let pressure = rig.state(wagons[2]).air.brake_pipe.pressure;
assert!(pressure < 0.5, "{pressure}");
```

How a long train brakes comes of the order in which the air goes from vehicle to vehicle:

1. every vehicle, in the order of its id: the compressor, the pressure of the cylinders as the step before left it, the brake
   pipe with the driver's valve, the emergency brake and the distributor, the main pipe with the spring brake;
2. after all of them the hoses, the brake pipe before the main pipe: each train in up to 10 parts of the step, in each of
   them one vehicle after another in the order of their ids, each with the pressure its neighbours have by then;
3. once a frame, before the steps, the average pressure of the pipe for the driver's valve, and in a train of induction motor
   vehicles the blending of the electrodynamic and the electropneumatic brake.

Fifteen scenarios `tests/reference/air_*.txt` compare all of it with the original.

### The controllers and the electrics

`src/controllers/` moves the controllers and what follows them, `src/electrics/` has everything between the wire or the battery
and the devices:

- **the master and the second controller** of every kind (`main`, `second`), their positions (`positions`) and the rows of the
  tables they stand for (`rows`); the line contactors, the camshaft with its delays and the automatic start of series motors
  (`auto_relay`, `connectors`); who shunts the field of a diesel-electric (`field_shunting`), and the switch which takes a part
  of its motors out (`disconnector`);
- **the controllers with one lever** for the drive and the brake, of all four kinds, with the demand of the universal one in steps
  (`integrated`, `universal_steps`), and the speed control (`speed_control`);
- **the supply**: the pantographs with their valves, air and small compressor (`pantographs`, `pantograph_air`), the line breaker
  (`main_switch`), the converter (`converter`), the battery (`battery`), the generator set of a dual-mode vehicle (`genset`),
  the voltages the vehicle runs on (`sources`) and those which go along the train (`train_line`);
- the heating, the lights with their dimmer, the energy meter.

```rust
use rsz_core::End;
use rsz_physics::types::{Operation, Scope};
use rsz_physics::{VehicleCommand as C, rig::Rig};
use rsz_vehicle_def::fiz::{CurrentCollector, EngineKind, SourceDetails, SourceKind, Start};

let mut rig = Rig::new();
rig.voltage = 3000.0; // of the wire
let engine = rig.add_with("engine", |fiz| {
    fiz.engine.kind = EngineKind::ElectricSeriesMotor;
    fiz.control.main_positions = 1;
    fiz.control.starts.ground_relay = Start::Automatic; // no need to reset it
    fiz.power.battery_voltage = 110.0;
    let (count, layout) = (2, 3);
    let (min_voltage, max_voltage) = (2000.0, 3600.0);
    let (min_pressure, max_pressure) = (3.5, 5.0);
    fiz.power.engine.kind = SourceKind::CurrentCollector;
    fiz.power.engine.details = SourceDetails::CurrentCollector(CurrentCollector {
        count, layout, min_voltage, max_voltage, min_pressure, max_pressure, ..Default::default()
    });
});
let (on, scope, operation) = (true, Scope::Local, Operation::Enable);
for command in [
    C::BatterySwitch { on, scope },
    // the pantographs on their own air, filled by the small compressor
    C::PantographsToMainReservoir { on: false },
    C::PantographCompressorSwitch { on },
    C::OperatePantographsValve { operation, scope },
    C::OperatePantographValve { end: End::Rear, operation, scope },
] {
    rig.fleet.command(engine, command).unwrap();
}
rig.run(60.0);
assert!(rig.state(engine).electrics.pantographs[End::Rear].active);
assert_eq!(rig.state(engine).electrics.pantograph_circuit.supply_voltage, 3000.0);
assert!(rig.fleet.command(engine, C::MainSwitch { on, scope }).unwrap());
assert!(rig.state(engine).traction.main.line_breaker.closed);
```

A voltage goes along the train by a vehicle in a step: each end of a vehicle shows what comes through it from the other end or
from its own sources, and its neighbour takes it from there. Whoever knows the wire calls `electrics::count_energy` once a frame,
after the voltages of the pantographs, for the energy meter and the current each pantograph draws.

Five scenarios `tests/reference/electrics_*.txt` are compared with the original, and `tests/electrics.rs` drives the locomotives
and units of its tests. `controllers/differential.rs` puts 268 trains into random states and gives them one step or command after
another; `differential.cpp` beside it does the same with the original, and both leave the same bits in every field.

### The diesel and the steam engines

`src/diesel/` has the engines which burn something, from their pumps to the force on the wheels:

- **starting, running and stopping** (`engine`, `pumps`): the pumps of the fuel, the oil and the water with their switches, the
  start with its delays, the fill the governor gives, the fuel burnt. A running engine is a closed line breaker, as in the
  original, and its revolutions are `state.traction.revolutions` \[1/s\];
- **an engine which drives the wheels** (`momentum`, `gearbox`, `converter`, `retarder`): the clutch, the gears which change by the
  speed, the hydraulic torque converter with its lock-up clutch, the retarder at each of its three places;
- **a diesel-electric**: its revolutions by a ramp or by the balance of its moments with a governor (`governor`, for
  `DieselTorqueModel=Yes`), its force by the hyperbola of its power (`electric`) or by the characteristic of its generator with
  the exciter and the load regulator (`generator`, for `DEGenUI:`), and its dynamic brake. A main circuit by its real parts is in
  `src/traction/circuits`; here is the step which feeds it;
- **the heat** (`heat`): the engine, the oil and the two water circuits with their fans and shutters, by the model of the original
  or by the heat balance of `rsz_dynamics::diesel_cooling` (`CoolingModel=HeatBalance`), and the protections which go by them
  (`guard`);
- **a steam locomotive** (`steam`): `rsz-steam` as the engine of a vehicle with `SteamLocomotive:` in its file. One without that
  section gives no force, as in the original. The regulator and the reverser are the two controllers and the direction, or levers
  of their own (`VehicleCommand::SteamLever`); the water and the coal come out of the vehicle or of the tender coupled to it
  (`SteamTender:`) and lighten it; the pump, the generator and the heating of the train take their steam. It never sleeps, for its
  fire burns on. `state.diesel.steam.readings` is for the gauges, the sounds and the smoke, `steam::rod_places` for the rods of a model.

```rust
use std::sync::Arc;

use rsz_physics::diesel::steam::{SteamEngine, with_engine};
use rsz_physics::types::Scope;
use rsz_physics::{VehicleCommand as C, VehicleDefinition, rig::{self, Rig}};
use rsz_steam::{Parameters, SteamTables};
use rsz_vehicle_def::fiz::{EngineKind, GeneratorPosition, Start};

let mut rig = Rig::new();
let engine = rig.add_with("engine", |fiz| {
    fiz.body.power = 1400.0; // [kW]
    fiz.power.battery_voltage = 110.0;
    fiz.engine.kind = EngineKind::DieselElectric;
    fiz.control.main_positions = 1;
    let starts = &mut fiz.control.starts;
    // the pumps start with the engine, and no relay waits to be reset
    (starts.fuel_pump, starts.oil_pump, starts.ground_relay) = (Start::Automatic, Start::Automatic, Start::Automatic);
    let position = |rpm, power| GeneratorPosition { rpm, power, ..Default::default() };
    fiz.diesel_electric.positions = vec![position(600.0, 0.0), position(1500.0, 1400.0)];
});
let (on, scope) = (true, Scope::Local);
// with nobody at its controls it would go to rest on its brakes and not be stepped
let (cab, enforce) = (1, true);
for command in [
    C::SetCabOccupied { cab },
    C::BatterySwitch { on, scope },
    C::CabActivisation { enforce },
    C::MainSwitch { on, scope },
] {
    rig.fleet.command(engine, command).unwrap();
    rig.run(10.0);
}
let state = rig.state(engine);
assert!(state.traction.main.line_breaker.closed);
assert!((60.0 * state.traction.revolutions - 600.0).abs() < 1.0); // it idles

// `SteamLocomotive:` in a file does this too
let mut fiz = rig::wagon();
fiz.engine.kind = EngineKind::SteamEngine;
fiz.body.power = 1500.0; // without a power the step asks a vehicle for no force
let figures = SteamEngine::new(Parameters::default(), Arc::new(SteamTables::new())).unwrap();
let locomotive = with_engine(VehicleDefinition::new("a steam locomotive", fiz).unwrap(), figures);
let locomotive = rig.add("steam", locomotive, &Default::default(), 0.0, false);
// its levers are `VehicleCommand::SteamLever`, what its boiler and its cylinders keep is in the state
assert!(rig.state(locomotive).diesel.steam.is_some());
```

Four scenarios `tests/reference/diesel_*.txt` are compared with the original: the engines with gears and converters,
the diesel-electrics from cold air to full power, the engines in frost and too hot, and those with circuits of their own parts.
The tests in `src/diesel/tests/` are those of the original for the SM31, the ST44, the transmissions and the heat; the ones which
need vehicles of an installation are ignored.

### The rest: doors, cabs, hits, derailments, the road

- `src/doors/`: the doors in a step, folding ones with their rocking too, the steps, the locks, the permits by the driver and the
  preset, the departure signal, the lamp of the closed doors;
- `src/cab/`: which cab drives (`cab_activisation` and its automatic one), the reverser, a unit hauled dead, the horns, the
  mirrors, the wipers (`update_wipers`, once a frame by the caller), the odometer, and a program of a controller (`plc`);
- `src/commands/run.rs`: what a vehicle does with a command of the control cable, `SendCtrlToNext` having brought it;
- `src/collisions/`: the hit of two vehicles as the original has it (`hit`) and past the buffers, with ends which crush, tear off
  the draw gear and climb (`crush_hit`), a vehicle pushed off the track (`pushed`), all ways off the rails and the criteria for them
  (`derail`), the buffer stops, and a vehicle put back and repaired (`rerail`, `repair_damage`);
- `src/offtrack/`: the motion of a vehicle on the ground beside the track, and the contacts of two such bodies;
- `src/security/`: the devices of `rsz-protection` in a vehicle: vigilance, SHP, radio-stop, train protection;
- `src/load/`: the kinds of load, a step of its exchange (`loading_done`), the exchange a scenery asks for;
- `src/road/`: road vehicles by the light model.

```rust
use rsz_core::End;
use rsz_physics::cab::plc::Plc;
use rsz_physics::fleet::Own;
use rsz_physics::{Event, VehicleCommand as C, rig::Rig};

/// A program which counts its cycles while the radio is on.
#[derive(Clone, Debug, Default)]
struct Counter(u32);
impl Plc for Counter {
    fn update(&mut self, vehicle: Own<'_>, _dt: f64) {
        self.0 += u32::from(vehicle.state.cab.radio);
    }
    fn duplicate(&self) -> Box<dyn Plc> {
        Box::new(self.clone())
    }
}

let mut rig = Rig::new();
let [standing, running] = ["standing", "running"].map(|name| rig.wagon(name));
rig.vehicle_mut(standing).set_plc(Some(Box::new(Counter::default())));
rig.vehicle_mut(running).state.body.velocity = 25.0; // 90 km/h into the one ahead
rig.run(2.0);
assert!(rig.state(running).couplers[End::Front].crush > 0.1);
let events = rig.fleet.take_events();
assert!(events.iter().any(|told| matches!(told.event, Event::Crushed { .. })));
// the crane has been
rig.fleet.command(running, C::Rerail).unwrap();
```

The caller gives a vehicle what the physics can't know: the buffer stop ahead for the frame (`track_ends[end].installation`), the
ground for `offtrack::step`, the shape of the track for `check_derailment`, and the telegrams of the line for the protection.

`tests/rest.rs` has the tests of the original for all this on trains of an installation, and 15 scenarios
`tests/reference/others_*.txt` are compared with the original: cabs, doors, vigilance, hits and derailments with the old, the new and the
monitored models, the road.

## Comparing with the original

`tools/cpp-reference` is the physics of the original as a program. A scenario is run through it, and then done again here by
`tests/support/replay.rs`, frame by frame, with the same vehicles of the installation, the same operations at the same frames
and the same order of calls (`Rig::step_in_turn`). Everything `tests/support/columns` has a value for is compared, up to 670
values of a vehicle in a row:

```text
sh crates/rsz-physics/tests/reference/run.sh               # or with the names of scenarios; about a minute
RSZ_REF_PHYSICS=D:/ruszyna-target/rsz-physics/reference \
    cargo test -p rsz-physics --test reference --target-dir D:/ruszyna-target/rsz-physics -- --ignored
```

These are the 63 scenarios of `tests/reference`, one for each thing, the 31 whole trains of `tools/cpp-reference/scenarios`, and
`params`: every vehicle of the installation as it is put down. Without `RSZ_MASZYNA_DIR` or `RSZ_REF_PHYSICS` nothing can be
compared: the comparisons then count as ignored, and the last line says how many weren't done.

Where a value is apart, the example `compare` tells when, in which vehicle and by how much, the first ones first; with `--dump` it
prints values of ours in every frame, and `RSZ_REF_EVERY=1` has the original write every frame too:

```text
cargo run -p rsz-physics --example compare --release -- \
    --exact crates/rsz-physics/tests/reference/air_steps.txt
```

**The math functions.** The original calls `exp` and `pow` of the C library, which differ from system to system in the last bit;
ours are those of `rsz_core::math`, the same everywhere. `tests/reference/its-math` builds `compare` with the functions of the C
library instead. With them all 94 scenarios have the same bits in every value, 221 million of them, but for what the dice decide
(whether an old hit breaks a coupler, whether a slip wears the wheels). So whatever is apart with ours is the last bit of a power,
and what a train makes of it: under 1e-10 of the largest value of a column in 87 scenarios, and up to 4.3e-7 in seven in which a
train is jerked or comes to a stand. That is so with the original of 29 December 2026 (a53a875), done again on 1 January 2027;
its program is `tools/cpp-reference` with the fields and the stubs of that version. The bounds of `tests/reference.rs` are set by that, at 1e-10 and 2e-6.

**By the dice.** A scenario shows what somebody thought of. `compare --write-random <folder> <seed> <seconds>` writes one for every
vehicle of the installation, in a train with others, with loads, slopes and weather, and with a driver who works all switches at
random; `run.sh <folder>` has the original run them, and `compare --results <folder>/results <folder>/*.txt` compares:

| | trains | the same to the last bit | apart |
|---|---|---|---|
| every vehicle, 12 s | 1482 | 1438 | 27 by the dice, 8 with a light pair, 3 without numbers in the original, 6 see below |
| the definitions the original proposes (ST44, SM41, SP32, ST43, SM31), 40 s each | 200 | 193 | 6 by the dice, 1 with a light pair |
| every vehicle with some of its figures changed, some with a generator set, a dynamic brake or a list for the compressor | 1475 | 1404 | 32 by the dice, 7 with a light pair, 20 without numbers in the original, 12 see below |

The first row was done again on 26 December 2026 with other dice (seed 2612): 1440 of 1482 are the same to the last bit. Of the 42 others 27
are furthest apart in the marks of damage, which the dice decide; they weren't sorted further.

With the original of a53a875 and the same dice on 1 January 2027, 1459 of 1493 (11 more are the definitions it proposes) are the
same to the last bit. Of the 34 others 24 are apart by the dice, 4 have the crane on a gauge of 24 m, 3 a light pair, 2 no numbers
in the original, 1 a controller of a car without power.

They were sorted by what else is apart in them, not each by hand: by the dice means that a coupler broke or the wheels wore out in
one of the two and not in the other, a light pair is one of a hand trolley or of two cars (see below). The rest: a car without
power takes its controller from the vehicle `FindPowered` finds, as in the game, where the program takes the first one of the train;
a crane on a gauge of 24 m is derailed by the dice in another step; and changed definitions which make no sense any more, such as
an electric unit with a diesel engine. Three more of those are not in the table: the original crashed on two and never came to
an end with one.

`tests/installation.rs` steps every vehicle of a real installation, first all of them on one line, then each in two trains made by
the same dice for 10 s, and looks at every number: `RSZ_RANDOM_SEEDS=30` makes that 44 000 trains.

## What is different on purpose

- A hand trolley. The couplers of the original throw a vehicle of 150 kg between two wagons to and fro, farther each time, until
  both go at a million km/h. The forces and the hits of a pair as light as that are held within what a step can take
  (`light_pair` in `src/couplers/force.rs`), and those of cars coupled with each other; every other pair has those of the original.
  Since a53a875 the original holds its springs too, by the length of a step: with one or two steps in a frame that is enough, with
  three a trolley swings on and with five ever faster, for the distance of a pair is that of the frame before.
- Where the original divides by nothing and its numbers are lost for the whole train: a definition without the revolutions of its
  engine, without the figures of its motors or without the power of its generator gives no force, a vehicle without brake blocks
  gives nothing to the blending of its train.
- A command goes along at most 256 vehicles in a call, and from there on in the next step.
- The switch of a compressor the engine drives does nothing. The original learns in its first step that it is one, and until then
  the switch still works.
- The releaser is on or off; the original takes a number, and one over 1 sets other bits of the state of the brake.

## How fast it is

`cargo run -p rsz-physics --example speed --release` measures how many vehicles one core steps in real time, 100 steps a second. On
a machine others were working on too:

| | a step of a vehicle | vehicles on one core |
|---|---|---|
| an ET22 with 29 wagons at 60 km/h | 0.5 us | 19 000 |
| the same with physical couplers | 0.7 us | 15 000 |
| an EU07 with 8 coaches under power | 0.6 us | 16 000 |
| an Impuls of four cars | 1.0 us | 10 000 |
| an ST44 with 20 wagons | 0.5 us | 20 000 |
| wagons at rest, but not asleep | 0.5 us | 21 000 |

## What stays as it was

These look like mistakes and are kept, because trains and sceneries go by them:

- The couplers reckon with the places of the previous frame, and the resistance of a curve with its radius of that frame.
- The sand never gets less.
- The fans of the coolers stop the faster the faster they turn, and one of a hundred revolutions at once.
- A series motor overloaded in the very first step after it was put down trips its relay without the usual delay.
- An ammeter which shows the current of another vehicle shows whole amperes, and of three units in a row the third one only if
  it stands the same way round as the second.
- A push of a rail bicycle lasts one step once the delay of its controller has passed since it was put down.
- The air of the spring brake flows by the step and not by its length: with more steps a second it works quicker.
- The governor of a compressor stops those of the vehicles coupled next to its own too, but not of the whole unit.
- `SwitchEPBrake` always tells that nothing changed, and the releaser works from the universal buttons only if all three have it.
- The horns take no air, they only need some.
- The current which comes to the last vehicle of a train through the cables is counted nowhere, and the voltages it is shared by
  are cut to whole volts.
- A battery switched off falls at once to the voltage of a run down one and stays there; that of a mechanical diesel is always
  full.
- The valves of the pantographs always tell that they were moved, and the master controller of series motors that it wasn't when
  it goes up to the next position without resistors at once.
- A command of the control cable no vehicle knows stays with the vehicle, waiting.
- An exchange of load asked for by a command goes at `LoadSpeed` both ways. An overloaded wagon unloaded only in part is left with no more than its capacity.
- The reverser of a rail bicycle turns its driver round too, and set back it doesn't stop at the rear cab.

## By the newer original

The physics follows the development version of the original of 29 December 2026 (a53a875) where a vehicle has the keys for it: several
supply systems (`SupplySystem1:` to `SupplySystem4:`), the limit of the current of the line (`LineCurrentLimit`), the resistors of the
electrodynamic brake with a power and fans of their own (`PhRes`, `ResistorFansByCurrent`), `EimEDLevel:`, `EDLosses`, the blending by
time and the holding brake by the speed (`EdFadeRate`, `HoldingSpeed`, `SBDReleaseDelay`), `HaulSupply`, `MredWeight`, `GensetHeating`,
`TractionCutZero`, and the motors of an SP32 on their resistors (`RheostaticBrake:`). Further keys:

- of induction motors: the power a whole train may take (`TrainPmax`), the power by the voltage of the line (`PvsU:`), and the
  electrodynamic brake with inverters out (`EDInverterLoss`), by the speed (`EDFList:`), limited by a button (`EDLimitPN`) and off in
  an emergency braking (`EDEmergencyOff`); `AutoSand=No`, and the emergency position of a universal controller (`UniCtrlEmergency`);
- of the air: the overcharge of the MHZ_K5P which comes by itself (`OMPAuto`, `BPFillRate`), the second compressor (`MinCP2`), the
  reducer valves of pneumatic wipers (`ReducerMax`);
- of a diesel-electric with a shunting button (`ShuntButtonFirst`, `ShuntButtonLast`): its curves with the field shunted
  (`DEGenUIShunt:`), its motors by their own data (`DEMotor:`), and the engine which idles when the vigilance device brakes
  (`SecurityEngineIdle`).

Vehicles without the keys have the numbers they had. These go for every vehicle:

- the full braking position of the Elf's controller asks for all of the brake at once;
- motor blowers switched by hand run in the whole multiple unit, and the pressure switch of the pantographs stops the heating too;
- a compressor with pressures by the cab keeps its fault, and a vehicle put back on the rails has its torn hoses shut;
- a diesel engine stopped before the pressure of its oil is up doesn't start;
- the power of induction motors counts the inverters which work;
- a vehicle held by its brakes goes to rest, and cars are stepped simply, unless `Settings` say otherwise.

## For whoever moves the vehicles

What the original does around the physics and this crate leaves to its caller:

- the neighbours and the buffer stops ahead, found anew in every frame; the contacts from the side, with the road and with the
  ground, through `Fleet::with_turn`;
- the driver of a vehicle put down on standby puts the independent brake on (`IncLocalBrakeLevel`), and the cab sets the
  lights and the dimmer to their defaults;
- the settings a scenery gives with a vehicle (brake, flat wheels, load, warm engine): commands, `Vehicle::drain`, or the
  state of a vehicle just added;
- the exchange of a load at a stop, step by step;
- a definition without a mass is a file included by others, not a vehicle, and `VehicleDefinition::new` refuses it.

Take the events after every frame. At most 256 wait in a vehicle.

## Texts

The keys of the messages and of the state of a vehicle, for the translations:

| Key | English | Polish |
|---|---|---|
| `physics.condition.good` | OK | sprawny |
| `physics.condition.wrecked` | wrecked | rozbity |
| `physics.condition.thin_wheel` | thin wheel | starte koło |
| `physics.condition.wheel_wear` | worn wheel | zużyte koło |
| `physics.condition.load_shifted` | load shifted | przesunięty ładunek |
| `physics.condition.load_damaged` | load damaged | uszkodzony ładunek |
| `physics.condition.load_destroyed` | load destroyed | zniszczony ładunek |
| `physics.condition.bearing` | bearing damaged | uszkodzone łożysko |
| `physics.condition.coupler` | coupler broken | zerwany sprzęg |
| `physics.condition.ventilator` | ventilator damaged | uszkodzony wentylator |
| `physics.condition.engine` | engine damaged | uszkodzony silnik |
| `physics.condition.axle` | axle broken | złamana oś |
| `physics.condition.derailed` | derailed | wykolejony |
| `physics.couplers.broke` | a coupler broke | zerwano sprzęg |
| `physics.couplers.repaired` | a coupler was repaired | naprawiono sprzęg |
| `physics.couplers.no_shared_control` | the vehicles can't be controlled together | pojazdy nie mogą pracować w ukrotnieniu |
| `physics.electrics.lost_power` | no voltage for {0} s | brak napięcia od {0} s |
| `physics.electrics.genset_running` | the generator set is running | agregat pracuje |
| `physics.electrics.genset_stopped` | the generator set has stopped | agregat zatrzymany |
| `physics.electrics.genset_out_of_fuel` | the generator set is out of fuel | brak paliwa w agregacie |
| `physics.collision.collided` | hit another vehicle, {0} km/h apart in speed | zderzenie z innym pojazdem przy różnicy prędkości {0} km/h |
| `physics.collision.inside` | put down {0} m inside another vehicle, not a hit | pojazd stoi {0} m wewnątrz innego, to nie zderzenie |
| `physics.collision.crushed` | its end crushed at {0} km/h, {1} m deep, by {2} kN | zgnieciona czołownica przy {0} km/h, na {1} m, siłą {2} kN |
| `physics.collision.crushed_on_road` | its end crushed {0} m deep on the road | zgnieciony na drodze na {0} m |
| `physics.collision.rode_up` | rode up onto another vehicle at {0} km/h, the ends crushed by {1} m, buffers at {2} m and {3} m | wspiął się na inny pojazd przy {0} km/h, czoła zgniecione o {1} m, zderzaki na {2} m i {3} m |
| `physics.collision.body_torn` | the body torn off its bogie at {0} km/h, crushed by {1} m of {2} m | nadwozie zerwane z wózka przy {0} km/h, zgniecione o {1} m z {2} m |
| `physics.collision.pushed_off` | pushed off the track by {0} kN at {1} km/h, radius {2} m, Y/Q {3} | wypchnięty z toru siłą {0} kN przy {1} km/h, promień {2} m, Y/Q {3} |
| `physics.collision.lifted_off` | lifted off the track by {0} kN at {1} km/h, radius {2} m, Y/Q {3} | uniesiony z toru siłą {0} kN przy {1} km/h, promień {2} m, Y/Q {3} |
| `physics.collision.monitor_both_stay` | a hit at {0} km/h would crush the ends by {1} m and {2} m, {3} kN; both stay on the rails | zderzenie przy {0} km/h zgniotłoby czoła o {1} m i {2} m, {3} kN; oba zostają na szynach |
| `physics.collision.monitor_rides_up` | a hit at {0} km/h would crush the ends by {1} m and {2} m, {3} kN; this one rides up | zderzenie przy {0} km/h zgniotłoby czoła o {1} m i {2} m, {3} kN; ten się wspina |
| `physics.collision.monitor_ridden_over` | a hit at {0} km/h would crush the ends by {1} m and {2} m, {3} kN; the other one rides up | zderzenie przy {0} km/h zgniotłoby czoła o {1} m i {2} m, {3} kN; wspina się drugi |
| `physics.collision.monitor_both_leave` | a hit at {0} km/h would crush the ends by {1} m and {2} m, {3} kN; both leave the rails | zderzenie przy {0} km/h zgniotłoby czoła o {1} m i {2} m, {3} kN; oba się wykolejają |
| `physics.bufferstop.held` | hit a buffer stop at {0} km/h, it held: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | uderzenie w kozioł oporowy przy {0} km/h, wytrzymał: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.damaged` | damaged a buffer stop at {0} km/h: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | uszkodzony kozioł oporowy przy {0} km/h: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.rode_up` | rode up onto a buffer stop at {0} km/h: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | wjazd na kozioł oporowy przy {0} km/h: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.demolished` | demolished a buffer stop at {0} km/h: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | zniszczony kozioł oporowy przy {0} km/h: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.overrun` | pushed a buffer stop off the end of the track at {0} km/h: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | kozioł oporowy zepchnięty z końca toru przy {0} km/h: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.monitor_held` | a buffer stop hit at {0} km/h, it would hold: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | uderzenie w kozioł oporowy przy {0} km/h, wytrzymałby: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.monitor_damaged` | a buffer stop hit at {0} km/h, it would be damaged: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | uderzenie w kozioł oporowy przy {0} km/h, byłby uszkodzony: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.monitor_rode_up` | a buffer stop hit at {0} km/h, the vehicle would ride up onto it: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | uderzenie w kozioł oporowy przy {0} km/h, pojazd by na niego wjechał: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.monitor_demolished` | a buffer stop hit at {0} km/h, it would be demolished: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | uderzenie w kozioł oporowy przy {0} km/h, byłby zniszczony: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.monitor_overrun` | a buffer stop hit at {0} km/h, it would be pushed off the end of the track: crushed {1} m, {2} kN, slid {3} m, the vehicle crushed {4} m | uderzenie w kozioł oporowy przy {0} km/h, byłby zepchnięty z końca toru: ugięcie {1} m, {2} kN, przesunięcie {3} m, zgniot pojazdu {4} m |
| `physics.bufferstop.crushed` | its end crushed by a buffer stop at {0} km/h, {1} m deep | czoło zgniecione o kozioł oporowy przy {0} km/h, na {1} m |
| `physics.derailment.end_of_track` | ran off the end of the track at {0} km/h | zjechał z końca toru przy {0} km/h |
| `physics.derailment.too_fast` | derailed by its speed, {0} km/h | wykolejony przez nadmierną prędkość, {0} km/h |
| `physics.derailment.wrong_gauge` | derailed, the gauge of the track is another one, {0} km/h | wykolejony, niezgodny rozstaw szyn, {0} km/h |
| `physics.derailment.wrong_track` | derailed, the track is of another kind, {0} km/h | wykolejony, niewłaściwy rodzaj toru, {0} km/h |
| `physics.derailment.collision` | derailed in a collision, {0} km/h | wykolejony w zderzeniu, {0} km/h |
| `physics.derailment.trailed_switch` | derailed on a switch run through, {0} km/h | wykolejony na rozprutej zwrotnicy, {0} km/h |
| `physics.derailment.forked` | ran forked on a switch and derailed, {0} km/h | rozjechał się na zwrotnicy i wykoleił, {0} km/h |
| `physics.derailment.at_switch` | derailed at a switch, {0} km/h | wykolejony na zwrotnicy, {0} km/h |
| `physics.derailment.flank` | derailed by a hit from the side, {0} km/h | wykolejony uderzeniem z boku, {0} km/h |
| `physics.derailment.pulled_off` | pulled off the track by a derailed vehicle | ściągnięty z toru przez wykolejony pojazd |
| `physics.derailment.road_wreck` | wrecked on the road, {0} km/h | rozbity na drodze, {0} km/h |
| `physics.derailment.off_rails` | the wheels climbed the rail: {0} km/h, radius {1} m, cant {2} mm, {3} m/s2, unloading {4}, Y/Q {5} | koła wspięły się na szynę: {0} km/h, promień {1} m, przechyłka {2} mm, {3} m/s2, odciążenie {4}, Y/Q {5} |
| `physics.derailment.overturned` | overturned: {0} km/h, radius {1} m, cant {2} mm, {3} m/s2, unloading {4}, Y/Q {5} | przewrócony: {0} km/h, promień {1} m, przechyłka {2} mm, {3} m/s2, odciążenie {4}, Y/Q {5} |
| `physics.derailment.monitor_off_rails` | its wheels would climb the rail, with the numbers of `off_rails` | koła wspięłyby się na szynę, z liczbami jak w `off_rails` |
| `physics.derailment.monitor_overturned` | it would overturn, with the numbers of `off_rails` | przewróciłby się, z liczbami jak w `off_rails` |
| `physics.derailment.held_back` | it would derail, but goes within the limit of its track, with the numbers of `off_rails` | wykoleiłby się, ale jedzie w granicach prędkości toru, z liczbami jak w `off_rails` |
| `physics.derailment.buckled_with_curve` | derailed by a buckled track, a bend of {0} m with the curve | wykolejony na wyboczonym torze, wygięcie {0} m zgodne z łukiem |
| `physics.derailment.buckled_against_curve` | derailed by a buckled track, a bend of {0} m against the curve | wykolejony na wyboczonym torze, wygięcie {0} m przeciwne do łuku |

## Missing

- Of the diesel and the steam engines:
  - the switch which starts the engine of another locomotive of the train (`vehicle/enginestart.h`) and the smoke
    (`vehicle/smoke.h`): they belong to the vehicle around the physics.
- Of the air and the brakes: the log of the blending the original writes to `MEDLOGS/`, if there is such a folder (its figures
  are in `air.brakes.consist_blending`).
- A program for the programmable controller of a vehicle (`m_plc`): `Vehicle::set_plc` takes one through the trait `cab::plc::Plc`,
  but nothing gives it any, as in the original, and a snapshot doesn't contain it.
- A difference between two snapshots, for the network. A snapshot is whole, about 5 kB a vehicle.
