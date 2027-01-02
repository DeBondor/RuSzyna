# rsz-launcher-core

What the launcher does, without its window: finds MaSzyna, lists what there is to drive, puts trains together, looks after
add-ons, starts RuSzyna or the original game, keeps the settings and the driving log, and finds out what is wrong. The program
`ruszyna` does all of it on the command line. The window sends the same requests and gets the same answers.

- **Finding MaSzyna** (`find`): Steam with all its libraries, Epic, GOG, usual folders, or a folder chosen by hand. The version comes
  from the name of the program and from Steam; missing parts are named.
- **Library** (`library`): sceneries with trains, descriptions and documents in the languages they have, vehicles with skins, small
  pictures. Read in parallel and kept in a cache.
- **Trains** (`train`): any vehicles and skins, loads, brakes. Couplings are checked, and each fault is explained. Mass, length, saved trains.
- **Add-ons** (`addons`): look into an archive, install with progress, order, conflicts, update and back, check by `rsz-check`. Scripts
  are installed only after they were shown. Lists of skins of several add-ons are put together.
- **Starting** (`play`): the command line of RuSzyna is defined here. The original can be started too. `classic` puts the add-ons
  into its folder only with consent, writes a journal, and puts everything back exactly.
- **Sessions of friends** (`sessions`): invitations, a comparison of the files before joining, a list of servers of the player's own.
- **Saved drives** (`saves`): the format of their folders, for the game which writes them and the launcher which lists them.
- **Gamepads and desks** (`devices`): what is connected, what it does, and changes of it, over `rsz-input`.
- **Side views** (`portraits`): sharp pictures of vehicles with their skins, drawn in the background by the program of the game and kept.
- **RuSzyna itself** (`program`): installed for one player without rights of an administrator, updated from a file or from its releases on GitHub
  (`updates`), taken back, removed.
- **Settings and keys** (`settings`; `graphics.trees_for_flat` and the `graphics.tree_*` beside it are the generated trees, imported from `treegenx.*`; `general.phone_view` and `general.phone_port` control the phone/tablet server, imported from `remotetimetable.port`), **hardware** (`system`) with a **list of bad graphics drivers** (`system::drivers`), **diagnosis with repairs and a report without personal data** (`diagnosis`).
- **Player and driving log** (`profile`): marks by the rules of `rsz-record`, details of a drive, a report as a page or as tables.
  **Recordings** of the black box (`recordings`): listed, read, and pruned to the limits of the settings.
- **Crashes, safe mode and logs** (`run`): a report of every crash, with an id to quote and without personal data. It is sent nowhere.

All texts are messages with a key, in Polish and in English (`text`). A test fails when a key has no translation, or a text no use.
The folder of the game is never written to but by `classic`, whatever path a request names.

## Use

```rust,no_run
use rsz_launcher_core::launcher::{Asker, Cancel, Launcher, Options, Request, Response, show};

let launcher = Launcher::open(Options::default())?;
let cancel = Cancel::default(); // cancel.cancel() from another thread stops the work
let asker = Asker::new(&cancel, &|event| println!("{event:?}"));
if let Response::State(state) = launcher.handle(Request::State {}, asker)? {
    println!("{:?}", state.game);
}
let sceneries = launcher.handle(Request::Sceneries { search: "goods".to_owned(), drivable: true }, asker)?;
println!("{}", show(&sceneries, launcher.language()));
# Ok::<(), rsz_launcher_core::text::Failure>(())
```

`handle` blocks until the work is done, so a window calls it from a thread of its own. Several threads may call it at once.

```sh
ruszyna find                                    # and: ruszyna use "D:\Games\MaSzyna"
ruszyna sceneries --drivable goods
ruszyna scenery td.scn                          # its trains with their numbers
ruszyna play td.scn --train 1 --time 14:05 --weather storm
ruszyna train copy td.scn 1 "My train"          # then: train add, drop, turn, couple, show
ruszyna play td.scn --train 1 --with my-train
ruszyna play td.scn --train 1 --host --ask      # prints the code and the link for friends
ruszyna play td.scn --train 1 --check           # what would stand in the way of a start
ruszyna join CODE --role dispatcher             # with --look only compares the files
ruszyna portrait made/fox/fox f1 --turned        # draws the vehicle and gives the file of the picture
ruszyna saves                                   # then: ruszyna continue ID
ruszyna devices                                 # then: devices press, devices button south hornlowactivate
ruszyna program install --desktop               # then: program roll-back, program remove
ruszyna program look                            # then: program update, or from a file: program update FILE
ruszyna addon inspect trains.zip                # then: addon install trains.zip
ruszyna classic plan                            # then: classic apply --write-to FOLDER, classic play, classic undo
ruszyna diagnose                                # and: ruszyna report report.txt
ruszyna crashes                                 # then: crashes show ID, crashes save ID crash.txt
ruszyna recordings                              # and: recordings show NAME, recordings prune
ruszyna profile report ID drive.html            # or a table: drive.csv --table stops
```

`ruszyna help` lists the rest. `--home FOLDER` keeps all files of the player elsewhere, `--game FOLDER` uses another installation,
`--lang pl|en` another language, `--json` writes lines of JSON as described below. The password of a session is read from the
variable `RUSZYNA_PASSWORD`. A `ruszyna://` link as the only argument is looked at, never followed. The number of the end is 0 if all went well,
1 if not (also for a game which crashed, a session one can't join and an add-on with faults), 2 for a wrong command line.

## The command line of the game

`play::GameArgs` is both the writer and the reader of it. `rsz-app` takes it in with `#[command(flatten)]`.

| Option | |
|---|---|
| `--game=FOLDER` | the folder of MaSzyna |
| `--scenery=FILE` | the scenery, as `td.scn` |
| `--overlay=FOLDER` | a folder over the game and the add-ons, with a scenario the launcher has changed |
| `--vehicle=NAME` | the vehicle to begin in, by its name in the scenery; without it the first one somebody drives |
| `--on-foot` | begin beside the track |
| `--player=NAME` | the name the others see |
| `--time=HH:MM`, `--date=YYYY-MM-DD` | when to begin; without them as in the scenery |
| `--weather=WORD` | `climate`, `live`, `random`, `typical`, `fair`, `overcast`, `precipitation`, `showers`, `storm`, `fog`, `frost`, `thaw`, `blizzard`, `gale`, `heat` |
| `--temperature=DEGREES` | degrees Celsius |
| `--seed=NUMBER` | the number all chance follows from |
| `--host` | let others in; with `--players=NUMBER`, `--reach=localhost\|local\|internet`, `--port=NUMBER`, `--ask` |
| `--join=CODE` | go to the session with this code or link |
| `--role=WORD` | what to be in a session: `driver`, `dispatcher`, `conductor`, `shunter`, `passenger`; the host decides |
| `--continue=ID` | go on with the saved drive of this id, read with `saves::Saves`; `--scenery` and `--overlay` are given with it |
| `--safe-mode=LEVEL` | `low`, `lowest` or `without_addons` |
| `--home=FOLDER` | where the files of the player are |

The password of a session comes in the variable `RUSZYNA_PASSWORD`, as other programs can read a command line.

### What the game has to do

- Open `folders::Folders::at(home)` or `Folders::of_player()`, and read `settings::Settings` and `settings::keys` from there.
- At the start `run::install_crash_hook`, `run::LogFile::begin` and `run::RunMark::begin`; then `RunMark::enter` for each phase and
  `RunMark::end` at a good end. The launcher knows of a crash by the mark which was left.
- Prepare what a driver may crash on with `run::DriverGuard`, in the folder of logs. `DriverGuard::known_current` filters out records of older drivers or game versions, and `run::effects_message` turns keys into Polish and English effect names.
- As a host, give `rsz-net` the manifest of `sessions::offer`, and call `sessions::announce` when the code or the link is known and
  `sessions::withdraw` at the end. As a guest, answer with the manifest of `sessions::answer`.
- Tell `RunMark::set_renderer` the name of the graphics card in use; the diagnosis then warns when a laptop took the weak one.
  `Hardware::drawn_by` says the same at once, and `Hardware::lines` is for the head of the log.
- With `general.recordings` record into `folders.recordings()` with `rsz_record::blackbox::BlackBox`, and call `recordings::prune` at the end.
- After a drive, with the `DriveLog` of the recorder and the vehicle with its `Library::series`:

  ```rust,ignore
  let drive = Drive { mode, recording, ..Drive::of_log(&log, began, vehicle) };
  Drives::open(folders.profile()?).add_watched(&drive, &log)?;
  ```
- Save a drive with `saves::Saves::open(folders.saves()?).write(header, state, picture, overlay)`, where `overlay` is the folder of
  `--overlay` if there was one, and after an automatic one `prune(general.autosaves_kept)`. For `--continue`, `read(id)` gives the
  state and the header after their sums were compared. Save by itself every `general.autosave_minutes`, 0 for never.
- Tell `rsz-net` the wish of `--role`: `rsz_net::roles::Role::from(role)`. The host decides.
- Open the microphone only with `sound.microphone`, the consent of the player.
- After the graphics card is known, write `DriverList::newest(&folders.settings).0.lines(name, asked)` into the log, with the interface
  it draws by. `LogFile::begin` has already written the computer and what the list says of its cards without that.
- Ask for the weather of now only with `general.live_weather`, and set it when the player agrees in the game.
- Take the new settings: `sound.output` by its word for `rsz_audio::OutputMode`, `sound.head_radius` in millimetres, `sound.voices`, and the levels
  `graphics.shadows`, `picture`, `air`, `particles`, `nature`, `snow_and_water`, `lamp_light` and `windscreen`, each for the part of `rsz_render::Settings`
  it is named after. Without a value they go by `graphics.quality`.

## The interface for a window

A request is a `launcher::Request`, an answer a `launcher::Response` or a `text::Failure`, and meanwhile there are
`launcher::Event`s. All are plain data. A window in Rust calls `Launcher::handle`. Another program starts `ruszyna serve` and
writes and reads lines of JSON, one message in each. Every line of JSON in this chapter is read by a test.

A request has a number of its choice. Events with this number may follow, then exactly one `response` or `failure`. Several
requests may run at once, and `cancel` stops one. At the end of the input the program stops what can be stopped and ends.

```json
{"id":1,"request":{"do":"state"}}
{"id":1,"response":{"is":"state","data":{"version":"0.1.0","first_start":false,"language":"en","experience":"played_a_little","game":{"root":"D:\\Games\\MaSzyna","source":"chosen","check":{"version":{"built":null,"commit":null,"steam_build":null},"sceneries":1,"has_program":true,"findings":[]},"version":null,"applied":0},"can_play":true,"player":{"name":"Ann","avatar":null},"safe_mode":"off","crash":null,"home":"D:\\Player\\data","notices":[]}}}
{"id":2,"request":{"do":"scenery","file":"none"}}
{"id":2,"failure":{"message":{"key":"play.no_scenery","pl":"Nie ma scenerii none.","en":"There is no scenery none."}}}
{"id":2,"cancel":true}
```

A message has a key and the text in both languages. `texts` gives all of them with their places unfilled, for labels.

### First start

`state` says what to show: `first_start`, whether there is a `game`, whether the last run ended with a `crash`, and which `safe_mode` to
offer. `find_games` gives a list of what `state` has in `game`; `choose_game` takes any path in or near the installation.

```json
{"id":3,"request":{"do":"begin","language":"pl","experience":"first_time"}}
{"id":4,"request":{"do":"find_games"}}
{"id":5,"request":{"do":"choose_game","path":"D:\\Games\\MaSzyna"}}
```

### Library

`search` finds words anywhere, without regard to accents. For `vehicles`, `!word` must not be there, `|word` is one of several, `<1990` and
`>1990` are years. A text of a scenery has an entry for each language, or one without a language. Other requests: `timetable`, `document`, `vehicle`,
`picture` (makes a small PNG from any texture and gives its path).

```json
{"id":6,"request":{"do":"library","reload":false}}
{"id":6,"event":{"event":"progress","text":{"key":"work.library","pl":"Wczytywanie scenerii i pojazdów","en":"Reading sceneries and vehicles"},"done":0,"total":0,"item":""}}
{"id":6,"response":{"is":"library","data":{"sceneries":1,"drivable":1,"vehicles":1,"skins":2,"groups":[["F",2]],"kinds":[{"kind":"ElectricLocomotive","name":{"key":"kind.electric_locomotive","pl":"Lokomotywy elektryczne","en":"Electric locomotives"},"count":1}],"read":0,"milliseconds":7,"notices":[]}}}
{"id":7,"request":{"do":"sceneries","search":"goods","drivable":true}}
{"id":7,"response":{"is":"sceneries","data":[{"file":"line.scn","title":{"":"The line"},"category":{"":"line"},"picture":null,"postcard":null,"old":false,"addon":null,"drivable":1,"trains":1}]}}
{"id":8,"request":{"do":"scenery","file":"line.scn"}}
{"id":8,"response":{"is":"scenery","data":{"file":"line.scn","title":{"":"The line"},"description":{"":"A short drive"},"category":{"":"line"},"picture":null,"postcard":"D:\\Player\\cache\\postcards\\0123456789abcdef.png","documents":[{"language":"pl","path":"docs/line.txt","label":"Rozklad","there":true}],"old":false,"addon":null,"begins":null,"trains":[{"file":"line.scn","lines":[5,9],"timetable":null,"speed_limit":null,"track":"t1","offset":0.0,"velocity":0.0,"reversed":false,"description":{"":"Morning goods"},"task":{},"drivable":true,"automatic":false,"start_in":"loco","cars":[{"name":"loco","folder":"made/fox","skin":"f1","model":"fox","gap":0.0,"turned":false,"crew":"front","coupling":3,"parameters":null,"load":null,"destination":null},{"name":"w","folder":"made/box","skin":"b1","model":"box","gap":0.0,"turned":false,"crew":"nobody","coupling":0,"parameters":null,"load":{"kind":"coal","count":10},"destination":null}],"mass":100000.0,"load":10000.0,"length":30.0,"unknown":0}]}}}
{"id":9,"request":{"do":"vehicles","search":"f2","kinds":["ElectricLocomotive"],"drivable":false,"skip":0,"limit":50}}
{"id":9,"response":{"is":"vehicles","data":{"total":1,"hits":[{"id":"made/fox/fox","folder":"made/fox","model":"fox","kind":"ElectricLocomotive","skin":{"name":"f2","group":"F","picture":null,"info":null}}]}}}
{"id":10,"request":{"do":"picture","path":"textures/mini/fox.bmp","side":256}}
{"id":10,"response":{"is":"file","data":"D:\\Player\\cache\\pictures\\0123456789abcdef.png"}}
```

### Side views of vehicles

`portrait` gives a picture of a vehicle as it is, drawn from its model by the program of the game: exactly from the side, standing with its front to
the left, with its skin and its load, on a transparent background (PNG with straight alpha). `folder` and `model` are those of a car of a train; `skin`,
`load`, `turned` (the front is on the right and the other side is seen, so nothing is mirrored) and `scale` (pixels per metre, 8 to 128, usually 40) may
be left out.

```json
{"id":62,"request":{"do":"portrait","folder":"made/fox","model":"fox","skin":"f1","load":{"kind":"coal","count":50},"turned":true,"scale":40.0}}
{"id":62,"response":{"is":"portrait","data":{"file":"D:\\Player\\cache\\portraits\\0123456789abcdef.png","width":644,"height":186,"length":16.0,"scale":40.0,"rail":8,"from":2.0,"to":642.0}}}
{"id":63,"request":{"do":"portrait","folder":"made/fox","model":"fox"}}
{"id":63,"failure":{"message":{"key":"portrait.playing","pl":"Podczas gry pojazdy nie są rysowane.","en":"Vehicles aren't drawn while the game runs."}}}
```

The top of the rail is `rail` pixels over the foot of the picture, the same for all pictures of a scale. The buffers are at `from` and `to`, pixels from the left
edge: what reaches farther, as a plough, is outside of them. So a train is made by laying the feet on one line and `from` of each vehicle on `to` of the
one before it. `length` is in metres.

A kept picture is answered at once, also while something else is drawn. Otherwise `portrait` waits until it is drawn, and the newest request goes first; `cancel`
takes one back which nobody needs any more. So a window may ask for all vehicles it shows, each from a thread of its own, but `serve` works on at most 64 requests
at once. There is one program which draws, in the background and with a low priority. It ends after a minute without requests and before a game starts, and
it is started again when it crashes, at most five times in a row. Failures a window answers with the small `picture` of the vehicle: `play.no_program`,
`portrait.playing`, `portrait.not_started`, `portrait.crashed`, `portrait.too_slow`, `portrait.given_up`, and those the program itself gives about a vehicle.

`postcard` of a scenery is a picture of 1920 by 1080 pixels the game took of the player's train when a drive there began last, as the path of a PNG.

The program is `ruszyna-game --portraits`, with `--game` and `--home` as usual. It reads one wish in each line and answers each with one line, in the order they came:

```text
{"id":1,"folder":"made/fox","model":"fox","skin":"f1"}
{"id":1,"portrait":{"file":"D:\\Player\\cache\\portraits\\0123456789abcdef.png","width":644,"height":186,"length":16.0,"scale":40.0,"rail":8,"from":2.0,"to":642.0}}
{"id":2,"folder":"made/fox","model":"none"}
{"id":2,"fault":{"key":"portrait.no_vehicle","pl":"...","en":"..."}}
```

### Trains

A train is a list of cars, which the window keeps; each request gives the changed list with a report. `couple_train`, `turn_train` and
`check_train` answer the same way. `save_train`, `saved_trains` and `remove_train` give the list of the kept ones.

```json
{"id":11,"request":{"do":"add_car","cars":[],"vehicle":"made/fox/fox","skin":"f1"}}
{"id":11,"response":{"is":"train","data":{"cars":[{"name":"f1","folder":"made/fox","skin":"f1","model":"fox","gap":0.0,"turned":false,"crew":"nobody","coupling":0,"parameters":null,"load":null,"destination":null}],"report":{"mass":80000.0,"load":0.0,"pulled":80000.0,"length":16.0,"on_rails":8.0,"max_speed":125.0,"power":0.0,"cars":[{"known":true,"mass":80000.0,"load":0.0,"length":16.0,"loads":[],"max_load":0.0,"brake_settings":0,"notices":[]}],"joints":[],"notices":[{"level":"warning","message":{"key":"train.no_driver","pl":"Nikt nie prowadzi tego pociągu. Umieść maszynistę w kabinie któregoś z pojazdów.","en":"Nobody drives this train. Put a driver into the cab of one of its vehicles."}},{"level":"warning","message":{"key":"train.no_engine","pl":"Żaden pojazd składu nie ma napędu, więc sam nie ruszy.","en":"No vehicle of the train has an engine, so it won't move by itself."}}]}}}}
{"id":12,"request":{"do":"turn_train","cars":[{"name":"f1","folder":"made/fox","skin":"f1","model":"fox"}],"first":0,"last":0}}
{"id":13,"request":{"do":"remove_train","id":"my-train"}}
```

### Add-ons

First `inspect_addon`, then `install_addon` with the same archive. If the plan has `roots`, one of them has to be chosen as `root`. If it
`asks_for_scripts`, show them; then `scripts` is `{"choice":"leave_out"}`, or `{"choice":"install","seen":MARK}` with the mark
`scripts_seen` of the plan. An archive of an add-on which is there updates it, and `roll_back_addon` undoes that. All changes give the
new list.

```json
{"id":14,"request":{"do":"inspect_addon","path":"D:\\Downloads\\more.zip"}}
{"id":14,"event":{"event":"progress","text":{"key":"work.inspecting","pl":"Przeglądanie archiwum","en":"Looking into the archive"},"done":0,"total":0,"item":""}}
{"id":14,"response":{"is":"plan","data":{"archive":"more.zip","id":"more","name":"more","version":"","authors":[],"licence":"","description":"","homepage":"","relation":"new","installed":null,"kinds":[{"key":"addon.kind.scenery","pl":"Scenerie","en":"Scenery"}],"vehicles":[],"sceneries":["scenery/more.scn"],"files":1,"size":10,"scripts":[],"scripts_seen":"af1349b9f5f9a1a6a0404dea36dcc949","asks_for_scripts":false,"readme":null,"conflicts":[],"conflict_count":0,"roots":[],"notices":[],"more_notices":0,"installable":true}}}
{"id":15,"request":{"do":"install_addon","archive":{"path":"D:\\Downloads\\more.zip"},"scripts":{"choice":"ask"}}}
{"id":15,"event":{"event":"progress","text":{"key":"work.unpacking","pl":"Rozpakowywanie","en":"Unpacking"},"done":0,"total":10,"item":""}}
{"id":15,"response":{"is":"addons","data":{"addons":[{"id":"more","name":"more","version":"","authors":[],"licence":"","description":"","homepage":"","kinds":[{"key":"addon.kind.scenery","pl":"Scenerie","en":"Scenery"}],"enabled":true,"files":1,"size":10,"scripts":0,"installed":1797990559,"archive":"more.zip","content":"4b4fb1fe9bb5a7443b5571f97d09a295cc735ae39fda8bbe4cfdfd27aaa77743","others":[],"documents":[],"notices":[]}],"overlaps":[],"hidden":0,"harmless":0,"notices":[]}}}
{"id":16,"request":{"do":"enable_addon","id":"more","enabled":false}}
{"id":17,"request":{"do":"order_addons","ids":["more","other"]}}
{"id":18,"request":{"do":"check_addon","id":"more"}}
{"id":18,"event":{"event":"progress","text":{"key":"work.verifying","pl":"Odczytywanie zainstalowanych plików","en":"Reading the installed files"},"done":10,"total":10,"item":"scenery/more.scn"}}
{"id":18,"response":{"is":"check","data":{"addon":"more","summary":{"level":"note","message":{"key":"addons.check_good","pl":"Wszystko jest w porządku.","en":"Everything is in order."}},"files":[],"file_count":0,"faults":[],"fault_count":0,"complete":true}}}
```

### Starting a game

`play` waits until the game ends, and tells of its start and of the invitation when there is one. `preview` gives the command line only. A
cancelled `play` leaves the game running and answers `null`. `train` and `cars` put another train in the place of one of the scenery.

```json
{"id":19,"request":{"do":"play","scenery":"line.scn","train":{"file":"line.scn","lines":[5,9]},"time":"14:05","weather":"storm","session":{"mode":"host","players":4,"reach":"internet","ask":true}}}
{"id":19,"event":{"event":"started","process":4711,"notices":[]}}
{"id":19,"event":{"event":"invitation","process":4711,"code":"ABCD-EFGH-JKLM","link":"ruszyna://join/ABCD-EFGH-JKLM"}}
{"id":19,"response":{"is":"ended","data":{"began":1798012800,"seconds":3720,"code":0,"failed":false,"notices":[],"crash":null,"safe_mode":"off"}}}
{"id":19,"response":{"is":"command_line","data":["D:\\RuSzyna\\ruszyna-game.exe","--game=D:\\Games\\MaSzyna","--scenery=line.scn","--player=Ann","--time=14:05","--weather=storm","--home=D:\\Player"]}}
```

The original starts with `classic_play`. Its folder is changed by `classic_apply` alone, and by a `classic_play` with changed `cars`; both need
a `consent` which names the folder. Ask the player with the numbers of `classic_plan`. `classic_undo` puts everything back; files somebody has
changed since are left, and named. It also does so after the whole folder of the game was moved: the new one is taken for it if most of what
was written is there as it was written, and otherwise nothing is touched.

```json
{"id":20,"request":{"do":"classic_plan"}}
{"id":20,"response":{"is":"classic_plan","data":{"game":"D:\\Games\\MaSzyna","addons":["more"],"up_to_date":false,"added":1,"replaced":0,"bytes":10,"merged":[],"scripts":[],"notices":[]}}}
{"id":21,"request":{"do":"classic_apply","consent":{"write_to":"D:\\Games\\MaSzyna"}}}
{"id":22,"request":{"do":"classic_play","scenery":"line.scn","vehicle":"loco"}}
{"id":23,"request":{"do":"classic_undo"}}
```

### Sessions

`look_at_session` compares before the player goes in with `play`. The host sees the visit. `host_asked` means that a person is being asked and it
may take a while. `servers`, `add_server`, `remove_server`, `import_servers` and `export_servers` keep a list; a list is a text file with an
invitation and a name in each line, from a disk or an address the player gives.

```json
{"id":24,"request":{"do":"look_at_session","invitation":"ABCD-EFGH-JKLM","password":"secret"}}
{"id":24,"event":{"event":"host_asked"}}
{"id":24,"response":{"is":"session","data":{"comparison":{"scenery":"line.scn","build":"0.1.0","players":["Mia"],"seconds":1260,"same":true,"differences":[],"count":0,"missing":[]},"message":{"key":"session.same","pl":"Sesja gra na line.scn i wszystko, czego potrzebuje, jest na tym komputerze.","en":"The session plays line.scn, and everything it needs is here."}}}}
{"id":25,"request":{"do":"play","session":{"mode":"join","invitation":"ABCD-EFGH-JKLM","password":"secret"}}}
{"id":26,"request":{"do":"import_servers","from":"https://example.org/servers.txt"}}
```

### Saved drives

`saves` lists them, the newest first; one which can't be gone on with has a `fault`. `play` with `saved` goes on with one. Everything else of
the start but the session and the safe mode is that of the drive.

```json
{"id":50,"request":{"do":"saves"}}
{"id":50,"response":{"is":"saves","data":[{"id":"2026-12-24-20-15","format":1,"name":"Before the climb","kind":"by_hand","saved":1798143300,"version":"0.1.0","scenery":"line.scn","train":"Os1101","vehicle":null,"vehicle_name":"loco","time":"14:12","date":null,"seconds":1800,"kilometres":8.4,"hosted":false,"bytes":1048576,"sum":"4b4fb1fe","picture":null,"fault":null}]}}
{"id":51,"request":{"do":"rename_save","id":"2026-12-24-20-15","name":"The climb"}}
{"id":52,"request":{"do":"play","saved":"2026-12-24-20-15"}}
```

### Gamepads and desks

`devices` looks at what is connected; no port is opened by it. Whoever changes a button of a device gives the device settings of its own, which begin
as what counted for it till then. `wait_for_pad` answers with the first button or axis moved, or `null` after 20 seconds.

```json
{"id":53,"request":{"do":"devices","place":"driving"}}
{"id":54,"request":{"do":"change_device","change":{"change":"button","device":"Made Pad","button":"west","action":"hornhighactivate"}}}
{"id":55,"request":{"do":"change_device","change":{"change":"desk","enabled":true,"port":"COM3","baud":115200}}}
{"id":56,"request":{"do":"wait_for_pad"}}
```

### RuSzyna itself

`program` says whether it is `installed`, `portable` (an unpacked package) or `loose` (built from its sources). A package is what `cargo xtask dist`
makes, as a zip or unpacked. Nothing is changed while the game runs. After an update the program has to be started again. An update or
`roll_back_program` which fails or is cut short is undone, at the latest at the next start; the version before stays there to go back to.

```json
{"id":57,"request":{"do":"program"}}
{"id":58,"request":{"do":"install_program","desktop":true}}
{"id":59,"request":{"do":"inspect_update","path":"D:\\Downloads\\ruszyna-0.2.0-windows-x86_64.zip"}}
{"id":59,"response":{"is":"update","data":{"version":"0.2.0","commit":"8aa9196","bytes":150000000,"relation":"newer"}}}
{"id":60,"request":{"do":"update_program","path":"D:\\Downloads\\ruszyna-0.2.0-windows-x86_64.zip"}}
{"id":61,"request":{"do":"remove_program","player_files":false}}
```

#### Newer versions

```json
{"id":65,"request":{"do":"look_for_update","again":true}}
{"id":65,"response":{"is":"updates","data":{"version":"0.1.0","way":"here","checked":1767350000,"installed":null,"offer":{"version":"0.2.0","bytes":79000000,"page":"https://github.com/DeBondor/RuSzyna/releases/tag/v0.2.0","ready":false,"declined":false}}}}
{"id":66,"request":{"do":"fetch_update"}}
{"id":67,"request":{"do":"install_update"}}
```

`updates` tells what is known and asks nobody. `look_for_update` reads the list of releases from `api.github.com`; an answer is good for an hour
unless one asks `again`. GitHub hears no more than `RuSzyna` as the name of the program. The release with the highest number counts which has a
package for this system and processor, early releases too, drafts not; its tag is `v` and the number in `Cargo.toml`. `fetch_update` puts the
package into `cache/updates`, compares it with the SHA-256 GitHub names and looks whether the version in it is the one which was promised.
`install_update` compares it once more and does what `update_program` does. A version one went back from is `declined`: the core still puts it
in when asked, and the window doesn't ask by itself.

`way` is `here` for an installed or unpacked package, `page` for the bundle on macOS, where the player takes the new one from the page, and `none`
for a program built from its sources. `Options::releases` leads to another list, as the tests have it.

An installed RuSzyna is a folder (`%LOCALAPPDATA%\Programs\RuSzyna`, `~/.local/opt/ruszyna`) with `.installed.json`, and `.old` with the version
before. On Windows the system knows it by `HKCU\Software\Classes\ruszyna`, an entry under `Uninstall` and `RuSzyna.lnk` in the menu and on the
desktop, on Linux by `ruszyna.desktop`. Only files of its own list are ever replaced or deleted.

Links are registered as `"ruszyna-launcher.exe" -- "%1"`, so that a link can't bring options along; `Launcher::mend_links` registers those anew
which an earlier version wrote without the `--`. When RuSzyna is removed, the launcher and what the system knows of it go last. Windows moves
a program which still runs only within its disk: if the temporary files are on another one, it goes beside the folder of the program, and the
answer says so.

The unit tests have a registry in memory (`src/program/registry.rs`) and never change that of the computer. The real one is tried by the job
`dist` of the CI, which installs and removes a package.

### From the `eu07.ini` of the original

`settings::import` takes over every key which has a meaning here, with the files named by `include`, and tells the player of every other one: one
notice for each reason (`settings::classic`: another renderer, no question for a player, chosen with the drive, done otherwise in the game, hardware
which is gone, not there yet), and one for the values which say nothing. `taken_tests.rs` has a line of the original for each setting, and fails for a
setting which is in neither list. `settings::read_lent` reads such a file for one run (`--ini`), without keeping anything.

What is too special for a row of its own goes into two fields, as `key value; key value` with the keys of the original, checked and kept within
their range (`settings::fine`):

- `graphics.fine`:
  `gfx.cabprobe` and `.interval`; `gfx.clouds` and `.distance`, `.interleave`, `.shadows`, `.shadows.range`, `.shadows.size`;
  `gfx.contactshadows` and `.length`, `.range`; `gfx.extraeffects`; `gfx.fog` and `.lights`, `.quality`, `.range`, `.shadows`,
  `.temporal.share`; `gfx.grass` and `.crops`, `.density`, `.distance`, `.fadedistance`, `.far`, `.light`; `gfx.lights` `.glare.fade`, `.range`,
  `.shadows`, `.shadows.lamps`, `.shadows.lamps.range`, `.shadows.lamps.size`; `gfx.particles` `.soft`; `gfx.postfx` `.ao`, `.ao.cab`,
  `.ao.quality`, `.ao.radius`, `.ao.strength`, `.autoexposure`, `.chromaticaberration.enabled`, `.motionblur.enabled`,
  `.motionblur.shutter`, `.whitebalance`, `.whitebalance.temperature`, `.whitebalance.tint`; `gfx.raytracing` `.range`;
  `gfx.reflections` `.fidelity`, `.range_instances`, `.range_vehicles`; `gfx.shadow` `.rank.cutoff`, `.smallcasters`;
  `gfx.skyvisibility` and `.fog`; `gfx.smoke` and `.fidelity`; `gfx.snow` and `.wake`; `gfx.ssr` and `.range`, `.roughness`; `gfx.stars`;
  `gfx.water` `.realistic`; `insects`; `insects.density`; `insects.range`; `moths`; `moths.range`; `moths.share`; `ravens`;
  `ravens.flocksize`; `ravens.interval`; `ravens.maxflocks`; `screens.cabframes`; `screens.externalframes`; `sparrows`;
  `sparrows.crosschance`; `sparrows.crossinterval`; `sparrows.flushchance`; `splinefidelity`.
- `realism.fine`:
  `ai.brakesetting` `.cw1`; `ai.powerlessahead`; `ai.signalscope`; `catenary.arcing`; `controlcoupling.enginecheck`; `couplerphysics`;
  `driverfigure.followsdirection`; `physics.bufferstops`; `physics.collisions` and `.flank`, `.road`, `.road.junctions`, `.road.yield`;
  `physics.derailment` and `.trustlimits`; `physics.snow`; `physics.trackbuckling`; `physics.weather` `.adhesion`, `.airdensity`,
  `.arcbrightness`, `.arcs`, `.brakeicecastiron`, `.brakeicecomposite`, `.brakeicedisc`, `.brakes`, `.brakewetcastiron`,
  `.brakewetcomposite`, `.brakewetdisc`, `.breakglaze`, `.breakrimehard`, `.breakrimesoft`, `.breaktime`, `.breakwetsnow`, `.emulsion`,
  `.glaze`, `.ice`, `.leaves`, `.leavesdry`, `.leaveswet`, `.minimum`, `.pantographs`, `.passrecovery`, `.rimehard`, `.rimesoft`, `.sand`,
  `.snow`, `.trailingshare`, `.wet`, `.wetsnow`, `.wind`, `.windyaw`, `.wirediameter`, `.wireicebreaks`, `.wireshadows`, `.wiretension`,
  `.wirewind`.

A setting with a row of its own wins over them. A guest has the rules of the host.

### Settings, keys and the player

`settings` describes every setting with its name, help, kind, limits and value, so a window can be made from it. A `value` of `null` follows the
quality. `set_realism` and `suggest_settings` are the presets, `import_settings` takes over what the original had. `keys` has the actions
of the cab or of walking with their keys, and names collisions. `profile` has the drives, statistics and qualifications.

The mark of a drive and the qualifications are our own rules (`profile/statistics.rs`): for each series of vehicles a trainee after a drive of
10 km, a driver after 5 drives, 150 km and an average of 70, an instructor after 30 drives, 1500 km and an average of 85. A stop is on time when
it is less than 6 minutes late.

```json
{"id":27,"request":{"do":"search_settings","text":"max_fps"}}
{"id":27,"response":{"is":"found_settings","data":[{"id":"graphics.max_fps","name":{"key":"setting.graphics.max_fps","pl":"Limit klatek na sekundę","en":"Limit of frames per second"},"help":{"key":"setting.graphics.max_fps.help","pl":"Niższy limit ucisza laptopa. 0 oznacza brak limitu.","en":"A lower limit makes a laptop quieter. 0 is no limit."},"kind":"number","least":0.0,"most":1000.0,"step":10.0,"whole":true,"by_quality":false,"advanced":true,"value":0,"usual":0}]}}
{"id":28,"request":{"do":"change_setting","id":"graphics.max_fps","value":60}}
{"id":29,"request":{"do":"set_realism","realism":"full"}}
{"id":30,"request":{"do":"change_keys","place":"driving","change":{"change":"add","action":"hornlowactivate","chord":"h","take":true}}}
{"id":31,"request":{"do":"set_name","name":"Ann"}}
{"id":32,"request":{"do":"export_drives","to":"D:\\drives.html","format":"html","with_name":false}}
```

### Drives, recordings and crashes

What stays of a drive or a crash has requests of its own. A line has `record` in the place of `request`, and the answer too; a window in Rust calls
`Launcher::records` with a `RecordRequest`. Everything else is as above.

```json
{"id":40,"record":{"do":"drive","id":"0123456789ab"}}
{"id":41,"record":{"do":"drive_report","id":"0123456789ab","to":"D:\\drive.html","form":"page","signature_lines":true}}
{"id":42,"record":{"do":"drive_report","recording":"td_2026-12-23_07-15-09.blackbox","to":"D:\\stops.csv","form":"stops"}}
{"id":43,"record":{"do":"recordings"}}
{"id":43,"record":{"is":"recordings","data":{"recordings":[{"name":"td_2026-12-23_07-15-09.blackbox","scenery":"td","began":"2026-12-23 07:15","bytes":1048576,"drive":"0123456789ab"}],"bytes":1048576,"most":50,"most_bytes":2147483648,"enabled":true}}}
{"id":44,"record":{"do":"crashes"}}
{"id":45,"record":{"do":"save_crash","id":"RSZ-7K3FQ-9QX2M","to":"D:\\crash.txt"}}
{"id":45,"record":{"is":"file","data":"D:\\crash.txt"}}
```

| Request | Answer |
|---|---|
| `drive`, `recording` | `drive`: the line of the log, the mark, where the points went, what happened, the whole `DriveLog` |
| `rules` | `rules`: what the mark is made by, in words |
| `drive_report` with `form` `page`, `summary`, `stops`, `events` or `speed`; `save_crash` | `file` |
| `recordings`, `prune_recordings`, `remove_recording` | `recordings` |
| `crashes`, `remove_crash` | `crashes` |
| `crash` | `text`: all of the report, as it would be given on |

A drive watched by the black box has the mark of `rsz_record::drive::Score`. Older lines of the log know nothing of jolts, hard brakings and
brakings of the train protection, and keep the mark they had. The whole log of a drive is kept beside its line, so a report can be made when the
recording is long gone.

A crash is reported when the launcher sees the game end badly, or at the next start when it finds the mark of a run which is gone. The report has the
version, how far the run got, the graphics card, the computer, the settings, the last 200 lines of the log and what the program wrote down itself;
of a crash in a driver there is only the number the process ended with. The `signature` is the same for the same crash. The last 20 are kept.

### When something is wrong

`diagnose` gives findings, some with a `repair` which can be sent back as it is. `report` makes the text for whoever helps: names of the user, of
the computer and of the player and the home folder are taken out. Nothing is sent anywhere.

```json
{"id":33,"request":{"do":"diagnose"}}
{"id":33,"response":{"is":"diagnosis","data":{"findings":[{"notice":{"level":"warning","message":{"key":"diagnosis.classic","pl":"Oryginalna MaSzyna: eu07.exe nie jest programem dla tego systemu.","en":"The original MaSzyna: eu07.exe isn't a program for this system."}},"repair":null}],"crash":null}}}
{"id":34,"request":{"do":"repair","repair":{"action":"clear_cache"}}}
{"id":35,"request":{"do":"report","to":"D:\\report.txt"}}
{"id":36,"request":{"do":"last_log","classic":false}}
```

### All requests

| Request | Answer |
|---|---|
| `state`, `begin`, `choose_game` | `state` |
| `texts` | `texts` |
| `find_games` | `games` |
| `library` | `library` |
| `sceneries`, `scenery`, `timetable`, `document`, `vehicles`, `vehicle` | the same word |
| `picture`, `export_drives`, `export_servers` | `file` |
| `duties`, `photos`, `portrait` | the same word |
| `add_car`, `couple_train`, `turn_train`, `check_train` | `train` |
| `train_room` | `train_room` |
| `saved_trains`, `save_train`, `remove_train` | `saved_trains` |
| `addons`, `install_addon`, `enable_addon`, `order_addons`, `uninstall_addon`, `roll_back_addon`, `drop_old_addon` | `addons` |
| `inspect_addon` | `plan` |
| `check_addon` (without `id` the whole game) | `check` |
| `saves`, `rename_save`, `remove_save` | `saves` |
| `check_start` | `checked`: what would trouble the start, a `fault` when it can't succeed |
| `play`, `classic_play` | `ended` |
| `preview` | `command_line` |
| `classic_plan`, `classic_apply` | `classic_plan` |
| `classic_undo` | `classic_undone` |
| `settings`, `change_setting`, `reset_setting`, `set_realism`, `suggest_settings` | `settings` |
| `search_settings` | `found_settings` |
| `import_settings` | `imported` |
| `keys`, `change_keys` | `keys` |
| `devices`, `change_device` | `devices` |
| `wait_for_pad` | `pressed` |
| `program`, `install_program`, `update_program`, `install_update`, `roll_back_program`, `discord_link` (Discord may open the launcher, or not) | `program` |
| `inspect_update` | `update` |
| `updates`, `look_for_update`, `fetch_update` | `updates` |
| `remove_program` | `removed` |
| `profile`, `set_name`, `set_avatar`, `remove_drive` | `profile` |
| `servers`, `add_server`, `remove_server`, `import_servers` | `servers` |
| `look_at_session` | `session` |
| `hardware` | `hardware` |
| `diagnose`, `repair` | `diagnosis` |
| `report` | `report` |
| `last_log` | `log` |

Events: `progress`, `started`, `invitation`, `host_asked`. The fields of all are documented in `launcher/protocol.rs`.

## Files of the player

In the usual places of the system, or under `--home` in the folders `data`, `settings` and `cache`:

- `data/addons`, `data/trains`
- `data/saves`: a folder for each saved drive with `drive.json`, `state.bin`, `picture.png` and `overlay`; see `src/saves.rs`
- `data/profile`: `player.json`, `drives.jsonl` (one drive in each line), `drives/ID.json` (the whole log of a drive), `avatar.png`, `servers.json`
- `data/recordings`: what the black box has recorded
- `data/classic`: the journal of the changes in the folder of the original, with the files it has replaced
- `data/logs`: `game.log` and older ones, `run.json` (the mark of a running game), `failed_runs.json`, `session.json`, `crash.json` (the last crash), `crashes` (the reports), `renderer.txt` (what drew last), `driver_*.txt` (what the
  graphics driver crashed on)
- `settings`: `settings.toml`, `keys.toml`, `launcher.json`; `drivers.json`, a newer list of bad graphics drivers, if somebody put it there
- `cache`: lists of files, `library.bin`, `pictures`, `portraits` (vehicles from the side, up to 384 MB), `postcards` (up to 400), `overlay` (changed scenarios), `updates` (what GitHub answered last, and a fetched package). It can be deleted at any time.

A damaged file is put aside with another name and told of, never overwritten in silence.

## Measured

On an installation of December 2026 with 137 sceneries, 7429 trains, 1454 types of vehicles and 3758 skins (i7-13700F, optimised
build with debug information): the first start took between 0.4 and 1.4 s in several runs, the next ones about 0.2 s, from the start of the
program to the lists of sceneries and vehicles. 3 vehicles have no definition. Finding the installation takes 6 to 33 ms. For the comparison of
a session the host needs 38 ms for `td.scn` and 1.1 s for a scenery with 364 trains (218 parts), the guest 4 and 222 ms. Checking
the whole game took 268 s beside other work; `cancel` stops it.

`cargo test -p rsz-launcher-core` needs no game: it makes small ones, and its own program stands for both games.
With `RSZ_MASZYNA_DIR` set, `-- --ignored --nocapture` measures the real one, which is only read.

## Missing

- **The game itself**: `rsz-app` reads this command line and leaves the marks of a run, but has no sessions, recordings and driving log yet: they were
  tried with a program that stands for it.
- **What the new settings do** is up to `rsz-app`: the levels of effects, `upscaling`, `sharpness`, `dynamic_fps`, the output of the sound, the size of
  the head, the number of voices, the microphone, the automatic saves and the rules `derailments`, `slippery_rails`, `switch_damage` and
  `animals` are kept and shown. `dlss` works only in a build with NVIDIA's library, which ours isn't. `metalfx` is offered on a Mac only, for `upscaling` and for `frame_generation`.
- **A crash in a driver** has no stack in its report: a minidump needs `unsafe` or a second program to write it.
- **A session on a scenario kept beside world packages** compares the texts which are kept, not the packages with the maps.
- **A joined session with a changed train**: the guest has the scenery but not the change. It isn't a difference; the game of the host has to send the state.
- **Looking at a session is a visit**: the host sees it, and one who wants to be asked is asked twice, for the look and for the joining.
- **Missing add-ons aren't fetched**, only named: there is no catalogue to fetch them from.
- **Updates of add-ons** aren't looked for. **Packages of RuSzyna aren't signed**: their sums tell a damaged file, but whoever could publish a
  release in our name could also name its sum.
- **The list of bad graphics drivers** has only four rules, all from what the makers have published and none from crashes of ours. Cards older than
  those named there have no rule, and `driver_below` can't be used on Linux, where only the name of the kernel's driver is known.
- **An installed program on macOS** is the bundle the player drags; nothing is removed from here, and a newer version is only shown on its page.
- **The low priority of the program which draws** is set on Windows only: elsewhere std has no way to do it.
- **Old drivers** are recognised on Windows by the date in the registry. Elsewhere it isn't known.
- **The original through Proton**: on Linux `wine` starts it. The game started by Steam itself isn't tried.
- **Safe mode of the original** changes its settings for one start; its cache of shaders isn't touched.
- **Its drives** are noted with the time only: nothing tells the launcher how far they went.
- **An `https://` list of servers** was tried only with a server on this computer, and sessions only on one computer.
- **Linux and macOS** weren't tried.
- **The help** of the command line is in English only.
- **Epic and GOG**: tested on made-up files, as there is no such installation of MaSzyna here.
