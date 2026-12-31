# The port: where it stands

Whoever goes on with the port begins here. The features and their states are in [PARITY.md](../PARITY.md).

- Branch `port`, on top of `main` at `3412d9b` since 31 December 2026. It is pushed as parts of it are finished; `main` waits until the whole is ready.
- C++: OLD is `60bdf66ce49793b4746af82fcad9eab832538dce` (22 December, what the port was made from), NEW is
  `a53a87580b146c3d8bf9937955989b8e14308ba9` (29 December). Get each with `git fetch --depth 1 origin <sha>` from
  https://github.com/MaSzyna-EU07/maszyna, outside of this repository.

## Order

| Stage | What | State |
|---|---|---|
| 1 | Signalling and routes, the full Lua interface, a steam locomotive, points of protection and ETCS, far terrain and the planet, power lines, generated trees, the diagnostic channel | under way |
| 2 | Everything which is written but not yet in the game, joined in `rsz-app` and `rsz-render` | begun with the trees and the diagnostic channel |
| 3 | What PARITY calls done, compared with the C++; every difference confirmed and repaired | compared, repairs not begun |
| 4 | Logic by regions, debug panels, all scenarios of the test mode, headsets, macOS | not begun |
| 5 | What changed between OLD and NEW, by `docs/behaviour-changes.md`, without the scenery editor | not begun |
| 6 | The open rows of PARITY which are left: ray-traced reflections, frame generation, extra windows | not begun |
