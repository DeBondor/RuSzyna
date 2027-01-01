# rsz-record

What stays of a session: the black box, the driving log of the player with its score, a report of it, and the verdict on a test
run. Nothing here knows the running simulation: plain values come in, and `rsz-sim` fills them later.

- `blackbox`: the whole session in a file, in the format of the original (its `docs/blackbox_doc.md`), so that its tools read ours and
  we read theirs. Written on a thread of its own, at least once in a second of the simulation, and brought to the disk itself every 5 s.
- `tape`: the logs `<vehicle>.dat` with a line every 0.05 s, from which today's tools draw the tape of a speed recorder.
- `drive`: what the player did well and badly, from the records of a black box: live, from a file, or from a file of the original.
- `report`: that as a page and as tables, in Polish and in English, without personal data.
- `trial`: when a test run ends and how, and the case files with their 29 kinds of checks.

## Recording

```rust,ignore
let mut black_box = BlackBox::create(&folder, Limits::default(), &start, local_time, &map, &surroundings)?;
// in each frame, with the time of the simulation it took (0 while it is paused)
let due = black_box.advance(delta);
if due.cab { black_box.recorder().cab(vehicle, CabSample { speed_kmh, brake_pipe, ..CabSample::default() }); }
if due.camera { black_box.recorder().camera(view); }
if due.look { black_box.recorder().look(&surroundings); }
// and whatever happens in between: command, driver_changed, signal_passed, station, horn_requested, derailed, vehicle_removed
black_box.recorder().command(Some(vehicle), "mastercontrollerincrease", true, [0.0, 0.0]);

let (recorder, state) = black_box.finish();
let log = recorder.watch().log();
prune(&folder, Keep::default())?; // the last 50 recordings, 2 GB at most
```

The recorder numbers the vehicles, tracks and signals, and writes of all but the player's train only what changed. A crash loses what
came since the last hand-over: a second or two of the simulation. A loss of power costs up to 5 s more. At the limit (512 MB) the file
ends in order, and the driving log goes on without it. The folder of the scenario isn't written, for it may have the name of a person in it.

`Recording::read` keeps a whole file and answers for any moment (`vehicles_at`, `aspect_at`, `second_of_day_at`); `read_more` goes on
with a file which is still being written. `RecordReader` gives one record at a time and needs no memory for the rest.

## The driving log and its score

`read_drive(path)?` or `recorder.watch().log()` give a `DriveLog`; `Score::of(&log)` marks it. Only what the player drives counts,
never the computer. The rules, as `drive::RULES` has them for the player:

1. Every drive starts with 100 points. Mistakes take points away.
2. A train which leaves the rails gets 0 points.
3. A signal passed at stop costs 40 points. The stop of an automatic block, which may be passed slowly, is free.
4. Every 10 seconds more than 5 km/h above the limit of the track or of the timetable cost 1 point, 40 at most.
5. An emergency braking costs 5 points. Radio-stop and the alarm chain are free.
6. A braking by the vigilance device or the cab signalling, not acknowledged in time, costs 5 points.
7. A coupling at more than 5 km/h costs 5 points.
8. Stops reached 6 minutes late or more, left too early or not made cost up to 20 points, as great a part of them as of the stops.
9. Every jolt (a change of the acceleration above 2.5 m/s³ over half a second) and every hard braking (above 1.3 m/s² for a second)
   costs 1 point, 10 at most.
10. A drive shorter than 100 m has no score.

Rules 2 to 8 have the numbers of `rsz-launcher-core`. Its `profile::Drive` has no place for the comfort, so the same drive may have up to
10 points more there; and it counts the brakings of rules 5 and 6 as one kind. `DriveEntry::new(&log, began, vehicle)` is what
`profile::Drives` stores: its JSON is a `profile::Drive`. A stop which was missed or left too early is a day late there.

A horn which didn't sound is told, but costs nothing. The energy is that of the engine of the driven vehicle, as the black box has it: no
consumption at the pantograph, and none for steam, whose figure is no power.

## The report

`Report { log: &log, date, language, signature_lines }` gives `html()`, one file without scripts or anything from outside, for the screen
and for paper, and `csv(table)` for a spreadsheet. Nobody's name is asked for: with `signature_lines` the page has empty lines to
fill in by hand.

## A drive of the game

`DriveSession::start(folder, Keep::default())` is what a drive needs besides the simulation: the local time it began at, the folder of the
recordings, `finish()` to clear away old ones, and `write_report` with the name of its file. `rsz-app` joins it to `rsz-sim`
(`src/world/running/drive.rs`), where the odometers and the log of drives are kept as well.

## Test runs

`rsz_sim::trial` runs sceneries and case files by these rules, and `rsz-check test` is the program for it.

```rust,ignore
let mut settings = TestSettings::default();
settings.apply(&TestOptions::parse(arguments)?);                 // --test-timeout and so on, which win
let faults = settings.read(config_words, Source::Scenery);       // the test.* keys of the `config` blocks
let mut judge = Judge::begin(&settings, vehicles, |name| exists(name));
// in each frame of settings.frame_step() seconds
judge.frame(&Frame { delta, reported: cell_value, reason: cell_text, at_rest }, &settings);
judge.derailed(&notice, is_tested, &settings);
if let Some(line) = judge.line() { println!("{line}"); std::process::exit(judge.exit_code()); }
```

A scenery writes its result into the memory cell `__test.result`: 1 for a pass, 0 for a failure. The exit codes are 0 pass, 10 fail,
11 signal passed at danger, 12 timeout, 13 standstill, 14 error, 15 derailment. The keys are `test.timeout`, `test.wall_timeout`,
`test.standstill`, `test.pass_on_standstill`, `test.fail_if_stop_overran`, `test.no_movement_before_pass`, `test.fail_on_derailment`,
`test.vehicle`, `test.step`, and in the settings only `test.noassets` and `test.roadtraffic`.

A case file is read by `Case::parse`. `Case::scenery` makes its scenery from one of the game: it gives texts, which have to go into a layer
over the game and never into its folder. `Case::judge` says what became of the run, from its end, `<vehicle>.dat`, the log and the
black box. All keys and checks of `tests/scenarios/README.md` of the original are known, those of its newer runner too (`script`, the
`changes`, `ini`, `load_ini` and `refused` of a snapshot, `security_light`, `no_jumps`, a `max_speed` between two places); a key which isn't
is an error.

## Tests

`cargo test -p rsz-record` needs no game. The ignored ones:

- `the_cases_of_the_original`: reads all its case files and makes their sceneries from the installation (`RSZ_CPP_DIR`, `RSZ_MASZYNA_DIR`);
- `recordings_of_the_original_come_out_the_same`: reads every recording under `RSZ_BLACKBOX_DIR` and writes it again to the same bytes;
- `the_same_as_the_original`: the runner of the original judges made-up runs (`tests/compare_checks.py`), and the checks here have to agree;
- `a_page_to_look_at` writes reports into `RSZ_REPORT_DIR`.

## Missing

- The options `--build-caches` and what belongs to them: they are for the caches of the C++.
- The lights the train shows aren't compared with those it should show, as the starter of the original does.
- The energy taken from the wire, and that of a second locomotive: the format has no place for it.
- A play-back on a map: `Recording` answers its questions, the map is `rsz-map`.
