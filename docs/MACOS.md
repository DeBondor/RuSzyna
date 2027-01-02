# macOS (and Linux cross-check)

RuSzyna ran on a Mac for the first time on 1 January 2027: a Mac mini with an Apple M4 (10 cores of the card, 16 GB),
macOS 27.3, Xcode 27.3, one screen of 2560x1440 with the scale 1. What was seen there is in section 8. That screen was
locked the whole time, so whatever needs a player in front of it is still open (section 7).

## 1. Architecture and differences from C++ MaSzyna

The original C++ MaSzyna (`docs/macos.md` in the C++ repository) runs on Apple silicon through
Vulkan 1.4 translated to Metal via MoltenVK, bundling `libvulkan`, MoltenVK, OpenAL Soft, and
Homebrew's Python 3.14 inside `MaSzyna.app`.

RuSzyna is structured differently:

- **Graphics (`rsz-render`)**: uses `wgpu` directly on Metal (`wgpu::Backends::PRIMARY`), so no
  MoltenVK or Vulkan loader is needed on macOS. Every WGSL shader in `rsz-render` is already
  checked against Naga's Metal Shading Language backend in unit tests
  (`rsz-render`: `all_shaders_can_be_written_for_metal`).
- **Audio (`rsz-audio`)**: uses `cpal` (CoreAudio on macOS) and `symphonia`, with no OpenAL Soft
  dependency.
- **Input (`rsz-input`)**: includes a built-in `KeyLayout::Laptop` preset that moves all numpad,
  Insert/Delete/Home/End/PageUp/PageDown/Pause bindings onto keys present on MacBook keyboards.
- **Launcher (`launcher`)**: uses GPUI (Metal-backed on macOS) and registers `app.on_open_urls`
  to receive `ruszyna://` and Discord invitation URLs from macOS Launch Services.
- **Python cab screens (`rsz-pyhost`)**: currently sandboxed on Windows and Linux only. On macOS,
  `rsz-pyhost` builds cleanly and reports that Python cab screens are unsupported on macOS
  (screens remain dark rather than running unsandboxed scripts).
- **MetalFX (`rsz-render`)**: the temporal scaler is one more way to enlarge the picture (`graphics.upscaling = "metalfx"`, *Apple
  MetalFX* in the settings), off unless chosen. FSR takes its place where it is missing (`crates/rsz-render/src/upscaling/README.md`).
  `graphics.frame_generation = "metalfx"` lets it make the pictures between the drawn ones from macOS 26 on
  (`crates/rsz-render/src/between/README.md`).

## 2. Building on macOS

Prerequisites on an Apple silicon Mac (macOS 12 or newer):

1. Xcode Command Line Tools:
   ```sh
   xcode-select --install
   ```
2. Rust toolchain matching `rust-toolchain.toml` (via `rustup`).
3. Verify the environment:
   ```sh
   cargo xtask doctor
   cargo xtask check
   cargo xtask check --launcher
   ```

## 3. Packaging, signing, DMG, and notarisation

`cargo xtask dist` builds all six binaries (`ruszyna-launcher`, `ruszyna-game`, `ruszyna`,
`rsz-server`, `rsz-pyhost`, `rsz-check`) and packs them into `RuSzyna.app` when run on macOS:

```text
ruszyna-<version>-macos-aarch64/
  RuSzyna.app/
    Contents/
      Info.plist                  # rendered from tools/package/macos/Info.plist
      PkgInfo                     # APPL????
      MacOS/
        ruszyna-launcher          # CFBundleExecutable
        ruszyna-game
        ruszyna
        rsz-server
        rsz-pyhost
        rsz-check
      Resources/
        RuSzyna.icns              # built from launcher/assets/pictures/logo.svg
      content/
        discord.toml
  BUILD.txt
  CZYTAJ.txt
  LICENSE
  README.txt
  THIRD-PARTY.txt
  package.json
```

### Info.plist, links, icon, and file types

- `tools/package/macos/Info.plist`:
  - `CFBundleIdentifier`: `io.github.debondor.ruszyna`
  - `CFBundleExecutable`: `ruszyna-launcher`
  - `CFBundleIconFile`: `RuSzyna` (`Contents/Resources/RuSzyna.icns`, generated from our own
    `launcher/assets/pictures/logo.svg` via `cargo run -p rsz-launcher-tools --bin icon` in `launcher`)
  - `LSMinimumSystemVersion`: `12.0`
  - `NSHighResolutionCapable`: `true`
  - `NSMicrophoneUsageDescription`: microphone consent for multiplayer voice chat
  - `CFBundleURLTypes`: `ruszyna://` invitations and Discord launch scheme (`discord-<app-id>://`)
  - `CFBundleDocumentTypes` / UTI declarations:
    - `.scn` (`io.github.debondor.ruszyna.scenery`, MaSzyna scenery, `Viewer` / `Alternate`)
    - `.blackbox` (`io.github.debondor.ruszyna.blackbox`, RuSzyna black box recording, `Viewer` / `Owner`)
- `tools/package/macos/entitlements.plist`: grants `com.apple.security.device.audio-input` under
  the macOS Hardened Runtime so microphone access continues to work in signed/notarised builds.

### Signing, DMG creation, and notarisation via `cargo xtask dist`

On a Mac, `cargo xtask dist` supports signing, `.dmg` packaging, and notarisation by arguments:

```sh
# Ad-hoc signed .app and .dmg (for local testing on the same Mac)
cargo xtask dist --locked --sign - --dmg

# Signed with a Developer ID Application certificate (hardened runtime + entitlements + timestamp)
cargo xtask dist --locked \
  --sign "Developer ID Application: <Your Name> (<TEAMID>)" \
  --dmg

# Signed, notarised via a notarytool keychain profile, and stapled
cargo xtask dist --locked \
  --sign "Developer ID Application: <Your Name> (<TEAMID>)" \
  --dmg \
  --notarize-profile "<keychain-profile>"

# Signed and notarised using environment variables (APPLE_ID, APPLE_TEAM_ID, APPLE_APP_PASSWORD)
cargo xtask dist --locked \
  --sign "Developer ID Application: <Your Name> (<TEAMID>)" \
  --dmg \
  --notarize-env
```

`tools/package/macos/dmg.sh` also accepts `SIGN_AS`, `ENTITLEMENTS`, `NOTARIZE_PROFILE`, or
`APPLE_ID` / `APPLE_TEAM_ID` / `APPLE_APP_PASSWORD` to sign, package, notarise, and staple an
already-built `dist/ruszyna-...` folder.

Without Apple Developer ID signing and notarisation, Gatekeeper blocks downloaded bundles on
first launch; players must either allow the app in *System Settings -> Privacy & Security ->
Open Anyway* or remove the quarantine attribute with `xattr -dr com.apple.quarantine RuSzyna.app`.

## 4. Installing and finding MaSzyna content on macOS

RuSzyna contains no MaSzyna sceneries, vehicles, or sounds of its own; it reads an existing
MaSzyna installation without modifying it. On macOS, players can obtain the content in three ways:

1. **GOG offline installer (`setup_maszyna_*.exe` + `.bin` parts)** using `innoextract`:
   ```sh
   brew install innoextract
   python3 tools/package/macos/install_gog.py \
     --installer ~/Downloads/setup_maszyna_<version>.exe \
     --target ~/Games/MaSzyna
   ```
   The script unpacks the installer, merges any `app/` directory into the target, and removes
   Windows-only binaries, DLLs, and `python64`.
2. **Steam** (native macOS Steam library under `~/Library/Application Support/Steam` or inside a
   CrossOver bottle).
3. **GOG Galaxy / Heroic Games Launcher / CrossOver / Whisky / Wine**.

`rsz-launcher-core` (`crates/rsz-launcher-core/src/find/places.rs`) automatically searches:

- Native Steam: `~/Library/Application Support/Steam`
- GOG folders: `/Applications/GOG Games`, `~/Applications/GOG Games`, `~/GOG Games`
- Heroic Games Launcher GOG database: `~/Library/Application Support/heroic/gog_store/installed.json`
- CrossOver bottles: `~/Library/Application Support/CrossOver/Bottles/<bottle>/` (and `$CX_BOTTLE_PATH`
  if set), scanning `drive_c` for Steam, GOG Galaxy / `GOG Games`, manual folders, and parsing
  `system.reg` for `[Software\\Wow6432Node\\GOG.com\\Games\\*]` entries
- Whisky bottles (`~/Library/Containers/com.isaacmarovitz.Whisky/Bottles/*`) and `~/.wine`
- Usual user folders: `~/Games`, `~/Gry`, `/Applications`, `~/Applications`
- `~/Desktop`, `~/Documents`, `~/Downloads`, but only when nothing was found in any other place: macOS asks the player
  about each of them, and the launcher waits for the answer. The reason it shows is in `Info.plist`

The settings are in `~/Library/Application Support/RuSzyna/settings`, beside the other files of the player: the system has
one folder for both, and the program keeps them apart.

## 5. CI workflows

- Existing workflows `.github/workflows/ci.yml` and `.github/workflows/release.yml` remain unchanged.
- `.github/workflows/platforms.yml` builds and tests both workspaces (engine + launcher) on
  `ubuntu-24.04`, `windows-2025`, and `macos-15`. It runs only when started manually
  (`workflow_dispatch`) or when pushing a version tag (`v*`).
- When run on a tag or with `package=true`, it runs `cargo xtask dist` on all three operating
  systems. On macOS it uses repository secrets (`APPLE_CERT_P12_BASE64`, `APPLE_CERT_PASSWORD`,
  `APPLE_SIGN_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD`) when configured,
  and falls back to ad-hoc signing (`--sign -`) when secrets are absent.

## 6. Cross-compilation check results (from Windows host)

Results below were gathered on a Windows host (`x86_64-pc-windows-gnu`, Rust 1.100.0) using
`cargo check --target <triple> --target-dir D:/ruszyna-target/port/MACOS -p <crate>`.
Passing `cargo check` proves Rust type-checking and `cfg` paths for that target, not linking or
runtime behaviour on macOS or Linux.

Summary (41 workspace crates, including `xtask`, `rsz-panels`, and `rsz-xr`):
- `aarch64-apple-darwin`: **27 / 41 crates pass** (`cargo check`), `rsz-xr` among them (there is never a headset on macOS: no runtime takes Metal); **14 / 41 cannot be checked on Windows** because native C build scripts (`ring`, `blake3` NEON, `hidapi`, `aws-lc-sys`) require an Apple C compiler (`-arch` / `-mmacosx-version-min`) and Apple SDK headers (`CoreServices/CoreServices.h`, IOKit). Note: `rsz-input` compiles for `aarch64-apple-darwin` with `--no-default-features` (without `hidapi`).
- `x86_64-unknown-linux-gnu`: **30 / 41 crates pass** (`cargo check`), `rsz-xr` among them; **11 / 41 cannot be checked on Windows** because native C build scripts or `pkg-config` require `x86_64-linux-gnu-gcc` (`ring`, `mlua-sys`, `aws-lc-sys`) or a Linux `pkg-config` sysroot (`alsa-sys`, `libudev-sys`).

| Crate | `aarch64-apple-darwin` | `x86_64-unknown-linux-gnu` |
| --- | --- | --- |
| `rsz-core` | checked, passes | checked, passes |
| `rsz-text` | checked, passes | checked, passes |
| `rsz-vfs` | checked, passes | checked, passes |
| `rsz-vehicle-def` | checked, passes | checked, passes |
| `rsz-model` | checked, passes | checked, passes |
| `rsz-scenery` | checked, passes | checked, passes |
| `rsz-texture` | checked, passes | checked, passes |
| `rsz-brakes` | checked, passes | checked, passes |
| `rsz-dynamics` | checked, passes | checked, passes |
| `rsz-steam` | checked, passes | checked, passes |
| `rsz-protection` | checked, passes | checked, passes |
| `rsz-track` | checked, passes | checked, passes |
| `rsz-events` | checked, passes | checked, passes |
| `rsz-playtime` | checked, passes | checked, passes |
| `rsz-record` | checked, passes | checked, passes |
| `rsz-wildlife` | checked, passes | checked, passes |
| `rsz-weather` | checked, passes | checked, passes |
| `rsz-trees` | checked, passes | checked, passes |
| `rsz-walk` | checked, passes | checked, passes |
| `rsz-physics` | checked, passes | checked, passes |
| `rsz-ai` | checked, passes | checked, passes |
| `rsz-vehicle` | checked, passes | checked, passes |
| `rsz-diagnostics` | checked, passes | checked, passes |
| `rsz-discord` | checked, passes | checked, passes |
| `rsz-render` | checked, passes | checked, passes |
| `xtask` | checked, passes | checked, passes |
| `rsz-audio` | checked, passes | can't check here: `alsa-sys v0.4.0` (`pkg-config` cross sysroot not configured) |
| `rsz-cab` | can't check here: `blake3 v1.8.9` NEON C build (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | checked, passes |
| `rsz-addon` | can't check here: `blake3 v1.8.9` NEON C build (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | checked, passes |
| `rsz-pyhost` | can't check here: `blake3 v1.8.9` NEON C build (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | checked, passes |
| `rsz-script` | can't check here: `blake3 v1.8.9` NEON C build (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | can't check here: `mlua-sys v0.14.0` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-input` | can't check here: `hidapi v2.6.7` (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`; needs Apple SDK) | can't check here: `libudev-sys v0.1.4` (`pkg-config` cross sysroot not configured) |
| `rsz-map` | can't check here: `ring v0.17.14` (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | can't check here: `ring v0.17.14` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-check` | can't check here: `ring v0.17.14` (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | can't check here: `ring v0.17.14` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-panels` | can't check here: `ring v0.17.14` (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | can't check here: `ring v0.17.14` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-net` | can't check here: `ring v0.17.14` (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | can't check here: `ring v0.17.14` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-sim` | can't check here: `ring v0.17.14` (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | can't check here: `ring v0.17.14` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-server` | can't check here: `ring v0.17.14` (`cc`: unrecognized `-arch`, `-mmacosx-version-min=11.0`) | can't check here: `aws-lc-sys v0.48.0` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-launcher-core` | can't check here: `ring v0.17.14` and `aws-lc-sys v0.48.0` (`cc`: unrecognized `-arch`, missing `CoreServices/CoreServices.h`) | can't check here: `aws-lc-sys v0.48.0` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-app` | can't check here: `aws-lc-sys v0.48.0` (`cc`: unrecognized `-arch`, missing `CoreServices/CoreServices.h`) | can't check here: `aws-lc-sys v0.48.0` (`x86_64-linux-gnu-gcc` not found) |
| `rsz-xr` | checked, passes | checked, passes (one warning: `pick` of `openxr_backend/system.rs` is used on Windows only) |

`rsz-render`, `rsz-xr` and `xtask` were checked again for both targets on 1 January 2027, with the memory of the card under Metal; the other rows are older.

Note: `launcher/` is a separate workspace (GPUI) and requires Apple's macOS frameworks (AppKit, Metal, CoreText) to compile for `aarch64-apple-darwin`; it is checked on GitHub's `macos-15` runner in `.github/workflows/platforms.yml` and `.github/workflows/ci.yml`.

## 7. Known limits and open items for `rsz-app` and `rsz-render`

- **Needs somebody at an unlocked screen**: full screen (behind the lock no window of any program gets it), `Cmd+Q` by
  the keyboard, a trackpad, a Retina screen and a change of `ScaleFactorChanged`, a second monitor, the pictures of the
  launcher after its first one (it draws nothing while it isn't seen), sound as it is heard, a microphone, notarisation.
- **Quit by the system (`rsz-app`)**: *Quit* in the Dock asks as the button of the window does (`hear_quitting` in
  `crates/rsz-app/src/shell/mac.rs`), and asked a second time the game ends. Tried with the same request the Dock sends. Who logs
  out gets the question too, and the session stays: it has to be ended again after the game, as with any program which asks.
- **Clock of the card (`rsz-render`)**: cards of Apple read it only at the edges of a pass, and passes which need nothing of each
  other run side by side. So the passes which end a picture read it themselves (`Timers::ends` in `timers.rs`), and a picture
  counts from the end of the one before it if the card began it sooner. They are collected once the card is done with the picture:
  before, the last of them were those of an older one. A program has some thirty sets of times at most, so a renderer takes
  one. In 2560x1440 the clock says 11.1 ms where pictures come every 11.0 ms, so the render scale which follows the speed can go
  by it. The times of single passes still come from passes made for the clock alone, and say less.
- **Programs of the card (`rsz-render`)**: the compiler of Apple ends with "Failed to encode." (in wgpu:
  `XPC_ERROR_CONNECTION_INTERRUPTED`) on programs which are too much for it. So loops have a counter on a Mac, and panes have
  a program of their own (`APART` in `pipelines.rs`). Whoever lets the program for all kinds of surfaces grow should run
  `cargo test -p rsz-render --test together` on a Mac.
- **Full screen (`rsz-app`)**: both kinds of the settings are a space of its own on a Mac (`toggleFullScreen:`, as in C++
  `application/macoswindow.mm`), and the screen keeps its mode (`captures` in `crates/rsz-app/src/shell/mac.rs`). It is asked for
  once the window is seen, and the key which switches it goes by what the window is, for the green button switches it, too. A
  size chosen in the settings while the game leaves full screen is not taken: the window gets the one it had. Written and tested without a player: behind
  the lock the system refuses, and the game goes on in its window.
- **Trackpad and wheel (`rsz-app`, `rsz-input`)**: 60 points of the fingers are a notch of a wheel, on a Retina screen too. Lists go
  along with the fingers, and for what goes by steps, as a lever, the parts are added up and the rest counts for the next step. A
  slow notch of a mouse, which is a tenth of a line on a Mac, is a whole one. How it feels nobody has tried.
- **Retina sizing & scale factor (`rsz-app`)**: the sizes of the window are points on a Mac
  (`crates/rsz-app/src/shell/mac.rs`), `WindowEvent::ScaleFactorChanged` is followed, and `Cmd+Q`
  closes the game as the button of the window does: the menu winit makes by itself, which would end it
  at once, is left out. On a screen with the scale 1 the window has the size it should.
- **Metal GPU memory query (`rsz-render`)**: `crates/rsz-render/src/memory.rs` (`of_card`) asks for
  `recommendedMaxWorkingSetSize`, 12.7 GB on the Mac mini with 16 GB.
- **Windows beside that of the game (`rsz-app`)**: views of the world on other monitors fill them as
  `Fullscreen::Borderless`, once they are seen. Never tried on a Mac, nor how they go with Spaces.
- **MetalFX (`rsz-render`)**: `MTLFXTemporalScaler` is there (`crates/rsz-render/src/upscaling/metalfx.rs`), looks better than FSR
  at half the size and takes the card less than half the time. The library of Apple ended the tests a few times for a reason nobody
  knows (see the README beside it), which a game can't catch: one more reason for it to stay off unless chosen. `MTLFXFrameInterpolator` of
  macOS 26 is there, too (`crates/rsz-render/src/between/metalfx.rs`): a third cheaper than the way of the other systems, and a little worse.
  How it looks in motion on a screen nobody has seen yet.
- **Python cab screens (`rsz-pyhost`)**: sandboxed on Windows and Linux only; disabled on macOS, and its tests are skipped.
- **macOS keyboard shortcuts**: by default macOS intercepts `Ctrl+Left/Right` (Spaces),
  `Ctrl+Up/Down` (Mission Control), `Ctrl+F1..F8` (keyboard focus), and `F1..F12` (media keys
  unless Fn is held or standard function keys are enabled in System Settings -> Keyboard).

## 8. What was seen on a Mac

On the Mac mini named above, 1 January 2027:

- `cargo xtask doctor`, clippy and the tests of both workspaces pass, but for `etcs_line` of `rsz-sim`, which needs a newer
  Testowo than there was.
- Pictures of Testowo, `td` and `zwierzyniec_sm42` by day, at night, in the rain and from the cab look right. White
  bars of drops on the seal of the side window of the SM42, first seen there, were on every system and are mended.
- The game opens its window in 1280x720 points, and opens the sound of CoreAudio (the Mac was muted).
- `cargo xtask dist --locked --sign - --dmg` makes an app whose signature is sound. It starts from the DMG, has its icon, finds
  MaSzyna in `~/Games` by itself, and is started by `ruszyna://` links.

Speed of the release build, from the cab by day, without a window in 2560x1440. Milliseconds of the card for a picture; each is the middle of
three runs of 120 to 240 pictures, one after another with nothing else to do:

| Scenery | Level | As it is | MetalFX, 0.67 | MetalFX, 0.5 | FSR, 0.67 | FSR, 0.5 |
| --- | --- | --- | --- | --- | --- | --- |
| `td` | Low | 2.9 | 6.7 | 5.5 | 11.9 | 9.8 |
| `td` | Medium | 10.4 | 11.9 | 10.5 | 16.9 | 14.5 |
| `td` | High | 16.5 | 14.7 | 12.6 | 20.0 | 16.6 |
| `zwierzyniec_sm42` | Low | 5.8 | 8.0 | 6.3 | 12.8 | 10.4 |
| `zwierzyniec_sm42` | Medium | 20.6 | 14.7 | 12.1 | 20.0 | 16.3 |
| `zwierzyniec_sm42` | High | 23.0 | 17.4 | 14.0 | 22.5 | 18.1 |

The numbers behind the names are the scale of the drawn picture. "As it is" has no upscaler: Low draws at 0.8 without anti-aliasing and only
stretches the picture, Medium and High draw the full size with two and four samples.

- **On this Mac MetalFX is the one to choose where an upscaler is wanted.** It was 4 to 5 ms quicker than FSR at the same scale in every one of
  these runs, and FSR at 0.67 is hardly quicker than the full size, or slower.
- It pays where the scene is heavy: High at `zwierzyniec_sm42` goes from 43 to 57 pictures a second at 0.67, and to 71 at 0.5. At Low it only
  costs, and at Medium it gains nothing at `td`.
- The first runs after the computer was busy took up to a quarter longer. One run alone says little.
