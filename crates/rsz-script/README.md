# rsz-script

Scripts of the game, without the simulation: whoever owns the simulation gives it as a trait.

- `lua`: the Lua scripts of a scenery (`lua <file>` in the `.scn`) and the functions of `eu07` they call. Port of
  `scripting/lua.cpp`, with the sandbox of `luasandbox.cpp` and the limits of `luaprogram.cpp`.
- `ladder`: the ladder logic of the vehicles' controllers. Port of `scripting/ladderlogic.cpp`, no Lua in it.
- `world::World`: what the scripts ask of the simulation.
- `circuits::next_circuit`: the walk behind `dynobj_getnextisolated`, over any track graph.
- The Python screens are not run here; what that takes is [below](#the-python-screens).

## Use

```rust,ignore
let folders = Folders { scenery: Some(game.join("scenery")), data: Some(saves.join("scripts")) };
let mut scripts = SceneryScripts::new(folders, Limits::default(), session_seed)?;

// while the scenery loads; `simulation` implements `World`
if let Err(error) = scripts.run_file("station.lua", &mut simulation) {
    log::error!("{error}");
}
// when an event of a script comes out of the queue: the HandlerCall has what `create_event` was given
let result = scripts.call_handler(call, &mut simulation);
// after either: what the scripts wrote
for line in scripts.take_log() { /* line.level, line.text */ }
```

A script which fails or is stopped gives an error with its file and line, and the scripts stay usable. The function of an
event stopped at a limit is not called again. Nothing here is global; two sceneries have nothing in common.

`World` never calls back into Lua. An event which runs at once (delay 0) is *returned*, by pushing a `HandlerCall` to
`now`; the scripts then run its function before the calling script goes on, as in the original.

```rust,ignore
let mut controller = ladder::Controller::default();
let faults = controller.load(program_text)?;
controller.set_input(controller.find("start").unwrap(), 1);
controller.update(dt);
```

## What a script can call

All of the original: `eu07.events.` `event_create`, `event_find`, `event_exists`, `event_getname`, `event_dispatch[_n]`,
`track_find`, `track_isoccupied[_n]`, `isolated_find`, `isolated_isoccupied[_n]`, `isolated_getlength`, `train_getname`,
`dynobj_getname`, `dynobj_putvalues`, `dynobj_getnextisolated`, `spawn_trainset`, `memcell_find`, `memcell_read[_n]`,
`memcell_update[_n]`, `random`, `writelog`, `writeerrorlog`; and `eu07.read_file`, `eu07.read_data_file`,
`eu07.write_file`. Then `print`, `bit`, `string`, `table`, `math`, `coroutine`, and of `os` only `time`, `clock`,
`difftime` and `date`.

There is no `io`, `package`, `require`, `debug`, `load`, `loadstring`, `loadfile`, `dofile`, `string.dump`, `ffi` or `jit`,
and precompiled code is refused. `read_file` reads below the scenery folder, `read_data_file` and `write_file` below the
data folder; a path which leads out, also through a link, is refused.

## The sandbox

| limit                             | load of a script | run of an event |
|-----------------------------------|------------------|-----------------|
| instructions of Lua               | 200 million      | 20 million      |
| time                              | 10 s             | 2 s             |
| memory, all scripts of a scenery  | 64 MiB held; the allocator refuses at twice that | the same |

Also 65536 events, 64 KiB for a text given to the simulation, 1 MiB for `string.rep`, 200 lines of 4096 bytes in the log
for a call.

- **Instructions** are counted by a hook every 1000. Functions of C, during which no hook is called, pay by the size of
  their data, and a pattern whose worst case would take too long is refused before it starts (`pattern`).
- **A stopped script can't catch that**: `pcall`, `xpcall` and `coroutine.resume` raise the error again.
- **Lua 5.1, not the workspace's 5.4.** The game's LuaJIT is a 5.1, so scripts are written for it. And from 5.2 on a script
  can give a table a finalizer, which runs with the hook off; from 5.4 a variable marked `<close>` runs code *after* the
  error of the limit. In both a script could go on for ever. 5.1 has neither.
- **The collector rests while a function of Rust runs.** At the depth where Lua takes no more calls (200), a finalizer of
  the mlua library fails, and that error jumped over Rust frames: the world stayed lent, and every later call of the script
  failed. `lua::guard::collector_off` says more. In 120 variations of a test, 80 showed it without this and none with it.

### Differences from LuaJIT in the original

- No `goto`, no `\x` escapes in strings, no yield across `pcall`.
- `math.random` draws from a generator of the scripts, seeded by the session. `os.time`, `os.clock` and `os.date` read the
  real clock: a script which uses them does not repeat.
- `print` writes to the log. There is no `lua.fulllibraries` setting which opens everything.
- A find function which finds nothing gives `nil`; the original gives no value at all, which `tostring` refuses.
- The order of `pairs` over handles as keys is not fixed.

### Ladder logic: differences

A timer saturates instead of wrapping, a fault while running is told once, a missing element or a number out of 16 bits
is an error of the load, and the quotes and `include` of the game's parser are not supported.

## The Python screens

What a replacement in RuSzyna needs to show the screens there are. Counted by parsing (not running) all 146 Python files of
`python/local`, `scripts` and `dynamic` in one installation, 47.9 thousand lines; the interpreter's own library and files
which are not of the distribution are left out. "n / m": in n files, m times in all.

### Who asks for them

- `pyscreen:` 659 times in 234 of 1476 `.mmd` files, naming 64 scripts (224 as `{ script target: … }`, the rest in the old
  form `target script`). `pydestinationsign:` in 212 files, naming 32 scripts. Every script named is there. Textures named
  `make:<script>?<parameters>` are a third way: `make:` stands 270 times in the text files of
  `scenery`, `dynamic` and `textures`.
- 94 of the 146 files are named by a vehicle. The others are helpers, used by `make:`, or not used.
- A screen is refreshed every 200 ms (`python.updatetime`), or slower: `pyscreenupdatetime:` 54 times, 250 to 750 ms.

### How the original runs them (`scripting/PyInt.cpp`)

- CPython 3.14 inside the game's process, with the standard library and Pillow. One worker thread draws everything.
- A script is run in the globals of `python/local/abstractscreenrenderer.py`; the class is called as the file, and made once
  with the folder of the script. All screens share the interpreter, and see names of each other through `builtins`.
- A refresh calls `render(state)`, which gives width x height x 4 bytes, bottom row first, then `get_width`, `get_height` and
  `getCommands`. A command is `name;parameter1;parameter2`, sent to the player's train. A renderer which failed isn't tried again.
- The working folder is the game's: the scripts open `./fonts/…`, `./scripts/font/…`.
- **Nothing stops a script** from opening files, sockets or processes: an add-on's screen has all the rights of the player.

### What the scripts use

| modules | files |
|---|---|
| `PIL`: `ImageDraw`, `ImageFont`, `Image` | 144, 144, 142 |
| `PIL`: `ImageChops`, `ImageFilter` | 1, 1 |
| `datetime`, `time` | 74, 76 (`strftime` 72, `gmtime` 71) |
| `random`, `math`, `sys`, `zlib` | 76 (72 of them the function `random`), 23, 77, 14 |
| `scripts.led_util`, `scripts.rozklad_tabelka` | 52, 5 |
| `os`, `json`, `copy` | 5, 2, 2 |

No numpy, no threads, sockets, processes, `eval` or `exec` in any of them. All 146 parse as Python 3.12.

| drawing on `ImageDraw` | n / m | on `Image` | n / m |
|---|---|---|---|
| `rectangle` | 68 / 2034 | `paste` | 114 / 2076 |
| `text` | 69 / 1587 | `Image.open` | 58 / 1187 |
| `line` | 30 / 795 | `copy` | 89 / 151 |
| `ellipse` | 28 / 216 | `resize` | 71 / 146 |
| `textbbox` | 23 / 203 | `Image.new` | 72 / 151 |
| `polygon` | 24 / 81 | `load()` for single pixels | 50 / 84 |
| `pieslice` | 14 / 78 | `getbbox` | 11 / 59 |
| `bitmap` | 7 / 56 | `split`, `transpose`, `convert` | 20 / 33, 7 / 11, 7 / 8 |
| `textsize`, `point` | 1 / 3, 1 / 1 | `crop`, `rotate`, `filter`, `point`, `putdata`, `merge`, `frombytes` | 1 each |

`ImageFont.truetype` 89 / 696 (`.ttf` and `.otf` from `./fonts`). Of the base class: `print_center` 44 / 1172,
`print_fixed_with` 23 / 213, `openimage` 73 / 199 (`.png`, `.tga`, `.dds`), `print_left` 25 / 161, `print_right` 21 / 64. The
base class also puts back what Pillow 10 removed (`getsize`, `textsize`, `ANTIALIAS`).

`led_util.render_post`, the glow of LED displays, is called by 50 scripts, 90 times. It is a loop in Python over every
pixel and its neighbours up to 4 away: for a display of 256 x 24, 24,576 pixels of up to 60 or so neighbours each, over a
million steps. This is the slowest thing the screens do; the original's own Lua screens have it as a native `led_post`.

Files written: 13 scripts keep a mileage in `kilometry/<vehicle>_przebieg.txt` beside the script, two (copies of one
another, it seems) append to `termometry.txt`, one keeps a book of the vehicle as JSON in the user's application data.

### The state

`render` gets a flat dictionary of numbers, booleans and texts (UTF-8, or else Windows-1250), made by
`TTrain::GetTrainState` (`vehicle/cab/train.cpp`), `etcsstate.cpp` and `mtable.cpp`; signs get only the timetable, `_id1`,
`_id2` and their parameters. The scripts read 369 different keys by name, and
204 different expressions put a key together (`'train_station' + str(i + 1) + '_name'`). By files:

- basics: `battery` 64, `seconds` 64, `hours` 63, `minutes` 63, `converter` 55, `velocity` 43, `cab` 38, `cabactive` 32,
  `direction` 27, `name` 21, `mainctrl_pos` 18, `light_level` 15, `sanding` 15, `speedctrl` 15, `air_temperature` 9;
- timetable: `trainnumber` 48, `train_stationcount` 45, `train_station<n>_ah` 31, `_name` 31, `_am`, `_dh`, `_dm` 23 each,
  `train_stationindex` 20, `train_stationto` 16, `train_stationfrom` 14;
- the unit: `car_no` 24, `unit_no` 19, `eimp_c<n>_…` (`ms` 22, `conv` 18, `ihv` 17), `eimp_u<n>_pf`, `_pr` 17, `eimp_pn<n>_bp`
  16, `_bc` 15, `brakes_<n>_spring_active` 20, `doors_l_<n>`, `doors_r_<n>` 13, `slip_<n>` 11, `diesel_param_<n>_…` 8;
- `touches`, the points touched since the last refresh: 2;
- parameters of the `.mmd` (`margin1` 42, `margin2` 42, `margin1x` 14, `tex` 11 …) and keys the scripts keep in the
  dictionary for themselves: about 60 names which the C++ never sets.

A missing key is a `KeyError`, which ends the screen: the dictionary has to have **every** key of the original from the
first refresh, also those of vehicles which don't have the device. Some scripts test for `'dummy' in state`, the blank sign.

Two scripts have commands: the base class (none) and one renderer (`lightsset;<front>;<rear>`).

### Recommended: CPython in a process of its own, without rights

The scripts unchanged, in a child process which the game starts and may end at any time.

1. `rsz-pyhost`, a small program which embeds or starts Python with Pillow and the base class. The game sends
   `make(script, folder)` and `render(id, state)`, and gets `width, height, commands` or an error over a pipe; the pixels go
   through shared memory. A refresh sends about a thousand keys, a few tens of kilobytes, five times a second for a screen.
2. No rights: on Windows an AppContainer (no network, no files but those granted) in a job object with limits for memory and
   processes; on Linux user namespaces or Landlock with seccomp. Read only: the game's folder. Written files (the mileage)
   go through a replaced `open` to a folder of the player's, never to the installation.
3. A render over a few seconds: the process is ended and started anew, and that screen stays off. A crash of Pillow or of a
   screen can't take the game along.
4. `led_util.render_post` replaced by a native one with the same result.
5. The game's checks: the size at most 4096 x 4096, the length equal to `width * height * 4`, commands only from a list of
   those a screen may give.

Why not the others:

- **Translation to Lua or Rust, by a program**: 48 thousand lines by many authors, in dynamic Python, with new ones in every add-on. A
  translator has to keep up with all of them, and would still need the drawing of Pillow to the pixel. By hand only the few
  heaviest are worth it, as the Lua screens of the original show.
- **CPython in the game's process**, as now: no protection. Python can't be restricted from inside.
- **An interpreter in Rust with a small `PIL` of our own**: promising later, as 10 drawing calls and some 20 image calls cover all
  146 files, and there would be nothing to escape from. But text has to match FreeType's hinting, `datetime`, `time`, `zlib`,
  `json` and `copy` are needed, and the speed of the pixel loops is not known. Worth a trial once the process works, with its
  pictures to compare with.

Not measured: the time of a render, and whether Pillow starts in an AppContainer. Both should be the first step of the work.

## Speed

In a release build on a busy desktop computer: a call which reaches the simulation (`memcell_read_n`) 2.6 µs, a
protected `string.find` 3.8 µs, an empty turn of a loop 7 ns.

## Missing

- The Python screens (above), and the Lua and WebAssembly screens of the original (`scriptscreen*.cpp`, `wasmprogram.cpp`).
- `goto`, `\x` escapes and other extensions of LuaJIT.
- Saving: neither the globals of the scripts nor the state of a ladder controller can be written to a save.
- Nobody implements `World` yet; the tests have a small one of their own. Loading `lua` lines of a scenery is the work of
  whoever reads sceneries.
- The installation looked at has no Lua script and no ladder program, so the port is checked against the C++ and its documents,
  not against real scripts.
- The Lua library is C with `longjmp`: memory asked for beyond the hard limit in the middle of a Rust call relies on
  mlua's own protection.
