# rsz-sim

The simulation as a whole, without pictures, sounds or a network: a scenery with its trains, drivers, signals, events, scripts, wires,
roads, weather, animals and people. It joins the crates which know one thing each (`rsz-track`, `rsz-vehicle`, `rsz-physics`, `rsz-cab`,
`rsz-ai`, `rsz-events`, `rsz-script`, `rsz-walk`, `rsz-weather`, `rsz-wildlife`, `rsz-record`) and gives them their turns.

- **`Content`** is a scenery read: what never changes while it is played. Files are read in parallel, the loading tells how far it is
  and can be stopped (`Watch`), and what is wrong with the content is in its report and stops nothing.
- **`Simulation`** runs on a `Content`, any number of them on one. The same start and the same actions give the same state, to the bit,
  on any number of threads.
- **`Action`** is what players do: taking a cab and working its controls, doors, couplers, hoses, cocks, hand brakes, points, events,
  orders to drivers, the weather, trains put down and taken away. Each is checked for whether the player may (`Rights`) and whether
  their person can reach it, and a `Refusal` has its text in Polish and English.
- **`Happening`** is what happened, told once: for sounds, effects, messages and the log. That of a run in test mode puts it into the words of
  the original: accidents and drivers in `trial/words.rs`, switches, tracks, zones, wires and faults of numbers in `trial/tidings.rs`.
- **`WorldView`** (`Simulation::view`) is how everything stands, borrowed: places in `f64` now and a frame before, moved parts, lamps,
  lights, cab shake, people, models moved by events, blades of switches, and the ground by squares.
- **`movement::Movement`** has the clips and the channels of a model the events set: names and times of the simulation, saved and told to
  the others by whoever leads the scenery. `Movement::animator` makes of it what moves the bones, for whoever has the model loaded.
- **`planet`** says where a scenery lies on a globe (`Wish::planet`, off by default; `WorldView::planet`), for who draws it. The simulation goes by
  the plane either way, to the bit; only its sun and its moon are those of the place where the scenery begins. `Planet::sky` has them for a camera.
- **`Saved`** is the whole state, every lever, needle and timer of a desk and the chances still to be drawn among it. A simulation restored
  from it goes on to the bit as the one which was saved. Taking it changes nothing, so it can be done at any time. A scenery changed since is
  taken too when everything the drive needs is still where it was (`save/matching.rs`): what was added begins as in a new drive, and what
  is in the way is told (`RestoreError::Changed`). `Simulation::restore_told` also gives the remarks.
  `save::in_polish` has the reasons and the remarks in Polish.
- **`signals`** has the signals of the scenery by their meaning, the routes of a dispatcher and the tools of an instructor, see below.
- **`net`** (feature, on by default) joins a simulation to a session of `rsz-net`.
- **`record`** fills the black box and the driving log with its score.
  `Begin::odometers` takes those of earlier drives, `Ended::odometers` gives them back.
- **`trial`** runs a scenery in the test mode of the original, or its case files, without a window. `rsz-check test` is the program. Without the
  assets the road vehicles are left out unless `test.roadtraffic` says otherwise, and the weather is always that of the scenery.
- **`load`** also takes from a scenery how hard it is and its kind of weather (`config`), where it lies (`//$g`, also in an included file) and the
  table of climates (`climate/stations.txt`). With the weather of now the date and the clock are those of now as well, and can't be set.

## How to use it

```rust,no_run
use rsz_core::glam::DVec3;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Action, Rules, Saved, Simulation};

# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let files: rsz_vfs::Vfs = rsz_vfs::Vfs::new(Vec::new())?;
# let vehicle = rsz_core::VehicleId(0);
let watch = Watch::new(); // Sync: another thread shows watch.stage(), or calls watch.stop()
let wish = Wish { scenery: "testowo_jazda.scn".into(), ..Wish::default() };
let content = Content::load(files, &wish, &watch)?;
let mut simulation = Simulation::new(&content, Rules::default());

let me = simulation.enter_alone("Player", DVec3::new(-5.2, 1.5, 30.0), 0.0);
simulation.walk(me, rsz_walk::WalkInput { forward: 1.0, ..Default::default() }); // what is held, until told otherwise
if let Err(why) = simulation.act(me, &Action::TakeCab { vehicle, cab: 1 }) {
    println!("{why:?}"); // too far away
}
simulation.step(); // a frame of FRAME = 0.02 s; pace::Pacer says how many a picture needs
for happening in simulation.take_happenings() { /* sounds, messages */ }
for vehicle in simulation.view().vehicles() { /* vehicle.before and vehicle.pose, to be blended with pace::blend */ }

let saved = simulation.save()?.to_bytes()?;
let again = Simulation::restore(&content, &Saved::from_bytes(&saved)?)?;
# Ok(())
# }
```

In a session everybody has the `Content` by themselves. `HostBridge` and `ClientBridge` stand between a simulation and a
`HostSession` or `ClientSession`: call `step` once a picture, give the actions of the player to `act`, and take the happenings from them.
What the host chose goes to who joins as `Terms`, the bytes of `HostConfig::settings`; both sides need `net::channels()`. The session
events the simulation has no use for (chat, voices, players) come out of `take_events`.

## The order of a frame

A frame is two steps of the physics of 0.01 s, as in the C++ (`docs/vehicle-architecture.md`, section 3). In it, `Simulation::step` does:

1. the clock and the weather; the grip, the wind, the ice on the wires and the snow go to the vehicles, the tracks and the events,
2. trains asked for in the frame before,
3. events which are due, models moved by them, turntables,
4. wires, road traffic, programs of vehicles,
5. the vehicles: `VehicleWorld::begin`, for each `prepare` and its driver's turn, `finish` with the physics on several threads,
6. switches, buckled tracks and the events they and the vehicles set off,
7. cabs with players in them, launchers of events, scripts, then the routes and the obstacles,
8. people, on what the vehicles and the ground are now (and the cab shake of every vehicle somebody rides in); the ground near them comes and goes,
9. animals, what the drivers told, once a second the regions of the logic which are needed, the black box.

The cells of the weather and the time are written five times less often, the temperature of the rails is found once a second. Trains far
from everybody go by the light model of `rsz-vehicle`, wherever a player is, not the camera.

## The cabs of others

`Simulation::listen_to_cabs` says which cabs are to be heard by whoever is near them, and `cab_heard` gives what sounds there: at a desk of
this machine, or in a cab which only goes along with its vehicle and changes nothing (`rsz_cab::Crew::Listener`). In a session the machine of
whoever drives tells those within 80 m of the clicks of the desk and of its radio (`net::DeskNews`), and what is said at the doors; the relays,
the buzzers and all the rest follow from the values of the vehicles (`rsz_vehicle::world::network::Heard`).

## Looked at, changed and written down while it runs

- `Simulation::inspect` gives all there is to see of a vehicle ([`inspect`](src/inspect.rs), the values of `widgets/vehicleparams.cpp`). In a session
  `Simulation::look_at` says whose panel is open: the machine which moves the vehicle is asked for it twice a second, for the others know only
  what is seen and heard of it.
- `Action::Tend` and `Action::Repair` are the buttons of that panel. They need `Right::Spawn`; the host checks it and passes them on to the
  machine which moves the train.
- `Simulation::set_rules` changes the rules from the next frame on, without a jump, since the physics reads them in every step. Decided once at the
  start, and kept, are the buffer stops, whether the world is curved, the weights of loads, road vehicles at junctions, the threads and
  whether others share the simulation. `HostBridge::set_rules` does it for a session.
- `Simulation::log_vehicle` writes the physics of one vehicle into `<name>.dat` by the columns of the original, with a driver or without;
  `Simulation::log_physics` is that of the drivers.
- `inspect/{couplers,cells,events}` add read/write helpers for the debug panels (`rsz-panels`): nearest-coupler lookup and live coupler
  parameter tuning, memory cell editing and logging, queued events, active/enabled vehicle counts, consist brake cylinder pressures and
  pantograph wire contacts. They ask for no right: who calls them has to (`rsz_panels::PanelCommand::right`).

## Trains far away

A train driven by the computer which is farther than `Rules::vehicles.kinematic_radius` (5 km) from every player goes without its forces: at
the speed its driver wants, within what its power and its brakes do, a step in 0.2 s; standing for a minute it costs nothing. Its driver, its
stops, its doors, the signals and the events go on as ever. It comes back to its forces before it stops, starts or meets somebody, and as soon
as a player is near, without a leap. In a session a train is moved by one machine only, which knows where all players are, so there is
nothing to agree on. `kinematic_radius: 0.0` reckons all trains whole.

Where there is no player at all, as on a dedicated server nobody has joined, everybody is far from every train: all those driven by the
computer go without their forces, and a train at rest costs nothing. This is meant. What compares trains with the original, like the test
mode, sets the radius to 0.

`cargo run --release -p rsz-sim --example traffic -- <scenery> [seconds=600] [radius=0] [log=out.txt]` tells what a scenery costs, and writes
down when each train passed its signals and stations, so that two ways of reckoning can be compared.

## Very long lines

`Wish::regions` (`world.regions`, off by default) keeps the tracks, the wires and the places of the models ready only where they are needed,
in squares of 8192 m: those around every vehicle which has a driver or moves, and around every player. A region nobody has needed for five
minutes of the simulation is let go of (`world.regions.release`). It stays packed in the memory and comes back by itself when anybody looks
at a thing of it: a driver who looks ahead, an event which names a track, a script, a player with the map open. So nothing has to ask
whether a region is there, and the same drive is the same to the last bit with the regions and without (`src/regions/tests.rs`, and for a
real scenery `cargo run --release -p rsz-sim --example regions -- <scenery>`). The models belong to the scenery and not to a simulation:
read them with `Content::model`, not from the table, or their region stays for good.

Never let go of: what changes (the switches, the limits, the vehicles on each track, the cells, the queue of the events), how the tracks are
joined, what the events of the scenery are, and what stands nowhere. A saved drive and a session say nothing of the regions: each machine
chooses for itself. `Simulation::regions` counts them.

## People

Every player has a person who walks on the ground and in vehicles, gets in through doors which are open, sits down, and takes a cab from its
seat. More than one can sit in a cab: the first drives, the others work the same controls. A key somebody holds is let go when they leave.
On the machine of another player a person is where they say, as long as it can be; the host puts back who can't be there.
The others see their torch, too: `Simulation::set_torch`, and `net::parcel::has_torch` of what the line tells of them.

Who has read the scenery already hands it over (`Content::of` with a `Read`), and the ground may stay in the cache of the scenery
(`GroundStore::stored`), from where a square of a kilometre comes when something is near.
The ground is worked out in squares of 80 m on other threads as somebody comes near, and waited for only when they are about to step on it.
So it is there at the same step on every machine.
The models which events hide or move are in no square. Each is a piece by itself, made anew when it changes (`Footing::thing`): a barrier
stops people where it is now. While a part moves it lets everybody through, and a model which is hidden isn't there. The game which draws
the world walks its player by the same pieces (`Streaming::things`), so the host and a guest run into the same.

## Signals and routes

- `Simulation::signals` has the signals `rsz_events::signalling::FoundSignals` finds, with the place and the way each stands for: where the
  event of a track reads it, else beside the nearest track. `signal_shown`, `signal_ahead` and `signals_ahead_of` say what they mean now.
  It is worked out when it is first asked for (`Content::signals`), so who shows a map asks for it while loading.
- Signals written as statements (`node ... signal`) are among them. `rsz-events` runs them; the drivers of the program get them with
  `EventSigns::with_written`, and know by them where the speed a signal gives ends.
- `Action::Route` sets a route from signal to signal, over several of them too, or to the end of a track; `way_between` and `may_set` tell
  before whether it can be. The way is the one which leaves the straight path of the fewest switches, and of those the shortest.
- A route is refused if a vehicle or another route is on it, if the scenery has cleared a signal over it, or if the scenery has the same
  route and its conditions don't hold (`Refusal::HeldByScenery`). Shunting may go to vehicles which stand, but not over switches under them.
- Its switches are thrown by the scenery's own events, so that its cells know of it, and are locked: players can't throw them, nor set off
  an event which does. Then the signal is cleared by its own event, with the aspect of the next one, and follows that. It goes to stop
  behind the first axles of a train, or behind the last ones in shunting. What the train has left is free at once; the rest until it
  stands on the last track.
- The events of the scenery win: one which throws a locked switch breaks the route, and the signal goes to stop. Where nobody sets a
  route nothing of this does anything, and old sceneries run to the bit as before.
- A scenery asks for a route by the memory cell `__dispatch.route` (`signals/asked.rs`).
- `Action::Instruct` is for whoever leads the session, and for no role of it: obstacles (a train which touches one sets off the event
  `obstacle_collision`), Pc6 and A1, commands to a driver, single lamps. `Action::RepairCoupler` mends one coupler with `Right::Spawn`.
- `Action::Disconnector` switches a disconnector of the overhead line as a click on it does in the original: closed, open and, where its card
  has an earthing contact, earthed. `Simulation::disconnector` tells its name, how it stands and what comes next.
- Routes and obstacles are in a `Saved`. In a session the host has them and tells the others what changes (`OfVehicles::Dispatch`).

## Scripts of a scenery

`sim/scripts.rs` runs the Lua scripts, `script/` answers what they ask: `docs/SCENERY-LUA.md` has every function with an example, all of which
`tests/scenery_lua.rs` runs. What a script changes goes out as an `Effect`, like what an event changes: a saved drive and the other machines
have it the same way. In a step the launchers of scripts come first, then their events the scenery called, then those of their own whose time
has come; what is over the budget of a step waits for the next one. In a session only the leading machine runs them, and the machine
which moves a train is told of the orders and timetables for it. A saved drive keeps the launchers and the submodels on their way with the scripts.

## In a session

- A driver's machine moves their train, the host all others, the scenery and the clock. All see the trains of the others as `rsz-net`
  shows them.
- A train changes hands as a `Parcel`: the state of its vehicles and its drivers. It goes on from where the new machine has seen it, so it
  doesn't leap under those who ride in it, and the others wear the small difference off. A parcel counts for the vehicles which change hands
  and for no other, whatever is written in it: what one of them is coupled with outside of them is as the machine which takes it has it.
  The host takes one only for a train which waits for it, so whoever has left a train can't move it any more.
- Who gets up from the desk leaves the timetable and the orders in the train (`rsz_ai::service::Duty`), and the next person who drives it goes
  on with them, on whichever machine. The host tells everybody how far each train is along its timetable (`OfVehicles::Duty`).
- A person can be the conductor of a train (`Action::Conduct`, the right `Doors`): the host keeps who serves which (`OfVehicles::Conductors`),
  the machine which moves the train works its doors, and the train leaves its stops on their signal. Who drives it, or is left behind,
  serves it no more (`sim/conducting.rs`).
- Others may sit down beside a driver who lets them: `ClientSession::open_train(true)`, or the same of the host.
- Trains of two machines which run into each other tell of it (`Report::strikes`), the host decides it once for both (`net/contact.rs`).
- Somebody who had an accident says so and is put back by the host. Who comes in may begin in a cab nobody drives.
- `net::settle` makes a drive of one player of a saved session: the trains the others moved go on from what their machines told last.
- Couplings join trains of two machines: the one who couples gets the other's vehicles if nobody drives them.
- Who joins gets a `Saved` and is told all that has changed since. It is written down and packed on a thread of its own (`net/world.rs`).
  Who is lost leaves a train which is braked.
- The command of a memory cell is taken by a driver on another machine only if a sign near their train reads the cell (`net/commands.rs`).
- What a player asks of something another machine moves goes to the host, is checked there once more, and is done by the machine
  which has it. A click on a model from a view outside is judged by the guest's own machine, which knows where its camera is; the host
  only looks whether somebody or some vehicle is within 1250 m of the model, as far as such a click reaches.

## Tests

`cargo test -p rsz-sim` takes about 15 s after building. On `content/testowo`: the computer drives both scenarios to their end; two runs, on one
thread and on four, are the same to the bit; a saved run goes on to the bit, also with somebody in the cab; people reach what they should and
nothing else. In `tests/session.rs`, over a line which loses, delays and mixes up packets: eight people and four trains, trains changing hands at
speed, wagons coupled on, a player who is lost. `tests/handing.rs` has the trains which change hands with a state that is old, comes late,
or speaks of trains it has nothing to do with.

`tests/scenery_lua.rs` and `tests/scenery_lua_world.rs` have the scripts of sceneries, on a small station of their own (`tests/fixtures/script/`).

`tests/session_world.rs` has what of the world is everybody's in a session: the climates, the clock, the debug mode, and who changes the cab by a key.

`tests/etcs_line.rs` drives `testowo_etcs.scn` of `content/testowo`: a mission begun in level 2 and driven to a stop at the end of its
authority, past works the balises tell of; a train tripped past the end; the radio block centre silent, and with an emergency stop; a magnet
read to the frame; the mission and the magnet of a guest in a session. The drive is saved on the way and goes on to the bit.

`tests/written_signals.rs` has the signals written as statements on a line of its own: lamps, cells, a driver who stops and goes on by them,
the faults told, a saved drive and a guest in a session.

`tests/signals.rs` sets routes for the trains of `content/testowo`, alone and in a session, and tells of installed sceneries how many of
their signals are understood (ignored).

`tests/steam.rs` drives a made-up steam locomotive with ten coaches (`tests/fixtures/steam/`): started and stopped by the computer, fired up again,
saved and gone on from, written into the black box, handed over in a session. `cargo test -p rsz-sim --test steam -- --ignored` drives the
20 km, 17 minutes of the line in two of the clock: on 31 December 2026 with 2.5 t of water and 281 kg of coal.

`tests/installation.rs` needs a MaSzyna installation, and `--release`. Ten minutes of each scenery, 23 December 2026, i.e. 30 000 frames, with
other work on the computer, the first four side by side:

| Scenery | Vehicles, drivers | Read and begun | Times as fast as the time | A frame, the longest | Memory | What went |
|---|---|---|---|---|---|---|
| `mini.scn` | 1, 1 | 0.9 s | 625 | 0.03 ms, 2.5 ms | 76 MB | nothing: the scenery has one engine at rest |
| `mini_road.scn` | 1, 1 | 0.1 s | 486 | 0.04 ms, 35 ms | 36 MB | nothing, as above |
| `td.scn` | 4, 1 | 1.5 s | 282 | 0.07 ms, 6 ms | 121 MB | nothing: its train has no order to leave |
| `zwierzyniec_sm42.scn` | 103, 7 | 1.4 s | 32 | 0.62 ms, 16 ms | 472 MB | 5 trains, 6.7 km, 7 signals passed |
| `l053_poranek.scn` | 486, 73 | 8.8 s | 6.2 | 3.24 ms, 44 ms | 724 MB | 64 trains, 295 km, 60 signals, 13 stations |

No train derailed, passed a signal at danger or ran through a switch, and each saved state went on to the bit for two seconds. The errors
in the reports (0, 0, 10, 55, 524) are of the content: names of events, cells and tracks which aren't there.

On 25 December 2026 `examples/traffic`, one scenery after the other with little else running, was 45.8 times as fast as the time in
`zwierzyniec_sm42.scn` (0.44 ms a frame, the longest 9.9 ms) and 11.5 times in `l053_poranek.scn` (1.74 ms, 25.6 ms). The same 5 and 64
trains went, 6.7 km and 296 km, without an accident. On 26 December, with nothing else running, it was 72 times (0.28 ms, the longest 7.6 ms)
and 16 times (1.25 ms, 34.5 ms), and all that happened in `l053_poranek.scn` was the same as the day before to the last digit.

## Missing

- The sound of a hose taken off alone on another machine: only whole couplings are heard to part.
- With the logic by regions the scenery is still read whole at the start; the original also reads only the regions it needs then.
- Of the routes: no overlap behind the last signal, no flank protection by switches beside the way, no substitute signal, and no block from
  station to station but the conditions of the scenery.
- The original sets off the launcher of an obstacle for somebody on foot as well; here only a train with a person at its desk does.
- Of what a scenery may set by `config`, these have no effect: the rate of the clock, the seed, the winter textures, where the driver's figure
  looks, the map, and `weather.manual`, `weather.live.*`, `physics.weather` and `physics.snow`.
- Whoever draws a player has to seat them anew when their desk goes to another cab: `Desks::take_moved` tells of it.
- The forms people walk on are worked out anew at each start; a cache on the disk would spare about a second in a large scenery.
- A client which was away for long leaves out frames to catch up; its own animations jump then.
