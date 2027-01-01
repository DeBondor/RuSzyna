# rsz-script

The scripts of the content, without the simulation: whoever owns the simulation gives it as a trait or as plain values.

- `lua`: the Lua scripts of a scenery (`lua <file>` in the `.scn`) and the functions of `eu07` they call. Port of
  `scripting/lua.cpp`, `luasandbox.cpp`. `events` has the events they make; `circuits::next_circuit` the walk behind
  `dynobj_getnextisolated`.
- `screen`: the screens of cabs and the signs written in Lua or WebAssembly. Port of `scripting/scriptscreen*.cpp`,
  `luaprogram.cpp`, `wasmprogram.cpp`. What a screen can call is described in `docs/script_screens_doc.md` of the original; a screen
  written for one runs in the other.
- `ladder`: the ladder logic of the vehicles' controllers (`scripting/ladderlogic.cpp`), and `ladder::vehicle`, which joins it with
  the values and the switches of a vehicle.

The screens in Python are run by `rsz-pyhost`.

## Scripts of a scenery

```rust,ignore
let folders = Folders { scenery: Some(game.join("scenery")), data: files::data_folder(&saves, "td.scn") };
let mut scripts = SceneryScripts::new(folders, Limits::default(), session_seed)?;

// while the scenery loads; `simulation` implements `World`
if let Err(error) = scripts.run_file("station.lua", &mut simulation) {
    log::error!("{error}");
}
// in every step: `ScriptEvents` is the queue of the events the scripts made
scripts.begin_step();
while let Some(call) = simulation.script_events.due(now) {
    let result = scripts.call_handler(call, &mut simulation);
    if scripts.is_step_over() {
        simulation.script_events.put_off(now); // the others come first in the next step
        break;
    }
}
// after either: what the scripts wrote
for line in scripts.take_log() { /* line.level, line.text */ }

let saved = scripts.save()?;                                       // into the saved game, with `script_events`
let scripts = SceneryScripts::restore(folders, limits, &saved)?;   // and from it
```

A script which fails or is stopped gives an error with its file and line, and the scripts stay usable. The function of an
event stopped at a limit is not called again. All the events of a step have a budget together (`Limits::step`) which stops none of
them: those left when it is used up wait for the next step, where they come first and in their order. So an event which sets itself off
for a time long past neither holds the step nor keeps the others waiting for ever. Nothing here is global; two sceneries have nothing in common.

`World` never calls back into Lua. An event which runs at once (delay 0) is *returned*, by pushing a `HandlerCall` to
`now`; the scripts then run its function before the calling script goes on, as in the original. `ScriptEvents` implements
that half of `World`: names, delays, repeated names, `onstart`.

A script has everything of `docs/SCENERY-LUA.md`, which describes each function with an example: launchers, memory cells, models, sounds, tracks,
circuits, the overhead line, vehicles, drivers, weather and texts on the screen. They are listed in `lua::full`, and each asks the simulation by a
`Request` (`World::ask`). An error the simulation answers with is one of the script, which it may catch. A launcher is a `Request::Watch` with the
number of a function; `World` calls it by a `HandlerCall` when what it waits for has happened.

The functions of the original are there under their names: `eu07.events.` `event_create`, `event_find`, `event_exists`, `event_getname`, `event_dispatch[_n]`,
`track_find`, `track_isoccupied[_n]`, `isolated_find`, `isolated_isoccupied[_n]`, `isolated_getlength`, `train_getname`,
`dynobj_getname`, `dynobj_putvalues`, `dynobj_getnextisolated`, `spawn_trainset`, `memcell_find`, `memcell_read[_n]`,
`memcell_update[_n]`, `random`, `writelog`, `writeerrorlog`; and `eu07.read_file`, `eu07.read_data_file`,
`eu07.write_file`. Then `print`, `bit`, `string`, `table`, `math`, `coroutine`, and of `os` only `time`, `clock`,
`difftime` and `date`.

### Saving

What a script holds can't be written down: functions with the variables they share, coroutines in the middle of their work.
All of it follows from what the script was told, so every call into the scripts is kept with the answers it got. `restore` makes
the same calls again, with the answers of then, touching neither the simulation nor any file, and checks that it comes to the same
place. Texts of scripts and files are in the saved state, so that it doesn't matter if they change.

Calls which were told the same are kept once and cost 4 bytes each. More than `Limits::journal` (64 MiB) can't be saved, which
`save` says. Bringing the scripts back takes as long as they ran, up to `Limits::restore` (60 s).

36 000 runs of events with a dozen questions each, ten in every second of an hour, all with other answers: they ran for 0.56 s, are
1.4 MB as a saved state, and came back in 0.47 s (release build, busy desktop computer).

### The same on every machine

- `^` and the functions of `math` are those of `rsz_core::math`, not of the C library; numbers are read and written by code of
  ours (`tostring`, `tonumber`, `string.format`). To get at `^` the text of a script is changed before Lua reads it, line by line.
- The clock is that of the simulation (`World::time`): `os.time`, `os.date` and `os.clock` repeat with the session.
- Random numbers come from the seed of the session.
- Handles have the same order in `pairs` everywhere. `tostring` of a table or a function numbers it instead of showing its address.
- **Left**: the order of `pairs` over a table which has tables, functions or coroutines as *keys* goes by their addresses. A script
  whose doings depend on it differs between machines, and `restore` refuses what came out otherwise.
- A number put into a text by `..` is still written by the C library: the same digits, as far as we know the libraries.

## Screens

```rust,ignore
let screens = ScriptScreens::new(Settings::new(Arc::new(vfs)));
let id = screens.add(ScreenRequest { kind: ScreenKind::Cab, script, parameters, key, frames })?;

// in every frame; nothing here waits
screens.next_frame();
if screens.is_due(id) { screens.submit(id, cab.screen_state(&fleet, &facts).values(), touches); }
for (id, picture) in screens.take_pictures() { resources.paint(canvas, &picture.pixels); } // rsz-render
for command in screens.take_commands() { /* only those a screen may give */ }
```

- The values are those of `rsz-pyhost` (`CabState::values()`), the same a Python screen gets.
- A `Picture` is width, height and RGBA with the top row first, as `Resources::paint` of `rsz-render` takes it. With
  `Settings::leaves_post` it comes as it was drawn, with the steps still to do (`PostStep`: the glow of the diodes, another
  size), for a renderer which does them on the graphics card. The pixels of both steps are those of `led_util` and Pillow.
- Screens asked for with the same key are one, as the signs of a train. `is_due` counts frames; ask only for those which are seen.
- A screen which fails is off for good; `state` and the log tell why. Dropping `ScriptScreens` stops the scripts.
- `signs::ScriptTexture` takes a name like `make:scripts/led.lua?x=1` apart, `signs::destination_texture` names the texture of a sign
  in whichever language it is to be drawn.
- `ScreenProgram` is a single screen without threads.

## The sandbox

| limit                             | script of a scenery, load | run of an event | screen, each call |
|-----------------------------------|------------------|-----------------|---|
| instructions                      | 200 million      | 20 million      | 200 million |
| time                              | 10 s             | 2 s             | 5 s |
| all events of a step, then the others wait | | 5 million instructions or 0.1 s | |
| memory                            | 64 MiB held by all scripts of a scenery; the allocator refuses at twice that | the same | 128 MiB with the pixels of its images |
| lines of the log                  | 200 of 4096 bytes | the same | 32 of 1024 bytes |
| commands                          | | | 64 |

Also 65536 events with 4 MiB of names, 64 KiB for a text given to the simulation, 1 MiB for `string.rep`, 16 MiB for a file.

There is no `io`, `package`, `require`, `debug`, `load`, `loadstring`, `loadfile`, `dofile`, `string.dump`, `ffi` or `jit`,
and precompiled code is refused. `read_file` reads below the scenery folder, or that of the script of a screen; `read_data_file` and
`write_file` below the data folder. A path which leads out, also through a link, is refused.

- **Instructions** are counted by a hook every 1000. Functions of C and of ours, during which no hook is called, pay by the size of
  their data, and a pattern whose worst case would take too long is refused before it starts (`pattern`). The iterator of `gmatch` looks
  at the limits whenever it is called, and one which has come to the end doesn't search again.
- **What is kept outside of Lua** isn't in the memory limit: the names of events, what a call was told (`Limits::journal`), and what the
  owner of the simulation keeps, as the texts of `spawn_trainset`. `World` has to limit the latter; `rsz-sim` does.
- **A stopped script can't catch that**: `pcall`, `xpcall` and `coroutine.resume` raise the error again.
- **Lua 5.1, not the workspace's 5.4.** The game's LuaJIT is a 5.1, so scripts are written for it. And from 5.2 on a script
  can give a table a finalizer, which runs with the hook off; from 5.4 a variable marked `<close>` runs code *after* the
  error of the limit. In both a script could go on for ever. 5.1 has neither.
- **The collector rests while a function of Rust runs.** At the depth where Lua takes no more calls (200), a finalizer of
  the mlua library fails, and that error jumped over Rust frames: the world stayed lent, and every later call of the script
  failed. `lua::guard::collector_off` says more. In 120 variations of a test, 80 showed it without this and none with it.
- **WebAssembly** is run by `wasmi`, an interpreter in Rust: fuel for instructions and for the work of the host, one memory, 1000 calls
  deep, no imports but those of `eu07`, and modules made to be slow to compile are refused (`EnforcedLimits::strict`).

### Differences from LuaJIT in the original

- `goto` works, but for two jumps of one block which cross each other, or one over a `local` of a `repeat` loop. `\x`, `\u{}` and `\z` in strings, `%s` of anything in `string.format` and a yield through `pcall` work as there.
- There is no `lua.fulllibraries` setting which opens everything.
- A find function which finds nothing gives `nil`; the original gives no value at all, which `tostring` refuses.
- A `pcall` in a coroutine runs in a coroutine of its own, so fewer than 200 can be inside of each other.
- `%` on a processor other than x86-64 may be computed with one rounding less.

## Ladder logic

```rust,ignore
let (ladder, faults) = VehicleLadder::new(&program_text)?;
ladders.put(vehicle, ladder);
let refused = ladders.step(&mut fleet, dt); // before the vehicles, in every step or frame
```

```text
ld  in.battery            // a value of the vehicle
and in.brakepipe>4.8      // compared: < > <= >= =
ani in.linebreaker
out t1 k2000
ld  t1
out out.compressor        // a switch, for the whole train; out.compressor.local: of this vehicle only
```

The original loads no program and joins the elements with nothing, so these names are ours. All of them, with what they mean, are
in `ladder::vehicle::READINGS` and `SWITCHES`; a wrong one is an error of the load. Switches go through `Fleet::command` when their
element goes on or off. `Ladders::state` and `set_state` are for a saved game.

`Plc` of `rsz-physics` isn't used: a program in there can't give commands which go along the train.

Differences from the original: a timer saturates instead of wrapping, a fault while running is told once, a missing element or a
number out of 16 bits is an error of the load, and the quotes and `include` of the game's parser are not supported.

The file of a vehicle's program is named by `ladderprogram:` in `internaldata:` of its `.mmd`, a key of ours; `rsz-sim` puts it into the vehicle
and saves its state.

## Speed

Release build on a busy desktop computer, a sign of 128 x 16 diodes with its glow and a thousand values for the script:

| | loading | a picture |
|---|---|---|
| Lua (128 pixels set one by one) | 7 ms | 0.8 ms |
| WebAssembly (every pixel) | 0.5 ms | 0.2 ms |

All 64 fonts of the Python screens in the installation are read and drawn, the slowest in 17 ms.

```sh
cargo test --release -p rsz-script --test installation --test lua_same_everywhere -- --ignored --nocapture --test-threads 1
```

## Missing

- The numbers `1LL`, `1i` of LuaJIT: they belong to its interface to C, which the original closes to scripts.
- Which commands a screen may give isn't decided here, nor are their names checked: `displays::commands` of `rsz-app` does.
- The state of a screen isn't saved: after loading a game its script starts anew, as in the original whenever the cab is left.
- The steps left to the renderer: `rsz-render` doesn't do them yet, so leave `leaves_post` off.
- The installation looked at has no Lua script, no WebAssembly module and no ladder program. The port is checked against the C++, its
  tests and its documents, and with the fonts of the Python screens, not against real scripts.
- The Lua library is C with `longjmp`: memory asked for beyond the hard limit in the middle of a Rust call relies on
  mlua's own protection.
