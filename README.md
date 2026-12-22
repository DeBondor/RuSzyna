# RuSzyna

A free railway simulator in Rust: drive, walk about and work a train together with friends.

**Early development. There is no playable version yet.**

RuSzyna's engine is a port of the [MaSzyna](https://github.com/MaSzyna-EU07/maszyna) engine (MPL-2.0). It contains no game
content: it reads the installation of MaSzyna you already have and never changes it. It is an unofficial project, not
affiliated with the MaSzyna team.

- The plan: [docs/PLAN.md](docs/PLAN.md) (in Polish)
- Rules for contributors and agents: [AGENTS.md](AGENTS.md)

## Building

```sh
git clone https://github.com/DeBondor/RuSzyna
cd RuSzyna
cargo run
```

Rust is the only requirement on Windows with the MSVC build tools; `cargo xtask doctor` tells what else a system needs.

## Licence

[MPL-2.0](LICENSE). Files ported from MaSzyna name their origin at the top.
