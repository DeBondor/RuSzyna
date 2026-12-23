# rsz-physics

The vehicles: the circuits, the motors, the diesel engine, the air, the body on its wheels, the couplers, the commands,
and the trains they make. Ported from `physics/` and the physics of `vehicle/dynamic/` of MaSzyna, with its numbers and its
order of calculation.

The models which stand alone are in other crates (`rsz-dynamics`, `rsz-brakes`, `rsz-steam`, `rsz-protection`); here they
become a vehicle. It knows no scenery, no files, no clock and no sound: the world gives plain values and gets distances and
events back.

**Not everything is written yet.** What is here: the layout, the frame, the body, the couplers, the commands as types.
The parts A to E below are being filled in; D, the air and the brakes, is done. What is missing says so, see
[Missing](#missing).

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

## Who writes what

Each part has its own files. Nobody edits a file of another part; what is needed there is reported.

| Part | Files | From the C++ |
|---|---|---|
| **A** traction and motors | `src/traction/` | `traction.cpp`, `drive.*`, `seriesmotor.h`, `inductionmotor.h`, `maincircuit.h`, `excitationprotection.h`, `shunt*relay.h`, `dieselelectriccircuits.cpp`, `dieselelectricmaincircuit.h`, `groupedmotors/`, `sm41/`, `sp32/`, `st43/`, `st44/` |
| **B** controllers and electrics | `src/controllers/`, `src/electrics/` | `controllers.cpp`, `electrics.cpp`, `lowvoltage.h`, `pantographs.h`, `motordisconnector.h`, `vehicle/fieldshunting.*` |
| **C** diesel and steam | `src/diesel/` | `diesel.cpp`, `selective.cpp`, `dieselengine.h`, `dieselgenerator.*`, `dieselgovernor.*`; links `rsz_dynamics::diesel_cooling` and `rsz-steam` |
| **D** air and brakes | `src/air/` | `pneumatics.cpp`, `airsupply.h`, `braking.h`, `hosetrains.h`; links `rsz-brakes` with its `ConsistBlending` |
| **E** the rest | `src/doors/`, `src/cab/`, `src/commands/run.rs`, `src/collisions/`, `src/security/`, `src/load/`, `src/road/`, `src/offtrack/` | `doors.cpp`, `cab.cpp`, `wipers.*`, `commands.cpp`, `collisions.cpp`, `bufferstops.cpp`, `securitysystem.cpp`, `atp.cpp`, `roadsimple.cpp`, `vehicle/derailmotion.*` |
| the layout, done | everything else in `src/`: `types/`, `definition/`, `state.rs`, `vehicle.rs`, `fleet/`, `step.rs`, `input.rs`, `event.rs`, `settings.rs`, `rig.rs`, `unported.rs`, `body/`, `couplers/`, `commands/{mod,entry,relay,wire}.rs`; `tests/support/`, `README.md`, `Cargo.toml` | `vehicle.h`, `vehicletypes.h`, `vehiclecommand.h`, `setup.cpp`, `body.cpp`, `couplers.cpp`, the frame of `vehicletable.cpp` and `update.cpp` |

`selective.cpp` is in part C, although its name says little: what it has is the protections, the starter and the cooling of the
diesel engines.

The first lines of each `mod.rs` list the C++ functions of that part, and what of it is done already: the positions of the
controllers (`controllers/positions.rs`), the levers and the setting by the load (`air/levers.rs`, `air/load_setting.rs`), a
vehicle repaired (`collisions/repair.rs`), the kinds of load.

### The traction and the motors

`src/traction/` makes the force of the step from the position of the controllers, for every kind of engine the original has:

- **series motors** (`series`): the rows of `RList:` with their resistors, groups and branches, the field shunting, the
  electrodynamic brake with or without its own excitation, choppers, flashovers and motors which burn out; the camshaft of the
  ET22, the pairs of the EP09, the two sections of the ET42;
- **induction motors** with their inverters (`induction`), the speed control by the position, the blending of their brake;
- **a generator with motors** by the table of `WWList:` (`drive`, `field_shunting`: the relays of the types 1 to 4 and those of the
  SM42), or by the parts of its real circuit (`circuits`): the exciter and the pile regulator of the SM41, the compound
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

`tests/traction.rs` compares ten scenarios `tests/reference/traction_*.txt` with the original: series motors, relays, the
electrodynamic brake, units, inverters, the speed control, generators, the circuits of the SM41, SP32 and ST43, shafts and the emergency
excitation of the SM31. The tests in `src/traction/tests/` drive the locomotives of the tests of the original; they need its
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
// the wagon of the rig has no brake: a pipe is all it gets here
let wagons = [(); 3].map(|()| rig.add_with("wagon", |fiz| fiz.brakes.pipe_section = 0.507));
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

`tests/air_reference.rs` compares all of it with the original in 15 scenarios `tests/reference/air_*.txt`.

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
use rsz_vehicle_def::fiz::{CurrentCollector, EngineKind, SourceDetails, SourceKind};

let mut rig = Rig::new();
rig.voltage = 3000.0; // of the wire
let engine = rig.add_with("engine", |fiz| {
    fiz.engine.kind = EngineKind::ElectricSeriesMotor;
    fiz.control.main_positions = 1;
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

`tests/electrics.rs` compares five scenarios `tests/reference/electrics_*.txt` with the original and drives the locomotives and
units of its tests. `controllers/differential.rs` puts 268 trains into random states and gives them one step or command after
another; `differential.cpp` beside it does the same with the original, and both leave the same bits in every field.

### Writing a part

1. What the step and the commands call is declared in `mod.rs` within `unported! { steps {...} commands {...} }`. Such a
   function notes its name and gives back a value which changes nothing; a command gives `CommandError::Unported`. Write the
   function with the same signature in a file of your part, take it out of the macro, and re-export it with `pub use`. The
   name leaves the list by itself. Some of them are there for the other parts to ask, not for the step (the drive of A calls
   the revolutions of C), so that all parts can be written at the same time.
2. The fields are in `state.rs` of your part, with the names of the C++. If one is missing, add it there. Read the state of other
   parts by its fields.
3. A method of the C++ called on a neighbour is `turn.on(id, |turn| ...)`; a look at one is `turn.coupled(end)`. A write
   to a neighbour stays where the original has it, or the numbers change.
4. `Global` is `turn.settings()`, `Random()` is `turn.random()`, `FuzzyLogic` is `turn.chance()`, `SoundFlag()` is
   `turn.sound()`, a log or a hint is `turn.message()` with the key of a text.
5. Tests in files of your own, `tests/<part>_*.rs`.

### Comparing with the original

`tools/cpp-reference` is the physics of the original as a program. A scenario in `tests/reference/` is run through it, and then
done again here by `support::replay`, frame by frame, with the same operations at the same frames:

```text
sh crates/rsz-physics/tests/reference/run.sh air_hoses     # or without a name: all of them, and `params`
RSZ_REF_PHYSICS=D:/ruszyna-target/rsz-physics/reference cargo test -p rsz-physics --test air_reference \
    --target-dir D:/ruszyna-target/rsz-physics -- --ignored
```

A scenario named `<part>_<what>.txt` is compared by the columns of `columns.txt` and of `<part>.columns`, a file of the part's
own. `tests/rolling_reference.rs` shows how a test names what it compares. The dice of the original are others: `prepare` of
`replay` gets each vehicle with the first row of the original, and `Vehicle::renew` puts it down again as the individual the
original drew. `support::operations` knows all operations of the program.

`tests/installation.rs` loads every `.fiz` of a real installation, compares each vehicle as it is put down with the original
(with the `params` of `run.sh`), and steps them all.

## What stays as it was

These look like mistakes and are kept, because trains and sceneries go by them:

- The couplers reckon with the places of the previous frame, and the resistance of a curve with its radius of that frame.
- A standing vehicle never goes to rest unless `Settings::rest_when_held` is on.
- The sand never gets less.
- The fans of the coolers stop the faster the faster they turn, and one of a hundred revolutions at once.
- A series motor overloaded in the very first step after it was put down trips its relay without the usual delay.
- An ammeter which shows the current of another vehicle shows whole amperes, and of three units in a row the third one only if
  it stands the same way round as the second.
- A push of a rail bicycle lasts one step once the delay of its controller has passed since it was put down.
- The air of the spring brake flows by the step and not by its length: with more steps a second it works quicker.
- A fault of the compressor ends as soon as a cab is occupied, where its pressures go by the cab.
- The governor of a compressor stops those of the vehicles coupled next to its own too, but not of the whole unit.
- `SwitchEPBrake` always tells that nothing changed, and the releaser works from the universal buttons only if all three have it.
- The horns take no air, they only need some.
- A command of the control cable no vehicle knows stays with the vehicle, waiting.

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

## Missing

- The parts A to E, 185 functions of the original at the time of writing. `rsz_physics::unported()` lists them by file and
  name, and can't go out of date; `Fleet::take_unported()` tells which of them a run asked for. Until they are written:
  - A, B, C: no vehicle moves by its own power, no circuit, battery, pantograph or engine works;
  - E: no doors, cabs, horns or wipers; vehicles which meet push each other by their buffers, but nothing breaks or derails by
    a hit; no buffer stops, no vigilance device, no motion off the track.
- The commands of the control cable are sent and wait, but vehicles don't do them before `commands/run.rs` is written.
- Of the air and the brakes: the log of the blending the original writes to `MEDLOGS/`, if there is such a folder (its figures
  are in `air.brakes.consist_blending`).
- The programmable controller of a vehicle (`m_plc`): the original has the field, but nothing ever gives it a program.
- A difference between two snapshots, for the network. A snapshot is whole, about 5 kB a vehicle.
