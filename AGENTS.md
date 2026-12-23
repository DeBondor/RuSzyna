# RuSzyna: rules for everybody who works here

RuSzyna is a free railway simulator in Rust. Its engine is a port of the MaSzyna engine (C++, MPL-2.0) and it plays on
the content of a MaSzyna installation the player already has. It has its own name, look, launcher, people and sounds.
Read `docs/PLAN.md` for what it is to become, and the documentation at the top of `crates/rsz-core/src/lib.rs` for units
and frames.

## Moved work: read this before anything else

On 23 December 2026 at 03:55 the work that had not begun yet was moved to a second session. If your task is **to write `rsz-cab`**, **to compare
the whole of `rsz-physics` with the C++ once its parts are written**, or **one of the effects of `rsz-render`** (clean picture, upscaling, clouds
and fog, particles, grass and terrain, snow and water, lamps and windscreen, or joining them), and your task does not say that you work in
the second session, then somebody else does it already: read nothing more, change nothing, and report at once that it was moved.
Everybody else carries on.

## Interrupted work: read this first

On 23 December 2026 at 03:20 all agents were cut off. If `D:/ruszyna-target/handover/` has a file with the name of your task, somebody
worked on exactly your task for one or two hours and most of it is done. Read that file first, all of it, then `git log` and the files
you own. **Go on from there; do not start again and do not read again what the summary already tells.** Compile, run the tests, compare
with your task, finish what is missing, and report on the whole of the work, not only on your part of it.

## Sources and licences

- The C++ to port from is in `$RSZ_CPP_DIR` (`D:\maszyna-rust-plan\research\maszyna-staging`), **read only**. Paths in this
  repository's comments are relative to it.
- A file whose logic comes from the C++ starts with:
  ```rust
  // SPDX-License-Identifier: MPL-2.0
  // Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp
  ```
  Any other file has only the SPDX line.
- **Never open, read or copy openOMSI** (`research\openomsi`, `D:\openOMSI`). It is AGPL-3.0.
- The game installation is in `$RSZ_MASZYNA_DIR`, **read only**: never write, rename or delete there.
- **Nothing from the installation goes into the repository**: no models, textures, sounds, sceneries, vehicle definitions, nor
  pieces of them in tests. Tests use small files written for RuSzyna. A test on the real installation reads
  `RSZ_MASZYNA_DIR`, is marked `#[ignore = "needs a MaSzyna installation"]` and passes when the variable is missing.
- The launcher's window is made with GPUI, not Tauri (decided by the owner on 23 December 2026).
- No logos, names or liveries of real carriers, and no characters of other games, in anything we make ourselves.

## Code

- Rust 1.100, edition 2024, `cargo fmt`, no clippy warnings. `unsafe` is denied; a crate which cannot do without it says why.
- Simulation code (everything a server and its clients must agree on) calls `rsz_core::math` for `pow`, `exp`, `ln`, `sin`
  and the like, never the methods of `f64`: those differ between systems and, on Windows, even between threads.
- No global state, no singletons, no `static mut`, no hidden I/O in simulation crates.
- Port the behaviour, not the shape: enums and small structs instead of integers and god objects, `Result` instead of
  silent defaults, `Option` instead of null. Keep the numbers and the order of calculations of the physics exactly, since they are
  compared with the C++. A bug of the original which content may rely on is kept, with a comment.
- Anything read from a file or the network is hostile: no panics, no unchecked indexing, no allocation by an unchecked
  count, a limit on depth and size. A fault is an error or a warning which says the file, the line and what was expected.
- Doc comment on every public item, one sentence where one is enough. Comments say why. Code and comments in English. Texts for
  the player go through translation keys, Polish and English both present.
- Files up to about 800 lines. No `todo!()`, `unimplemented!()` or stubs that pretend to work: what is missing is absent and listed in
  the crate's `README.md` under "Missing".

## Tests

- Every piece of logic has unit tests; a test must fail when the code is broken. Port the cases of the C++ tests
  (`tests/unit/test_*.cpp`) which cover what you port, with their numbers and tolerances.
- Parsers have a `proptest` which feeds them garbage.
- A test run of one crate stays under a minute. Longer ones are `#[ignore]`d.

## Working together

- You own the directory you were given and nothing else. Need a change elsewhere? Say so exactly in your report.
- Exception: you may add a dependency to your own `Cargo.toml`. Prefer pure Rust and few dependencies; prefer the versions in
  `[workspace.dependencies]`.
- **No git commands that change anything**: no commit, add, stash, checkout, reset. The lead commits.
- Commit messages are in English, short and in the imperative, and name no AI as author or co-author. The same goes for pull
  requests and issues.
- Building: `source /d/ruszyna-toolchain/env.sh`, then always with your own target folder:
  `cargo test -p <crate> --target-dir /d/ruszyna-target/<crate>`. Never run a build of the whole workspace. Keep
  `CARGO_BUILD_JOBS` as the script sets it: others are building too, and the machine has little free memory.
- What the authors of finished crates ask of others is in `D:/ruszyna-target/handover/needed.md`. Search it for the name of your crate before you
  design and again before you finish, above all if you join crates (`rsz-sim`, `rsz-app`, `rsz-server`, `rsz-vehicle`).
- **Memory is short** (32 GB for everybody, and the owner's own programs come first). A test or tool stays under 4 GB; large sceneries
  run one after another, never several at once, and are dropped before the next. A guard stops programs under `D:\ruszyna-target` that
  take more than 12 GB, or the largest one when memory runs out: if your program vanished, read `D:/ruszyna-target/memory-guard.log`,
  and make it need less instead of starting it again.
- Report faithfully: what is done, what was run with which result, what is missing, what you are unsure of. No claim without a run.
