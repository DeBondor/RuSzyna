# xtask

The developer commands of RuSzyna. Nothing to install: cargo builds them on first use.

```sh
cargo xtask doctor               # is everything here to build, and how to install what is not
cargo xtask check                # what a pull request must pass: fmt, licences, clippy, tests
cargo xtask check -p text        # the same for one crate (licences are always looked at everywhere)
cargo xtask test text            # the tests of rsz-text
cargo xtask test text --real     # also those on the installation in RSZ_MASZYNA_DIR
cargo xtask test text -- comment # only the tests with "comment" in the name
cargo xtask check --launcher     # fmt, clippy and tests of the launcher, whose workspace is separate
cargo xtask launcher             # a release build of it
cargo xtask dist                 # the package for players: dist/ruszyna-<version>-<system>-<processor>, .zip, .zip.sha256
cargo xtask version              # the version; `version 0.3.0` sets it in both workspaces and their lock files
cargo xtask version --check      # can it come after the last one: higher, and the formats of saved drives and the network looked at
cargo xtask version --notes      # the text of the release, with what CHANGELOG.md says of the version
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
- `version`: the middle number goes up when something of an older version stops working (a saved drive, playing together) and for larger news, the
  last one for repairs. The number in the repository is always that of the **next** release, so raise it right after one: the launcher looks for
  versions higher than its own, and a build for trying things out would be taken for an old one. `--check` compares the formats of saved drives and of
  the network with those of the last tag `v…`, so it needs the tags (`git fetch --tags`). To release: write `CHANGELOG.md`, look at `version --notes`,
  then *Actions > Release* with `publish`.
- `dist` packs the launcher, the game, the server, `rsz-pyhost`, `rsz-check`, the command line `ruszyna`, the readme for players in
  Polish and English (`tools/package/players`), `LICENSE`, `BUILD.txt` (commit, compiler), `THIRD-PARTY.txt` and `package.json`, the list by which
  the launcher installs and updates. `THIRD-PARTY.txt` has the licences of the libraries of both workspaces, of the letters and the shaders of GPUI,
  and the notices in our own sources which have code of others in them. On Linux there is `install.sh`, on macOS the programs are in
  `RuSzyna.app` (with `Info.plist`, `RuSzyna.icns`, `ruszyna://` links and `.scn`/`.blackbox` file types). On macOS, `--sign <IDENTITY>`
  signs the bundle (`-` for ad-hoc, or a Developer ID with hardened runtime and `--entitlements`), `--dmg` creates `<name>.dmg` and its
  `.sha256`, and `--notarize-profile <PROFILE>` or `--notarize-env` submits and staples via `xcrun notarytool`/`stapler`. `--without-launcher`
  makes a package for a server, `--target-dir` builds elsewhere. On Windows, `--openxr-loader <openxr_loader.dll>` puts the OpenXR loader for
  headsets beside the game, with its licence; Khronos publishes it at <https://github.com/KhronosGroup/OpenXR-SDK/releases>, and `dist` downloads nothing. The same programs give the same zip. The paths of your computer are
  kept out of the Rust code of the programs, and on Windows the runtime of C is linked in.

There is no `tests/` folder here, see the top of `src/main.rs`.

## Missing

- Signing of the programs. Without it Windows and macOS warn of an unknown publisher. The installer is the launcher itself, or `ruszyna program install`.
- Packages for Linux and macOS are made by `.github/workflows/release.yml`; nobody has played them yet.
- `licenses` cannot recognise a ported file that does not mention its origin, nor a file of the game that was renamed
  or put into `fixtures`.
- `dist` for another system than the one it runs on. A Linux package needs a glibc as new as that of the computer it was
  built on.
- The daily build from nothing and the packages for each pull request that the plan wants: left out while the port is under way.
