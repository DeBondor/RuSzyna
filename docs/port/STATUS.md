# The port: where it stands

Whoever goes on with the port begins here. The features and their states are in [PARITY.md](../PARITY.md).

- Branch `port`, on top of `main` at `3412d9b` since 31 December 2026. It is pushed as parts of it are finished; `main` waits until the whole is ready.
- C++: OLD is `60bdf66ce49793b4746af82fcad9eab832538dce` (22 December, what the port was made from), NEW is
  `a53a87580b146c3d8bf9937955989b8e14308ba9` (29 December). Get each with `git fetch --depth 1 origin <sha>` from
  https://github.com/MaSzyna-EU07/maszyna, outside of this repository.

## Order

| Stage | What | State |
|---|---|---|
| 1 | Signalling and routes, the full Lua interface, a steam locomotive, points of protection and ETCS, far terrain and the planet, power lines, generated trees, the diagnostic channel | the crates are done and here; the trees and the diagnostic channel are being joined in the game |
| 2 | Everything which is written but not yet in the game, joined in `rsz-app` and `rsz-render` | begun with the trees, the diagnostic channel, and routes on the map |
| 3 | What PARITY calls done, compared with the C++; every difference confirmed and repaired | compared; repairs begun with the sound, the profiles of tracks and roads, the network, the cab and the computer drivers |
| 4 | Logic by regions, debug panels, all scenarios of the test mode, headsets, macOS | not begun |
| 5 | What changed between OLD and NEW, by `docs/behaviour-changes.md`, without the scenery editor | not begun |
| 6 | The open rows of PARITY which are left: ray-traced reflections, frame generation, extra windows | not begun |

## Not in the game yet, though its crate can do it

- A steam locomotive: its sounds, the colour of the smoke, moving rods, the glow of the fire, default keys. No installed vehicle has the figures for one.
- Drawing of the terrain to the horizon and of the round planet; dust and snow on wires and poles; lamps of whole power lines; the springs, variants and levels of EU07M models.

## Known to fail

- `crates/rsz-sim/tests/smooth.rs`, `trains_of_others_go_evenly_on_a_bad_line`: on a bad line a guest sees trains jerk a little more than allowed. `main` fails it as well, for about
  half of the chances of the line which were tried. Being worked on.

## To say when this is released

- A saved drive of a scenery WITH Lua scripts, saved by an older build, can't be restored. All others can.
