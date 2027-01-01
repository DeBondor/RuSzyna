# What goes into the packages for players

`cargo xtask dist` takes these files. It is described in [`xtask/README.md`](../../xtask/README.md).

| | |
|---|---|
| `players/` | the readme in Polish and in English; `{version}` and the names of the programs are filled in |
| `linux/install.sh` | installs an unpacked package for one user, by `ruszyna program install` |
| `linux/ruszyna.desktop` | for packages of distributions; the launcher writes one of its own |
| `windows/openxr_loader-LICENSE.txt` | the licences of the OpenXR loader, for `THIRD-PARTY.txt` when `dist` gets one with `--openxr-loader` |
| `macos/Info.plist` | of `RuSzyna.app`, with the `ruszyna://` links and `.scn`/`.blackbox` file types |
| `macos/entitlements.plist` | hardened runtime entitlements for Developer ID signing and notarisation (microphone access) |
| `macos/dmg.sh` | signs the bundle, makes a `.dmg` image, and optionally notarises and staples it on a Mac |
| `macos/install_gog.py` | unpacks a GOG offline installer (`setup_maszyna_*.exe`) with `innoextract` on macOS |
| `release.md` | the text of a release on GitHub, which `.github/workflows/release.yml` makes |

The icons are drawn from the logo of the launcher: `cargo run -p rsz-launcher-tools --bin icon` in `launcher`.

Nothing for Linux and macOS was tried yet: the scripts were only read by a shell for their syntax, and the property list by a parser.
