# rsz-events

The logic by which sceneries of MaSzyna run their signals and traffic: events, memory cells, event launchers and insulated
sections. The crate has no tracks, vehicles, models or sounds of its own. What an event does to them leaves as an `Effect`,
and what it has to know of them is asked of a `World`.

- `Linker` puts the entries `rsz-scenery` reads together into a `Program`: names become numbers, and what is missing is told
  as a `Fault` with the file and the line. The program never changes, and everybody who reads the same scenery has the same.
- `Events` runs it: `begin_step` before the vehicles move, `finish_step` after. In between the tracks and the vehicles call
  `launch_of_track`, `count_axles`, `take_command` and `announce`. Everything runs in the order of the original.
- `State` is all that changes, and `State` with the same `Program` goes on as the run it was taken from. `Standing` keeps
  what the events have done to the world (lights, skins, hidden nodes, limits), for who comes later.
- `sign` is what a driver reads from an event ahead: a signal, a limit, a place to stop at.
- `crew` decides about `Crew:` commands, `write_environment` and `environment_changes` join the cells `__simulation.*` with the
  weather and the time, `moved_parts` tells how the submodels stand which events turn and shift.
- `Program::children` lists the events a `multiple` sets off. `Program::is_made` tells the memory cells the scenery doesn't have: those of
  the weather, of insulated sections, and `<crossing>:block` of each level crossing (`node ... crossing`) which names no cell that is there.
- `signalling` has signals as objects: what an aspect tells a train, the aspects of the Polish instruction Ie-1, and a
  network of signals which work out their aspects from the next one. `FoundSignals` finds the signals of a real scenery among its
  events, by what they do and not by the names of files, and says of each what about it isn't understood (`Doubt`).
  `scenery_routes`, `switch_events` and `switches_thrown` tell how the scenery itself sets routes and throws switches. The events
  stay as they are: `rsz-sim` sets routes by them.
- A signal written as a statement (`node ... signal`) gets what the templates of signals wrote out: its memory cell
  `<name>_sem_mem` (`_sem_distmem` of a warning disc, none of a repeater), the event drivers read it by (`_sem_info`,
  `_sem_distinfo`), and an event for each aspect its head can show. They are made while linking, and the scenery has them as if they
  were written in it. `Events::written_signals` is the `SignalTable` of them: it lights the lamps of the `models`, and follows the
  signal each refers to. What a signal shows is kept in a hidden cell, `<name>:asked`, so a saved state and a session have it as
  they have every other cell.

```rust
use rsz_events::{Events, Linker, Moment, Options};

let program = Arc::new(Linker::link(&scenery.entries, &Options::default(), &|model, submodel| models.has(model, submodel)));
program.report(&diagnostics);
for effect in program.setup() {
    world.apply(effect.clone());
}
let mut events = Events::new(program, seed);
loop {
    events.begin_step(&mut world, Moment { now, dt, hour, minute, second });
    // the vehicles move, and set events off
    events.finish_step(&mut world, &observers);
}
```

Tracks, wires, models, sounds and power sources are numbered by their kind, from 0, in the order of the scenery's entries.
Who makes them has to number them the same way.

The crate which has the tracks sets off by name the events the original sets off there: `<track>:forced+`,
`<track>:forced-`, `<table>:done`, `<table>:joined`, `<vehicle>:derailed`, `<track>:bufferstop` and `__simulation.runthrough`.

## For who shows them

`State::queue` gives the events which wait in the order they will run, each with its time and the vehicle which set it off. The original leaves
those out of its list for which `Program::is_ignored` is true. `Program::cell_track` is the track a memory cell belongs to.

## For the scripts

`heard` tells who asks what the scenery called and nobody here has: the events a script may have made, by their names
(`Program::wanted_of_scripts`, `event_to_call`), the events which ran, models clicked and radio messages. `by_hand` does what an event does without
one: cells written, commands sent. `LooseLauncher` and `LooseParts` are a launcher and moved submodels which belong to no node of the
scenery. The functions a script has for all this are in `docs/SCENERY-LUA.md`.

## Speed

An hour of simulated time in steps of 0.02 s, with ten trains without a shape going from track to track, optimised build:

| Scenery | Events | Linking | The hour | State | What stands |
| --- | --- | --- | --- | --- | --- |
| `mini.scn` | 0 | 0.1 ms | 0.06 s | 131 B | 1 B |
| `mini_road.scn` | 0 | 0.01 ms | 0.06 s | 131 B | 1 B |
| `td.scn` | 414 | 0.4 ms | 0.08 s | 1.1 KB | 0.1 KB |
| `zwierzyniec_sm42.scn` | 6909 | 6 ms | 0.10 s | 4.7 KB | 2.7 KB |
| `l053_poranek.scn` | 29 926 | 50 ms | 0.50 s | 16 KB | 35 KB |
| `calkowo_v2_cementa.scn` | 28 878 | 73 ms | 1.8 s | 7.9 KB | 15 KB |

All 161 sceneries of the installation link and run their first minute.

## Kept as in the original

- An event waits in the queue once: what sets it off again meanwhile is lost. An event runs when its time is past, not at it.
- Of a repeated name the first event is the one the name calls, and it doesn't run, so the name does nothing. There are
  exceptions: a `multiple` (it runs without its comparison), an `addvalues` without a delay (it passes the call on), the names
  with a negative delay or `onstart`, and `Options::join_repeated_names`, which joins all the events of one name.
- `config joinduplicatedevents yes endconfig` in the scenery switches that joining on or off for the events which come after it,
  and `config hiddenevents` whether tracks take the events named after them, whatever the options say.
- An ignored event which came to its turn can never be set off again.
- A test of a track which isn't one passes, a missing cell turns the comparison of a `multiple` off, and a missing target of
  another event turns the event off.
- With an even number of `else` words in a `multiple` nothing runs when the condition fails, not even what stands between two of them.
- A mask of `whois` with +56 asks what +40 asks. A part turned beyond 360 degrees turns for ever, unless its speed is negative.
- A launcher without a radius for a train goes off only while the train moves forward.

## Differences from the original

- An event which waits on its own when its turn comes among the events of its name leaves its old place in the queue. In the
  original the queue is tied into a knot, and may never end.
- At most 100 000 events run in one step; the rest runs in the next one. The original can hang with a departure long past.
- An area inside of itself is refused, and a text in a cell grows up to 64 KB.
- The submodels are followed all the time, and not only while they are drawn, so that `:done` comes at the same step for everybody.
- With several players a launcher goes off for the first one who is near it.
- A launcher makes only its own cell of the world larger. In the original every node in the cell does, which only matters
  for launchers without a limit, 1 km and more away.
- Messages, `digital` and `.vmd` animations leave as effects. The original reads them and does nothing.

## Tests

`cargo test -p rsz-events`. With an installation, the hour above, and the linking of every scenery (`RSZ_PART`, 0 to 7, is an
eighth of them):

```sh
cargo test -p rsz-events --test installation -- --ignored --nocapture --test-threads 1
```

With the sources of the original in `RSZ_CPP_DIR`, all 1225 events of its lists of signal templates are compared with the
signals of `signalling`, cell and lamps:

```sh
cargo test -p rsz-events --test signal_templates -- --ignored --nocapture
```

The order of the events was checked against the C++ by reading, not by running both side by side.

## Missing

- Sceneries loaded by regions (`world.regions`): the events, the cells and the launchers are all there from the start; `rsz-sim` lets go of
  tracks and wires only.
- The messages to an external dispatcher program (`WyslijEvent`, `WyslijString`), and writing events back as text.
- What only the test runs of the original use: draws of their own for every event (`own_draws`), and the cell `__test.result`.
- The arms of a signal (`arms`) don't move, as in MaSzyna; the log says so. The signals of the regions aren't there (see above), nor is
  writing signals back as text.
- The routes of `rsz-sim` go by the signals found in the scenery and by its events, not by the `SignalNetwork`. The rules of shunting (Ir-9) are in `rsz-ai`, in `shunting`.
- `dynvel`, an event of older versions, which the C++ this is ported from doesn't have.
