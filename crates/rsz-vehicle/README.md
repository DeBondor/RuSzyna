# rsz-vehicle

Vehicles in the world: a physics vehicle (`rsz-physics`) on its two axles on the tracks (`rsz-track`), under the wires, beside
other vehicles, in a train, with a load, a destination, lamps and all that moves on its model. Ported from `vehicle/DynObj.h`,
`vehicle/dynamic/` and the small modules of `vehicle/` they use of MaSzyna, with the order of a frame and the numbers kept.

The crate opens no window, plays nothing and runs no events: a frame gives a `Report` with all that came of it, as plain data, and
the caller carries it out. The only file it reads and writes is that of the odometers, when it is asked to.

- `world::VehicleWorld` has all vehicles of a simulation. An id is never given twice.
- `world::placing` puts trainsets and single vehicles of a scenery on the tracks, with the settings the scenery writes after the
  coupling (`parameters`), their crew and their first order. Vehicles can be put down, moved and taken away at any time.
- A frame finds the neighbours along the tracks, puts the pantographs under the wires, steps the forces (separate trains side by
  side on several threads, with the same result as on one), moves the axles, and looks after derailing, buffer stops, hits at
  switches (`flank`), on level crossings and roads (`road`), and vehicles which slide on the ground.
- `animation` tells how the wheels, rods, bogies, springs, doors and their steps, pantographs, wipers and mirrors stand, by the
  names of the submodels, and which couplers, hoses, lamps and boards are shown. A renderer and the people who get in use the same.
- `load`, `destination`, `lights`, `odometer`, `smoke`, `snow_wake`, `joints`, `shake`, `driver_figure` and `universal_drag` are
  the small models beside it.
- `steam` tells what comes out of the chimney of a steam locomotive with the figures of its engine (`plume`: how much, how thick, how
  black), which `smoke` takes for it, how its fire glows (`glow`), and turns its cranks and counts its beats on a machine which only
  shows it. Its wheels stand by the angle of its cranks, so that the rods `animation` moves stay on their pins.
- `own_wipers` gives a vehicle with a cab what its files lack of the wipers: two drives, one for each end, with a switch of four positions (off,
  at intervals, slow, fast), and the knob in the model of its cab nobody uses, which goes to what its plate says. `rsz-sim` and `rsz-app` both call it where they read a definition,
  so a server and all its guests come to the same; the physics doesn't know of it. In a car whose
  battery is never on (`BatteryStart=Disabled`) they have the voltage of the train (`world::wipers`). What they move is in `stage::effects::wipers` of `rsz-app`: the
  wipers of the model. Where a model has none, nothing is seen of them.
- Trains push the snow off the tracks at every difficulty (`Network::clear_snow`), also those shown for another machine and those which go
  without their forces, which leave it lying in the original. It holds a vehicle back only with `Settings::snow`.
- The antennas of the train protection go along under every vehicle which has one: they give its protection what the points beside
  the line say (`rsz_track::wayside`), set off the events of those points, and ask the radio block centre of an ETCS every 2 s.
- Vehicles on the lanes of the newer roads keep to the middle of them; `road_users` shows them to `rsz_track::road::Roads`, and those
  of a spawn point are put on the road and taken off it by turns.
- `world::network` gives the place, the levels and the switches of a vehicle in few numbers, shows a train another machine moves,
  and hands a whole train over. `snapshot` and `restore` keep the whole world.

## How to use it

```rust
// the tracks and the vehicles; the seed decides all chances
let cells = sections_without_cells(&scenery.entries); // names of memory cells to be made, if rsz-events doesn't do it
let mut network = Network::new(&scenery.entries, &names, track_settings, &diagnostics);
let mut wires = Wires::new(&scenery.entries, &diagnostics);
let mut world = VehicleWorld::new(&network, physics_settings, Settings::default(), seed);
world.install_buffer_stops(&network, &scenery.entries, &diagnostics);

// `stock` gives an Arc<Stock> for a vehicle of the scenery, `odometer` what it had run before
let placed = world.place_trainset(&mut network, trainset, &mut stock, &mut odometer);
// placed.order is for the driver, placed.errors are for the log

// a frame
wires.update(dt, &mut opened);
let mut around = Surroundings::of(&mut network, &mut wires); // and the weather, the ground, the track points, who watches
world.begin(&mut around, frame);
for id in world.ids() {
    if let Some(time) = world.prepare(id, around.network, frame) {
        // the driver of `id` acts now, with `world.command(id, ...)`
    }
}
let report = world.finish(&mut around, frame);
```

`src/lib.rs` has the frame as an example which is compiled as a test.

What the caller has to do with it:

- `VehicleWorld::heard` gives what of a vehicle is only heard and lies deep in its devices, also of one another machine moves; relays and
  buffers are counted there, so a report which is lost loses no sound (`world::network::Heard`).
- **Commands** go through `VehicleWorld::command`. `fleet_mut` is for settings; adding or removing a vehicle there breaks the world.
- **The report** is carried out in its order: `effects` of the tracks (events by their ids, insulated sections, switches run
  through), then `events` of the vehicles and `notices`. `Notice::names` gives the names an event or a memory cell of the scenery
  may have for it (`<vehicle>:derailed`, `<track>:bufferstop`, `__simulation.derailment`), `Notice::content` what the cell gets.
  `tidings` say what no event of the scenery does and a player or an author may want to know: a switch run forked, run through or split,
  a derailment which would have happened, two road vehicles which touch no longer (`world::Tiding`). The test mode puts them into its log.
- Vehicles **placed** by a scenery launch the events of the insulated sections they stand in, as those running in do: the first report
  has them.
- **At the start** the events of the tracks under standing vehicles are launched for each of `world.on_tracks()`, with the most
  delay of -1 (`Events::launch_of_track(.., Some(-1.0))`).
- **Protection**: `Surroundings::points` has the `TrackPoints` of the scenery, `Surroundings::signs` what its signs and signals show.
  Without points nothing is read.
- **Roads with lanes**: `place` the vehicles `Traffic::new` lists, give them to `Traffic::keep` and call `wait_off_road` for each. Before
  the drivers act, `Roads::update` with `world.road_users(&cells)`; `RoadEffect::Put` is `put_on_road` and the order `Timetable:` for the
  driver, `RoadEffect::Remove` is `wait_off_road` for one the traffic keeps and `remove` for any other. What waits
  (`WorldState::waiting`) isn't to be drawn. The other machines are to be told of both, as of a vehicle added or taken away.
- **Threads**: `world.set_threads(Some(4))` steps the vehicles on a few threads of their own. By itself the world takes those the whole
  program shares, one for each core, which is slower, and much slower once something else keeps the cores busy. The result is the
  same to the last bit.
- **Definitions** without the models, as on a server, are fine: every part they name is taken to be there.
- After `set_crew`, and whenever `Report::trains_changed` says so, `take_train` gives a driver the vehicles of his train, and
  `leave_train` takes them from him.

The current of overhead lines made by types is in `rsz_track::catenary::Supply`: lend it in `Surroundings::supply` and call its `update`
before the frame. It is asked first; the older wires answer for the rest.

Trains farther than `Settings::kinematic_radius` from all `observers`, 5 km unless it is set, go without their forces, on whichever
machine moves them. A train runs so only with its power: `VehicleWorld::set_engine_running` tells that the engine of a driver doesn't
work, and the wires over its raised pantographs are looked at once a second. After 10 s without a voltage it goes by its forces again.

A train another machine moves:

```rust
// there
let place = world.train_place(engine, &network);
let (levels, switched) = (world.levels(id), world.switched(id)); // send what `changed` finds
// here
world.set_replica(id, true); // for each vehicle of it
world.show_train(engine, &shown, &mut network); // before every frame, with the place reckoned for now
world.show_levels(id, &levels);
// handing over
let state = world.hand_over(engine, &network);
other.take_over(&state, &mut its_network)?; // checks it whole before anything changes
```

Two trains of two machines which run into each other: whoever sees it finds a `Strike` in `Report::strikes`, with the ends, the closing
speed, the masses of both trains and the impulse by the buffers, and nothing done yet. The springs of these two ends are left out of it, so
nothing is felt twice. Slower than 0.5 m/s the ends only touch, and the springs do hold.

```rust
for strike in &report.strikes { /* tell the host; once it counts: */ world.take_strike(strike, strike.impulse); }
// the verdict: what is left for this machine, also if it noticed nothing
let strike = world.strike_between((vehicle, end), (other, other_end), closing)?; // the host decides with the same one
world.take_strike(&strike, left); // the whole train is pushed, and the end damaged once
```

`network::check_command` bounds the texts, lists and numbers of a command from the network; `network::check(&snapshot,
&Limits::STATE)` does it for a whole state. A state which makes no sense is refused, and one which is let through can't bring
the program down or hang it: that is tested with states spoilt at random.

## Otherwise than the original

- Frames are the stages of `vehicle_table::update`; the original's other order, one vehicle after the other, isn't there.
- The exchange of loads counts the whole time of a frame, not only its last step.
- A train which goes without its forces keeps the speed it has when it gets them again.
- `shift_train`, which moves a standing train along by hand, does nothing where the tracks end too soon; the original pushes it off them.
- `show_train` puts the vehicles of a replica at the distance of coupled buffers: the play of the couplers isn't sent.
- A frame moves a vehicle by 300 m at most, and a speed which is no number moves it by nothing: a spoilt state would otherwise lay
  tracks for the one who ran off the rails without end.
- Vehicles with the same name are all kept; `find` gives the first.
- The antennas go once a frame by all the vehicle went in it, right after its axles, and a state put back has them where they were.
- One beside its track goes by `show_off_track`, with whether it rests there. How fast it goes isn't told: that follows from the places told
  one after another. A vehicle which runs into it has its share of the hit once, for the wreck gives way only when its machine tells.
- A replica sets off the events of the track points, those only for a train which read the point too, but its protection isn't told: it
  is on the machine which moves the vehicle.

## Tests

`cargo test -p rsz-vehicle` has the cases of the original for doors, pantographs, mirrors, couplers and hoses, buffer stops, contacts
at switches and on roads, followed cars, yielding at crossings, odometers, lights, loads and placing, and small worlds of its own
for everything the frame does. States spoilt at random are loaded and stepped.

A test on an installation (`RSZ_MASZYNA_DIR`) puts all trains of four small sceneries on their tracks, with the models of the
vehicles, and steps them for a minute in frames of 20 ms, without drivers. No vehicle may go farther in a frame than its speed says,
come apart from its train, or derail where it stands; and a state put back in another world, on one thread, has to go on to the
same state to the last bit.

```
cargo test -p rsz-vehicle --test installation -- --ignored --nocapture --test-threads 1
```

| | mini | mini_road | td | zwierzyniec_sm42 | $baltyk_skm1 | calkowo_v2_osobab_poranek | l053_noc |
| --- | --- | --- | --- | --- | --- | --- | --- |
| tracks | 1 | 1 | 99 | 2181 | 2340 | 21 759 | 4478 |
| vehicles, types | 1, 1 | 1, 1 | 4, 4 | 103, 38 | 412, 111 | 622, 109 | 561, 182 |
| moving parts found in the models | 22 | 2 | 79 | 1218 | 4204 | 5621 | 6431 |
| buffer stops, models of them | 0, 0 | 0, 0 | 0, 0 | 0, 2 | 13, 14 | 33, 34 | 5, 20 |
| vehicles with a speed at the start | 0 | 0 | 0 | 46 | 354 | 418 | 299 |
| a frame, the longest | 5 us, 0.2 ms | 4 us, 0.05 ms | 14 us, 0.1 ms | 1.0 ms, 1.6 ms | 3.6 ms, 5.2 ms | 5.1 ms, 19 ms | 4.7 ms, 6.9 ms |
| farther than the speed says in a frame, trains and cars | 0, 0 | 0, 0 | 0, 0 | 0, 0 | 0, 7 cm | 0, 7 cm | 0, 14 cm |
| drift of the standing ones | 0 | 0 | 0 | 0 | 0 | 0 | 0 |
| the widest gap in a train | - | - | 0 | 5.5 cm | 1.9 cm | 11.9 cm | 1.8 cm |
| a snapshot of a vehicle | 6.0 kB | 5.6 kB | 5.9 kB | 6.0 kB | 6.0 kB | 6.0 kB | 6.0 kB |

The last three aren't among the four small ones: `RSZ_SCENERY` names others, with commas between them, `RSZ_SECONDS` another time and
`RSZ_THREADS` how many threads the vehicles get. On a machine with 24 logical cores, 20 s of `zwierzyniec_sm42` and `$baltyk_skm1`:

| threads | those of the program | 1 | 3 | 4 | 6 |
| --- | --- | --- | --- | --- | --- |
| a frame of 103 vehicles | 1.1 ms | 0.56 ms | 0.52 ms | 0.48 ms | 0.73 ms |
| of 412 vehicles | 3.8 ms | 4.5 ms | 2.9 ms | 3.1 ms | 3.1 ms |

With 24 compilers running beside it, a frame on the threads of the program took 18 ms and 85 ms.

The cars go farther than their speed in sharp curves of the roads, whose length `rsz-track` reckons roughly, as the original does. In
`l053_noc` two buses on one road ran into each other, having no drivers.

## Missing

- **The sounds of vehicles** (`vehicle/dynamic/sounds.cpp`, P14). What sets them off is there: `Report::events` and `Report::signs`,
  the clatter of each wheel over each joint among them.
- **Roads with lanes in a real scenery**: no scenery of the installation has any, so they were tried on small layouts only.
- **The haze of the snow** a train throws up (L10): `snow_wake` gives how much and where, drawing it is for `rsz-render`.
- Of the parsing of `.mmd` files nothing is here, it is in `rsz-vehicle-def`; the cab (`Train.h`) is for `rsz-cab`, the driver
  for `rsz-ai`, with the speed limits and the obstacles he sees.
- The text of the destination isn't among the numbers of the network: whoever sends the state sends the arguments of
  `set_destination` with it.
- A replica has no forces of its own: a hit goes to its machine as a `Strike`, but a gentle push doesn't move it. It is a wall then.
- A train which pushes a wreck of another machine along isn't braked by its friction on the ground, only by the hit itself.
