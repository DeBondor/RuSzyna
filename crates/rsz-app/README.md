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
`--interface`, `--quality`, `--language`, `--torch`; besides `--mute`. `--help` has them all.

Keys: those of `rsz-input` (W A S D, Shift, Space, C, E, X, F, V, F5 for the views), and these of the game itself:

| key | what |
| --- | --- |
| Esc | the menu |
| F6 | the free camera, and back |
| F7 | time and weather |
| F8 | the times of the frames |
| F9 | the head is in the middle now (head tracking) |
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
| `stage::line` | the line from near: `rails` (tracks in 3D), `wires`, `built` (lines by types, power lines, new roads), `growth` (ground of heights, grass), `ahead` (what the train comes to). See "The line" below. |
| `camera` | eyes, behind the person, around the train, from above, beside a coupling, at the track, free. |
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

## The line

- **Tracks in 3D** (`rsz_track::look`). A square of 400 m of tracks near the camera is taken apart into chunks, each in the detail of its
  distance: fastenings to 25 m and sleepers to 180 m at High. Farther away, and until all chunks of the square are there, it is one model of whole rails and
  ballast. `graphics.track` sets the level; at "low" the tracks look as in the original. Blades are made anew while they move, the
  track of a turntable turns as an instance, tracks bent by the heat are worked out on another thread.
- **Ballast** (`content::stones`). Classic textures have sleepers painted on them. They are found by coming again and again along the picture, tell
  which sleepers to lay where the name of the texture doesn't, and the stones between them are laid over them, in the normal map as well.
- **Wires.** Those within 110 m are put into every frame and sway by the formula of the physics, thicker and paler with ice; within 15 m they are
  round. The others are lines of the scenery.
- **Built** squares of 120 m have three details: poles, brackets, tensioners, portals, power poles with lamps, roads, junctions, barriers.
- **Ground of heights** is `rsz_render::nature::GroundTile`: squares of 250 m nearer than 700 m, of a kilometre beyond. The feet walk on the same heights.
- **Grass in every scenery** is `graphics.grass_everywhere`, off by default as in the original. Trees sway by the names of their models.
- **Ahead.** Along the route of the player's train, as the switches lie, squares are loaded for the next minute though they are out of reach.

`content/proba` is a trial scenery for what no installed one has:
`ruszyna-game --game content/testowo --overlay content/proba --scenery proba_linia.scn`.

## Reading a scenery

`content::reading` reads the texts once and keeps them (`rsz_scenery::cache`, in `cache/sceneries`, 12 GB at most, the oldest go). From then on the
entries come from there, and the ground stays there: `GroundStore` reads a square when somebody is near. The simulation is made of the
same reading on a thread of its own (`Content::take_simulated`), begun before the picture has its materials.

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

The same on 25 December 2026, the old and the new program one after another while others were building beside them, 60 frames where the player
begins. "Drawing" is what a picture takes of the processor without the steps of the world, which a window has on another thread. The files
were read before, and "second" has the scenery in our cache.

| scenery | loading before | now: first, second | drawing before, now | card before, now |
| --- | --- | --- | --- | --- |
| td | 3.9 s | 1.8 s, 1.5 s | 4.9 ms, 2.5 ms | 2.4 ms, 2.3 ms |
| baltyk_skm1 | 4.3 to 5.1 s | 4.5 s, 2.7 s | 3.8 ms, 4.0 ms | 3.2 ms, 2.6 ms |
| l053_noc | 13.0 s | 9.3 s, 6.4 s | 6.6 ms, 5.9 ms | 6.1 ms, 5.7 ms |
| Galicja_poludnie | 104 s | 72 to 100 s, 5.1 to 7.2 s | 7.0 ms, 7.0 ms | 4.0 ms, 2.4 ms |

Flying 600 m at 60 m/s no picture took longer than 14.5 ms in l053_noc and 17.8 ms in Galicja_poludnie, 26.2 and 23.1 ms with the steps of the world.

## Missing

- **Of the simulation**, which runs behind the picture ([`world::running`](src/world/running/mod.rs)): the trains, the cabs and the events of
  the scenery make no sounds yet, and nobody speaks. The screens in cabs are
  dark, their compartments and cabs aren't lit inside. The animals are left out, since they aren't drawn. Models with an animation
  file of their own (`.vmd`) stand still, as in the original, which reads the file and does nothing with it; no installed scenery has one.
- Saving a drive, the difficulty (it is the usual one), the driving log at the end, coupling by keys other than those of the original.
- Timetable window with the card of the SKSRJ, task and texts of a scenario, map, list of stations: they show what only the simulation
  has.
- Playing together: `--host` and `--join` are refused with a word to the player.
- Captions come from files spoken through the sound of the world; the game itself says nothing yet.
- Of the line: the clamps on the wires of a line by types stand still while the wires sway; dust on poles and wires; the crossed pictures of
  grass of old sceneries aren't turned into blades; barriers of concrete and those on both sides of a post are kept, not drawn (nor does
  the original); a trackbed of a switch cut out of its texture. Wires farther than 110 m show no ice.
- The consent to the live weather is asked in every game, as there is no place for it among the settings of rsz-launcher-core.
- Head tracking as through a window moves the eyes but doesn't skew the picture: `rsz_render::Camera` has no way to.
- Real desks on a serial port aren't opened, `run::DriverGuard` isn't used, `Ctrl+Shift` may change the language of the keyboard.
- Later: panels for authors, extra monitors, status in Discord, the diagnostic channel, macOS.
