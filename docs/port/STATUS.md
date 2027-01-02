# The port: where it stands

Whoever goes on with the port begins here. The features and their states are in [PARITY.md](../PARITY.md).

- Branch `port`, on top of `main` at `3412d9b`. All of the planned work is in it since 1 January 2027; `main` waits until its owner says so.
- C++: OLD is `60bdf66ce49793b4746af82fcad9eab832538dce` (22 December, what the port was made from), NEW is
  `a53a87580b146c3d8bf9937955989b8e14308ba9` (29 December). Get each with `git fetch --depth 1 origin <sha>` from
  https://github.com/MaSzyna-EU07/maszyna, outside of this repository.

## Order

| Stage | What | State |
|---|---|---|
| 1 | Signalling and routes, the full Lua interface, a steam locomotive, points of protection and ETCS, far terrain and the planet, power lines, generated trees, the diagnostic channel | done |
| 2 | Everything which was written but not yet in the game, joined in `rsz-app` and `rsz-render` | done |
| 3 | What PARITY calls done, compared with the C++; every difference confirmed and repaired | done |
| 4 | Logic by regions, debug panels, all scenarios of the test mode, headsets, macOS | done; headsets were tried with a stand-in only, macOS as [MACOS.md](../MACOS.md) says |
| 5 | What changed between OLD and NEW, by `docs/behaviour-changes.md`, without the scenery editor | done: all 237 entries looked at, 115 of them to port, 68 were here already, 54 don't concern us |
| 6 | Ray-traced reflections, frame generation, extra windows | done, all off by default |

## Never tried for real

Nobody had what these need. Each has tests, with a stand-in where one was possible.

- A headset and its controllers. The loader of OpenXR (`openxr_loader.dll`) goes into a package only with `xtask dist --openxr-loader <file>`.
- A card of NVIDIA with the SDK for DLSS, a PoKeys55 card, `.ktx2` files, world packages, motion platforms, head trackers.
- A second monitor, and how evenly the pictures of the frame generation come in a real window.
- The timetable and the cab screens on a real phone.
- A steam locomotive from MaSzyna: no installed vehicle has the figures for one.
- More than two people playing together, and a session through a relay of our own between two homes.
- macOS with somebody in front of the screen: full screen, a trackpad, a Retina screen, and the pictures MetalFX makes in motion
  ([MACOS.md](../MACOS.md), section 7). The library of Apple ended the tests of MetalFX four times in forty runs at first and never since; it is off
  unless chosen.
- The Polish texts added since 31 December were read by nobody but their writers.

## Known to fail

- `st43_steel_td_downgrade12_long` of the scenarios of MaSzyna: the train halts 18 m short of where it may, then goes on.
- Two EU04 in multiple pass a signal at danger from 52 and 64 km/h; they did so before.
- In Tomaszewo a chain of the overhead line ends in mid-air near (-105250, -26390); it did before the real parts, too.

## Speed against `main`

Measured without a window, the two games in turn, at High and 1920x1080 on an i7-13700F with a Radeon RX 9070 XT: the middle of three runs, in
milliseconds for a picture. A second measurement at the end, on a busier computer, showed no difference beyond its noise.

| Scenery | Card, `main` | Card, `port` | Processor, `main` | Processor, `port` |
|---|---:|---:|---:|---:|
| td | 1.09 | 1.05 | 0.54 | 0.56 |
| baltyk_skm1 | 2.05 | 2.06 | 0.91 | 0.96 |
| l053_poranek | 2.01 | 2.02 | 0.93 | 1.00 |

What each new effect costs is in the [README](../../README.md#speed). The parts of the overhead line are the one thing on by
default which costs something worth a word: in Tomaszewo about 0.7 ms of the processor for a picture and 350 MB on the card. Without them
(`graphics.line_parts`) it is as fast as `main`.

## To say when this is released

- No drive saved by an older build can be restored: the state of the vehicles has more values in it, and the physics moved on. Saved drives
  are of version 9 now. The game says so.
- All who play together need the same version: that of the network is 6 now.
- Each scenery loads longer once, as its cache is made anew.
- A server lets in only players whose files are the same as its own, unless `session.same_files` is switched off.
