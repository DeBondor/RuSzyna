# rsz-map

The map of a scenery as plain shapes a program can draw, its stations, the route ahead of a train as a strip, and a schematic
view of a station. Ported from `widgets/map.cpp`, `widgets/map_objects.*`, `simulation/scenerystations.*` and the map parts of
`scene/scenenodegroups.cpp` of MaSzyna; the strip, the schematic view, the kilometre posts and the platforms are our own. The
crate opens no window and reads no files.

- **`Map`** is made once from the entries of a scenery: lines of the rails, roads, waters and wires in five levels of detail with
  an index by place, switches, slip switches, signals, level crossings, platforms, stations and kilometre posts.
- **`Live`** is the world as it is now: tracks, wires, memory cells and vehicles. `Map::draw` makes the `Shape`s for a `View`.
  Every shape has a `Role`; `Role::colour` has colours for a dark and a light picture. Widths, dashes and forms say the same as
  the colours: a bar is stop, an arrow is go, hollow is shunting, a taken track is thick, the way set at a switch is thick and
  the other one has a gap in the schematic view. `legend` draws the key.
- **`Map::under`** tells what is under a point and which `Order`s there are: throw a switch, set off the event of a signal, a
  route or a crossing. `Order::permission`, `is_allowed` and `roles` say who may give it by the roles of `rsz-net`, and
  `Order::change` is the message for the host, who decides. The events of a scenery need `Permission::Events`, which a
  dispatcher has. Those which throw one switch and do nothing else (`Switch::events`) need only `Permission::Switches`, so that a
  shunter can work them; the host has to be told so with `set_event_right` of `rsz-net`. A single lamp has no permission, for it is a
  tool of an instructor, and neither lamps nor routes have a `change()`: both go to `rsz-sim` as an action.
- **Routes of a dispatcher** (`dispatch`): `Map::route_start` and `route_end` tell whether a way may begin or end at what was clicked, and
  why not. `Moment::with` takes what the simulation has locked, the way which is proposed and the obstacles (`Dispatched`), as plain data.
  A locked route is a tube with two edges around its track: whole for a train, dashed for shunting, with arrows once its signal is
  cleared. A way which may be set is filled and has arrows, one which may not is dashed and has none. An obstacle is a triangle, hollow
  once it was hit. So all of them are told apart without colours.
- **Stations** come from the stop points (W4) of the memory cells and events. `Map::find_stations` finds them by a part of the name
  in any spelling. A `Station` has its stops with their tracks, its platforms, its extent, and `standing`, a place for somebody
  who begins on foot. `sure` says that it is on a platform which is there; otherwise look for the ground below it.
- **`Moment`** is the state of a world as plain data, for a window on another thread than the simulation: `Moment::of` there, `Live::at`
  here. Drawing, `under` and the orders work on it as on the running world; only `strip` needs the world itself.
- **`Map::strip`** is the route set ahead of a train: signals with their aspects, stops, limits, gradients, switches, kilometre
  posts, taken tracks. `Strip::draw` makes a picture of it.
- **`Map::schematic`** straightens a station into parallel tracks, the main one on level 0. `Schematic::at` puts a train on it,
  `under` finds a switch or a signal. It is made once and drawn with every state; 360 by 120 pixels are enough for a small station.

## Use

```rust,ignore
let map = Map::new(&entries, &network, &wires, &events, &Options { size_of: Some(&size_of), surfaces: Some(&surfaces) });

let live = Live::new(&network, &wires, &events, &vehicles);
let marks = live.marks(); // goes through all tracks: once for a picture, or a few times a second
let mut view = View::of(map.bounds(), [1280.0, 800.0], 40.0);
view.zoom(mouse, 2.0);
for shape in map.draw(&view, &live, &marks, &DrawOptions::default()) { /* a line, an area or a text */ }

for found in map.under(view.to_plan(mouse), 10.0 * view.scale, &live) {
    for order in found.orders.iter().filter(|order| order.is_allowed(player.permissions)) {
        // a button with order.label.render(language), and order.warning first; then send order.change(),
        // or for a lamp and a route what order.doing says
    }
}

let place = route_place(&network, head, way, 5.0);
let strip = place.map(|place| map.strip(&live, place, 5000.0, &own_vehicles));
let station = map.find_stations("testowo").next();
```

`PlatformSurfaces::add` takes the triangles of a scenery as they are read, and `Options::size_of` gives the size of a model. Without
both only the platforms the stop points tell of are known. The program of the events has to be made from the same entries.

The whole of it, with a small painter for pictures, is in the example:

```sh
cargo run -p rsz-map --example map_png -- content/testowo testowo_jazda.scn <folder for the pictures> testowo ground
```

## Tests

`cargo test -p rsz-map`. The cases of `tests/unit/test_station_names.cpp` are in `rsz-scenery`, which has the names. The maps of
an installation, one after another:

```sh
cargo test -p rsz-map --test installation -- --ignored --nocapture --test-threads 1
```

`RSZ_SCENERY` names other sceneries, `RSZ_GROUND=1` reads the ground too. Measured with the optimised dev build, without the
ground, on a computer which was building other things. The peak is that of the example, with the whole scenery in memory:

| | Testowo | zwierzyniec_sm42 | l053_poranek | calkowo_v2_cementa | Galicja_poludnie |
| --- | --- | --- | --- | --- | --- |
| tracks | 126 | 2181 | 4476 | 21 755 | 19 827 |
| signals, stations | 13, 2 | 183, 10 | 329, 20 | 451, 30 | 615, 87 |
| reading the scenery | 0.07 s | 0.2 to 0.3 s | 0.5 to 0.6 s | 7 to 9 s | 18 to 23 s |
| making the map | 21 ms | 20 to 103 ms | 85 to 180 ms | 0.2 s | 0.7 to 0.8 s |
| the map in memory, about | 0.1 MB | 1.1 MB | 2.3 MB | 8.2 MB | 7.2 MB |
| a picture, at the slowest scale | 0.1 ms | 0.5 ms | 1.1 ms | 2.5 ms | 3.3 ms |
| `Live::marks` | 0.06 ms | 0.4 ms | 1.1 ms | 5.1 ms | 3.5 ms |
| peak memory of the example | 21 MB | 55 MB | 160 MB | 177 MB | 725 MB |

## Differences from the original

- The view zooms about the mouse. The original brings the place to the middle and moves the mouse there.
- Signals are also known by a cell called `<name>_sem`, or because drivers read it from a track. Those no track reads are put at the
  nearest one, the way their model is turned. Their events are listed without the inner ones (`a-s1` behind `a_s1`).
- Signals written as statements (`node … signal`) are there with the models they light as well as those named after them. As in the
  original their discs aren't, unless drivers read them from a track.
- Both ways of working switches are there at once; the original has one or the other by `map.manualswitchcontrol`. Events which
  throw one switch are found whatever they are called.
- An order of the map warns when a vehicle stands on the switch. It doesn't refuse: that is for the host.
- The names of the stations and the stop points are those of `simulation/scenerystations.cpp`, in the same order.

## Missing

- Nothing is sent over a network here. The window is `screens/map.rs` of `rsz-app`.
- The way of a route isn't worked out here, nor whether it may be set: that is `rsz_sim::signals`. The caller gives the parts of it, and
  the states of the lamps of a signal for `Map::lamp_orders`.
- Turntables aren't drawn, since `Network::map_lines` leaves them out. A scenery on a curved body is drawn as a plane.
- The platforms in many sceneries are triangles with a material that isn't called a platform. Then only the stop points tell of
  them, and `standing.sure` is false: with the ground read, 4 of 10 stations of baltyk_skm1 and 1 of 30 of calkowo_v2_cementa have a sure place.
- Kilometre posts whose digits are painted as triangles (`slupek-hmsmall.inc`, `slupek-hmmedium.inc`) aren't read.
- Two tracks which cross in reality are parallel in the schematic view, and a station of 40 tracks needs a large picture. Tracks
  more than 350 m aside of the main one are left out.
