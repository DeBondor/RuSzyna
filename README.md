# RuSzyna

A free railway simulator in Rust. Drive a train, leave the cab and walk through it, and work it together with other players.

[Status](#status) · [Coverage](#coverage) · [Physics](#physics) · [Speed](#speed) · [Cost](#cost) · [Build](#build) · [Plan](docs/PLAN.md)

> [!NOTE]
> Early development. The game opens, loads a scenery, and trains drive in it by their timetables. You can walk around, sit down in a
> cab and drive; a panel names the next thing to do and its key.

RuSzyna's engine is a port of the [MaSzyna](https://github.com/MaSzyna-EU07/maszyna) engine (C++, MPL-2.0). The name, the launcher,
the vehicles and the test line in this repository are its own. It can also play the content of a MaSzyna installation you already
have, which it only reads and never changes. It is an unofficial project, not affiliated with the MaSzyna team.

## Status

| | |
| --- | --- |
| **Works in the game** | Driving with the cab, brakes, couplers and accidents. Computer drivers who keep to signals and timetables. Sounds, cab screens, weather, animals, walking. Playing together with a code, chat and voices. Saving a drive and going back to it. The launcher and the dedicated server. |
| **Written, never tried for real** | Playing over the internet (tried with four games on one computer), DLSS, driving desks and head trackers, Linux. |
| **Missing** | Ray-traced reflections, frame generation, far terrain, Discord status, macOS. VR has only its beginnings. |

## Coverage

![184 of 217 features of MaSzyna are written, 177 of them work in the game. 20 are written in part and 13 are open.](docs/charts/coverage.svg)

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

## Speed

![Reading four sceneries takes 3 to 50 seconds from their files and 0.4 to 3.9 seconds from the cache.](docs/charts/loading.svg)

This is the time to read a scenery, without its models and textures. Ten minutes of traffic, simulated without a picture:

| Scenery | Vehicles | Trains that moved | Distance together | Against real time |
| --- | ---: | ---: | ---: | ---: |
| l053_poranek | 486 | 64 | 296 km | 11 times faster |
| zwierzyniec_sm42 | 103 | 5 | 6.7 km | 45 times faster |

Measured on an i7-13700F while other programs were running.

## Cost

![Estimated cost by area of work, about $3,451 for 10,449 calls and 3.7 billion tokens.](docs/charts/cost.svg)

What the tokens of the AI agents who worked on this would cost at [public prices](https://openrouter.ai/api/v1/models). It is an
estimate from the local logs, not a bill: the work ran on subscriptions. Reading from the prompt cache makes up $646 of it; at the
full price of input it would have been $12,921.

## Build

```sh
git clone https://github.com/DeBondor/RuSzyna
cd RuSzyna
cargo run                               # the game, on our own test line
cd launcher && cargo run --release      # the launcher
```

On Windows you need Rust and the MSVC build tools. `cargo xtask doctor` tells what is missing on your system.

| Folder | What is in it |
| --- | --- |
| [`crates`](crates) | The engine and the game, 34 crates, almost all with a `README.md` of their own |
| [`launcher`](launcher) | The launcher |
| [`content`](content) | Testowo, and the program that makes it |
| [`tools`](tools) | The C++ reference for the comparisons, and the charts on this page |
| [`docs`](docs) | The plan and the list of features |

Rules for contributors are in [AGENTS.md](AGENTS.md).

## Licence

[MPL-2.0](LICENSE). Files ported from MaSzyna name their origin at the top.
