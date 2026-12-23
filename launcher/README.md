# The launcher

The window of RuSzyna's launcher: Home, Drive, Together, Train, Add-ons, Learn, Log, Settings and Help, and a first start which finds
MaSzyna and ends in the first drive. Polish and English, a dark and a light theme, everything also with the keyboard and for screen
readers. It is drawn with [GPUI](https://www.gpui.rs) and has a look of its own: enamel signs, the yellow poster with the departures, tickets.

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
player elsewhere, `--game FOLDER` and `--program FILE` take another MaSzyna and another program of the game.

| Keys | |
|---|---|
| Ctrl+1 to Ctrl+9, F1 | the places on the left, Help |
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
| `text` | all texts in both languages; a test finds missing and unused ones |
| `invented` | a made-up game, written as files, on which the real launcher works |

What comes from add-ons is always plain text. A web page opens only when it is `https`, has an ordinary address, and after a question. A
`ruszyna://` link is only looked at until the player presses the button.

## Looking at it

`--invented` shows an invented game and touches nothing of the player. `--invented new`, `first`, `no-game`, `loading`, `error`, `broken` and
`crash` show other moments. `--screen drive`, `--theme light`, `--lang en`, `--size 1024x576`, `--scale 1.5` go to any place, `--press "tab*3 enter wait"`
presses keys, `--drop FILE` drops a file, `--times` tells how long the start took, `--leave-after 5` closes the window.

On Windows a program takes pictures of all this on a desktop of its own, so that no window appears on yours:

```sh
cargo build --release --workspace
target/release/pictures --program target/release/ruszyna-launcher.exe --out pictures
target/release/pictures --program target/release/ruszyna-launcher.exe --out pictures --name mine -- --invented --screen train
```

`--sizes 1280x720,1024x576`, `--themes dark,light`, `--langs pl,en` and `--only drive` choose among the usual ones.

## The shaders

GPUI compiles its shaders on Windows with `fxc.exe`, which most people don't have. So the compiled ones are in `shaders/`, and
`.cargo/config.toml` points GPUI to them. When GPUI is updated:

```sh
cargo run -p rsz-launcher-tools --bin shaders            # on any Windows: it uses d3dcompiler_47.dll
cargo run -p rsz-launcher-tools --bin shaders -- --check # only says whether they are right
```

`shaders/shaders.toml` names the version they are of, and a test compares it with `Cargo.lock`. The shaders are a part of GPUI
(Copyright Zed Industries, Apache-2.0, see `shaders/LICENSE-APACHE`). The letters are Fira Sans and Fira Mono under the SIL Open Font Licence, whose texts are
beside them in `assets/fonts`. Logo, icons and pictures were drawn for RuSzyna.
