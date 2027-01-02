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
`--interface`, `--quality`, `--language`, `--torch`, `--pointer`, `--programs`, `--set id=value` for any setting,
`--ini FILE` for the settings of an `eu07.ini` in this run alone, `--autopilot`,
`--stand x,y,z,yaw,pitch` to put the player somewhere, and `--input` for keys, clicks and letters one after another; besides `--mute`.
`--help` has them all. `-s`, `-v`, `-seed` and `-ini` of the original are understood as well. On Windows the game built with `--release` opens no terminal. It writes into the one it is started from, but PowerShell and `cmd`
don't wait for its end; `start /wait` and Git Bash do.

Keys: those of `rsz-input` (W A S D, Shift, Space, C, E, X, F, V, F5 for the views), and these of the game itself:

| key | what |
| --- | --- |
| Esc | the menu |
| F1, F2 | the driving aid, the timetable: off, short, full |
| F3 | hides all of the interface, and shows it again |
| Tab | the map |
| F10 | the trains, and the events the scenery has on keys |
| Ctrl+Shift+F12 | the debug mode and its window, on and off together (the command `DebugToggle`, which can be given another key). The mode has a switch in the window as well. In it the clock can be moved on and trains shifted; in a session only who leads it may switch it |
| E at a vehicle | what can be done there by hand |
| O on foot | the window of the conductor: the doors of the train, the signal to go, the next stops |
| E on foot | sit down, stand up, open; a click opens and uses things, but never sits down or stands up |
| Alt | the cursor, or looking around with the mouse. Without the cursor a click and the wheel work the control in the middle of the picture |
| F6 | the free camera, and back |
| F7 | time and weather |
| F8 | the times of the frames |
| F9 | the head is in the middle now (head tracking); it can be changed as any other key |
| F11 | full screen |
| F12 | a picture; with Shift without the interface |
| [ ] | the vehicle the cameras look at; in the laptop layout they move the camera down and up at the controls instead |
| arrows, Page Up, Page Down | at the controls: the head about the cab, or the camera of the view from outside; quicker with Shift |
| Ctrl + left, right | at the controls: the head out of the window while held, back along the train; with Shift besides, to the side |
| left click in a view from outside | the model of the scenery under the pointer does what the scenery has for it, as far as 1250 m; with Shift the second thing |
| Ctrl + wheel | the picture is magnified, and stays so; the middle button does it while held |
| Ctrl + digit | to a kept place of the free camera, or keeps this one |

### Two pictures for a frame

With `graphics.frame_generation` the window gets two pictures for a drawn frame: the one between it and the last one, then its own
(`shell/window/pairs.rs`; how it is made is in [`between`](../rsz-render/src/between/README.md)). The screen keeps the beat (VSync), as `wgpu` has no
other clock for pictures. `metalfx` instead of `x2` lets Apple's library make them on a Mac with macOS 26; elsewhere it is the same as `x2`. `pace/pairing.rs` decides from frame to frame: nothing is made while the computer keeps up with the screen by itself, in menus, in a
pause, while loading, after a jump of the camera or the clock, and below 8 frames a second. The counter of frames shows both numbers.

What it costs, by a simulated screen (`pace/pairing/tests.rs`): at most half as many frames are drawn as the screen shows pictures, and what the controls do is seen up to
a picture and a half of the screen later. `graphics.low_latency` reads the controls later and takes most of that back where there is time to spare; without VSync it
lets no more than one frame wait for the card.

## Driven by a tool

A build with the Cargo feature `diagnostics`, which is off by default, can be looked at and driven by a program on the same computer. Without the
feature nothing of it is in the program, and its options are unknown; with it, but without the options, nothing is opened.

```
cargo build -p rsz-app --features diagnostics
ruszyna-game --diagnostics-port 7007                         # 0 takes a free port; the log tells which
ruszyna-game --headless-frames 3600 --diagnostics-port 0     # without a window, and so without --screenshot
ruszyna-game --input-script selftest.txt                     # input from a file
```

It listens on 127.0.0.1 only. A tool says `auth <token>` first: the one of `--diagnostics-token`, or the one the game makes and writes to the log
(`diagnostics: token ...`). The commands are in the [README of rsz-diagnostics](../rsz-diagnostics/README.md), and `tools/diagnostics/ruszyna_mcp.py`
offers them to MCP clients. For 5 seconds after a mouse command of a tool the player's own mouse is ignored, and what a tool holds is let go when it
is gone. A script begins once the scenery is there; from its first input on the player's own keys and mouse are ignored. `command` does what the key
of the command does, so `pausetoggle` opens the menu. `tests/diagnostics.rs` plays both in Testowo (`--features diagnostics -- --ignored`).

## Windows of a drive

What they show is plain data in `Scene::facts`, made by `world::running::facts` a few times a second and only while a window asks for it
(`Act::Watch(Wanted)`). What the player does in them goes back as `Act::Do` (an `Action` of `rsz-sim`), `Order::Place` or `Order::Sit`.

| window | file | what |
| --- | --- | --- |
| driving aid | `screens/aid.rs`, `line.rs`, `levers.rs` | in the lower right corner: speed and limit, over them the next signal or limit in words, what is wrong, and the handle moved last for 2.5 s. When it is full (F1), slim rows besides: up to three things ahead, levers, pressures, gradient, and the engine for who wants it. Each part can be switched off |
| next step | `screens/steps.rs` | the assistant of `rsz-cab` until the train moves, the steps of `rsz-ai` afterwards, for who has "first time" as their experience: one line with the key, why after 12 s, and a ring on the control, or an arrow towards it when it is out of sight; ticked off when done |
| lesson | `lesson`, `world/running/lesson.rs` | a file `name.lesson.json` beside the scenery teaches driving one thing at a time: it stands where the next step does, whatever the experience of the player, with its number, its key and the ring. Done things get a tick, undone ones come back. A step with a `view` turns the head there and brings the eye to it. "Stop the lesson" is in the pause; a file with a mistake goes to the log, and there is no lesson |
| timetable | `screens/timetable.rs` | in the upper right corner the time and the next stop; as a column (F2) planned and real times, delay, mass, length, radio; or the card of a SKSRJ timetable |
| task | `screens/task.rs` | a page of the pause: the assignment, the orders, what was said last |
| conductor | `screens/conductor.rs` | going on duty, the doors by their sides with the platform marked, the signal to go with the time until it may be given, the next stops |
| map | `screens/map.rs` | `rsz-map` from above and as a schematic, stations with a search, orders by the rights of the player, "go there" on foot; a route from a signal to another one or to a track, with why it can't be set, and back (`screens/map/card.rs`); for an instructor single lamps, obstacles, end signals, commands to a driver and the repair of a coupler (`screens/map/tools.rs`) |
| trains | `screens/trains.rs` | look at one, take one over within 50 m of the camera, give one's own to the computer |
| a vehicle | `screens/vehicle.rs` | from the list of trains, and on through the vehicles of its train: all values of `vehicleparams.cpp` in groups, five times a second; buttons for the radio-stop, repair, the start, the main reservoir, the brake pipe, the releasers, 500 m on or back; the switch of its physics log, which goes to `physicslog` in the player's folder |
| debug | `screens/debug.rs`, `debug/lay.rs` | the twelve pages of `rsz-panels`, made on the thread of the world (`world/running/panels.rs`) ten times a second and only while the window is open; a guest reads, and every change goes by the rights of the session |
| at the vehicle | `screens/hands.rs` | coupler, hoses, adapter, hand brake, releaser, cock, setting, with why not |
| difficulty | `screens/realism.rs` | sets and single rules, which hold at once in the drive which runs (`Act::Rules`); locked when the host chose them |
| the drive | `screens/drive.rs` | mark, points lost, numbers, stops, events. On leaving it goes into `profile::Drives`. The report is a page in the folder `reports`, written by the world for `Act::Report`, from here or from the pause |

How much of the picture the interface may cover is in `docs/DESIGN.md` ("In the game"), and `screens::hud::tests::at_rest_the_window_stays_free` keeps it so. The pause and its
pages are one panel at the left edge (`screens/page.rs`), the windows of a drive stand at the right one.

The map, the trains, the panel of a vehicle, the debug window and the list at one are windows (`Menu::is_window`): the world goes on, and the keys of the vehicle work beside them.
A key the player or the layout has given to something else isn't taken by the game (`game::hands::is_given`). The panels are kept in `panels.json` beside the settings. **A page of the settings for another part of the game**: implement
`screens::pages::Page` (a `Section` of `rsz-launcher-core`: ids, names, kinds, values) and give it to `Game::add_page`; nothing else is needed.
Pages whose entries `rsz-launcher-core` has already are there by themselves. The interface is laid out for 960x540 pixels at a scale of 1: on a
smaller picture the scale stops growing there, at 1280x720 with 1.33.

## Windows beside that of the game

All of them are off as the game comes, and then nothing is asked for in a frame but whether they are on. None of them is there with a headset.

- **The world on other monitors** (`graphics.extra_monitors`): each fills its monitor. Without a list every other monitor shows what is beside the picture
  of the game, by its place on the desktop and turned by `graphics.monitor_angle`. `graphics.extra_views` has the entries of `extraviewport` of the original,
  with `;` between them: monitor (as the log of the game tells it), width, height, range, and the corners of the screen and the eye in metres; `MAIN` is the
  window of the game itself. The size says how fine it is drawn.
- **Screens of the cab** (`graphics.screen_windows`, `graphics.screen_views` with the entries of `python.viewport`) and **panels** (`graphics.panel_windows`):
  the page "Windows" of the settings opens and closes each, and has "before other windows". Where they stood is in `windows.json` beside the settings. A screen
  shows the texture the cab has, and a click there is a touch of the screen.
- `apart` says what they are, `game::apart` which there are and what is in them (`Game::apart`, `Game::end_with`, `Game::of_apart`), `shell::others` opens them.
- **No window waits for another** (`shell::presenter`): each has a thread which gets its next picture, and the game draws only into those which are there. They
  are never shown with `Fifo`, for showing one holds a lock of the card: with `Mailbox`, or else `Immediate`, which may tear. The picture of the game is shown first.
- A monitor which isn't there or is pulled out is told once, in the log and to the player; the monitors are looked at each second. While the window of the
  game is folded up the others keep their last picture.
- A monitor of 1920x1080 more takes 1.0 ms of the card and 0.8 ms of the processor at the medium level in Testowo (RX 9070 XT, without a window, other builds
  running). A screen or the map more is lost in the noise of the processor's times; the times of the card don't count their one pass. Measured by `tests/apart.rs`.

## Parts

| module | what |
| --- | --- |
| `content` | `Content::load` reads a scenery on the thread of the loading: with progress (`Watch`), stopped at any moment, faults in the log and in `Report`. The triangles are packed and go to a temporary file when they are many. |
| `world` | the line. `Scene` is all that is drawn and heard of a moment, `Act` what the player does, `News` what happened. `Runner` steps the world and the player on foot; `WorldThread` does it on a thread of its own and hands out two scenes blended to the time of a picture. |
| `stage` | keeps ground, tracks, models and the forms to walk on around the camera. Threads make them, the picture takes them in helpings of 3 ms, and lets go of what is far. Models with lamps, a clock or seasons are sent with each picture only while something of them changes (`objects::lively`); after some seconds without a change they are sent once, by `Scenery::add_changing`, and look the same. The livery of a kind of vehicles which comes for the first time is read by a thread, too. |
| `stage::figures` | the people of the installation the players look like (`models/posers`), with the bones found in them. The role chooses the clothes: a vest for who shunts, a suit for conductors and dispatchers. |
| `stage::line` | the line from near: `rails` (tracks in 3D), `wires`, `built` (lines by types, power lines, new roads), `growth` (ground of heights, grass), `ahead` (what the train comes to). See "The line" below. |
| `camera` | eyes, behind the person, along the train from its front and its rear, at its wheels, around the train, from above, beside a coupling, at the track, free. |
| `play`, `game` | one scenery played; the whole program without its window. |
| `xr` | the game with a headset: see [With a headset](#with-a-headset). |
| `portrait` | side views of vehicles for the launcher, see [Pictures for the launcher](#pictures-for-the-launcher). |
| `phone` | local-network HTTP/SSE server and QR panel (`Menu::Phone`) for the live/paper/SKSRJ timetable and interactive cab screens on a phone or tablet (`general.phone_view`, `general.phone_port`, off by default). Splits dual displays sharing one texture (`taps`) and routes taps to overlaid cab buttons (by the mouse bindings of the player) or screen scripts. It listens only while a drive is played, and each has its own code. **Meant for a network one trusts**: data, pictures and taps are encrypted, but the page itself comes over plain HTTP, as no certificate is trusted for a local address, so whoever can change the traffic there (not only record it) can give the phone another page and take the key. |
| `ui`, `screens` | our own kit, drawn after the picture: text (Instrument Sans, with Sofia Sans for letters it lacks, both SIL OFL), panels, buttons, lists, sliders, fields, focus by keyboard, scale. The screens are functions which give an `Ask`. |
| `sound` | what is heard, through rsz-audio: wind, rain and steps of the game itself, all of them recordings, and the running scenery (see [Sounds](#sounds)). |
| `fireworks` | the night of the New Year's Eve: shells from 23:45 to 00:07 by the clock of the scenery, drawn by `rsz_render::fireworks`, heard by `sound/fireworks.rs` as late as sound needs. `graphics.fireworks`, on as in the original (`fireworks`), takes them away; outside of these minutes one comparison is made. |
| `discord` | what friends see in Discord: `words` makes the lines and pictures of a moment, `game::friends` finds the moment and answers who asks to come. The line itself is `rsz-discord`. |
| `game::hours` | the time at Steam, counted by `rsz-playtime` in a process of its own (`--playtime`). |
| `live` | the weather of now at the place of the train, from Open-Meteo, with the date and the clock of now, which can't be set then. Nothing is asked before the player agrees. |
| `shell` | window, pacing of the frames, a lost card (`recovery`: five tries with growing pauses, then the drive is saved and the game ends), the guard against crashes of the graphics driver (`guard`), the log, the terminal the game was started from (`console`), `--headless-frames`, and in builds for tests `diagnostics` (see [Driven by a tool](#driven-by-a-tool)). |

`tests/running.rs` sits down in a locomotive and drives it off by nothing but the keys the panel names; with `-- --ignored` it does the same
in four vehicles of an installation. `tests/testowo.rs` walks through Testowo without a card, `tests/pictures.rs` draws it (and passes without a card),
`tests/installation.rs` reads sceneries of an installation (`-- --ignored`; `RSZ_SCENERY` names others, `RSZ_SCRATCH` a folder for the
temporary files).

`tests/joined/` plays the whole game on a small line of its own: the weather and the clock of now, a pause at the beginning, screens a scenery does
without, its climates, the debug mode, the other cab by a key.

What a setting, a key, a sound or an event ends in is checked to the end by `tests/taken.rs` (nobody forgot an action or a sound), `tests/unread.rs`
(keys, in the picture), `settings::tests` (each setting changes something), `tests/on_foot.rs` (every step is heard as the foot comes down), `tests/own_sounds.rs` (how loud the sounds of the game itself are; `--ignored` beside
recordings) and `tests/scenery_events.rs` (what events do to models; `--ignored` goes through all sceneries of an installation in three minutes).

## When nobody sees it, and when the card is gone or full

- **Folded up or covered.** The window calls `Game::frame_unseen` ten times a second in the place of `Game::frame`: all goes on but the drawing. What was
  held is let go with the focus, the sound and the pause are as `sound.in_background` and `interface.pause_in_background` say. That pause stops
  the world of who plays alone until they return, and one they made themselves stays; in a session there is none, whoever leads it (`tests/unseen.rs`).
- **A lost card** is asked for at once, and again after 1, 2, 4 and 8 seconds (`shell::recovery`); after a minute of pictures the count begins anew.
  Until then `Game::frame_without_card` lets the world of who plays alone stand still, and a session go on. When all tries fail the drive is
  saved as it is by itself from time to time, and the game ends with a fault, which the launcher shows.
- **A full card.** A texture or a model which finds no room makes the renderer keep less and take textures in half their size. Anything else
  which finds none makes the game begin on the card anew, as after a loss, with half as much on it. The player is told once
  (`say.card_full`). Unless the player chose `graphics.memory`, textures and models get two thirds of the memory of the card at most.

## With a headset

`graphics.headset` (off at first) lets the game look for a headset with OpenXR when it starts, through `rsz-xr`. **It was never tried with a
device**, only with the stand-in `MockHeadset` (`tests/headset`).

- **Start.** `xr::start` asks the runtime before the graphics card is opened, for the runtime makes the device or names the card. Without a headset the
  player reads why, and plays in the window. While the setting is off nothing is loaded.
- **Eyes.** `game::headset` waits for the headset at the beginning of each frame, and `xr::draw` draws both eyes in the place of the window, which
  shows the left one. The seat is where the eyes of the player are without a headset, level with the ground and turned by the mouse. Motion
  blur and fringes are off.
- **Interface.** It is put together as for a window of 1280x800 and stands on a sheet before the seat; a page opens where the head is turned
  to. Over a page the trigger presses, the grip goes back and the stick scrolls. The mouse works on it, too.
- **Hands.** Trigger and grip work what the beam points at in the cab, as `m_buttonbindings` of the original says. On foot the trigger is a click. The
  button for the middle of the view, or its key, sets it. The stick raises and lowers the seat, which is kept in
  `graphics.headset_height`.
- **Taken off** the game goes on in the window, and comes back when it is put on. **Lost**, it stays there until the next start. What a hand held is let
  go in both cases.

## The simulation behind the line

`world::running` has it. The simulation reads the scenery for itself, since it keeps other things of it than the picture does, and gets
the weather and the forms people walk in from the game. One of its frames is two steps of the runner; the step between shows the trains
half way. The runner walks the player, and the simulation is only shown where they are. Who sits down on the seat of a driver takes the
cab. Who gets up keeps it while they stand in it (`Scene::stands`): the keys walk, and the mouse works the controls around them, some of
which are out of reach from the seat. Who walks away leaves it, and the train is braked. `Scene::driving` is the panel of the driver, with the advice of `rsz_cab::Cab::advise`.

## The shaking of a vehicle

`rsz-sim` moves the head of whoever rides in a vehicle (`VehicleView::shake`): by the curves, the joints, the uneven track, the bogies, the
engine. `camera::shake` puts it on the eyes and on the view from behind them inside a vehicle, as `driver_mode::update` does. As there,
only the eye moves, the vehicle and its cab stay, and what the mouse points at is worked out from the shaken eye. Views from outside stay
still; in the original they shake as well. The setting `general.cab_shake` goes from 0, which is off, to 1. Head tracking comes on top.

## The line

- **Tracks in 3D** (`rsz_track::look`). A square of 400 m of tracks near the camera is taken apart into chunks, each in the detail of its
  distance: fastenings to 25 m and sleepers to 180 m at High. Farther away, and until all chunks of the square are there, it is one model of whole rails and
  ballast. `graphics.track` sets the level; at "low" the tracks look as in the original. Blades are made anew while they move, the
  track of a turntable turns as an instance, tracks bent by the heat are worked out on another thread.
- **Ballast** (`content::stones`). Classic textures have sleepers painted on them. They are found by coming again and again along the picture, tell
  which sleepers to lay where the name of the texture doesn't, and the stones between them are laid over them, in the normal map as well.
- **Wires.** Those within 110 m are put into every frame and sway by the formula of the physics, thicker and paler with ice, each span in the gust which goes over it; within 15 m they are
  round. The others are lines of the scenery.
- **Built** squares of 120 m have three details: poles, brackets, tensioners, portals, power poles with lamps, roads, junctions, barriers.
  A lamp on a pole is the model the catalogue of its lamps names (`powerline_catalog.txt`, in `data` or beside the models), lit or dark by the
  submodels `light_on` and `light_off`; one without a model is a plain housing. They go on at dusk, blink or stay off as the pole says (`stage::lights`).
- **Laid** (`line::swept`, `line::laid`). What a scenery bends along a track or a road (bridges, buildings, platforms, walls: `sweep`), and the models of sleepers and
  timbers a track names, in squares with three details by distance. `graphics.laid_models` says how far each goes; "off" draws no sweeps.
  One stands and walks on the sweeps (`content::footing`), whatever that setting says.
- **The joints of the rails** (`line::warmth`) open and close with the heat of them. Once a gap differs by 0.25 mm the tracks are laid again on a
  thread of the jobs, and the chunks with joints near the camera are made anew.
- **Models of the format EU07M** (`content::behaviour`): the variants, the lamps, the springs and the pendulums of their components are in the
  picture, and the coarser shapes of the file are drawn from afar. A model without any has no `Behaviour`, and costs nothing.
  A track without a rail profile of its own takes `railprofile_default` of the installation where there is one, as in the original.
- **Obstacles** an instructor put onto a track are drawn from `Scene::obstacles` with the model given (`stage::objects::obstacles`).
- **Disconnectors** of an overhead line (`stage::line::levers`) have a blade each, drawn apart from the pole: it goes over in 1.5 s. One points at it
  from as far as one sees it, the label says how it stands and what a click does, and the click is `Action::Disconnector`, also of a guest in a session.
- **Ground of heights** is `rsz_render::nature::GroundTile`: squares of 250 m nearer than 700 m, of a kilometre beyond. The feet walk on the same heights.
- **Ground up to the horizon** (`stage::far`) is `graphics.far_terrain`, off by default as in the original. A thread makes its heights once the scenery is there,
  from the files of terrain (`_ter.scm`, `.txtf`) or the ground of heights, and keeps them in `cache/far` of the player; sceneries with their ground
  in other files have none. Tiles are made on the threads of the stage. Which parts are drawn is worked out anew when the camera has gone 20 m, a square
  of near ground came or went, or a tile came. Far ground is left out where all nine squares around a place are drawn from near; under the
  outermost squares it lies behind them, so nothing shows through where the two meet.
- **A globe** (`stage::globe`) is `graphics.globe`, off by default. The world stays on the plane; the renderer lays the picture on the globe of
  `Content::planet`, and the sun, the moon and the stars are those of the place of the camera. Each player of a session has the own wish, and
  it counts from the next loading. What is under the pointer and the names over heads go by the plane: 1 m of height at 4 km.
- **Grass in every scenery** is `graphics.grass_everywhere`, off by default as in the original. Trees sway by the names of their models.
- **Generated trees** (`content::trees`, the crate `rsz-trees`). A model named `treegenx/<species>_h<height>_<form>_v<number>` has no file: all such trees
  of a scenery are grown while it loads, on all processors, and kept in `cache/trees` of the player, 256 MB at most; the stage reads
  them there on its own threads, and bodies bump into the trunk. `graphics.trees_for_flat`, off by default as in the original, puts one in the
  place of each old tree of two crossed pictures (`tree.inc`, `treesmall.inc`, `treebig.inc`): `ClassicFiles` gives these three files another text, and
  the scenery is kept apart for it, in `cache/sceneries-trees`. The trees so made come behind all models of the scenery itself, whose numbers
  events and other players know. `graphics.trees_for_models`, off as well (`treegenx.classicmodels`), does the same for
  `tree.t3d` and `tree_small.t3d` placed as models with the picture of a tree: each is as tall as it was, and the entries of the scenery stay as they are. `graphics.tree_*` say how they are made (season, leaves, detail, wind, light through leaves), from the next loading
  on, and which level casts the shadow and how the levels change, at once.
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
7. Submodels which nothing changes are melted together for the card. What `parts` or `works` changes has to be among those
   `stage::controls::apart` names, or the player never sees it. `vehicles[].works.load.kind` chooses the model of the load.

`cargo test -p rsz-app --lib _tests:: -- --ignored --nocapture` with `RSZ_MASZYNA_DIR` and `RSZ_SCRATCH` asks this of all vehicles of an
installation, `RSZ_ONLY=ep07` of some: `seen_tests` (what the world changes is a part of its own), `clicks_tests` (a click moves the
control), `dials_tests` (a needle points where the file says), `moving_tests` (wheels, doors, wipers and the like move).

## Playing together, saving, going on

`session` has it. The running world holds a `Party`: the simulation with whoever shares it. It steps and acts alike whether the player is
alone, leads (`lead`, over `rsz_sim::net::HostBridge`) or visits (`visit`, over `ClientBridge`).

```
ruszyna-game --scenery td.scn --host --reach local --players 4 --ask    # others come in; the password is in RUSZYNA_PASSWORD
ruszyna-game --join ruszyna://... --player Ann                          # on foot, near the host
ruszyna-game --join ABCD-EFGH-JKLM --vehicle EU07-004 --role shunter    # in a cab nobody drives, asking for a role
ruszyna-game --continue 2026-12-24-21-04                                # on with a saved drive, alone or with --host
```

- **Coming in**: the host says what is played, the files are compared (`sessions::{offer, answer}` of rsz-launcher-core), the scenery is loaded,
  the state of the world comes. Without `--vehicle` a guest stands at the camera of the scenery nearest to the host, or beside the train.
- **Keys**: Shift+F2 the window of the session, Enter to write, V to speak (held), Ctrl+Shift+F9 saves. The pause menu has the session and the saved drives.
- **Time** belongs to the host. A menu doesn't stop it. While it stands still people walk, always by the clock on the wall.
- **Accidents**: whoever is struck goes back to where they came in; in a session the host puts them there, once in two seconds at most.
- **Rules**: `session::rules` makes those of the simulation from the settings of the player. The host's go to everybody, also when they change them while
  the drive runs. The buttons of the panel of a vehicle need the right `Spawn`, the radio-stop `Events`: the host has both, a moderator too.
- **A lost line** is made again by itself for a minute and the player gets their train and desk back. After that a window says why, with "Join again".
- **Voices**: `session::voice`. The microphone is opened on a thread of its own while the key is held and only after a question was answered with yes.
- **A saved drive** is the state of the simulation, what the scenery was read by, where the player was, and the trains the machines of others
  moved. It is a copy between two frames; packing and writing go on beside the game. The game saves by itself every few minutes of play
  (`general.autosave_minutes`). In a session only the host can. Going on alone, the trains the others drove go to the computer.
  What has changed in the scenery since is told at the beginning, or why the drive can't go on.

`tests/session.rs` plays real games against each other over 127.0.0.1. `--trial FILE` does the same with separate programs, without a card: the lines
it takes are at the top of `src/session/trial.rs`.

## Pictures for the launcher

**Side views.** `ruszyna-game --portraits` has no window. It reads wishes from the standard input and answers each on the standard output, one line of JSON
for one, in their order; the lines and the types are those of `rsz_launcher_core::portraits`, and the README of `rsz-launcher-core` shows them. `--game`, `--home` and the add-ons are as in
any start. A line which is no wish gets a fault as its answer, one longer than 64 KiB as well, and the program ends when the input does. It leaves no log and no
mark of a run, and its faults don't count against the effects of the game.

`portrait::Artist` draws: `sitter` is the vehicle at rest (brakes on, lamps dark, doors shut, pantographs down, nobody in it, no cab), `studio` a camera 950 m away
with a narrow angle, a soft light from above and before the side, and no ground. Each vehicle is drawn twice at four times the size, before a white wall and before a black one. What is the same in both
is the vehicle, and what differs is transparent (`matte`), so edges have no colour of any background. A grey card measured once makes white
white. Under the frame the darkest colours are lifted, or a black bogie would be a hole. Windows one could see the page through get dark glass (`panes`). Sheets with a painted shadow under a vehicle, and parts hidden in the ballast, are left out. Textures are
read no larger than the picture needs. When the look is changed, raise `rsz_launcher_core::portraits::LOOK`, or the kept pictures stay.

**Postcards.** When a drive begins, `game::postcard` takes one picture of the player's train from outside, 1920x1080 without the interface, for the lists of the
launcher. It does so behind the loading screen, a small piece in each frame, once the surroundings are there: up to sixteen places beside the head of the train
are tried, those on the side of the sun first. What stands before the train is read from the depth of a small picture. Without a good place, in a night in which the train
can't be seen, in the safe mode and after 3.5 s there is none, and the last one stays.

A drive saved by hand has a picture of what is seen, without the interface and at least 1600 pixels wide.

## Displays

[`displays`](src/displays/mod.rs) has the pictures scripts draw: the screens of cabs, the signs with the destination, the boards of stations.

- `watch` stands beside the simulation and puts what the scripts are told into `Scene::displays`: ten times a second for the cab the
  player sits in or stands near (9 m), twice for signs, timetables and the skins events gave to models. A cab nobody sits in is set up
  in a copy of the vehicles, for sitting down works switches.
- `Displays` tells the scripts (`artists`: Python in `rsz-pyhost`, Lua and WebAssembly in `rsz-script`), has their pictures made ready for the
  card on other threads, and lays them on. The faces of the screens are a model of their own a hair before the old ones (`faces`), so the
  models stay shared. Without voltage a display is black, and a sheet or a strip of paper isn't there.
  A display shines as strongly as its submodel says (`light_level`), or as the room it is in is lit.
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
scenes), the cabs with somebody at their desk near the listener, the sounds the events keep going, the rails. `sound::running` plays it on the thread of the game and
tells through `Ears` where one listens from. Without sound nobody listens, and only the texts of what is spoken are worked out.

| module | what |
| --- | --- |
| `sound::trains` | `vehicle/dynamic/sounds.cpp` rule by rule: `power` the engine and the motors, `brakes` with the converter and the compressors, `body` the wheels, curves, doors, horns and couplers. Sources are made as one comes near, six at a look. |
| `sound::trains::steam` | the beats, the blast, the safety valves, the blower, the cocks and the injectors of a steam locomotive, if its `.mmd` names them. `tests/steam.rs` drives one made up there. |
| `sound::cab` | what `rsz_cab` says plays, the radio, the broadcast receiver: of the cab of the player, and of up to two others within 40 m, whoever drives there. |
| `sound::scenery` | the sounds events play, conductors, messages by radio. |
| `content::loudspeakers` | which sounds of a scenery are announcements of a station though their range is -1, everywhere: they are heard 500 m around it. |
| `sound::ears` | in which cab one listens, between them, at an open window or door, or outside. |
| `sound::footfalls` | feet, jumps, landings, rungs and clothes, of the player and of the others alike. |
| `sound::recorded` | the recordings the game carries, all CC0: `assets/sounds/SOURCES.md` names each with its author and address. |
| `sound::rain` | `data/sound_overrides.txt` and the rain of the installation. |
| `sound::made_world` | our own vehicles and Testowo have no recordings, so theirs are made in code; a file of the same name in `sounds/` takes their place. No vehicle or scenery of an installation ever gets one of them. |
| `world::running::noises::speech` | the texts beside the recordings (`-pl.txt`, `-en.txt`), told as `News::Caption`, also without sound: in the language of the player, or else in Polish. Those of the devices of vehicles and cabs come from the mixer, by `Ears`. |

Nothing the game adds to an installation is made in code. What it takes from there: `wind_cold` and `wind_soft_interior` from a fresh wind on,
`rain-sound-loop` and, under a roof, `rainsound_default`, `24150_eu07_drzwi_otwarcie` and `_zamkniecie` for doors without a sound,
`8522_motorak_wiper_from_park` and `_to_park` for such wipers, `gwizdek` and `gwizdek02` for who gives the signal without a recording.
Where a file is missing there is silence. Its own recordings are the steps on nine floors (snow and wet stone by the weather, rubber in cabs
and coaches), landings, cloth, the arc of a pantograph, the shutter and the press of a button. A file `sounds/ruszyna_gravel_walk_1.ogg` and
the like takes the place of one.

What the original does by the picture is taken for sixty pictures a second, whatever there are. Other differences from it: a vehicle which
comes into earshot doesn't sound its switches as if they had just been thrown; in a cab without a `runningnoise:` the wheels are heard
through the walls instead of not at all; an open door beside a passenger lets the outside in as an open window of a cab does; the turbo
isn't heard dying away as a scenery begins.

The broadcast receiver has the stations of `fmradio.txt` in the folder of the game or of an add-on (a line for each: name; address;
MHz). No such list comes with the game, and without one nothing is asked of the network.

`Sound::set_mixing` takes what the settings have, `Sound::set_details` the rest of what the original lets one choose: the language of the
texts, the device, Doppler, muffling, the air, the limiter, the resampler, the mixing rate, the receivers with their list, the singing of
the rails. `WorldSound::arcs` takes the arcs the pictures have, for every picture.

`tests/sounds.rs` hears Testowo from the cab, as a passenger and by radio, with the sound going into a buffer. With `-- --ignored` it
drives EP07-424, EN57-636 and SM42-907 of an installation, prints which sounds began with what volume and pitch, and fails if one which
sounds once never ends. Measured there, beside other work: a look takes 0.12 to 0.25 ms with 13 vehicles within 100 m and 54 within
earshot (zwierzyniec_sm42), 0.26 ms with 61 and 141 (baltyk_skm1); a frame of the world takes 0.1 and 0.4 ms more on its own thread.
`world::running::noises::heard_tests` measures in the mixer how loud each sound is for the driver, an assistant in the cab and passengers
in the cars behind, on the machine which moves the train and on another one in the session, and wants both alike; with `--ignored` for an
Impuls 45WE of an installation. `RSZ_HEARD` names a file which gets the tables. `tests/game_sound.rs` hears the whole game; `RSZ_APP_SOUNDS` names a folder which gets it as `.wav`, to be listened to.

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

## What the effects of the renderer are told

`stage::effects` fills the inputs of the effects of `rsz-render` in every frame. Each part keeps what it needs from picture to picture and takes the
rest from the `Scene`; `Effects::put_into` lends all of it to the frame.

| file | what |
| --- | --- |
| `air` | the four heaviest layers of clouds of `rsz-weather`, the wind up there, patchy fog |
| `smoke` | the sources of smoke in the models, by the templates of `data/`: chimneys always, engines as `Works::exhaust` says; what trains whirl up (snow, leaves, dust and water as they lie on the tracks); arcs at the pantographs, as `data/traction_arcing.txt` says; the snow trains leave in the air |
| `ground` | snow, water, ice; puddles which fill in a rain and dry in some hours; the roads around, which are kept clear, and the tracks with what came onto them since a train (`ways`, from `Scene::swept`); marks of feet, tyres and flanges |
| `glass` | the panes of the cab, or of the body where the cab has none; wipers, rain, frost, breath; insects, by the pictures of the installation (`textures/fx/bugs-atlas`) where it has them and as spots of their own where not, before the glass |
| `wipers` | the wipers which are in the model of a vehicle whose definition names none: found by their shape, taken out of what they are a part of, and moved |
| `lights` | the lamp of the cab, the fire of a steam locomotive through its open door, lit compartments, the cab light goes from wall to wall in, the light at the vehicles; a stop-gap for tunnels on cards which don't work it out |
| `shelter` | the four nearest of the vehicles, halls and roofs it doesn't rain in |
| `beasts` | deer, boars, sparrows, ravens, butterflies, flies and moths, drawn by `rsz_render::animals`: the figures of `rsz-wildlife`, or the models of the installation for the movements it has them for |
| `known` | what of a model all these need, worked out once while it is read |

`Scene::vehicles[].works` ([`world::works`](src/world/works.rs)) and `Scene::weather.air` are what the world says for it. `stage::rooms` lights the
compartments and seats the passengers. Everything seen from above, by the snow and by the dark places, has to cast shadows and stand in the
`Scenery` of the renderer, the ground too. Materials with holes are left out there, for snow falls through trees: `known::mark_whole` finds the parts of
models whose own piece of such a texture has none, or a roof with a window in another corner of its texture would keep nothing off.

Settings: the levels of `graphics.*` go to the parts of the renderer in `settings.rs`. The upscaler, the frame rate to hold, the marks of a lens and
single effects are `settings::wishes::Wishes`, kept in `picture.json` beside the settings; `Wishes::section` gives them in the types of the
launcher's settings for a screen, and `Ask::Set` takes their ids. `lens.shadow_rank` is the `shadow.rank.cutoff` of the original:
materials of a higher `shadow_rank:` cast no shadow. `lens.plant_shade`
makes the plants of a scenery lighter and darker from place to place, and is off as there. `lens.fixed_daylight` keeps the sky at half past ten; `graphics.winter_textures` off
makes the winter an autumn with snow on it, from the next loading (`Content::season`). `--set ID=VALUE` sets any of both kinds for `--headless-frames`.
`graphics.fine` is laid over the levels by `settings/fine.rs`, and the wishes over that. What counts from the next loading (rail joints, number plates,
poles seen from afar, the size of textures, `splinefidelity`, the buckling of the tracks) goes with `content::Wish::making` and `buckling`;
`realism.fine` goes with the rules. Without `general.random_seed` each drive in a window has another seed, and one without a window has 0.

`tests/effects.rs` looks at the pictures of the whole game with the running world: snow, arcs, animals, glass, lamps, insects. Its ignored `tour` goes
round a scenery of an installation and leaves pictures in `RSZ_APP_PICTURES`.

Wipers: few definitions name some, but nearly every model has them, as a part of its details or of its whole body. `wipers` finds them among the
triangles over the panes ahead: what hangs together, lies on the outside, is long and thin and has an arm which goes over the edge of the glass. The
strip across the end of the arm is the blade, the other end is the pivot; two rods beside each other carry the blade without turning it, each about its
own hub, and what drives them stays where it is (`rods`). It turns to the side where it stays on the glass and goes over what the driver looks through.
Nothing goes through anything: `clearance` keeps the surfaces around the pane, lifts the blade over glass which bulges, and ends its way before a post
or the frame; two wipers which would meet are one ahead of the other, or turn back sooner (`look::keep_apart`). Where the blade ends up to
24 cm beside the view of the driver it wipes that much farther than it reaches (45WE). What is found is taken out of its submodel into one of its own when
the cab or the wet body is read, once for a kind (`WiperShelf`, some tens of milliseconds). The body with moving wipers is drawn for the vehicle the
player is in and for those within 120 m whose wipers work. A cab whose model has no wipers gets none. Neither rain nor snow
falls on its glass then, as in the original, for the driver would soon see nothing; and no hint tells of a key for them.

Only the glass of the cab the player sits in, or sat in last, has water. Glass which is no part of a window (`known::on_panes`), as that of a gauge, stays dry. A cab which is switched on blows
warm air at the glass: no frost and no breath there. At the lowest quality the drops only stand, and no wiper moves them. `tests/seen/wipers.rs` compares
what the driver sees with dry glass, on Testowo always and in a real scenery with `RSZ_SCENERY` and `RSZ_VEHICLES`; `--test wipers -- --ignored` looks
at the glass and the wipers of every cab of an installation in under a minute, and fails if a blade goes into something, if a rod leaves its blade, or if two
wipers meet. `seen::nose` takes pictures of those of the vehicles in `RSZ_CABS` from outside.

Switches: `seen::switches` works each one of a cab through all its positions and draws every position a second time without it, so that it is known how much
of it is seen: one which vanishes, stands still or looks the same in two positions is a fault. On Testowo always, and with `RSZ_MASZYNA_DIR` in the vehicles
of `RSZ_CABS`. A knob the content never let turn is turned about the middle of its own ring (`content::knob`) and to the numbers on its plate
(`own_wipers` of `rsz-vehicle`), and no button goes in deeper than it stands out of the panel.

The card at 2560x1440, High, against the build before the effects were told anything, medians of seven times 60 frames in turn, other programs running
(Radeon RX 9070 XT): Testowo clear 3.2 to 3.4 ms, zwierzyniec_sm42 clear 4.4 to 4.8 ms, in a storm 9.5 to 7.8 ms.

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

On 26 December 2026, with no other work on the computer, `--headless-frames 120` at 1920x1080 and High, three times each (td six times), the
scenery in our cache. The processor has the steps of the world with it here.

| scenery | loading | frame: processor, the longest | card | on the card |
| --- | --- | --- | --- | --- |
| td | 1.9 to 2.1 s | 4.8 to 7.6 ms, 14.9 ms | 2.4 to 2.5 ms | 187 MB |
| zwierzyniec_sm42 | 2.1 to 2.2 s | 7.0 to 7.5 ms, 18.8 ms | 3.3 to 3.5 ms | 784 MB |
| baltyk_skm1 | 1.8 s | 5.5 to 6.9 ms, 14.6 ms | 2.8 to 2.9 ms | 769 MB |
| l053_poranek | 6.2 s | 9.0 to 9.5 ms, 18.3 ms | 4.9 to 5.7 ms | 1117 MB |

That was before the work on the speed of the renderer later that day. In a window at the same size, with eight samples a pixel, `--quit-after 40` told
330, 219 and 203 frames a second in td, baltyk_skm1 and l053_poranek before it, and 543, 285 and 300 after it. `--passes` adds the
times of the card.

In the measurement before that one, flying 600 m at 60 m/s, no picture took longer than 14.5 ms in l053_noc and 17.8 ms in Galicja_poludnie, 26.2 and 23.1 ms with the steps of the world.

## Missing

- **Of the simulation**, which runs behind the picture ([`world::running`](src/world/running/mod.rs)): models with an animation file of
  their own (`.vmd`) stand still, as in the original, which reads the file and does nothing with it; no installed scenery has one.
- **Of the windows beside that of the game**: a try with a second monitor; nothing but the tests without a window has used them. A screen of a cab without
  a model of it (`target: none`) has no window.
- **Of the headset**: a try with a real one. Marks and names over things lie on the sheet of the interface, so near things have them a little beside
  for each eye. Nobody is turned or moved by a stick: the mouse and the keys do that. There is no way to open a page by a controller.
  A headset which was lost or switched on comes with the next start only.
- **Of the effects**: the glass gets no dirt but insects. A
  vehicle whose load changes its kind keeps the old model. Models of the scenery come and go at the ends of their
  ranges at once, those of vehicles fade.
- **Of the side views**: a picture whose longer side is over 8192 pixels is refused, which is a vehicle of 100 m at 80 pixels a metre. A window with something behind it (a wall of the
  cab, a seat) shows that and isn't dark. The low priority of the process is given by the launcher, on Windows only.
- **Of the panel of a vehicle**: the pictures of the screens of its cab, which the original shows beside it. Sand and the fuel of a diesel engine can't
  be refilled, for neither runs out, as in the original; only the tank of a generator set does.
- The physics log of a vehicle is written by the machine which moves it. In a session the others are told so.
- The map shows the overhead wire with the power it had at the start, since `rsz_sim::Simulation` doesn't lend its wires.
  The route ahead as a strip (`rsz_map::Map::strip`) isn't shown.
- A stored drive has the type of the vehicle as its series, where the launcher knows the class of the skin.
- Playing together was tried on one computer only: neither the internet (codes, hole punching, relays) nor a real local network. A session can't
  be searched for in the game, only made findable. Nobody has heard a voice yet: it was tried with a made-up microphone and without a loudspeaker.
- **Of the sounds:** the loose cantilevers don't creak. The original plays a file for it, `sounds/siec_trakcyjna/skrzypienie`, which no
  installation has, so there they are silent as well.
  Nobody has listened to any of it: it was checked by numbers. A window of a cab is open where
  the vehicle has one as a control (`universalN: okno...`), and while the driver has the head out of it.
- Of the line: the clamps on the wires of a line by types stand still while the wires sway; barriers of concrete and those on both sides of a post are kept, not drawn (nor does
  the original); a trackbed of a switch cut out of its texture. Wires farther than 110 m show no ice.
- A screen of a Python script marked to be drawn once doesn't follow the vehicle, as in the original. The picture of a cab which isn't the
  player's own shows no universal buttons, and of a session only what the own machine knows.
- **Of the interface**: a handle the computer moves is told of as one of the player's.
- Later: panels for authors, extra monitors, macOS.
- **Of the diagnostic channel**: `line_voltage` is what the voltmeter of the desk shows, and `pantographs_up` is true only of pantographs which touch the
  wire, as the scene knows no more. `softcursor` and `editorscript` do nothing. The window itself was not tried with it, only `--headless-frames`.
