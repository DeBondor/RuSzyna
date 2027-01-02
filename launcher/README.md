# The launcher

The window of RuSzyna's launcher: Home, Drive, Train, Together, Learn, Log, Add-ons, Settings and Help, and a first start which finds
MaSzyna and ends in the first drive. Polish and English, a dark and a light theme, everything also with the keyboard and for screen
readers. It is drawn with [GPUI](https://www.gpui.rs). What it looks like and why is in [`docs/DESIGN.md`](../docs/DESIGN.md): a picture of the
MaSzyna installation the player has, the train of the chosen duty on its rail, and the colours taken from the picture.

All work is done by [`rsz-launcher-core`](../crates/rsz-launcher-core/README.md): the window sends its requests on threads in the background,
shows the progress and the answers. Nothing here reads the game or writes a file of the player but through it.

## Building

This folder is a Cargo workspace of its own, so that whoever works on the engine doesn't build GPUI. In this folder:

```sh
cargo run --release              # or: cargo build --release, which makes target/release/ruszyna-launcher
cargo test --workspace
cargo clippy --workspace --all-targets
cargo test --workspace --release -- --ignored --nocapture     # with the game in RSZ_MASZYNA_DIR
```

It has to be this folder, and not `--manifest-path` from elsewhere: `.cargo/config.toml` says where the shaders are.
`cargo fmt --all` would also format the crates of the engine; use `cargo fmt -p rsz-launcher -p rsz-launcher-tools`.

## Using it

`ruszyna-launcher` opens the window, `ruszyna-launcher ruszyna://join/...` shows an invitation and asks. `--home FOLDER` keeps the files of the
player elsewhere, `--game FOLDER` and `--program FILE` take another MaSzyna and another program of the game. `--remove` asks whether RuSzyna
is to be removed, as the system's list of programs starts it.

The system opens a link as `ruszyna-launcher -- LINK`. What is in a link is somebody else's, so with one in the command line no option counts,
and behind `--` only one word is looked at. Links which an earlier version registered without the `--` are registered anew at the start.

### Newer versions

*Settings > RuSzyna and MaSzyna* says whether there is a newer release on [GitHub](https://github.com/DeBondor/RuSzyna/releases), and
`general.updates` what happens by itself:

| | |
|---|---|
| Automatic (the usual) | looked for when the launcher is opened and every six hours, fetched in the background, put in when the launcher is opened the next time |
| Only tell me | looked for as often; the bar shows it, and it is fetched and put in after a yes |
| Don't look | GitHub is asked only by the button |

After it was put in the launcher opens itself again with the same options. Nothing is put in while the game runs, and nothing is looked for before
the questions of the first start are answered. Whoever goes back to the version before doesn't get the newer one again by itself, until there is a
newer one still. On macOS the page of the release is opened instead, and one built from its sources has nothing to update. How it is fetched and
checked is told [there](../crates/rsz-launcher-core/README.md#newer-versions).

| Keys | |
|---|---|
| Ctrl+1 to Ctrl+9, F1 | the places in the bar, Help |
| Tab, Shift+Tab | the next and the previous control: first those of the place, then the places |
| arrows, Home, End, Page Up, Page Down, Enter | in lists |
| Left, Right, Alt+Left, Alt+Right, Delete, Ctrl+Z | in a train: go along it, move a car, take it out, undo |
| Alt+Up, Alt+Down | in Add-ons: the order |
| Escape | closes what lies over the window |

## How it is made

| | |
|---|---|
| `backend` | who answers the requests: the launcher, or an invented game |
| `desk` | what all places share: state, library, the choice of a drive, the running game, dialogs, messages |
| `ask`, `load` | a request in the background, and what is waiting, there, or failed |
| `logic` | what the places decide, without a window |
| `screens`, `shell`, `ui`, `theme` | what is drawn |
| `stage` | the picture behind a page, and the train on its rail with the portraits of its vehicles |
| `friends` | what friends see in Discord while the launcher is open, and the way from there into a session |
| `text` | all texts in both languages; a test finds missing and unused ones |
| `updates` | newer versions: when they are looked for, fetched and put in |
| `invented` | a made-up game, written as files, on which the real launcher works |

What comes from add-ons is always plain text. A web page opens only when it is `https`, has an ordinary address, and after a question. A
`ruszyna://` link is only looked at until the player presses the button.

## Looking at it

These options are only in a debug build and in one with the feature `development`. The program for players hasn't got them, since they can press
buttons in the place of the player.

`--invented` shows an invented game and touches nothing of the player. `--invented new`, `first`, `no-game`, `loading`, `error`, `broken` and
`crash` show other moments. `--screen drive`, `--theme light`, `--lang en`, `--size 1024x576`, `--scale 1.5` go to any place, `--press "tab*3 enter wait"`
presses keys and uses the mouse (`click:X,Y`, `down:X,Y`, `move:X,Y`, `up:X,Y`), `--drop FILE` drops a file, `--times` tells how long the start took, `--leave-after 5` closes the window.

On Windows a program takes pictures of all this on a desktop of its own, so that no window appears on yours:

```sh
cargo build --release --workspace --features rsz-launcher/development
target/release/pictures --program target/release/ruszyna-launcher.exe --out pictures
target/release/pictures --program target/release/ruszyna-launcher.exe --out pictures --name mine -- --invented --screen train
```

`--sizes 1280x720,1024x576`, `--scales 1,1.5`, `--themes dark,light`, `--langs pl,en` and `--only drive` choose among the usual ones.

In the pictures of the usual set: every place, the first start step by step, and the empty, loading, failed and unusual moments.

## The program's icon

`assets/icon.ico` and, for macOS, `assets/icon.icns` are drawn from `assets/pictures/logo.svg` with `cargo run -p rsz-launcher-tools --bin icon`, and
`build.rs` puts the first into the program without a compiler of resources.

## The shaders

GPUI compiles its shaders on Windows with `fxc.exe`, which most people don't have. So the compiled ones are in `shaders/`, and
`.cargo/config.toml` points GPUI to them. When GPUI is updated:

```sh
cargo run -p rsz-launcher-tools --bin shaders            # on any Windows: it uses d3dcompiler_47.dll
cargo run -p rsz-launcher-tools --bin shaders -- --check # only says whether they are right
```

`shaders/shaders.toml` names the version they are of, and a test compares it with `Cargo.lock`. The shaders are a part of GPUI
(Copyright Zed Industries, Apache-2.0, see `shaders/LICENSE-APACHE`). The letters are Instrument Sans under the SIL Open Font Licence, whose text is
beside them in `assets/fonts`. Logo and icons were drawn for RuSzyna. The photographs behind the pages are read from the installation of the
player and are not a part of the launcher.

## Size, start and memory

A release build on Windows 11 (i7-13700F, 1280x720), while other programs were building:

| | |
|---|---|
| `ruszyna-launcher.exe` | 49.6 MB, with fonts, icons and shaders in it |
| the window is there after | 78 to 107 ms |
| memory with the invented game | about 85 MB of its own (at most 102 MB) |
| memory with a real installation (137 sceneries, 3758 skins) and its pictures | about 200 MB of its own (at most 273 MB) |

## Missing

- **Going on with a saved drive** works as soon as the game writes them; it was tried with invented ones. Without any, "Drive again" takes the last
  duty with its train, time and weather from its beginning.
- **A turning model.** Vehicles are shown from the side, as the program of the game draws them once and keeps them. Without the program of the
  game there are only their names.
- **What others drive in a session** isn't told before one is in it: the launcher asks at the door and hears only who is there and since when.
- **Pads and desks**: the switches of a desk are taken over from the original and only counted here, axes keep their meaning and get only their
  direction and dead zone. No real gamepad or desk was there to try it.
- **News, friends, a list of add-ons from the net.** Nothing is fetched but newer versions, and what belongs to the sessions one asks for.
- **A second start** by a `ruszyna://` link opens a second window, it doesn't hand the link to the first.
- **What is new** in a release is read on its page, not in the window.
- Tried on Windows only. The code has nothing of Windows but the icon and the pictures; GPUI also runs on Linux and macOS.
- Names, roles and states for screen readers are checked by the tests in the tree of GPUI, but nobody has listened to it with a reader yet.
