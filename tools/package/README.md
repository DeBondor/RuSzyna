# What goes into the packages for players

`cargo xtask dist` takes these files. It is described in [`xtask/README.md`](../../xtask/README.md).

| | |
|---|---|
| `players/` | the readme in Polish and in English; `{version}` and the names of the programs are filled in |
| `linux/install.sh` | installs an unpacked package for one user, by `ruszyna program install` |
| `linux/ruszyna.desktop` | for packages of distributions; the launcher writes one of its own |
| `macos/Info.plist` | of `RuSzyna.app`, with the `ruszyna://` links |
| `macos/dmg.sh` | signs the bundle and makes an image of it, on a Mac |
| `release.md` | the text of a release on GitHub, which `.github/workflows/release.yml` makes |

The icons are drawn from the logo of the launcher: `cargo run -p rsz-launcher-tools --bin icon` in `launcher`.

Nothing for Linux and macOS was tried yet: the scripts were only read by a shell for their syntax, and the property list by a parser.
