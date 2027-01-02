# RuSzyna

A free railway simulator in Rust. Drive a train, leave the cab and walk through it, and work it together with other players.

[Status](#status) · [Coverage](#coverage) · [Physics](#physics) · [Checks](#checks) · [Speed](#speed) · [Cost](#cost) · [Build](#build) · [Contribute](CONTRIBUTING.md) · [Changes](CHANGELOG.md) · [Plan](docs/PLAN.md)

> [!NOTE]
> Early development. Packages for Windows, Linux and macOS are under [Releases](https://github.com/DeBondor/RuSzyna/releases); you also
> need an installed MaSzyna. You can start a scenario from the launcher, walk around, sit down in a cab and drive
> while the other trains keep their timetables. One line on the screen names the next thing to do, and its control is marked.

RuSzyna's engine is a port of the [MaSzyna](https://github.com/MaSzyna-EU07/maszyna) engine (C++, MPL-2.0). The name and the launcher
are its own. It plays the content of a MaSzyna installation you already have, which it only reads and never
changes. It is an unofficial project, not affiliated with the MaSzyna team.

## Status

| | |
| --- | --- |
| **Works in the game** | Driving with the cab, brakes, couplers and accidents, also with road vehicles. Computer drivers who keep to signals and timetables. Sounds, cab screens, weather, snow that lies on the track until a train clears it, animals, walking. Playing together with a code or from Discord, chat and voices; one of the players can be the conductor, who works the doors and gives the signal to go. Where a router lets nobody in, a [relay](docs/RELAY.md) carries the session. The wipers in the models work, also those which stand still in MaSzyna. Saving a drive and going back to it. A debug window shows the inside of vehicles, drivers, events and the weather. On the map an instructor sets routes and works single lamps, end signals and couplers. Sceneries may use the whole Lua interface. Lessons teach driving step by step. Switched on in the settings: hills to the horizon and a round planet, real weather at the train, generated trees, reflections by ray tracing, a picture between every two drawn ones, and screens, panels and side views on other monitors. Friends in Discord see what is driven, and where to, and Steam counts the time as time in MaSzyna. The launcher and the dedicated server. |
| **Written, never tried for real** | Headsets and their controllers (tried with a stand-in only), a second monitor, playing over a network with more than two players (two have played together, and four games on one computer), a session through the relay of our own between two homes, joining somebody through Discord, the timetable and cab screens on a real phone, DLSS, driving desks, motion platforms and head trackers, Linux. On [macOS](docs/MACOS.md) the game runs and draws on a Mac mini with an M4, but nobody has driven a train there yet. A steam locomotive drives, smokes and sounds, but no vehicle of MaSzyna has the figures for one. |
| **Missing** | Ray-traced shadows and light of the surroundings, which MaSzyna hasn't either; its scenery editor, left out on purpose. |
| **Known faults** | A train longer than the siding it begins on derails at once; the launcher warns of it. Drives saved by an older version don't open. Two EU04 in multiple pass a signal at danger from 52 and 64 km/h. In one scenario of MaSzyna's own tests a goods train halts 18 m short of where it may. |

## Coverage

![216 of 219 features of MaSzyna are written, 213 of them work in the game. 3 are written in part and none is open.](docs/charts/coverage.svg)

Counted from [docs/PARITY.md](docs/PARITY.md), which lists every feature of MaSzyna's development version. "Written" means that the
code is there with tests, not that you can play it. 11 more features are left out on purpose.

## Physics

![221,121,870 of 221,128,813 values in 94 scenarios are the same to the last bit as in the C++.](docs/charts/physics.svg)

Both programs, the original C++ and the port, drive the same trains step by step, and the results are compared bit by bit. In the
random runs somebody works all the switches at random. Most of the differences that remain come from random draws and invalid
numbers in the original.

This comparison uses the math functions of the C library. The game has its own, so that all computers in a session agree. With those,
and leaving out what random draws decide, 89 of the 94 scenarios stay within 2.3 · 10⁻¹¹ of the largest value in a column, and the
other five within 4.3 · 10⁻⁷.

## Checks

| What is checked | Result |
| --- | --- |
| Automatic tests | Over 7,200 run on 2 January 2027, those of the launcher among them, and all passed. 673 more need an installation of MaSzyna or take long, and are run by hand |
| The scenarios with which MaSzyna tests itself | 154 of the 158 of 22 December 2026 pass, and 2 of the other 4 are marked there as expected to fail. Of 86 which came after, 63 pass |
| Every kind of cab in an installation, 190 of them | Each moving part is moved and the drawn picture compared: 13,613 of 13,786 change it. The mouse moves 6,740 controls |

The pictures are compared because a lever can move in the simulation and still stand on the screen. The search for such faults found 68
vehicles whose wipers never moved, pressure gauges at a tenth of their value and a cab nobody could see out of. They are repaired.

## Speed

![Reading four sceneries takes 3 to 41 seconds from their files and 0.3 to 2.3 seconds from the cache.](docs/charts/loading.svg)

This is the time to read a scenery, without its models and textures. Ten minutes of traffic, simulated without a picture:

| Scenery | Vehicles | Trains that moved | Distance together | Against real time |
| --- | ---: | ---: | ---: | ---: |
| l053_poranek | 486 | 64 | 296 km | 16 times faster |
| zwierzyniec_sm42 | 103 | 5 | 6.7 km | 72 times faster |

Frames a second in a window, where the player begins, beside MaSzyna as of 20 December 2026 in the same place on the same summer day:

| Scenery | RuSzyna | MaSzyna, shadows of 2048 | MaSzyna, shadows of 8192 | RuSzyna: until one can play |
| --- | ---: | ---: | ---: | ---: |
| td | 740 | 493 | 384 | 2.2 s |
| l053_poranek | 400 | 316 | 265 | 4.0 s |
| baltyk_skm1 | 397 | 331 | 285 | 3.6 s |

All at 1920x1080 with eight samples a pixel, without VSync and without sound; ours at the quality High. The two games don't have the same settings.
Shadows are aligned in the first column of MaSzyna: its maps have a side of 2048 texels there, as ours have at High, and textures are filtered
eightfold in both. The second one is MaSzyna with maps of 8192 and sixteenfold filtering. Middle ones of three runs, taken in turn on 30 December 2026
with an i7-13700F and a Radeon RX 9070 XT, with no other work on the computer. The two pictures are close but not the same, so a few frames
more or less mean nothing. How the renderer got there is in its [README](crates/rsz-render/README.md).

Most of what came since costs nothing unless it is switched on. At l053_poranek, where a picture of 1920x1080 at High takes the card 2.0 ms and the
processor 1.0 ms, each of these adds, in milliseconds (one run each, so
the last digit means little):

| Switched on | Card | Processor |
| --- | ---: | ---: |
| Reflections by ray tracing | 0.29 | 0.39 |
| Grass wherever the ground is green | 0.18 | 0.16 |
| Dust on the overhead line | 0.10 | 0.09 |
| A round planet | 0.10 | 0.12 |
| Hills to the horizon | 0.08 | 0.05 |

Generated trees in place of flat ones cost the most: in a forest the card needed 9.1 ms instead of 1.9. The detailed overhead line is on from the
start. In Tomaszewo, which is full of it, it takes some 0.7 ms of the processor and 350 MB of the card, and can be switched off.

## Cost

![Estimated cost by area of work, about $4,829 for 16,396 calls and 6.0 billion tokens.](docs/charts/cost.svg)

What the tokens of the Claude agents who worked on this would cost at [public prices](https://openrouter.ai/api/v1/models). It is an
estimate from the local logs from 22 to 30 December 2026, not a bill: the work ran on subscriptions. What Gemini did isn't counted, and
neither is the work since 31 December, of which there are no such logs. Reading from the prompt cache makes up $1,062 of it; at the full
price of input that alone would have been $21,247.

## Build

```sh
git clone https://github.com/DeBondor/RuSzyna
cd RuSzyna
cargo run -- --game <MaSzyna> --scenery td.scn   # the game
cd launcher && cargo run --release      # the launcher
```

The line most tests drive on, `content/testowo`, isn't in the repository: without it those tests fail. On Windows you need Rust and the
MSVC build tools. `cargo xtask doctor` tells what is missing on your system.

| Folder | What is in it |
| --- | --- |
| [`crates`](crates) | The engine and the game, 40 crates, almost all with a `README.md` of their own |
| [`launcher`](launcher) | The launcher |
| [`content`](content) | What the game tells Discord, and a line for tests |
| [`tools`](tools) | The C++ reference for the comparisons, and the charts on this page |
| [`docs`](docs) | The plan and the list of features |

## Help

[Report a fault or an idea](https://github.com/DeBondor/RuSzyna/issues/new/choose), in English or Polish. How to test, build and send in code
is in [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence

[MPL-2.0](LICENSE). Files ported from MaSzyna name their origin at the top.
