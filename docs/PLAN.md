# RuSzyna: the full plan

As of 22 December 2026, version 2. The analysis of players and competitors is in [PLAYER-ANALYSIS.md](PLAYER-ANALYSIS.md).
**[estimate]** marks a judgement, not a measurement.

## 1. In short

RuSzyna is a free, open railway simulator written in Rust. It loads content from an installed MaSzyna and adds what MaSzyna does not have.

| Pillar | What the player gets |
|---|---|
| **Launcher** | choosing a drive, friends, add-ons and lessons in one window |
| **Add-ons from a zip** | you drag a file in, it installs, and one click undoes it |
| **A real player** | a character, WASD, walking around a station and through a moving train |
| **Crew multiplayer** | a code or a link, trains of your own, working one train together |
| **Easy building** | `git clone`, `cargo run` and done |

**The order that shows results soonest:**

1. **The launcher first, and for today's MaSzyna.** It is useful before the engine exists, and it starts building a community at once.
2. **Then walking around a scenery together.** This is the simplest real multiplayer, and it tests walking without waiting for the physics.
3. **Only then driving, driving together, AI traffic and roles.**

## 2. Identity and principles

- **A game of its own, not a copy.** Its own name, logo, icons, launcher design, characters, interface sounds and texts. openOMSI is a model for features, not for looks or code.
- **The engine** is a port of the MaSzyna code, which is under MPL-2.0. RuSzyna will be under MPL-2.0 too.
- **We do not bundle assets.** The game reads them from the player's MaSzyna installation.
- **The MaSzyna folder is read-only for the engine.** The only exception is described in section 4.4.
- **We do not rewrite the editor.** It is 192 thousand lines, almost a quarter of the code. Sceneries are still made in MaSzyna.

## 3. Launcher

Today StarterNG (C#, Avalonia) is good at putting trains together and starting scenarios. I found no add-on installation, multiplayer, lessons or driving log in it.

### 3.1 Screens

| Screen | Contents |
|---|---|
| **Home** | "Continue", "First drive", invitations from friends, news |
| **Drive** | scenery, scenario, train, time, weather; a big "Drive" button |
| **Together** | "Invite friends", "Join with a code", servers, choice of role |
| **Train** | putting a train together with a 3D preview, liveries, mass and length, warnings about couplers |
| **Add-ons** | list, installation, switching off, conflicts, updates, author and licence |
| **Learn** | lessons for particular vehicles, progress |
| **Log** | kilometres driven, punctuality, driving score, qualifications |
| **Settings** | simple presets up front, the rest under "Advanced", a search box |
| **Help** | detected problems with a "Fix" button, an error report without personal data |

### 3.2 First start

1. The launcher finds MaSzyna by itself (Steam, Epic, GOG, a folder chosen by hand).
2. It asks for the language and experience: "first time", "played a little", "I know my way around".
3. It runs a short hardware test and sets the graphics by itself.
4. It offers the "First drive". Goal: a new player gets a train moving in less than 5 minutes.

### 3.3 Technology

- **Logic separate from the window:** `rsz-launcher-core`, with the same functions on the command line (`ruszyna addon install file.zip`). This makes it testable.
- **The window in GPUI** (the GPU-accelerated framework of the Zed editor, Apache-2.0) with the controls of `gpui-kit`. One
  language for everything, no browser inside, no Node. A trial window on Windows opened in 0.11 s and took about 106 MB in a debug
  build. The cost: GPUI is before 1.0 and changes, so its version is pinned and the window is kept thin over
  `rsz-launcher-core`. On Windows its shaders are built ahead and committed, so nobody needs the Windows SDK.
- **The 3D preview** is drawn by the game engine, which hands the picture to the window.
- **`ruszyna://` links** for joining a session and opening an add-on's page. A link never installs anything without asking.
- **Updates** are signed, with Stable and Testing channels and a way back to the previous version.
- **Languages:** Polish and English complete from version 0.1. A missing translation blocks the release.

## 4. Add-ons

### 4.1 What the player sees

They drag a `.zip`, `.7z` or `.rar` onto the window. They see the name, author, contents, size and warnings. They click "Install". The add-on can be switched off or removed without a trace.

### 4.2 What happens inside

1. **Archive check:** paths leading out of the folder, zip bombs, size limits, disk space.
2. **Recognition:** `dynamic`, `scenery`, `models`, `textures`, `sounds`, `scripts` at any depth. Without such folders, by `.fiz`, `.mmd`, `.scn` and `.e3d` files.
3. **Validation:** `rsz-check` reads the files and shows errors and missing dependencies before the player sets off.
4. **Installation into a separate folder**, all of it or nothing.
5. **An entry in the registry:** version, checksum, list of files. Removal, conflicts and comparing add-ons in multiplayer rely on it.

### 4.3 Layers instead of overwriting

The engine sees one folder made of layers: the player's add-ons, with MaSzyna underneath. Switching off an add-on means switching off a layer.

**A MaSzyna trap:** your installation has 230 `textures.txt` files, and several add-ons for one series can overwrite the same file of one another. RuSzyna is to merge their entries instead of picking one.

### 4.4 The mode for today's MaSzyna (version 0.1)

The current engine knows nothing of layers, so the launcher has to copy files into the game folder. It keeps a journal and a copy of every overwritten file, so "Undo" restores the state from before the installation. It asks for consent before the first installation.

### 4.5 Security and authors

- **Python scripts in add-ons are ordinary code with full access to the computer.** In RuSzyna they run in a separate process with restricted rights, and the launcher shows that an add-on contains scripts.
- **An add-on catalogue** only with the authors' consent. Without consent, only a link to the author's page.
- **The `ruszyna.toml` file in an add-on is optional**: name, version, author, licence, dependencies. Old add-ons work without it.

## 5. A real player: character and walking

### 5.1 Controls

| Key | Action |
|---|---|
| `W` `A` `S` `D` | walk |
| `Shift` | run |
| `Space`, `C` | jump, crouch |
| `E` | stand up, sit down, open, couple, use |
| `F` | torch |
| `V` | radio or voice |

In the cab the letters control the vehicle, so there are two sets: **seated you drive, standing you walk**. The free camera stays for photos and looking around, and a server can switch it off.

### 5.2 How to walk in a moving train

- **Position relative to the vehicle, not the world.** A player in a coach is stored as "coach 3, 2.1 m from the middle". At 160 km/h they do not shake and do not fall through a wall.
- **The frame of reference changes** on the step, in the door and at the gangway between coaches. Jumping off keeps the speed of the train.
- **The gangway between coaches** is a moving bridge computed from the positions of both vehicles, so it works in curves too.
- **A simple controller of our own:** a capsule, steps up to 45 cm, slopes, platforms, ladders. Full body physics is not needed.
- **Being hit by a train** ends with a black screen and a return to the platform. No blood.

### 5.3 Where the floor in coaches comes from

This is the biggest risk of the idea, so I checked your installation (1476 `.mmd` files):

| Group | Count | Conclusion |
|---|---:|---|
| Vehicles with a separate interior | 500 | a good start |
| Of these, passenger vehicles | 243 | mainly Impuls, ELF, modernised EN57 and some coaches |
| Vehicles with an engine room or a middle section (`cab0`) | 514 | one can walk between the cabs |
| No interior and no cab | 932 | mainly freight wagons and others; steps and end platforms are enough |

The models have no walking surfaces. The solution:

1. **An automatic tool** works out from the interior model where the floor, walls and passages are, and caches the result.
2. **A manual correction** in a small `*.walk.toml` file next to the automatic result, without changing the author's model.
3. **A "tested for walking" list** in the launcher, so that a player does not end up in a box without a floor.

The first goal is one locomotive, one Impuls and one coach of the 11xA family. The numbers say that an interior exists, but not whether it is complete. The first prototype checks that.

### 5.4 Reasons to leave the cab

| Activity | How it works |
|---|---|
| Coupling | step between the vehicles, hook up, connect the hoses, open the cocks |
| Brake test | walk along the train, check the brake blocks, report by radio |
| Working the train | parking brakes, tail signals, doors, faults |
| Trackside | hand-operated points, derailers, the telephone at a signal |
| Passengers | dispatching the train, tickets, information |

Each of these can also be done with a shortcut, so that playing alone does not become a chore.

### 5.5 Characters

RuSzyna's own models: driver, train manager, shunter, dispatcher, passenger. Different builds, genders and skin tones. Generic clothing, without the marks of real carriers until they give their consent.

## 6. Multiplayer

### 6.1 Starting point

In `D:\maszyna-mp` you already have multiplayer for MaSzyna in C++: a session code, a train for every player, reconnecting after a dropped connection, and a radio. According to your notes 16 of 16 automatic scenarios passed, and the first test over two real connections is still to come.

**RuSzyna takes over these decisions**, and the results of that test should go into its design before the network code is written.

### 6.2 Modes

| Mode | For whom | Players |
|---|---|---:|
| **Friends** | one player hosts, the others enter a code or click a link | 2-8 |
| **Server** | runs all the time, also on Linux without a screen | goal: 32 |
| **Walk** | walking and sightseeing only, version 0.2 | 2-8 |

### 6.3 Roles

| Role | What they do | Version |
|---|---|---|
| Passenger | boards, walks, rides | 0.4 |
| Driver | drives their own train | 0.4 |
| Shunter | couples, sets points, guides the driver by radio | 0.6 |
| Train manager | doors, departure, tickets | 0.6 |
| Dispatcher | signals and routes at their station | 0.7 |

AI takes over roles nobody has filled. A game for two is to work as well as one for eight.

### 6.4 Who decides what

| Thing | Decided by |
|---|---|
| My character | my computer; the host checks speed and place |
| The train I drive | my computer, so the master controller responds at once |
| Signals, events, AI, weather, time | the host or the server |
| Couplers, doors, brakes in somebody else's train | I ask, the computer driving the train carries it out |
| A train without a driver | the host |

### 6.5 Network

- **The `iroh` library** (Rust, version 1.x): a direct connection over QUIC, encryption, and a relay when that fails. It replaces hand-written router traversal. Before deciding: a prototype over two connections and a check of the limits of the public relays.
- **Two channels:** a fast one for movement, a reliable one for chat, doors, couplers and joining.
- **Other players are shown with a small delay and smoothing**, so that they do not teleport.
- **Character traffic:** about 16 bytes per state, 20 times a second. For 31 other players that is about 10 KB/s plus headers **[estimate]**.
- **Joining in progress:** the full state of the world once, then only changes.
- **Matching add-ons:** the launcher compares the registries and says what is missing. It never sends files with somebody else's code automatically.

### 6.6 Order on the server

- Friends' sessions are private, and appearing on the public list has to be switched on by the owner.
- Somebody else's train cannot be taken over or uncoupled without the consent of its driver or the right role.
- Muting, kicking, bans, an event log, detection of a blocked track.
- Collisions with other players' trains are off by default on public servers.
- Voice works only while a key is held and is not recorded.

## 7. Engine

The principle: the simulation does not know that graphics or a network exist.

| Crate | Role |
|---|---|
| `rsz-vfs` | layers: add-ons and MaSzyna |
| `rsz-formats` | `.scn/.inc/.scm`, `.fiz`, `.mmd`, `.e3d/.t3d`, `.mat`, timetables |
| `rsz-check` | checking add-ons, also used by the launcher |
| `rsz-physics` | drive, brakes, couplers; `f64`, fixed step |
| `rsz-world` | tracks, points, catenary, events, streaming |
| `rsz-walk` | character, floors, doors, passages |
| `rsz-sim` | trains, AI, signalling, timetable, roles |
| `rsz-net` | sessions, synchronisation, voice |
| `rsz-script` | Python in a separate process, Lua, WASM |
| `rsz-render` | `wgpu`, positions relative to the camera |
| `rsz-audio`, `rsz-input` | sound; keyboard, gamepads, UART control desks |
| `rsz-app`, `rsz-server` | the game; the server without a screen |
| `rsz-launcher-core`, `launcher` | launcher logic; the GPUI window |

- **`wgpu` without Bevy.** Bevy announces changes that break its API about once a quarter, and we need streaming of our own anyway.
- **No global state.** In MaSzyna `Global.` occurs about 4500 times, and it is what makes a server and threads hardest.
- **Scope of the port:** without the editor, the tests and the OpenGL renderer about 470 thousand lines of C++ remain. The port follows the needs of the next versions, not file after file.

### 7.1 Graphics: where we are going

The renderer of MaSzyna's development version is strong: about 37 thousand lines on Vulkan, with ray tracing, DLSS, FSR,
grass, tracks in the snow and water on the windscreen. RuSzyna starts below that and is to catch up with it. Its renderer
is MPL-2.0 too, so effects can be ported.

| Step | What the player gets |
|---|---|
| **G1 Core** | materials, sun shadows, many lights, sky, weather, walking characters, cab screens; every frame already comes with depth, motion vectors and a jittered camera |
| **G2 Clean picture** | temporal anti-aliasing, dynamic resolution, ambient occlusion, screen-space reflections, automatic exposure |
| **G3 Upscaling** | **DLSS** and DLAA on NVIDIA RTX, **FSR** on any card, both with a sharpness setting |
| **G4 Nature** | grass, snow with tracks, puddles, rain and wipers on the windscreen, particles, smoke |
| **G5 Light** | ray-traced shadows, reflections and ambient light with DLSS ray reconstruction, for cards that can do it |
| **G6 Frame generation** | DLSS and FSR frame generation, once a way through `wgpu` is proven |

- **DLSS** through the `dlss_wgpu` crate (7.0.0 works with `wgpu` 31, on Vulkan). It needs NVIDIA's SDK, whose licence somebody
  has to accept and which is not in the repository, so it is an optional feature: RuSzyna builds and runs without it.
- **Nobody is left behind.** Every step has a setting, and the game stays playable on integrated graphics.
- **Ray tracing in `wgpu` is experimental**, so G5 comes after everything that helps every player.
- A step is finished when screenshots of the same places and frame times of both games have been compared.

## 8. Easy building

**Goal: from `git clone` to a working window in 10 minutes on an ordinary computer, without CMake and vcpkg.**

```sh
git clone https://github.com/<organisation>/ruszyna
cd ruszyna
cargo run
```

- `rust-toolchain.toml` picks the version of Rust by itself.
- `cargo xtask doctor` says what the system lacks and how to install it.
- `cargo xtask launcher`, `test` and `dist` are the only other commands one has to know.
- **A small test scenery of our own in the repository**, so programming does not need 125 GB of data.
- The launcher and Python are separate. Whoever works on the physics does not build the launcher.
- Every pull request gets a ready package for Windows and Linux to download and try.
- CI builds the project from scratch on a clean system once a day. When it stops building, that is a bug of the highest priority.

## 9. Releases

Time **[estimate]** for 3-5 people in their spare time with the help of AI. The only point of reference is openOMSI, so the uncertainty is large.

| Version | What the player gets | Release condition | Time |
|---|---|---|---|
| **0.1 Launcher** | a new launcher for today's MaSzyna, add-ons from a zip, fixing problems | 50 real add-ons install and are undone without a trace | 1-3 months |
| **0.2 Walk** | our own engine shows a scenery, WASD, friends at one station | 4 people walk for an hour over the internet; FPS no worse than MaSzyna with Vulkan | 3-5 months |
| **0.3 First drive** | one locomotive and one EMU, cab, assistant, leaving the cab, coupling | physics match the C++ within tolerance; 8 of 10 new people get moving in 5 minutes | 4-8 months |
| **0.4 Together** | trains of one's own, walking in a moving train, passenger, radio | 8 people for 2 hours without a dropped connection; nobody falls out of a coach | 3-5 months |
| **0.5 Traffic** | AI trains, signalling, timetables, cab screens | 20 popular scenarios can be completed | 6-10 months |
| **0.6-0.9 Crew** | roles, dispatcher, service log, living stations, public server | the server runs for a week without a restart | 4-6 months |
| **1.0** | the same, but stable | no known blocking bugs | |

The first drive comes out after about 8-16 months, and 1.0 after about 2-3 years.

**In parallel from the start:** physics without a window, compared with the C++. This is the longest work and cannot wait for 0.3.

**We change course when:** 0.1 wins no users, the walking prototype shows that the interiors are unsuitable, the physics do not match the C++, or only one person works for a whole quarter.

## 10. The first 30 days

| # | Task | Done when |
|---|---|---|
| 1 | Repository, MPL-2.0, CI, contribution rules | a clean computer builds the project |
| 2 | A message to the MaSzyna and MaSzyna: Reloaded teams | sent, reply recorded |
| 3 | A set of 50 real add-ons for tests | a list with authors and sources |
| 4 | Recognising and safely unpacking archives | tests on malicious files pass |
| 5 | Installation with a journal and "Undo" | the folder is identical to the byte after undoing |
| 6 | Merging `textures.txt` | three add-ons for one series work together |
| 7 | A design of our own for the launcher | mock-ups of Home, Drive, Add-ons |
| 8 | The window: Home, Drive, Add-ons, Help | it starts today's MaSzyna |
| 9 | A parser for `.fiz` and `.mmd` | every file of the installation is loaded or gives a clear error |
| 10 | **Floor prototype:** the automatic tool on three vehicles | we know whether walking through a train is feasible |
| 11 | **`iroh` prototype** over two different connections | we know whether joining with a code works |
| 12 | A test of `D:\maszyna-mp` over two connections | conclusions added to section 6 |

Tasks 10 and 11 check the two biggest ideas before they swallow months of work.

## 11. Quality

- **Physics:** the same scenario in C++ and in Rust, comparing speeds, currents, pressures and forces step by step. MaSzyna has 3299 tests and real vehicles for this.
- **Walking:** an automatic walker goes through every tested vehicle from end to end, also at 160 km/h and in a curve.
- **Network:** a simulator of delay and packet loss, and real connections before a release.
- **Files from the internet:** fuzzing of parsers, archives and the protocol.
- **Code from AI:** allowed, but with human review and a test. No copying of openOMSI code under AGPL.

## 12. Risks

| Risk | What we do |
|---|---|
| Interiors are unsuitable for walking | a prototype in the first month, a list of checked vehicles |
| The scope outgrows us | every version is useful by itself; roles and the server only after 0.5 |
| "Almost right" physics put players off | comparison with the C++ from the start |
| MaSzyna adds the same things sooner | we offer them the launcher and the add-on mechanism too, with shared formats |
| A split community | a talk with the team and Reloaded before the announcement |
| Malicious add-ons | isolated scripts, archive checks, open warnings |
| Disruptive players | private by default, permissions for trains |
| A dispute over assets | we bundle nothing; confirmation from the team before the public version 0.2 |

## 13. Licences

This is not legal advice.

- **Code:** files translated from C++ stay under MPL-2.0 with notes on their authors.
- **Assets:** the MaSzyna licence requires the author's consent to use parts of the simulator for purposes unrelated to use in the Simulator. It is not clear whether that covers a new engine. Version 0.1 is not affected, since it starts the original game.
- **openOMSI:** its code has been under AGPL since 14 October 2026, so we do not copy it. The older code, up to commit `8e9a6139a`, is under MIT.

## 14. To be decided

| Decision | My proposal |
|---|---|
| Name | RuSzyna |
| First vehicles | EU07 as the locomotive, Impuls as the EMU with an interior |
| First scenery | a small one, such as Całkowo, to be confirmed after tests |
| Launcher window | GPUI (decided on 23 December 2026, Tauri 2 before) |
| Where people come from | an announcement together with a working version 0.1, not earlier |

## Sources

- https://github.com/MaSzyna-EU07/maszyna (`staging` 60bdf66ce), https://github.com/MaSzyna-EU07/StarterNG (fb51b4a)
- https://github.com/openOMSI-org/openOMSI (f3d190741), https://github.com/MaSzyna-Reloaded
- https://iroh.computer/blog/v1, https://docs.rs/crate/bevy/0.18.1/source/README.md
- Local: `D:\maszyna-mp\docs`, the MaSzyna installation in `D:\SteamLibrary` (read only)
