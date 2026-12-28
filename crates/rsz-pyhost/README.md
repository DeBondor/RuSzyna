# rsz-pyhost

The Python screens of cabs, the signs with the destination and the `make:` textures. The scripts are those of the original and come
from strangers, so they run in a process of their own which has no rights: the program `rsz-pyhost`, with the CPython 3.14 and
Pillow of the player's own installation of MaSzyna, loaded while running (our build needs no Python). The library is the side of
the game.

```rust
let screens = Screens::new(Settings::new(installation, cache), Arc::new(vfs), KeptFiles::in_folder(user));
let id = screens.add(ScreenRequest { script, parameters, owner, refresh, priority });

// in every frame; none of these waits for a script, a process or a disk
for id in screens.due(now) { screens.submit(id, Arc::clone(&values), now); }
for (id, picture) in screens.take_pictures() { picture.copy_into(staging, stride); }
screens.touch(id, [0.4, 0.7]);
for command in screens.take_commands() { /* only those a screen may give */ }
```

The documentation of the crate has the whole example. Dropping `Screens` ends the processes.

| | |
|---|---|
| `Screens`, `Settings`, `Limits` | starts and watches the processes, spreads the screens among them, draws the most important first |
| `ScreenState`, `Cause`, `Darkness` | why a screen is dark: a key and a sentence in Polish and English, and the detail for the log |
| `state::CabState` | what the simulation fills in; `values()` makes the names the scripts know (all that `train.cpp` sets: a test compares them with the C++ sources) |
| `signs` | `destination_texture` names the texture of a sign, `MadeTexture` takes such a name apart, `shows_destination` says if it is lit |
| `Content` | where the scripts read from; done for `rsz_vfs::Vfs`, so add-ons count |
| `KeptFiles` | what scripts write (`kilometry/…_przebieg.txt`): text files only, 64 KiB each, in the folder of the player, never in the game |
| `led::post` | the glow of the diodes in Rust |

- **Pictures** have the top row first, 4 bytes a pixel (RGBA, alpha not multiplied in), up to 4096 on a side. They lie in memory
  shared with the process, and the game copies them once, to where it wants them. Copy and drop: a process has 512 MiB for them.
- **All the screens of one vehicle** (`owner`) are drawn in one process, one after another. Scripts of a cab use functions of each
  other, which in the original works because they all share one place.
- **The first picture** of many screens has to be one without voltage: only there they begin to keep what the buttons were like. A cab
  somebody comes into while the train is under way has voltage, so a screen which fails for want of such a thing is shown one without first.
- **Files**: a script opens what it likes with `open`, `os.path`, `Image.open`, `ImageFont.truetype` or `import`, and each time the
  process asks the game, which looks into the content and nowhere else. `__pycache__` is never written.
- **`led_util.render_post`** is replaced while the module is loaded, after a trial picture has shown that ours gives the same
  bytes. A changed one stays as it is.
- **Losses**: a process which hangs (4 s for a picture, 20 s for the first), crashes or eats its memory is ended and started again. Those
  seconds are of work: one which gets no processor on a busy computer has up to five times as long.
  A screen which causes a loss twice is off, one which was only too slow for five minutes; more than five losses in ten minutes, and the
  process is given up, and begun anew after 30 s, then after twice as long each time, up to ten minutes. `Screens::retry` tries at once.

## The sandbox

On Windows (tried on Windows 11, build 26200, only; what it calls is there since Windows 10):

- a less privileged AppContainer without capabilities: no network, no registry, no other processes, nothing of the player's;
- a restricted token on top, to which one folder is granted: a copy of the interpreter (36 MB, made once, in `Settings::cache`,
  since rights can't be given to the installation without writing to it);
- a job: one process, 768 MiB, processor time and share, no clipboard, no desktop, ended with the game;
- policies: no child processes, no code made while running, no libraries from the network.

The game asks Windows whether the process is confined before it runs, and the process tries two forbidden files before it reads
the first script. If anything of that fails, no script runs and the screens are dark with the reason.
Tested with scripts which try to read a file of the player, list folders, write, connect, listen, start programs, open the
game's process, the registry and pipes, crash, hang and eat memory (`tests/sandbox.rs`, `tests/native.rs`).

What it doesn't take away: the calls of the kernel for windows (`win32k`), because Pillow is linked with `user32`; the clock; and
that a script can say wrong things on its screen and give commands to the train, which the game has to choose from.

On Linux (`src/sys/linux`): landlock and seccomp with a list of allowed calls, limits, no share of the processor. seccomp also looks at
the flags a file is opened with: before Linux 6.2 landlock lets a process empty files it may neither read nor write.
**It has never run.** There was no Linux and no compiler for it; it was only checked against the types of `libc`, and the program
for seccomp was tested on Windows with an interpreter of its own. Elsewhere the screens are dark.

## Numbers

The real installation, release build, 6 processes at once on a computer with other work:

| | screens of cabs | signs |
|---|---|---|
| `.mmd` files naming one | 528 of 1476 (236 themselves, the others through an include) | 497 (212) |
| different ones, by script and parameters | 112 | 70 |
| draw | 111 | 70 |
| a picture, half of them within | 13 to 35 ms | 4 ms |
| 95 % within | 92 to 339 ms | 12 ms |
| the first picture, half within | 57 to 138 ms | 15 ms |
| most memory of a process | 245 MiB | 27 MiB |

- The one which never draws: `scripts/radiotelefon_gsmr` in `e186_v2/f140ms.mmd.inc`, named without the parameter it needs.
- Many draw in one kind of train only, and fail in others, as in the original: `en63_renderer` (15), `web_renderer` and `skm_renderer` need
  more cars with motors, `sod_en57` and `sod_en71` units of three. `rg_sti4` fails when the train goes to a station with a short
  name, `en63_renderer` when its first picture comes with the battery on and more than 20 s past the minute.
- `render_post` of a sign of 128 x 16 diodes: 106 ms, now 0.2 ms; of 255 x 127: 1.8 s, now 0.9 ms.
- A process is ready about 0.15 s after its start. The longest frame in which the game called everything: 1.6 ms.

`cargo test --release -p rsz-pyhost --test installation -- --ignored --nocapture --test-threads 1` measures it again on
`RSZ_MASZYNA_DIR` in about a minute and a half. `RSZ_PICTURES=<folder>` keeps the pictures, `RSZ_TIMES=60` draws each so often.

## Missing

- Linux: see above. There is also no Python 3.14 for it in the installation at hand (2.7 in a zip), so where it lies is a guess.
- Screens in Lua and WebAssembly are `rsz-script`'s.
- `scripts/mcp_probe.py` and `mcp_bridge.py` can't work: they need sockets and threads.
- Random numbers of the system: `os.urandom` and `secrets` fail in the sandbox. `random` works.
- Fonts of Windows which the game doesn't have: the process can't read them. None of the screens above fails for that.
- The name `file_on_disk` of the original's base class, which no script uses: files are found in any case anyway.
- Which commands a screen may give isn't decided here but in `displays::commands` of `rsz-app`.
