# The port: where it stands

Whoever goes on with the port begins here. The features and their states are in [PARITY.md](../PARITY.md).

- Branch `port`, on top of `main` at `3412d9b` since 31 December 2026. It is pushed as parts of it are finished; `main` waits until the whole is ready.
- C++: OLD is `60bdf66ce49793b4746af82fcad9eab832538dce` (22 December, what the port was made from), NEW is
  `a53a87580b146c3d8bf9937955989b8e14308ba9` (29 December). Get each with `git fetch --depth 1 origin <sha>` from
  https://github.com/MaSzyna-EU07/maszyna, outside of this repository.

## Order

| Stage | What | State |
|---|---|---|
| 1 | Signalling and routes, the full Lua interface, a steam locomotive, points of protection and ETCS, far terrain and the planet, power lines, generated trees, the diagnostic channel | the crates are done and here; still to join in the game: far terrain, the planet, what one sees and hears of a steam locomotive |
| 2 | Everything which is written but not yet in the game, joined in `rsz-app` and `rsz-render` | in the game: routes and the tools of an instructor on the map, generated trees, the diagnostic channel, the debug window; under way: what stands along the line, the weather of now at the train, sound details |
| 3 | What PARITY calls done, compared with the C++; every difference confirmed and repaired | compared; repaired: sound, profiles of tracks and roads, network, cab and computer drivers, world and weather, camera and keys; under way: light and materials; open: nature, settings |
| 4 | Logic by regions, debug panels, all scenarios of the test mode, headsets, macOS | headsets (`rsz-xr`) and macOS are written and were never tried on the real thing; the debug window is in the game; scenarios under way; regions not begun |
| 5 | What changed between OLD and NEW, by `docs/behaviour-changes.md`, without the scenery editor | all 237 entries looked at: 115 to port, 68 were here already, 54 don't concern us; tracks, roads, the overhead line, physics, drivers, sceneries and sounds are here; under way: what the picture and the windows need, a few keys of vehicles |
| 6 | The open rows of PARITY which are left: ray-traced reflections, frame generation, extra windows | in the game: ray-traced reflections; the rest not begun |

## Not in the game yet, though its crate can do it

- A steam locomotive: its sounds, the colour of the smoke, moving rods, the glow of the fire, default keys. No installed vehicle has the figures for one.
- Drawing of the terrain to the horizon and of the round planet; dust and snow on wires and poles; lamps of whole power lines; the springs, variants and levels of EU07M models.

- Headsets: the game doesn't ask for one, and `rsz-render` lacks what `crates/rsz-xr/README.md` names.
- The weather of now at the train, jumps of the clock, and the body of a player who changes the cab by a key.

## Known to fail

- The handcar `dr2` of the installation doesn't move since trains are handed over as in the original; MaSzyna has the same fault. Being repaired.
- `st43_steel_td_downgrade12_long` of the scenarios of MaSzyna: the train halts 18 m short of where it may, then goes on.
- Two EU04 in multiple pass a signal at danger from 52 and 64 km/h; they did so before.

## Open before this may go to `main`

- The frame times of the new graphics were not compared with `main`. Generated trees are off by default for the flat trees of old sceneries; switched on in a
  forest they took the card from about 2 to 9 ms in a first rough run.

## To say when this is released

- No drive saved by an older build can be restored: the state of the vehicles has more values in it, and the physics moved on. The game says so.
- All who play together need the same version: that of the network is 5 now.
- Each scenery loads longer once, as its cache is made anew.
- A server lets in only players whose files are the same as its own, unless `session.same_files` is switched off.
