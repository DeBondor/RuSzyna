# xtask

The developer commands of RuSzyna. Nothing to install: cargo builds them on first use.

```sh
cargo xtask doctor               # is everything here to build, and how to install what is not
cargo xtask check                # what a pull request must pass: fmt, licences, clippy, tests
cargo xtask check -p text        # the same for one crate (licences are always looked at everywhere)
cargo xtask test text            # the tests of rsz-text
cargo xtask test text --real     # also those on the installation in RSZ_MASZYNA_DIR
cargo xtask test text -- comment # only the tests with "comment" in the name
cargo xtask dist                 # the programs for players: dist/ruszyna-<version>-<system>-<processor>, .zip, .zip.sha256
cargo xtask licenses             # headers of the files, and no files of the game
cargo xtask new-addon et22 --author "Jan" --with dynamic,sounds
```

`cargo xtask` is an alias from `.cargo/config.toml`; without it, write `cargo run -p xtask --` in its place.
Every command ends with 0 only when all is well.

## Before the first build

Cargo needs a linker to build anything, the doctor too. If the first command ends with ``linker `link.exe` not found``
or ``linker `cc` not found``:

- Windows: `winget install Microsoft.VisualStudio.2022.BuildTools --override "--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"`
- Debian, Ubuntu: `sudo apt install build-essential pkg-config libasound2-dev libudev-dev`
- Fedora: `sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel systemd-devel`
- Arch: `sudo pacman -S --needed base-devel alsa-lib systemd-libs`

Then open a new terminal and run the doctor.

## What the commands decide

- `check` runs every step even when an earlier one failed, and ends with a table. CI runs the same command.
- `licenses` fails when a source file lacks its SPDX line, when a "Ported from MaSzyna" line has another form or place
  than AGENTS.md gives, or names no file, and when a `.e3d .dds .t3d .scm .fiz .mmd` file lies outside of a folder named
  `fixtures` or `content`. With `RSZ_CPP_DIR` set it also looks up the named files in the C++. A file which mentions a C++
  file but has no such line gets a note: only a person can tell a port from a mention.
- `dist` adds `LICENSE`, `README.md`, `BUILD.txt` (commit, compiler) and `THIRD-PARTY.txt` with the licences of the
  libraries. The same programs give the same zip. The paths of your computer are
  kept out of the Rust code of the programs, and with Visual Studio the C runtime is linked in.

There is no `tests/` folder here, see the top of `src/main.rs`.

## Missing

- `cargo xtask launcher` from the plan: the launcher does not exist yet.
- Installers, signing of the programs, and packages for macOS.
- `licenses` cannot recognise a ported file that does not mention its origin, nor a file of the game that was renamed
  or put into `fixtures`.
- A full `dist` of the real programs has not been run yet, only one of a small test workspace.
- `dist` for another system than the one it runs on. A Linux package needs a glibc as new as that of the computer it was
  built on.
- The daily build from nothing and the packages for each pull request that the plan wants: left out while minutes cost.
