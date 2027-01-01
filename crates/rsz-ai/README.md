# rsz-ai

The computer driver: what lies ahead of a train, its orders, its timetable, driving it, the steps a person is told, and who sits
where. Ported from `TController` (`vehicle/Driver.h`, `vehicle/ai/`) of MaSzyna and the small modules of `vehicle/` it uses, function
by function, with the numbers and the order of the calculations kept.

He drives every kind of vehicle there is: electric, diesel-electric and diesel engines, multiple units, induction motors with one
lever, universal controllers, cars. He starts them cold, raises the pantographs, charges the brakes, starts uphill, keeps to limits
and signals, stops at platforms by the timetable, couples and uncouples, turns round, and switches everything off again.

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
| `table::scan`, `watch`, `update`, `signs`, `stops`, `limits` | the speed table: the way ahead, signals, signs, stops, limits past their signs, curves | `ai/routescan.cpp`, `speedtable.cpp`, `speedpos.cpp` |
| `obstacles` | the vehicle ahead, a closed crossing, signals behind | `ai/obstacles.cpp` |
| `situation` | clocks, wheelslip, pantographs, horn, vigilance, radio, lights, braking distance, margins | `ai/situation.cpp` |
| `service` | the timetable, by its stops and flags; a person as the conductor (`Conductor`), whose signal the train waits for | `mtable.cpp`, `timetableservice.cpp`; the person is ours |
| `given` | a timetable put into the hands of a driver as a text, by a script | `ai/orders.cpp` |
| `hints` | the 109 steps of the original and the one for the conductor: what each does, takes back, and when it is done | `application/driverhints.cpp` |
| `handover` | what changes as a person takes over | `handover.cpp` |
| `signal_passing`, `track_end` | passing a signal, the end of the line | `signalpassing.cpp`, `trackend.h` |
| `consist`, `turning`, `inspection`, `condition` | the train: who leads it, the reverser and the cabs, the inspector of the brakes, how it stands now | `ai/consist.cpp` |
| `speed`, `approach`, `brake_test` | how fast to go and how hard to pull or to brake | `ai/speed.cpp` |
| `force`, `braking`, `brake_pipe` | power, brakes, relays, the start uphill, the brake pipe and the releaser | `ai/force.cpp` |
| `controls`, `throttle`, `timed_levers` | the levers of every kind of vehicle | `ai/controls.cpp` |
| `banking`, `banking_rules` | a bank engine: he leaves the train to its leader and only pushes | `ai/banking.cpp`, `banking.h` |
| `powerless_section` | a section run without power ahead: power off and pantographs down in time | `powerlesssection.cpp` |
| `genset_takeover` | the generator set of a dual-mode vehicle taken where the wire gives nothing | `ai/genset.cpp`, `gensettakeover.cpp` |
| `signal_scope` | where the speed of a signal written as a statement ends | `signalling/speedend.h` |
| `steam` | the fireman of a steam locomotive with the figures of its engine, who keeps the pressure and the water whoever drives, and the regulator, the cut-off and the cylinder cocks of the computer | ours |
| `engine`, `doors` | starting and stopping every engine, pantographs; doors, passengers, departure | `ai/engine.cpp`, `ai/doors.cpp` |
| `brake_setting`, `brake_charge`, `brake_releaser`, `braking_curve`, `light_engine_brake`, `uphill_start`, `notching`, `power_stall`, `engineless_braking`, `cell_command`, `road_turn` | the rules those go by, without a vehicle | the headers of the same names in `vehicle/`, `ainotching.h`, `aipower.h` |
| `shunting` | the rules of shunting of Ir-9: speeds, cuts and what may roll off a hump, hand brakes, the way onto the line, the permission and the order, and the old command `Shunt` as steps. As in the original no driver goes by them yet | `signalling/shunting.cpp`, `signalling/systems/plir9.cpp` |
| `physics_log` | a line of the state of a train every 0.05 s (`Settings::physics_log`), as `rsz-record` reads it; `physics_line` is that of a vehicle without a driver | `ai/physicslog.cpp` |

The turn (`Driver::update`) is that of the original: the clocks and the log; then, once in the time of his reaction, the hints, the
train, the braking distance and the margins, the table, the obstacles, the devices, the orders, the brakes left to be cut out, the
speed, the force, the levers.

Already elsewhere: field shunting (`rsz_physics::controllers::field_shunting`), following and yielding of cars
(`rsz_vehicle::road::following`, `crossing_yield`), starting the engine by the cab's button (`enginestart`, only the cab does), the
driving aid (`drivingaid`, in `rsz-cab`), the wire a stop is to be under (`rsz_track::coverage`; no driver asks for it, neither here
nor in the original).

## Kept as it was

- The hints to reduce the power or the brake wait until there is none of it, though a twentieth less was meant.
- `PantographAirFromCompressor` takes back the hint for the compressor, and not the one for the main reservoir.
- The end of the line is a stop from as far as it is known, also beyond the range of the look.
- A signal is read ahead only if its memory cell held a command for the speed when the scenery was loaded.
- To let the electropneumatic brake go by a button he presses the one which applies it.
- A goods train doesn't wait for its departure, and leaves as soon as it is ready and the signal is clear.
- Approaching a signal at stop in shunting he takes power again under 10 km/h, up to 10 km/h and more, until 7 to 12 m before it;
  not with locomotives in multiple, see below.
- An order put in the place of the current one doesn't reset the lamps asked for by `SetLights`; the next one does.

## From the newer MaSzyna

The source the rest is ported from ends before these; each comment where it matters names the pull request of MaSzyna.

- Heating works up to the first coach without the line (eu07/maszyna#590). Near the overspeed relay of the excitation he takes
  positions off (1068). The bank engine (1225). `GensetTakeover`, `ShuntButtonFirst` and `AwareSystem=Passive` of a `.fiz` (1157).
- He shuts off before a section run without power, and takes none on it. `ai.powerlessahead` of the settings
  (`Settings::powerless_ahead`) puts the old way back.
- The speed of a signal holds past the switches it protects, or to the next signal (`Settings::signal_scope`, `ai.signalscope`).
- With the engine off he brakes a train which rolls, and keeps the last of the air (1154, 1173).
- The end of a line is planned for from afar beside the limit before it (1376). A command past wagons he pushes is his (1375).
- A place beside the roads past a crossing of roads counts from its near side (eu07/maszyna#588). The traction of a road vehicle is
  held to 3 m/s2 (1040), and a car turns at the speed the curve allows (1254).
- Shunting: `ShuntVelocity 0 0` stops a train on the move (1335), the nearest signal behind counts (1207), nobody turns round with the
  signal ahead clear (1336), the stop of the timetable doesn't hold an engine told to shunt there (1337), and a slow independent brake
  is put on sooner. A banking driver has distances of his own (1178).
- The magnet of the SHP is that of the vehicle driven from (1179). The last stop for passengers is the last one which isn't technical
  (1187). No crawl down a gradient before a limit (263).
- Induction drives cut off by their speed get the controller at zero, or they wouldn't come back. A load being exchanged by a command of
  the scenery isn't taken from the vehicle. The voltages are those of the supply system the vehicle is set to. The world is told whether
  his engine works: a running train without one goes by its forces wherever it is.

## Otherwise than the original

- The hint for an adapter at the rear coupler is done when that one has it; the original looked at the front one.
- The tracks to be passed without current are looked at under the vehicles with pantographs at each look, instead of being
  marked as each axle comes onto them.
- A vehicle ahead, a neighbour or a train which is gone is forgotten; the original kept pointers to it.
- The way over a crossing of roads is drawn by the weights `rsz-track` has for it; without any, by even chances as in the original.
- Numbers which aren't finite in a command count as 0; the list has 64 orders, and one more is told as dropped.
- Drivers of one train change hands by `Drivers`: there is never more than one in a vehicle.
- Shunting locomotives in multiple up to a stop he goes no faster than the train brake still stops them from (`creep_up`). By the
  rules of the original two EU07 passed the signal in 6 of 12 runs with other dice, two EU04 in all of them: the train brake takes
  longer to act than the last 12 m last at 10 km/h. The physics isn't the cause: the same movements of the levers given to the C++
  physics (`tools/cpp-reference`, curve of 600 m, brakes on R) give the same pressures within some thousandths of a bar, and the
  speed of the EU07 within 0.5 km/h over a minute. The original's own test is a single run with fixed dice. As they come up slowly,
  the last metres don't begin sooner for them with a brake worked by time (pull request 1222): they stood short and moved off again.
- A triple valve without a control reservoir (ET21, EU04) which is in lap with an empty cylinder doesn't hold the train
  (`holds_nothing`). Such a locomotive put down ready to go is so from the first step, in the C++ physics too, and the driver of
  the original waits more than 20 minutes until enough of the air has leaked.
- A train which rolls with its engine off (a dead wire, torn pantographs) is braked as in the newer MaSzyna (`engineless_braking`),
  but the brake isn't let go for a start of the engine while the train has to slow down (`prepare_brakes`).
- The original keeps every track which a `switch` event names in the table (`iAction 0x100`). Here plain tracks the search left out
  are watched beside it, and come into it when they are closed (`table::watch`). They don't break a limit which goes on through
  them, as those in the table would.

## Tests

`cargo test -p rsz-ai` puts trains on small sceneries written as text, and drives three of RuSzyna's own scenarios (`tests/driving.rs`)
in about two seconds. The cases of `test_signal_passing`, `test_handover`, `test_crew`, `test_timetable` (the flags),
`test_ai_notching`, `test_ai_power`, `test_brake_setting`, `test_brake_releaser`, `test_braking_curve`, `test_light_engine_brake`,
`test_brake_charge` and the end of the track of the original are ported, and its table of the hints
(`test_driver_hints_characterisation`, the part of the EU07): 109 hints in 207 states, on and off. Not from the table: the lamps
in the "on" half, where the original's bench shows all signals at once, and the blowers switched by themselves one by one.

On an installation (`RSZ_MASZYNA_DIR`), all of them with `-- --ignored --nocapture`; `RSZ_TRACE=2` tells every two seconds what the
driver does:

```
cargo test --release -p rsz-ai --test driving       # trains on td.scn, on testowo, on mini.scn
cargo test --release -p rsz-ai --test cases         # the scenario tests of the original, with RSZ_CPP_DIR
cargo test --release -p rsz-ai --test installation  # whole sceneries: RSZ_SCENERY=a.scn,b.scn RSZ_SECONDS=600
cargo test --release -p rsz-ai --test left          # trains left on the way
cargo test --release -p rsz-ai --test endurance     # an hour of traffic in the simulation of the game: RSZ_SCENERY, RSZ_SECONDS
```

### Single trains

`td.scn` from Stacja1 by the timetable `td/rozklad` (the exit signal clears at 10:34, the departure is at 10:35), and
`content/testowo` from Testowo to Próbowice, whose entry signal is held at stop for a minute. The window at a signal at stop is 8 to
15 m, the place is where the head should stand at a platform.

| | EU07, 4 coaches, 289 t | EN57, 143 t | SM42, 6 wagons, 444 t | ET22, 24 wagons, 2058 t |
| --- | --- | --- | --- | --- |
| td: moves at \[s after 10:32\] | 188 | 192 | 20 (goods trains don't wait) | 27 |
| highest speed \[km/h\], over the limit | 118, 0 | 109, 0 | 58, 0 | 35, 0 |
| Przystanek after 1.4 km, short of the place \[m\] | 6.4 | 6.6 | 16.1 | 16.5 |
| Stacja2 after 2.6 km \[m\] | 3.8 | 6.7 | 16.2 | 14.0 |
| red signal after 5.8 km, before it \[m\] | 11.6 | 11.5 | 9.8 | not driven so far |
| testowo: highest speed \[km/h\], over the limit of the track | 71, 1.0 | 73, 0.1 | 39, 0 | 40, 0 |
| red signal after 2.47 km, before it \[m\] | 11.5 | 11.7 | 11.5 | 9.4 |
| Próbowice, short of the place \[m\] | 2.9 | 6.7 | 16.9 | 14.0 |

Goods trains keep 10 m more than others. None passed a signal at stop, broke a coupler or ran into something. RuSzyna's own train 101
leaves at 10:05:05, runs at up to 71 km/h and stands 4.8 m short of its board after 3005 m at 10:08:54; the goods train 602 comes back
the other way driven from its rear cab. A locomotive couples three wagons at 4 km/h, turns round, pulls them off, leaves two and goes
on with one. On the 100 m of `mini.scn` a train with nowhere to go stays.

### The scenario tests of the original

77 of its cases with a computer driver, judged by its own rules (`rsz_record::trial`), those of the newer MaSzyna too: 76 pass. The
goods train of the ST43 down 6 km of 12 per mille stops after 5931 m, 19 m before what is allowed, with the driver of before as well.
Left out: what needs a signal of the signalling (`node .. signal`) or a script in Lua, and `e6actad_genset_powerless_section`, in which
he keeps the power on as he should, but near 40 km/h the drive gives 8.9 kN and 10 are asked for. An EU07 stands 758 m on before a red
signal, as the original did; with three coaches it stops at Przystanek after 1402 m (1380 to 1420 are allowed), the EN57 after 1401 m.
An EU07A with eight coaches up 5.5 km of 10 per mille, an ET41 with
1670 t starts on a slope of 10 per mille with slippery rails. What needs the log of the program isn't looked at, and told.
The two pairs of locomotives in multiple are driven from 11 speeds between 40 and 90 km/h besides: none passes the signal. From 26
speeds the two EU07 always stand well, the two EU04 in 17 runs: from 52 and 64 km/h they pass it, in the others they creep on once more
or work the brakes otherwise than the case asks for.

### Whole sceneries

| | zwierzyniec_sm42 | calkowo_osobowy | l053_poranek | drawinowo | lk197_osobowy | linia61_osobowy1 |
| --- | --- | --- | --- | --- | --- | --- |
| vehicles, drivers | 103, 7 | 153, 72 | 486, 73 | 446, 13 | 79, 75 | 74, 21 |
| time \[s\] | 300 | 900 | 240 | 900 | 240 | 1800 |
| trains (and cars) which ran, km together | 3, 0.6 | 68, 751 | 61, 116 | 11, 138 | 74, 186 | 18, 294 |
| highest speed \[km/h\] | 19 | 106 | 104 | 140 | 100 | 104 |
| signals passed, at stop | 0, 0 | 13, 0 | 22, 0 | 125, 0 | 0, 0 | 27, 0 |
| time of all drivers together \[s\] | 1.1 | 4.5 | 1.6 | 2.1 | 1.0 | 3.2 |
| a saved state of a driver | 1.5 kB | 1.9 kB | 1.7 kB | 3.0 kB | 1.4 kB | 2.1 kB |

No train passed a signal at stop, derailed, crushed a vehicle or broke a coupler. Trains which came to a platform on their way stood 5.6 to
8.1 m short of the place, a goods train 16 m, and left at the minute of their timetables. `--test left` takes the driver off real
vehicles at 40 km/h, as `test_crew` does:
an EU07 climbing by 2 % stands after 10 s with 4.0 bar in its cylinders and stays, one with two coaches stands after 11 s, a bus after 3 s.
All these figures are of the dev profile, on a machine busy with other work.

### An hour of traffic

3600 s of each scenery in the simulation of the game (`--test endurance`, release, the usual rules, 25 December 2026), one after
another. In this run `rsz-vehicle` had a correction which isn't in it yet, see below the table.

| | drawinowo | linia61_osobowy1 | baltyk_skm1 | calkowo_osobowy | lk197_osobowy | zwierzyniec_sm42 | braniewo_szeroki | l61+l144_osobowy | l053_poranek |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| vehicles, drivers | 446, 13 | 74, 21 | 410, 65 | 153, 72 | 79, 75 | 103, 7 | 510, 3 | 101, 4 | 486, 73 |
| went, km together | 13, 442 | 15, 438 | 54, 1851 | 69, 3339 | 74, 2764 | 5, 7 | 1, 6 | 4, 38 | 66, 1742 |
| signals passed, stops made | 410, 86 | 40, 49 | 254, 86 | 28, 22 | 1, 8 | 7, 2 | 2, 0 | 16, 15 | 402, 187 |
| **passed a signal at danger** | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| ran through a switch | 2 | 0 | 0 | 1 | 0 | 0 | 0 | 0 | 0 |
| vehicles derailed, couplers broken | 10, 1 | 2 cars, 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| stood 10 min without a reason | 2 wrecks | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| over 5 min later than at its first station | 0 | 1 | 1 | 1 | 0 | 0 | 0 | 0 | 6 |
| time it took \[s\] | 117 | 52 | 195 | 168 | 101 | 90 | 241 | 47 | 291 |

What was found, and why:

- drawinowo: the routes `Gra_It3-Drw2` and `Gra_It5-Drw2` (`grabowek.ctr`) forget the switch `Gra_5`, which the other routes set. The
  102e runs through it at 937 s and derails, and at 1594 s an express hits the wreck. `Grabowek_wjazd2_brutto1` (`sc3_events.ctr`)
  sets the crossing `Gra_31` as `ac` 314 s before a goods train comes over it as `ad`. Both are faults of the scenery.
- calkowo_osobowy: the route `wos_sp45_1zwr` (`events_os.ctr`) forgets switch 13. The late train waits 1302 s at signals which the
  scenery clears by chance within 600 s, and has 20 and 40 km/h to go.
- l053_poranek: four of the late trains stood 677 to 1399 s before signals at stop. A fifth stood 208 s, followed another train for
  208 s and had low limits. The goods train t448p-020 never stood: signals at 20 and 40 km/h and limits of 60 and 70 km/h kept it
  from its times, and it went as fast as they allow. The trains hold each other up on the single tracks.
- baltyk_skm1: the late unit stood 470 s before a signal at stop. linia61: 30 to 50 km/h for most of the way, which the unit keeps
  to the kilometre an hour.
- linia61, two cars: one turns from a side road into a road where another comes at 98 km/h. The original has no right of way at
  junctions of roads either, so it is a matter of chance; the two hours driven before had no such hit.
- In a run before this one an EP07 in baltyk_skm1 passed a signal at danger with both pantographs torn off, one of them in the step it
  came back from going without forces (`kinematic_radius`), and on linia61 an EN57 without power rolled into a standing one. The
  strips have the height of a wire far behind at that moment, and a wire more than 15 cm lower breaks them; the source of the original
  has the same. Now the computer brakes such a train too, but it doesn't go on without its pantographs. The correction belongs into `VehicleWorld::touch_wires` of `rsz-vehicle`.

## Missing

- When he goes to the other end of a train a person sits in, the cab the person sees has to follow: `Drivers::take_moves` tells of it,
  and the desks of `rsz-sim` go along. The original moved its `TTrain`.
- The black box and the log of the drivers' tables are for who gets the tellings.
- The lines of the log about a bank engine coming to a train and going off it, and about the change between the wire and the
  generator set, aren't told.
- Where the speed of a signal ends needs who holds the written signals to hand them over (`EventSigns::with_written`).
- Buses have a word for standing in a bay (`Driver::hold_at_bus_stop`); the ways into the bays belong to the roads.
