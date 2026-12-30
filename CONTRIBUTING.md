# Contributing

Thank you for wanting to help. You don't have to write code: playing, and telling what went wrong, helps as much.
Issues and pull requests may be in English or Polish. / Zgłoszenia i pull requesty mogą być po polsku.

[Report a fault](#report-a-fault) · [Test](#test) · [Write code](#write-code) · [What may not go in](#what-may-not-go-in) · [Pull requests](#pull-requests)

## Report a fault

[Open an issue](https://github.com/DeBondor/RuSzyna/issues/new/choose). Three things help most:

1. **The scenery and the vehicle**, and what you did just before.
2. **Whether the original MaSzyna does it right.** RuSzyna is a port, so a difference between the two is nearly always a fault of ours.
3. **The report of the launcher:** *Help > Report for whoever helps > Copy*. It leaves out your name and folders, and is sent nowhere by itself.

Look first whether [somebody has reported it already](https://github.com/DeBondor/RuSzyna/issues), and use one issue for one fault.

## Test

Some of it nobody has ever tried, above all Linux, macOS and sessions of more than two players. The issues marked
[help wanted](https://github.com/DeBondor/RuSzyna/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22) say what is needed. "It works" is a
result too.

## Write code

You need [rustup](https://rustup.rs), which fetches the right Rust by itself, and on Windows the MSVC build tools. An installed MaSzyna is
needed to play.

```sh
git clone https://github.com/DeBondor/RuSzyna
cd RuSzyna
cargo xtask doctor                               # what is missing on your system
cargo run -- --game <MaSzyna> --scenery td.scn   # the game
cargo xtask check -p track                       # format, licences, clippy and tests of the crate rsz-track
cargo xtask check --launcher                     # the same for the launcher, a workspace of its own
```

- **Where things are:** each folder in [`crates`](crates) is one part of the engine, almost all with a `README.md` which says what it does and
  what is missing. [docs/PARITY.md](docs/PARITY.md) lists the features and the crate each belongs to.
- **How we write:** the parts "Sources and licences", "Code" and "Tests" of [AGENTS.md](AGENTS.md) hold for everybody. The part "Working together", with its folders on `D:`, is
  only for the agents on the owner's computer.
- **The C++ to compare with** is [MaSzyna-EU07/maszyna](https://github.com/MaSzyna-EU07/maszyna).
- **Tests which fail for everybody:** many tests drive on Testowo, a small world which isn't in the repository. They fail without it, on
  your computer and in the checks of a pull request. Say in the pull request which tests failed; those that did before your change don't count against it.

Before something large, open an issue, so that two people don't write the same thing.

## What may not go in

- **Nothing from a MaSzyna installation:** no models, textures, sounds, sceneries or vehicle files, nor pieces of them in tests. We have no
  right to pass them on.
- **No code under a licence which doesn't fit** [MPL-2.0](LICENSE), above all nothing from openOMSI, which is AGPL-3.0.
- **No logos or liveries of real carriers** in anything we make ourselves.

What you send in is published under MPL-2.0. A file with logic from the C++ of MaSzyna names its origin at the top, as [AGENTS.md](AGENTS.md) shows.

## Pull requests

1. Fork the repository and make a branch from `main`.
2. Keep to one matter. A repair comes with a test which fails without it.
3. Write commit messages in English, short and in the imperative: `Feed every part of a line which names a power source`.
4. Say what you ran and what you didn't check. An honest "not tried on Linux" is worth more than silence.

Be kind to each other. We are here because we like trains.
