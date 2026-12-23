# rsz-physics

The vehicles: the circuits, the motors, the diesel engine, the air, the body on its wheels, the couplers, the commands,
and the trains they make. Ported from `physics/` and the physics of `vehicle/dynamic/` of MaSzyna, with its numbers and its
order of calculation.

The models which stand alone are in other crates (`rsz-dynamics`, `rsz-brakes`, `rsz-steam`, `rsz-protection`); here they
become a vehicle. It knows no scenery, no files, no clock and no sound: the world gives plain values and gets distances and
events back.

**Not everything is written yet.** What is here: the layout, the frame, the body, the couplers, the commands as types.
The parts A to E below are being filled in. What is missing says so, see [Missing](#missing).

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
  - D: the air stands still in the pipes and the cylinders. The hand brake works, and so does the braking force of cylinders
    which have a pressure;
  - E: no doors, cabs, horns or wipers; vehicles which meet push each other by their buffers, but nothing breaks or derails by
    a hit; no buffer stops, no vigilance device, no motion off the track.
- The commands of the control cable are sent and wait, but vehicles don't do them before `commands/run.rs` is written.
- The programmable controller of a vehicle (`m_plc`): the original has the field, but nothing ever gives it a program.
- A difference between two snapshots, for the network. A snapshot is whole, about 5 kB a vehicle.
