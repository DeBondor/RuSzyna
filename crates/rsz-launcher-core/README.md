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
- **Settings and keys** (`settings`), **player and driving log** (`profile`), **hardware** (`system`), **crashes, safe mode and logs**
  (`run`), **diagnosis with repairs and a report without personal data** (`diagnosis`).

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
ruszyna join CODE                               # with --look only compares the files
ruszyna addon inspect trains.zip                # then: addon install trains.zip
ruszyna classic plan                            # then: classic apply --write-to FOLDER, classic play, classic undo
ruszyna diagnose                                # and: ruszyna report report.txt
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
| `--safe-mode=LEVEL` | `low`, `lowest` or `without_addons` |
| `--home=FOLDER` | where the files of the player are |

The password of a session comes in the variable `RUSZYNA_PASSWORD`, as other programs can read a command line.

### What the game has to do

- Open `folders::Folders::at(home)` or `Folders::of_player()`, and read `settings::Settings` and `settings::keys` from there.
- At the start `run::install_crash_hook`, `run::LogFile::begin` and `run::RunMark::begin`; then `RunMark::enter` for each phase and
  `RunMark::end` at a good end. The launcher knows of a crash by the mark which was left.
- Prepare what a driver may crash on with `run::DriverGuard`, in the folder of logs.
- As a host, give `rsz-net` the manifest of `sessions::offer`, and call `sessions::announce` when the code or the link is known and
  `sessions::withdraw` at the end. As a guest, answer with the manifest of `sessions::answer`.
- After a drive `profile::Drives::open(folders.profile()?).add(&drive)`, with the kilometres, stops and mistakes.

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
{"id":7,"response":{"is":"sceneries","data":[{"file":"line.scn","title":{"":"The line"},"category":{"":"line"},"picture":null,"old":false,"addon":null,"drivable":1,"trains":1}]}}
{"id":8,"request":{"do":"scenery","file":"line.scn"}}
{"id":8,"response":{"is":"scenery","data":{"file":"line.scn","title":{"":"The line"},"description":{"":"A short drive"},"category":{"":"line"},"picture":null,"documents":[{"language":"pl","path":"docs/line.txt","label":"Rozklad","there":true}],"old":false,"addon":null,"begins":null,"trains":[{"file":"line.scn","lines":[5,9],"timetable":null,"speed_limit":null,"track":"t1","offset":0.0,"velocity":0.0,"reversed":false,"description":{"":"Morning goods"},"task":{},"drivable":true,"automatic":false,"start_in":"loco","cars":[{"name":"loco","folder":"made/fox","skin":"f1","model":"fox","gap":0.0,"turned":false,"crew":"front","coupling":3,"parameters":null,"load":null,"destination":null},{"name":"w","folder":"made/box","skin":"b1","model":"box","gap":0.0,"turned":false,"crew":"nobody","coupling":0,"parameters":null,"load":{"kind":"coal","count":10},"destination":null}],"mass":100000.0,"load":10000.0,"length":30.0,"unknown":0}]}}}
{"id":9,"request":{"do":"vehicles","search":"f2","kinds":["ElectricLocomotive"],"drivable":false,"skip":0,"limit":50}}
{"id":9,"response":{"is":"vehicles","data":{"total":1,"hits":[{"id":"made/fox/fox","folder":"made/fox","model":"fox","kind":"ElectricLocomotive","skin":{"name":"f2","group":"F","picture":null,"info":null}}]}}}
{"id":10,"request":{"do":"picture","path":"textures/mini/fox.bmp","side":256}}
{"id":10,"response":{"is":"file","data":"D:\\Player\\cache\\pictures\\0123456789abcdef.png"}}
```

### Trains

A train is a list of cars, which the window keeps; each request gives the changed list with a report. `couple_train`, `turn_train` and
`check_train` answer the same way. `save_train`, `saved_trains` and `remove_train` give the list of the kept ones.

```json
{"id":11,"request":{"do":"add_car","cars":[],"vehicle":"made/fox/fox","skin":"f1"}}
{"id":11,"response":{"is":"train","data":{"cars":[{"name":"f1","folder":"made/fox","skin":"f1","model":"fox","gap":0.0,"turned":false,"crew":"nobody","coupling":0,"parameters":null,"load":null,"destination":null}],"report":{"mass":80000.0,"load":0.0,"pulled":80000.0,"length":16.0,"max_speed":125.0,"power":0.0,"cars":[{"known":true,"mass":80000.0,"load":0.0,"length":16.0,"loads":[],"max_load":0.0,"brake_settings":0,"notices":[]}],"joints":[],"notices":[{"level":"warning","message":{"key":"train.no_driver","pl":"Nikt nie prowadzi tego pociągu. Umieść maszynistę w kabinie któregoś z pojazdów.","en":"Nobody drives this train. Put a driver into the cab of one of its vehicles."}},{"level":"warning","message":{"key":"train.no_engine","pl":"Żaden pojazd składu nie ma napędu, więc sam nie ruszy.","en":"No vehicle of the train has an engine, so it won't move by itself."}}]}}}}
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
changed since are left, and named.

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
{"id":24,"response":{"is":"session","data":{"comparison":{"scenery":"line.scn","build":"0.1.0","same":true,"differences":[],"count":0,"missing":[]},"message":{"key":"session.same","pl":"Sesja gra na line.scn i wszystko, czego potrzebuje, jest na tym komputerze.","en":"The session plays line.scn, and everything it needs is here."}}}}
{"id":25,"request":{"do":"play","session":{"mode":"join","invitation":"ABCD-EFGH-JKLM","password":"secret"}}}
{"id":26,"request":{"do":"import_servers","from":"https://example.org/servers.txt"}}
```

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
| `add_car`, `couple_train`, `turn_train`, `check_train` | `train` |
| `saved_trains`, `save_train`, `remove_train` | `saved_trains` |
| `addons`, `install_addon`, `enable_addon`, `order_addons`, `uninstall_addon`, `roll_back_addon`, `drop_old_addon` | `addons` |
| `inspect_addon` | `plan` |
| `check_addon` (without `id` the whole game) | `check` |
| `play`, `classic_play` | `ended` |
| `preview` | `command_line` |
| `classic_plan`, `classic_apply` | `classic_plan` |
| `classic_undo` | `classic_undone` |
| `settings`, `change_setting`, `reset_setting`, `set_realism`, `suggest_settings` | `settings` |
| `search_settings` | `found_settings` |
| `import_settings` | `imported` |
| `keys`, `change_keys` | `keys` |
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
- `data/profile`: `player.json`, `drives.jsonl` (one drive in each line), `avatar.png`, `servers.json`
- `data/classic`: the journal of the changes in the folder of the original, with the files it has replaced
- `data/logs`: `game.log` and older ones, `run.json` (the mark of a running game), `failed_runs.json`, `session.json`, `crash.json` (the last crash), `driver_*.txt` (what the
  graphics driver crashed on)
- `settings`: `settings.toml`, `keys.toml`, `launcher.json`
- `cache`: lists of files, `library.bin`, `pictures`, `overlay` (changed scenarios). It can be deleted at any time.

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

- **The game itself**: `rsz-app` doesn't read this command line yet, so sessions, the driving log and the marks of a run were tried with a program
  that stands for it.
- **A joined session with a changed train**: the guest has the scenery but not the change. It isn't a difference; the game of the host has to send the state.
- **Looking at a session is a visit**: the host sees it, and one who wants to be asked is asked twice, for the look and for the joining.
- **Missing add-ons aren't fetched**, only named: there is no catalogue to fetch them from.
- **Updates** of RuSzyna and add-ons aren't looked for; an update is installed from a file.
- **`ruszyna://` isn't registered** in the system. This is for the installer or the window; the program understands the link.
- **The list of bad graphics drivers** (L13): only the age and the kind of the card are looked at.
- **Old drivers** are recognised on Windows by the date in the registry. Elsewhere it isn't known.
- **The original through Proton**: on Linux `wine` starts it. The game started by Steam itself isn't tried.
- **Safe mode of the original** changes its settings for one start; its cache of shaders isn't touched.
- **Its drives** are noted with the time only: nothing tells the launcher how far they went.
- **An `https://` list of servers** was tried only with a server on this computer, and sessions only on one computer.
- **Linux and macOS** weren't tried.
- **The help** of the command line is in English only.
- **Epic and GOG**: tested on made-up files, as there is no such installation of MaSzyna here.
