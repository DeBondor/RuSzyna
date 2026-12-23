# rsz-track

The tracks, roads, rivers and overhead wires of a scenery, joined into one world, and the movement along them. Ported from
`world/Segment.cpp`, `Track.cpp`, `TrkFoll.cpp`, `TrackUneven.cpp`, `TrackBuckle.cpp`, `Traction.cpp` and `TractionPower.cpp`
of MaSzyna. The crate has no hidden state, runs no events and reads no files.

- `Network` joins the tracks of a scenery by the places of their ends: plain tracks, switches, crossings, turntables, roads and
  water. It finds tracks by name and by place, throws switches with their blades, counts axles on insulated sections and
  vehicles on tracks, and keeps speed limits, damage, friction, unevenness, buckles in the heat and snow.
- `Segment` is the curve of a path: length, position by distance, cant, slope, heading.
- `Follower` is an axle. `advance` takes it along the tracks both ways, over switches (running through one set the other way
  too), crossings and turntables, and past the end of the rails. `probe` does the same for looking ahead and changes nothing.
- `Effect` is what the tracks ask of the rest of the simulation: events to queue, sections taken and left, a switch run
  through, a vehicle derailed, a track moved. The caller carries them out in their order.
- `Wires` joins the overhead wire, finds its resistances to the power sources, and gives the voltage under a load. `touch` tells
  which wire a pantograph is under and how high it is, `is_covered` whether there is one over a place.
- `mesh` gives what is drawn as plain vertices: rails, blades, ballast, roads, shoulders and banks along the curve, wires as
  lines, and the places of the sleeper models.
- `fork` and `buckle` have the formulas for vehicles on two ways of a switch and for rails in the heat.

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

## Missing

- A scenery on a curved body (`world_geometry`): the ground is a plane.
- The new shapes of switches: blades by a table of shapes, cut rails, frogs, check rails, the shape of a movable nose
  (`RailCarve`, `RailPlan`, `RailLayer`, `RailCrossings`). Switches are drawn the older way. The state of a movable nose is there.
- Sleepers made of parts with fastenings, buffer stops, blending of the ballast of two tracks (`TrackBlend`), and the checks of
  tracks for the editor (`TrackCheck`).
- Catenary by types (`catenary_types`, `catenary_spans`, `catenary_power`). Wires which name a type are taken and drawn as plain
  ones. The colours of wires for the switched-off and the live ones.
- The wind on wires is up to the caller, who gives `sway`; the formula is in rsz-dynamics.
- `wire_shortfall` and `stops_under_wire` of `aiwire`: they are of the driver, and `is_covered` is what they need from here.
- Loading and dropping parts of a world on the way: all tracks are joined at once.
- Points of the train protection on a track (`TrackPoint`: SHP resonators and the like).
- Junctions of roads with their lights and priorities, and the points road vehicles appear at (`Road.cpp`): roads here are what a
  vehicle goes along.
- Tracks lying across a buckling one don't hold it.
- The picture of the way over a crossing a driver picks, and the lines of the map.
- Messages for the old multiplayer, the radio stop and sounds of switches: `Effect` and `Blades::moving` tell when.
