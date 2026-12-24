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
`--interface`, `--quality`, `--language`, `--torch`, `--set id=value` for any setting, `--autopilot`, `--stand x,y,z,yaw,pitch`
to put the player somewhere, and `--input` for keys, clicks and letters one after another; besides `--mute`. `--help` has them all.

Keys: those of `rsz-input` (W A S D, Shift, Space, C, E, X, F, V, F5 for the views), and these of the game itself:

| key | what |
| --- | --- |
| Esc | the menu |
| F1, F2 | the driving aid, the timetable: off, short, full |
| F3 | the task and the messages |
| Tab | the map |
| F10 | the trains, and the events the scenery has on keys |
| E at a vehicle | what can be done there by hand |
| F6 | the free camera, and back |
| F7 | time and weather |
| F8 | the times of the frames |
| F9 | the head is in the middle now (head tracking) |
| F11 | full screen |
| F12 | a picture; with Shift without the interface |
| [ ] | the vehicle the cameras look at |
| Ctrl + digit | to a kept place of the free camera, or keeps this one |

## Windows of a drive

What they show is plain data in `Scene::facts`, made by `world::running::facts` a few times a second and only while a window asks for it
(`Act::Watch(Wanted)`). What the player does in them goes back as `Act::Do` (an `Action` of `rsz-sim`), `Order::Place` or `Order::Sit`.

| window | file | what |
| --- | --- | --- |
| driving aid | `screens/aid.rs` | speed and limit, the next limit and signal in words, gradient, levers, pressures, voltage, current, force, the vehicle ahead, vigilance, SHP, slip. Each part can be switched off |
| next step | `screens/steps.rs` | the assistant of `rsz-cab` until the train moves, the steps of `rsz-ai` afterwards, with the key and a ring on the control, or an arrow towards it when it is out of sight; ticked off when done |
| timetable | `screens/timetable.rs` | planned and real times, delay, mass, length, radio; or the card of a SKSRJ timetable |
| task | `screens/task.rs` | the assignment, the orders, what was said last |
| map | `screens/map.rs` | `rsz-map` from above and as a schematic, stations with a search, orders by the rights of the player, "go there" on foot |
| trains | `screens/trains.rs` | look at one, take one over within 50 m of the camera, give one's own to the computer |
| at the vehicle | `screens/hands.rs` | coupler, hoses, adapter, hand brake, releaser, cock, setting, with why not |
| difficulty | `screens/realism.rs` | sets and single rules; locked when the host chose them |
| the drive | `screens/drive.rs` | mark, points lost, numbers, stops, events. On leaving it goes into `profile::Drives`. The report is a page in the folder `reports`, written by the world for `Act::Report`, from here or from the pause |

The map, the trains and the list at a vehicle are windows (`Menu::is_window`): the world goes on, and the keys of the vehicle work beside them.
The panels are kept in `panels.json` beside the settings. **A page of the settings for another part of the game**: implement
`screens::pages::Page` (a `Section` of `rsz-launcher-core`: ids, names, kinds, values) and give it to `Game::add_page`; nothing else is needed.
Pages whose entries `rsz-launcher-core` has already are there by themselves. The interface is laid out for 960x540 pixels at a scale of 1: on a
smaller picture the scale stops growing there, at 1280x720 with 1.33.

## Parts

| module | what |
| --- | --- |
| `content` | `Content::load` reads a scenery on the thread of the loading: with progress (`Watch`), stopped at any moment, faults in the log and in `Report`. The triangles are packed and go to a temporary file when they are many. |
| `world` | the line. `Scene` is all that is drawn and heard of a moment, `Act` what the player does, `News` what happened. `Runner` steps the world and the player on foot; `WorldThread` does it on a thread of its own and hands out two scenes blended to the time of a picture. |
| `stage` | keeps ground, tracks, models and the forms to walk on around the camera. Threads make them, the picture takes them in helpings of 3 ms, and lets go of what is far. |
| `camera` | eyes, behind the person, along the train from its front and its rear, at its wheels, around the train, from above, beside a coupling, at the track, free. |
| `play`, `game` | one scenery played; the whole program without its window. |
| `ui`, `screens` | our own kit, drawn after the picture: text (Fira Sans, SIL OFL), panels, buttons, lists, sliders, fields, focus by keyboard, scale. The screens are functions which give an `Ask`. |
| `sound` | wind, rain and steps on eight grounds, computed at the start; the voices go through rsz-audio. |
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

- **Of the simulation**, which runs behind the picture ([`world::running`](src/world/running/mod.rs)): the trains, the cabs and the events of
  the scenery make no sounds yet, and nobody speaks. The blades of switches are drawn as they lay at the start. The screens in cabs are
  dark, their compartments and cabs aren't lit inside. The animals are left out, since they aren't drawn. Models which are animated
  by a file of their own (`.vmd`) stand still.
- Saving a drive.
- The rules of a drive which runs can't be changed: `rsz_sim::Simulation` has no way to. A choice holds from the next drive on, and the window says so.
- The map shows the overhead wire with the power it had at the start, since `rsz_sim::Simulation` doesn't lend its wires. Orders for the lamps of a signal one by one
  (a tool of an instructor) aren't offered, and the route ahead as a strip (`rsz_map::Map::strip`) isn't shown.
- A stored drive has the type of the vehicle as its series, where the launcher knows the class of the skin.
- Playing together: `--host` and `--join` are refused with a word to the player.
- Captions and the list of what was said show what the world tells (`News::Caption`); the running world tells none before its sounds are played.
- Not drawn: overhead lines by types (`rsz_track::catenary`) and the new shapes of rails and switches (`rsz_track::look`), which were being
  written beside this; the new roads (their lanes are tracks), the wind in the wires. Ground given as heights has under each triangle the
  material there is most of, without blending, and neither its patches nor its grass.
- The consent to the live weather is asked in every game, as there is no place for it among the settings of rsz-launcher-core.
- Head tracking as through a window moves the eyes but doesn't skew the picture: `rsz_render::Camera` has no way to.
- Real desks on a serial port aren't opened, `run::DriverGuard` isn't used, `Ctrl+Shift` may change the language of the keyboard.
- Later: panels for authors, extra monitors, status in Discord, the diagnostic channel, macOS.
