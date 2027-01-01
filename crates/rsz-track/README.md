# rsz-track

The tracks, roads, rivers and overhead wires of a scenery, joined into one world, and the movement along them. Ported from
`world/Segment.cpp`, `Track.cpp`, `TrkFoll.cpp`, `TrackUneven.cpp`, `TrackBuckle.cpp`, `Traction.cpp` and `TractionPower.cpp`
of MaSzyna, with what stands beside the line (`TrackPoint*.cpp`, `EtcsBalise.cpp`, `vehicle/etcsroute.cpp`, `etcstrackside.cpp`)
and the roads of newer sceneries (`Road*.cpp`). The crate has no hidden state, runs no events and reads no files.

- `Network` joins the tracks of a scenery by the places of their ends: plain tracks, switches, crossings, turntables, roads and
  water. It finds tracks by name and by place, throws switches with their blades, counts axles on insulated sections and
  vehicles on tracks, and keeps speed limits, damage, friction, unevenness, buckles in the heat and snow.
  `Network::swept` tells how far trains cleared the tracks of it, for who draws them.
- `Segment` is the curve of a path: length, position by distance, cant, slope, heading.
- `Follower` is an axle. `advance` takes it along the tracks both ways, over switches (running through one set the other way
  too), crossings and turntables, and past the end of the rails. `probe` does the same for looking ahead and changes nothing.
- `Effect` is what the tracks ask of the rest of the simulation: events to queue, sections taken and left, a switch run
  through, a vehicle derailed, a track moved. The caller carries them out in their order.
- `Wires` joins the overhead wire, finds its resistances to the power sources, and gives the voltage under a load. `touch` tells
  which wire a pantograph is under and how high it is, `is_covered` whether there is one over a place. `SourceState` has the voltage, the
  current and the breaker of a source, with how long it has been open and how often it opened in a row.
- `mesh` gives what is drawn as plain vertices: rails, blades, ballast, roads, shoulders and banks along the curve, wires as
  lines, and the places of the sleeper models.
- `fork` and `buckle` have the formulas for vehicles on two ways of a switch and for rails in the heat.
- `wayside`: the points of the train protection on their tracks (`TrackPoints`), the antennas of a vehicle which pass over them
  (`Antennas`), and what a balise group or the radio block centre of the ETCS tells a train by the route set ahead (`Trackside`).
- `road`: pieces of roads with lanes, junctions with priorities, level crossings, points where vehicles appear and vanish.
  `Network::with_roads` lays the lanes as tracks after those of the scenery; `Roads::update` moves the `Traffic` on, and
  `Roads::orders` is what a driver sees on a lane.
- `Network::outlook` is another number whenever tracks look otherwise, and `Network::seen` has only those: for who draws them.
- `Roads::road_shape` and `junction_shape` give surfaces, kerbs, sidewalks, banks, islands, markings, barriers, bays for the buses
  (`road::busbay`) and the bridges under a road (`road::bridge`) as triangles; the lanes have ways into the bays (`road::bay_lanes`), on which
  buses stop (`road::busstop`); `road::crosswalk` and `road::stop_lines` what is painted at crossings.
- `rail_joints`: where the joints of the rails are, running on through joined tracks: `Follower::joint_phase` how far an axle is past the last one,
  `Follower::joint_of_switch` the joints of the blades and the frog, `gap` and `clatter` how wide they are and how loud by the heat of the rails.
  `Settings::rail_joints` turns the joints running on off, `Settings::switch_joints` those of the switches. The wheels are heard by them;
  the physics of the vehicles still goes by `Follower::rail_phase`.
- `power_lines` has what belongs to the power lines of `catenary::powerline` besides: the catalogues beside the models of a set, the lamps
  drawn with models of the game and how those are hung, and `findings`, which tells lines hanging too low, poles bent too much and
  lamps running into each other.
- `sweep`: models laid along curves (`node … sweep … endsweep`): platforms, fences and walls bent to follow the track, with the gaps between them
  filled along the tracks which join them and the platforms kept off the structure gauge. `Sweeps::read`, then `shapes` and `chunks`.
- `check` finds suspicious tracks, `rails_across` those which lie across another one and hold it in the heat, `wire_shortfall` and
  `WireAhead` how much short of a stop a train stays under the wire, `map_lines` and `map_marks` are the lines of the map.

On a very long line the tracks and the wires can be divided into parts (`Network::divide`, `Wires::divide`, [`parted`](src/parted.rs)). A part
which was let go of (`release_part`) is packed in the memory and comes back by itself when one of its tracks is asked for, so nobody can tell. What
changes, and how the tracks are joined, always stays.

Geometry never changes, but for a turntable, a buckle and a track made for who ran off the rails. What changes is small and can
be sent over a network: `Network::save` gives the tracks which differ from the scenery, `State::since` and `apply` a difference
of two states, `Wires::save` the state of the power sources. `Follower` and all of `Effect` can be written with serde as well.

```rust
let mut network = Network::new(&scenery.entries, &names, Settings::default(), &diagnostics);
let mut wires = Wires::new(&scenery.entries, &diagnostics);

axle.put(&mut network, track, true, &mut run, &mut effects);
axle.advance(&mut network, metres, &mut run, &mut effects);
let place = axle.placement(); // position, roll, slope, heading

let touch = wires.touch(&slide, held, true, &still);
let voltage = wires.voltage(wire, volts, amperes);

network.update(dt, &mut effects); // blades and the like
wires.update(dt, &mut opened); // breakers of the substations
```

`src/lib.rs` has a whole example which is compiled as a test. A `TrackId` is the number of a track among the tracks of the
entries, and a `WireId` that of a wire among the wires.

### Points and the ETCS

```rust
let points = TrackPoints::new(&network, wayside::track_points(&entries, &diagnostics), &names, &diagnostics);

// after the axles have moved; `cab` is the one driven from
for pass in antennas.follow(&network, &points, &front_axle, axles, reach, metres, cab, &mut run) {
    let place = antennas.place(cab)?;
    let ask = Ask { ahead: antenna_location, ..Ask::default() };
    let side = Trackside { network: &network, points: &points, signs: &signs };
    let point = &points.points()[pass.point];
    let read = point.is_read(pass.along) && side.telegram(pass, place, &ask).is_some_and(|told| protection.read(&told));
    events.extend(point.events(pass.along, read));
}
```

`Signs` tells what the events ahead say at the moment; `rsz_events::Events::sign` has it. `Radio::poll` tells when the radio block
centre sends something, `Trackside::radio_message` what.

### Roads

```rust
let plan = RoadPlan::read(&entries, &diagnostics);
let (mut network, roads) = Network::with_roads(&entries, &plan, &names, Settings::default(), &diagnostics);
let (mut traffic, wanted) = Traffic::new(&roads, seed); // `wanted`: vehicles to be made for the spawn points

roads.update(&mut traffic, &network, &vehicles, dt, &mut effects); // before the drivers decide
let stop = roads.orders(&traffic, lane).any(|order| order.stop);
```

## Order of a step

As in the original: `Wires::update` first, then the vehicles, each putting its load on its wire with `voltage` and moving its
axles. The voltage answers to the loads of the step before. The effects are carried out after that. `Network::update`, which
moves the blades, is done with the drawing in the original; once a step will do.

## Tests

`cargo test -p rsz-track` has the cases of the original for joints of switches, moves along a path, events of sections, ends of
tracks, run-through switches, unevenness, buckles and pantographs, among them the one comparing the resistances of 6000 random
networks of wires with the original by one hash.

Tests on an installation (`RSZ_MASZYNA_DIR`) go along the longest route there and back by 1 m, with the switches set on the way
and a pantograph up, save and restore the state, and make everything there is to draw:

```
cargo test --release -p rsz-track --test installation -- --ignored --nocapture --test-threads 1
```

| | td | zwierzyniec_sm42 | Galicja_poludnie |
| --- | --- | --- | --- |
| tracks, switches | 99, 2 | 2181, 184 | 19 827, 1242 |
| joining them | 1 ms | 16 ms | 0.26 s |
| wires, joining them | 124, under 1 ms | 1335, 1 ms | 5040, 11 ms |
| the longest route | 7.9 km, 89 tracks | 28.5 km, 463 tracks | 269.3 km, 5469 tracks |
| the widest gap at a joint | 1.3 mm | 1.3 mm | 33 mm |
| the most a 1 m move is too long | 0.4 mm | 0.5 mm | 0.30 m, see below |
| lowest voltage at 500 A | 3415 V | 3484 V | 3194 V |
| the state after the route | 22 bytes | 1786 bytes | 10 536 bytes |
| vertices of all tracks, time | 83 616, 2 ms | 1 289 440, 0.02 s | 12 013 266, 0.20 s |

An axle with a search of the wire makes 2 to 8 million moves a second; a wire out of nothing is found in 0.2 to 0.3 us. `RSZ_SCENERY`
names another scenery for the test `named`. None of these sceneries has a crossing of roads, a turntable or models of sleepers:
those are only tested on small layouts.

What stands beside the lines is counted by a test of its own (`RSZ_SCENERY=all` with `RSZ_PART` 0 to 3 takes a quarter of all sceneries,
about 3 minutes with the four side by side):

```
cargo test --release -p rsz-track --test wayside -- --ignored --nocapture
```

| | Galicja_poludnie | all 161 sceneries |
| --- | --- | --- |
| points of the train protection, new roads, junctions, points on roads | 0 | 0 |
| rail tracks | 17 445 | 975 177 |
| roads of the older kind | | 711 595, of which 786 crossings |
| rail tracks with others lying across | 441, looked for in 1.6 s | 19 250 |
| tracks the check finds suspicious | 381 | 6216: cant on a straight 4050, overturning 2037, cant too high 129, tight curve 5 |
| curves without a speed limit it tells of, not defects | | 28 716 |
| lines of the map | 18 687 with 78 036 points, 6 ms | 1 034 339 |
| routes asked for, those which end at a signal at stop | 3256, 1401, in 41 ms | 183 148, 82 168 |

That count is of December 2026; since then Tomaszewo has 554 balise groups. As no scenery had points of the train protection or roads of the
new kind, those are only tested on small layouts:
cars drive for ten minutes each over a crossroads with and without priorities and around a small roundabout, with their middles never nearer than
1.9 m (their bodies are not checked). The data of balise groups is compared with the original by the hash of what it writes.
The ETCS was not run beside the original on a scenery.

## Kept from the original

- The way along a curve is found from intervals of about 2 to 10 m. On a short track with unusual control points it is stretched
  in one place and shrunk in another: on 5 tracks of the 5469 above by more than 3 cm in a metre, at most 0.30 m. The whole
  track has the right length.
- `Placement::slope` is made of a tangent which isn't of unit length, so it is steeper than the track. The physics is tuned to it.
- Ends are joined within 2 cm along each axis, and the order of the tracks in the scenery decides which of two is joined.

## Differences from the original

- Limits for hostile content: a million steps for the length of a curve, 100 000 tracks in one move, 100 000 sleepers on a
  track, 1000 droppers on a wire. The search for resistances stops in a ring of wires without a source, and the one for a
  texture of ballast after 64 tracks; the original hangs there.
- The track for who runs off the rails is made from the path the axle left, and is joined to it. It keeps the section taken.
- A turntable is joined to switches too after a turn, and its links are cleared when it is released.
- An axle which turns back on a crossing leaves it by the road it came from.
- Blades always move at their speed. The original throws them at once in a part of the scenery which isn't made for drawing yet.
- Buckling by the heat waits for the first temperature of the rails.
- A broken pantograph ends the search for a wire at once. After 30 spans in one step a wire is looked for around it, where the
  original keeps the one reached with the height of the old one.

- A track lying across a buckling one always holds it. The original knows such tracks only with its setting for cut rails.
- An antenna past the end of the tracks waits there and comes back in time; that of the original loses the way it couldn't go.
- A spawn point draws by a generator of its own from the seed of the session, so that every player has the same traffic.

## Missing

- A scenery on a curved body (`world_geometry`): the ground is a plane, for roads and points as well.
- What of the 3D look and of the lines by types is missing is told in `src/look/README.md` and `src/catenary/README.md`.
- Of `sweep`: what only the editor of the original has (export, projection on a curve), bridging a gap over the lanes of new roads, and a
  scenery on a curved body. A curve past the end of the tracks goes on for at most 250 km.
- The wind on wires is up to the caller, who gives `sway`; the formula is in rsz-dynamics. `WireAhead` looks at still wires.
- `stops_under_wire` of `aiwire`, which stops keep the pantograph under the wire: it is of the driver.
- Loading and dropping parts of a world on the way: all tracks are joined at once.
- Of the shapes of roads (`road::road_shape`, `Roads::junction_shape`): barriers of concrete and those with rails on both sides, as in the original.
- Traffic lights at junctions of roads: the original has none, only priorities.
- A bus of a guest's own machine passes the bays: the traffic of the roads is the host's. What only the editor of the original does with bays
  (shortening them, keeping them within a road) isn't here. The shelter of a bay is a model of the scenery.
- What the editor of the original does with roads and points: laying them out, writing them back as text. Points of the train
  protection, balise groups and barriers can be written.
- The picture of the way over a crossing a driver picks, and the signs of the map (signals, switches, launchers).
- Messages for the old multiplayer, the radio stop and sounds of switches: `Effect` and `Blades::moving` tell when.
