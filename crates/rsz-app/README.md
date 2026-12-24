# rsz-app

The game: `ruszyna-game`. Its window and its loop, the reading of a scenery, what of it is on the graphics card, the player on foot,
the cameras, the interface, the weather and the sounds of the player. What a railway does is behind a narrow line, `world::World`:
the simulation of `rsz-sim`, or for tests of the picture alone a scenery at rest.

```
 shell ─ window or pictures without one, command line, log
   │  Event ▼          ▲ Wants
 game ─ states, menus, settings, sound, interface (ui, screens)
   │
 play ─ camera, hands of the player ──► Order ──► world::thread ─ world::runner ─ 100 steps a second
   │                                   ◄── Arc<Scene> ──┘          ├─ World     (running::RunningWorld over rsz-sim, or still::StillWorld)
 stage ─ what is near is on the card                               └─ Walking   (rsz-walk, the player on foot)
   │
 content ─ a scenery read: files, terrain, models, tracks, vehicles
```

## Use

```
ruszyna-game                                                 # our own small world, content/testowo
ruszyna-game --game D:/Games/MaSzyna --scenery td.scn        # a scenery of an installation, which is only read
ruszyna-game --scenery td.scn --vehicle ep07-424 --time 6:30 --weather fog
ruszyna-game --headless-frames 20 --screenshot walk.png --camera 0,3,40,180,-5 --camera -7,3,-45,20,-3
```

The options are those of `rsz_launcher_core::play::GameArgs` and, for pictures without a window, `shell::args::Args`:
`--headless-frames`, `--screenshot`, `--camera x,y,z,yaw,pitch`, `--size`, `--view`, `--advance`, `--fly`, `--screen`,
`--interface`, `--quality`, `--language`, `--torch`, `--pointer`, `--programs`; besides `--mute`. `--help` has them all.

Keys: those of `rsz-input` (W A S D, Shift, Space, C, E, X, F, V, F5 for the views), and these of the game itself:

| key | what |
| --- | --- |
| Esc | the menu |
| F6 | the free camera, and back |
| F7 | time and weather |
| F8 | the times of the frames |
| F9 | the head is in the middle now (head tracking); it can be changed as any other key |
| F11 | full screen |
| F12 | a picture; with Shift without the interface |
| [ ] | the vehicle the cameras look at |
| Ctrl + digit | to a kept place of the free camera, or keeps this one |

## Parts

| module | what |
| --- | --- |
| `content` | `Content::load` reads a scenery on the thread of the loading: with progress (`Watch`), stopped at any moment, faults in the log and in `Report`. The triangles are packed and go to a temporary file when they are many. |
| `world` | the line. `Scene` is all that is drawn and heard of a moment, `Act` what the player does, `News` what happened. `Runner` steps the world and the player on foot; `WorldThread` does it on a thread of its own and hands out two scenes blended to the time of a picture. |
| `stage` | keeps ground, tracks, models and the forms to walk on around the camera. Threads make them, the picture takes them in helpings of 3 ms, and lets go of what is far. |
| `camera` | eyes, behind the person, around the train, from above, beside a coupling, at the track, free. |
| `play`, `game` | one scenery played; the whole program without its window. |
| `ui`, `screens` | our own kit, drawn after the picture: text (Fira Sans, SIL OFL), panels, buttons, lists, sliders, fields, focus by keyboard, scale. The screens are functions which give an `Ask`. |
| `sound` | what is heard, through rsz-audio: wind, rain and steps of the game itself, computed at the start, and the running scenery (see [Sounds](#sounds)). |
| `live` | the weather of now, from Open-Meteo. Nothing is asked before the player agrees. |
| `shell` | window, pacing of the frames, a lost card, the log, `--headless-frames`. |

`tests/running.rs` sits down in a locomotive and drives it off by nothing but the keys the panel names; with `-- --ignored` it does the same
in four vehicles of an installation. `tests/testowo.rs` walks through Testowo without a card, `tests/pictures.rs` draws it (and passes without a card),
`tests/installation.rs` reads sceneries of an installation (`-- --ignored`; `RSZ_SCENERY` names others, `RSZ_SCRATCH` a folder for the
temporary files).

## The simulation behind the line

`world::running` has it. The simulation reads the scenery for itself, since it keeps other things of it than the picture does, and gets
the weather and the forms people walk in from the game. One of its frames is two steps of the runner; the step between shows the trains
half way. The runner walks the player, and the simulation is only shown where they are. Who sits down on the seat of a driver takes the
cab, who gets up leaves it. `Scene::driving` is the panel of the driver, with the advice of `rsz_cab::Cab::advise`.

Rules of the line, for whoever changes it or puts another world there (`shell::start::begin` chooses the maker):

1. A world implements `world::World` (`step`, `act`, `know_form`, `show`, `take_news`, `pace`) and `world::WorldMaker::make(content, watch)`,
   which gives a `Made { world, sound, start }`. `still.rs` is the simplest example.
2. Nothing else in this crate has to know what runs there.
3. `Content` has what a simulation needs: `entries` (events, memory cells, launchers in the order of the text), `network` with their
   numbers, `roads`, `wires`, `trains` with the definitions read (`VehicleKind::def`), `weather`, `places.models`, `seed`. The models
   have as `InstanceId` their place among the models of the scenery, the events and cells the one `content::names` gives.
4. `Scene`: `vehicles[].motion` places a vehicle, `parts` moves, shows and lights submodels by name, `doors` opens the way for feet,
   `coupled` joins the gangways, `lamps` light. `models` changes models of the scenery, `tracks` the switches. An unchanged `Arc` says
   that nothing changed, so keep them. `drives` gives the keys to the vehicle; every key then comes as `Act::Input`. `cab` has the
   controls for sliders and levers, the lamps of a real desk and the motion for a moving seat.
5. `Act::Look` says what is under the cursor, `Scene::looked` answers with its name and its state. In a cab it is `Thing::Control`, the
   submodel of a lever, a button or a needle, which `rsz_cab::Cab::clicked` takes. With `Scene::drives` the pointer works the controls: a
   click finds the control, `rsz-input` makes the commands of it, by a press, a hold or a drag, and they come as `Act::Input`.
6. `WorldSound::update` gets the `Audio` of the game for every picture.

## Displays

[`displays`](src/displays/mod.rs) has the pictures scripts draw: the screens of cabs, the signs with the destination, the boards of stations.

- `watch` stands beside the simulation and puts what the scripts are told into `Scene::displays`: ten times a second for the cab the
  player sits in or stands near (9 m), twice for signs, timetables and the skins events gave to models. A cab nobody sits in is set up
  in a copy of the vehicles, for sitting down works switches.
- `Displays` tells the scripts (`artists`: Python in `rsz-pyhost`, Lua and WebAssembly in `rsz-script`), has their pictures made ready for the
  card on other threads, and lays them on. The faces of the screens are a model of their own a hair before the old ones (`faces`), so the
  models stay shared. Without voltage a display is black, and a sheet or a strip of paper isn't there.
- A texture named `make:` is asked for by the renderer when it is seen, and only then its script runs (`made`). At most 256 are kept.
- A click of the left button on a screen of the player's own cab goes to its script as a place in the texture, up being more. What a
  screen may do is one list, `commands::is_permitted`: the devices of its cab, but no radio-stop, no call which sets off events, no
  other cab, no coupling by hand, and nothing of the session. It is given as the player's own command and let go after 0.25 s.
- `rsz-pyhost(.exe)` is looked for beside the game and in the folders above; `cargo build -p rsz-pyhost` makes it. Without it, or without
  Python in the installation, the log says so once and those screens stay dark. What the scripts write is in `screens` of the folder of
  the settings.

`cargo test -p rsz-app --test displays -- --ignored --nocapture` goes through cabs of an installation; `RSZ_CABS=elf_v1,vectron_v1` picks some,
`RSZ_SECONDS=80` gives the scripts time to start their computers, `RSZ_APP_PICTURES` keeps the pictures.

## Sounds

`world::running::noises` gathers fifty times a second what there is to hear, as plain data in `Scene::noises`: the state of the vehicles
within 2750 m of the listener as far as it is heard, what happened in the last seconds (each thing with a number, so a picture may miss
scenes), the cab of the player, the sounds the events keep going, the rails. `sound::running` plays it on the thread of the game and
tells through `Ears` where one listens from. Without sound nobody listens, and only the texts of what is spoken are worked out.

| module | what |
| --- | --- |
| `sound::trains` | `vehicle/dynamic/sounds.cpp` rule by rule: `power` the engine and the motors, `brakes` with the converter and the compressors, `body` the wheels, curves, doors, horns and couplers. Sources are made as one comes near, six at a look. |
| `sound::cab` | what `rsz_cab` says plays, the radio, the broadcast receiver. |
| `sound::scenery` | the sounds events play, conductors, messages by radio. |
| `sound::ears` | in which cab one listens, between them, at an open window or door, or outside. |
| `sound::rain` | `data/sound_overrides.txt` and the rain of the installation in place of our own. |
| `sound::made_world` | our own vehicles and Testowo have no recordings, so theirs are made in code; a file of the same name in `sounds/` takes their place. |
| `world::running::noises::speech` | the texts beside the recordings (`-pl.txt`), told as `News::Caption`, also without sound. |

What the original does by the picture is taken for sixty pictures a second, whatever there are. Other differences from it: a vehicle which
comes into earshot doesn't sound its switches as if they had just been thrown; in a cab without a `runningnoise:` the wheels are heard
through the walls instead of not at all; an open door beside a passenger lets the outside in as an open window of a cab does; the turbo
isn't heard dying away as a scenery begins.

The broadcast receiver has the stations of `fmradio.txt` in the folder of the game or of an add-on (a line for each: name; address;
MHz). No such list comes with the game, and without one nothing is asked of the network.

`tests/sounds.rs` hears Testowo from the cab, as a passenger and by radio, with the sound going into a buffer. With `-- --ignored` it
drives EP07-424, EN57-636 and SM42-907 of an installation, prints which sounds began with what volume and pitch, and fails if one which
sounds once never ends. Measured there, beside other work: a look takes 0.12 to 0.25 ms with 13 vehicles within 100 m and 54 within
earshot (zwierzyniec_sm42), 0.26 ms with 61 and 141 (baltyk_skm1); a frame of the world takes 0.1 and 0.4 ms more on its own thread.
`tests/game_sound.rs` hears the whole game; `RSZ_APP_SOUNDS` names a folder which gets it as `.wav`, to be listened to.

## Devices and other programs

`devices` joins what the player drives with beside the keyboard. All of it is off until the player switches it on, on the page Devices of
the pause menu or in `keys.toml`. No scenery can: the settings come from the player's file alone.

- **Desks** on a serial port and with a PoKeys55 card are opened by the window (`Game::connect`), never by pictures without one nor by a
  window which is only tried. They get the lamps and the gauges of the cab the player drives; a lever in percent goes on as `Act::Power`.
- **The motion platform** gets a packet for each step of the simulation, whatever the rate of the pictures, and begins anew when the player
  changes the vehicle or it is put elsewhere.
- **Head tracking** with a key for the middle. With `window` only the place of the head counts, and going nearer widens the view
  and skews the picture (`window_view.rs`).
- **The mouse in the cab**: the control under the pointer has a mark around it, and beside the pointer its name, what it is at, its keys
  and what the mouse does with it (`tooltip.rs`). It is clicked, held, dragged and turned with the wheel.
- **`language.rs`** keeps shortcuts with Ctrl+Shift and Alt+Shift from changing the language of the keyboard; pressed alone these keys still
  change it.
- **Other programs** come in by a door on 127.0.0.1, with a word from a file of the player:
  [`devices/programs/README.md`](src/devices/programs/README.md).
- **The first start** asks whether the keyboard has a number pad, unless the player chose keys before.

`cargo test -p rsz-app --test devices` plays with stand-ins for a desk, a seat, a gamepad and the lock keys, and with a program over
127.0.0.1. `--test reach -- --ignored --nocapture` tells which controls of an EP07, an EN57, both kinds of SM42 and an Impuls the mouse can't
find. Never tried with a real desk, card, seat or tracker.

## Measured

`--headless-frames 60` where the player begins, 1280x720, quality High, an i7-13700F and a Radeon RX 9070 XT beside other work, the files
read before. The build had this crate at `opt-level = 1`. Loading counts from the start of the game until one can play.

| scenery | loading | memory at most | frame: processor | card | on the card |
| --- | --- | --- | --- | --- | --- |
| Testowo | 0.5 s | 207 MB | 1.0 ms | 0.6 ms | 11 MB |
| td | 1.0 s | 312 MB | 1.6 ms | 1.0 ms | 172 MB |
| zwierzyniec_sm42 | 2.5 s | 786 MB | 2.4 ms | 1.7 ms | 716 MB |
| calkowo_noc | 3.5 s | 618 MB | 4.4 ms | 2.7 ms | 503 MB |
| baltyk_skm1 | 4.7 s | 760 MB | 3.2 ms | 1.6 ms | 749 MB |
| braniewo_szeroki (240,000 entries, ground as heights) | 2.8 s | 1873 MB | 8.3 ms | 3.8 ms | 1541 MB |
| l053_noc | 9.4 s | 1405 MB | 5.9 ms | 2.5 ms | 1267 MB |
| Galicja_poludnie (41 million triangles) | 42 s | 2030 MB | 4.9 ms | 2.3 ms | 332 MB |

Most of the time of the processor is the renderer's; the stage takes 0.6 ms at most. Flying 600 m at 60 m/s through calkowo_noc
(`--fly 60 --headless-frames 600`) the longest frame took 9.5 ms. The first game with a vehicle works out where one can walk in it, up
to 1.5 s for each kind on other threads, and keeps it in the cache.

## Missing

- **Of the simulation**, which runs behind the picture ([`world::running`](src/world/running/mod.rs)): the blades of switches are drawn as
  they lay at the start. Compartments and cabs aren't lit inside. The animals are left out, since they aren't drawn. Models which are animated
  by a file of their own (`.vmd`) stand still.
- Saving a drive, the difficulty (it is the usual one), the driving log at the end, coupling by keys other than those of the original.
- Timetable window with the card of the SKSRJ, task and texts of a scenario, map, list of stations: they show what only the simulation
  has.
- Playing together: `--host` and `--join` are refused with a word to the player.
- **Of the sounds:** the lamp of the radio doesn't light as somebody speaks (`rsz-sim` doesn't tell the cab), other players aren't heard,
  the loose cantilevers of the original don't creak.
  Nobody has listened to any of it: it was checked by numbers. There is no window to lean out of, so a window of a cab is open only where
  the vehicle has one as a control (`universalN: okno...`).
- Not drawn: overhead lines by types (`rsz_track::catenary`) and the new shapes of rails and switches (`rsz_track::look`), which were being
  written beside this; the new roads (their lanes are tracks), the wind in the wires. Ground given as heights has under each triangle the
  material there is most of, without blending, and neither its patches nor its grass.
- The consent to the live weather is asked in every game, as there is no place for it among the settings of rsz-launcher-core.
- A screen of a Python script marked to be drawn once doesn't follow the vehicle, as in the original. The picture of a cab which isn't the
  player's own shows no universal buttons, and of a session only what the own machine knows.
- `run::DriverGuard` isn't used.
- Later: panels for authors, extra monitors, status in Discord, the diagnostic channel, macOS.
