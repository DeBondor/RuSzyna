# rsz-ai

The computer driver: what lies ahead of a train, its orders, its timetable, the steps a person is told, and who sits where.
Ported from `TController` (`vehicle/Driver.h`, `vehicle/ai/`) of MaSzyna and the small modules of `vehicle/` it uses, function by
function, with the numbers and the order of the calculations kept.

**This is the first half: he knows everything and moves nothing yet.** The parts which move the controls are declared, and do
nothing but note their names; see "The second half".

- `Drivers` has all drivers of a simulation, by their vehicles. It can be saved, compared and cloned. The same seed and the same
  calls give the same drivers.
- `Driver` is one of them, a person or the computer. What he keeps in mind is in groups of plain data (`state`, `table`,
  `service`, `hints`).
- A person has one too: the speed table, the timetable, the hints (`driver.hints`), what the computer would do
  (`driver.reference`, `driver.next_speed_limit`) and the notes for the log go on, only the controls are left alone.
- He reads the world through `Around`: the vehicles (`rsz-vehicle`), the tracks (`rsz-track`), the signs (`Signs`, which
  `EventSigns` has for `rsz-events`), the timetables (`Timetables`), the time, the light, the grip.
- He acts by commands of `rsz-physics` on the vehicles. What he has to say goes out as `Telling`s: signals passed, stations,
  announcements, the horn, faults.
- Junctions and level crossings of newer roads hold a car as a signal holds a train (`SignId::Road`).
- `texts` has the texts of all hints and orders in English and Polish, by their keys.

## How to use it

```rust
let mut drivers = Drivers::new(seed);
// what every call needs
let mut signs = EventSigns::new(&mut events).with_roads(&roads, &traffic); // the roads of rsz-track, if there are any
let mut around = Around { vehicles: &mut world, network: &network, signs: &mut signs, timetables: &timetables,
    settings: Settings::default(), clock, brightness, grip };

// the crew of a scenery, and then the first order of each train (PlacedTrain::order)
drivers.seat(&mut around, vehicle, seat, person);
drivers.begin(&mut around, &order);

// a frame: between VehicleWorld::begin and VehicleWorld::finish
if world.prepare(id, &network, frame).is_some() {
    drivers.update(&mut around, id, dt); // he may sit in another vehicle afterwards
}

// a command of an event (Effect::DriverCommand); false: nobody drives there, it is for the vehicle
drivers.command(&mut around, vehicle, &command, Some(position));
// what taking a command from a memory cell set off, and what the drivers told
let effects = signs.effects;
let told = drivers.take_told();
```

What the caller has to do with it:

- **Carry out the tellings.** `Told::Destination` and `Told::DestinationOver` are for `VehicleWorld::set_destination` and
  `clear_destination`, `Announcement`, `DepartureCall` and `HornRequested` for the sound, the rest for the log and the records.
- **Carry out `EventSigns::effects`** as those of the events.
- `Drivers::update` forgets the driver of a vehicle which is gone; `forget_gone` does it for all.
- For `rsz_events::World`: `train` is `Drivers::train_facts`, `seconds_until_departure` is the function of the same name.
- The implementer of `Timetables` moves the times by the setting of the player, if there is one.

## Where what is

| Module | What | From |
|---|---|---|
| `crews` | all drivers, their turns, changing seats, `Crew:` commands, a vehicle left secured | `crewchange.cpp`, `crew.cpp` |
| `driver` | the turn, a person or the computer, the next speed limit | `ai/driver.cpp` |
| `reactions`, `command`, `orders`, `coupling` | the commands of a scenery, the list of orders, coupling and uncoupling | `ai/orders.cpp` |
| `table::scan`, `update`, `signs`, `stops`, `limits` | the speed table: the way ahead, signals, signs, stops, limits past their signs, curves | `ai/routescan.cpp`, `speedtable.cpp`, `speedpos.cpp` |
| `obstacles` | the vehicle ahead, a closed crossing, signals behind | `ai/obstacles.cpp` |
| `situation` | clocks, wheelslip, pantographs, horn, vigilance, radio, lights, braking distance, margins | `ai/situation.cpp` |
| `service` | the timetable, by its stops and flags | `mtable.cpp`, `timetableservice.cpp` |
| `hints` | the 109 steps: what each does, takes back, and when it is done | `application/driverhints.cpp` |
| `handover` | what changes as a person takes over | `handover.cpp` |
| `signal_passing`, `track_end` | passing a signal, the end of the line | `signalpassing.cpp`, `trackend.h` |
| `consist`, `speed`, `controls`, `doors` | in part, see below | `ai/consist.cpp` and others |

The turn (`Driver::update`) is that of the original: the clocks; then, once in the time of his reaction, the hints, the train, the
braking distance and the margins, the table, the obstacles, the devices, the orders, the speed, the force, the levers.

## The second half

`rsz_ai::unported()` lists the functions, `Drivers::take_unported()` those which were called. They are declared with the macro
`unported!` with the signatures their callers use; whoever writes one takes it out of the macro, and it goes from both lists.

| Module | To be written | From |
|---|---|---|
| `consist` | `activation`, `auto_rewident`, `reinspect_brakes`, `determine_consist_state`, `order_direction_change`, `zero_direction`, `direction_forward`, `sync_consist_reversers` | `ai/consist.cpp` |
| `speed` | the steps of `pick_optimal_speed` which make a speed and an acceleration of what the table says: for uncoupling, obstacles, limits, the target, the speed of now, the brake test, uphill | `ai/speed.cpp` |
| `controls` | the levers: `inc_brake` to `set_time_controllers` | `ai/controls.cpp` |
| `engine` | `prepare_engine`, `release_engine` | `ai/engine.cpp` |
| `force` | `control_tractive_and_braking_force` (which calls `control_handles` of `situation`), `hand_road_demand` | `ai/force.cpp` |
| `doors` | `control_doors`, `guard_opens_door`, `check_departure`, `check_load_exchange` | `ai/doors.cpp` |
| `physics_log` | `update_logs` | `ai/physicslog.cpp` |
| `brake_setting`, `brake_charge`, `brake_releaser`, `braking_curve`, `light_engine_brake`, `uphill_start`, `notching`, `power_stall` | the types and what he keeps of them are there, the functions are listed with their signatures at the top of each | the headers of the same names in `vehicle/` |

Until then the state these functions keep has its first values: `train.ready`, `train.braked`, `power.engine_active` and
`flags.active` stay false, so a driver of a game looks at nothing, for the original looks ahead only once the engine runs.

Already elsewhere, so not to be written again: field shunting (`rsz_physics::controllers::field_shunting`), the wire over the
pantographs (`aiwire`, in `rsz-track`; the driver never asks for it), following and yielding of cars
(`rsz_vehicle::road::following`, `crossing_yield`), starting the engine by the cab's button (`enginestart`, only the cab does), the
driving aid (`drivingaid`, in `rsz-cab`).

The tests for it: `test_ai_notching`, `test_ai_power`, `test_brake_setting`, `test_brake_releaser`, `test_braking_curve`,
`test_light_engine_brake`, `test_brake_charge`, and those of the tests of `tests/scenarios` with a computer driver.

## Kept as it was

- The hints to reduce the power or the brake wait until there is none of it, though a twentieth less was meant.
- `PantographAirFromCompressor` takes back the hint for the compressor, and not the one for the main reservoir.
- The end of the line is a stop from as far as it is known, also beyond the range of the look.
- A signal is read ahead only if its memory cell held a command for the speed when the scenery was loaded.
- An order put in the place of the current one doesn't reset the lamps asked for by `SetLights`; the next one does.

## Otherwise than the original

- The hint for an adapter at the rear coupler is done when that one has it; the original looked at the front one.
- The tracks to be passed without current are looked at under the vehicles with pantographs at each look, instead of being
  marked as each axle comes onto them.
- A vehicle ahead, a neighbour or a train which is gone is forgotten; the original kept pointers to it.
- The way over a crossing of roads is drawn by the weights `rsz-track` has for it; without any, by even chances as in the original.
- Numbers which aren't finite in a command count as 0; the list has 64 orders, and one more is told as dropped.
- Drivers of one train change hands by `Drivers`: there is never more than one in a vehicle.

## Tests

`cargo test -p rsz-ai` puts trains on small sceneries written as text. The cases of `test_signal_passing`, `test_handover`,
`test_crew`, `test_timetable` (the flags) and the end of the track of the original are ported, and its table of the hints
(`test_driver_hints_characterisation`, the part of the EU07): 109 hints in 207 states, on and off. Not from the table: the lamps
in the "on" half, where the original's bench shows all signals at once, and the blowers switched by themselves one by one.

On an installation (`RSZ_MASZYNA_DIR`) the trains of real sceneries are pushed along at the speed their drivers' tables allow, with
the events of the scenery running; none passed a signal at stop:

```
cargo test --release -p rsz-ai --test installation -- --ignored --nocapture --test-threads 1
```

| | td | zwierzyniec_sm42 | calkowo_osobowy | l053_poranek | drawinowo | lk197_osobowy | linia61_osobowy1 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| vehicles, drivers | 4, 1 | 103, 7 | 153, 72 | 486, 73 | 446, 13 | 79, 75 | 74, 21 |
| time \[s\] | 120 | 120 | 120 | 120 | 240 | 240 | 240 |
| trains (and cars) which ran, km together | 0 | 3, 0.5 | 65, 89.8 | 46, 55.7 | 3, 7.1 | 73, 197.4 | 11, 26.8 |
| signs seen, most places in a table | 1, 2 | 6, 6 | 40, 20 | 74, 32 | 44, 34 | 13, 11 | 30, 36 |
| time of all drivers together | 1 ms | 0.12 s | 0.83 s | 1.5 s | 0.98 s | 1.05 s | 0.60 s |
| a saved state of a driver | 1.4 kB | 1.4 kB | 1.8 kB | 1.7 kB | 2.7 kB | 1.4 kB | 2.2 kB |

`--test left` takes the driver off real vehicles on the way at 40 km/h, as `test_crew` does: an EU07 climbing by 2 % stands after 10 s with
4.0 bar in its cylinders and stays, one with two coaches stands after 11 s, a bus after 3 s.

The times are of a machine busy with other work. Most trains there wait for a signal or for the hour, and a scenery starts others only
when a player drives his. `RSZ_SCENERY` names other sceneries, `RSZ_SECONDS` another time; without them the first three go for 60 s.

## Missing

- **Driving** (P23) and all else of "The second half": with it the brake inspector (P25), the doors and the exchange of passengers,
  and road traffic (P42), whose drivers see the car ahead and the closed crossing, but don't act on it.
- **A track set by an event to let nobody pass** isn't told from others by `Signs::changes_speed`, which knows the events only.
- The black box and the log of the drivers' tables are for who gets the tellings.
