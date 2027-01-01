# rsz-check

Reads the content of the game with all the parsers of RuSzyna, follows what the files name, and tells what is missing or wrong:
the file and the line, how bad it is, what it means in plain words and, where that can be known, how to repair it. It is a
library for the launcher and a program for authors of add-ons and for us. Nothing is changed and nothing of the content is run.

What is followed:

- vehicles: `.fiz`, `.mmd` and all they include, models, loads, cabs with their controls, lamps and screens, sounds, scripts,
  skins and pictures of `textures.txt`; a file with random choices is read with each of them,
- models: `.ng3d`, `.e3d` and `.t3d`, their materials and textures,
- sceneries: includes, models, textures, vehicles with their skins and loads, sounds, timetables, scripts, terrain, and the
  names of tracks, events, memory cells, models and power sources, and names used twice,
- tracks: speed limits a vehicle doesn't survive in a curve, cant on straight tracks or too much of it, very tight curves, unevenness out of
  range, ends which nearly meet but don't join, kinks, jumps of the gradient and of the cant where tracks meet, cant which changes too steeply
  within a track, and vehicles which stand foul of a switch at the start; as a note, curves without a speed limit,
- materials: the shader and the textures of every season, weather and choice,
- textures: the header, or with `pixels` the whole file,
- the archive of an add-on: programs in it, files with no place in the game.

Names are looked for in the places and the order of the original. The same fault met many times is one fault, and faults alike
are put together in groups. Every fault belongs to the layer its file is in, so those of an add-on stand apart from those of
the installation.

## The program

```text
rsz-check --game D:/MaSzyna                                  the whole installation, without the terrain
rsz-check --game D:/MaSzyna --addon D:/work/my-wagon         an add-on: only its own faults are told
rsz-check --game D:/MaSzyna --addon "D:/work/My wagon.zip"   the same for the package as it is sent out (.zip, .7z)
rsz-check --game D:/MaSzyna --only vehicles,models --lang en --groups 50 --places 5
rsz-check --game D:/MaSzyna --scenery baltyk --terrain all --format json --output report.json
rsz-check --game D:/MaSzyna --only tracks --scenery td       only the shape of the tracks, which is quick
rsz-check --game D:/MaSzyna --only sceneries --terrain sample --part 1/8      a part, for eight programs side by side
```

It ends with 0 without errors, 1 with some, 2 if nothing could be checked. `--severity note` shows also the small things.
`RSZ_MASZYNA_DIR` stands for `--game`. The report is never written into the installation.

A package is opened by `rsz-addon` just as the launcher installs it: the places of its files are guessed, programs are left out, and
what is refused there is refused here, with the reason. The files stand in a temporary folder until the check ends (`--temporary`
chooses where), and nothing of them is run.

## Sceneries run as tests

```text
rsz-check test --game D:/MaSzyna --scenery td.scn --test-timeout 60 --out out        one scenery; ends with the code of its result
rsz-check test --game D:/MaSzyna --cases tests/scenarios/cases --no-assets           the case files of the original, but the slow ones
rsz-check test --game D:/MaSzyna --cases tests/scenarios/cases eu07_td_timetable     chosen ones
```

The codes are those of the original: 0 pass, 10 fail, 11 signal passed at danger, 12 timeout, 13 standstill, 14 error, 15 derailment; for case
files 0 if all went as expected, else 1. Cases marked `needs_models` are left out with `--no-assets`, as they can't pass so, and the road
vehicles are left out too unless the case has `test.roadtraffic yes` in its `ini`. What a case adds goes into a folder for temporary files over the game, never into it. `--out` keeps the log,
`<vehicle>.dat` and the black box. The log has the words of the original, for the cases look for them; what it has no words for is in `UNTOLD` of
`rsz_sim::trial`, and where a case asks that such a line is missing, that is told, as it proves nothing. `WORDS` instead of `FAIL` is a case
which failed for such lines only. Cases run side by side as the free memory allows, or `-j` at once, with `--threads` each. The work is done by `rsz_sim::trial`; the
feature `trial`, on by default, brings it along, and the launcher goes without it.

## The library

```rust
let options = Options { layer: Some("my-wagon".into()), ..Options::default() };
let watch = Watch { progress: Some(&|now| show(now.stage, now.done, now.total)), ..Watch::default() };
let cancel = watch.cancel.clone(); // stops the check from another thread; the report then has what was found
let report = check(&vfs, &options, &watch)?;
for group in report.groups() { /* layer, kind, severity, pattern, faults */ }
report.to_text(&TextOptions::new(Language::Polish));
report.to_json(Language::English)?;

let package = Package::open(archive, Some(&game), &std::env::temp_dir(), &cancel)?; // deleted when it is dropped
let layer = Layer::scan(LayerSource::addon(package.id(), package.folder()))?;
```

`Stage::Tracks` stands for the shape of the tracks. With `Stage::Sceneries` the files are read once for both, and `Report::checked` has the
number of the tracks.

`texts` has all the texts in Polish and in English, by keys. `texts::title_of(&fault, language)` says what is wrong,
`texts::detail_of` more about it, `texts::repair` what to do about it.

## What the parsers say, in Polish

The parsers write their messages in English. `src/texts/parsers.rs` and the folder beside it have the Polish texts, one row
for a message:

```rust
said(
    "vehicle.pitch-alone",                                   // the key
    "`{key}` has no `{sound}` before it; it is left out",    // the English text, letter for letter as in the parser
    "przed `{key}` nie ma `{sound}`; wpis pominięto",
),
```

To add yours:

1. In the parser, tell the fault with `reader.tell(severity, Message::new("vehicle.pitch-alone", "...").with("key", key))` of
   `rsz-text` in the place of `report(severity, format!(...))`. The key is the crate and the fault, and never changes.
2. Add the row. A message whose parser gives no key yet needs only the row: it is recognised by its English text. Of `rsz-scenery`
   only what is wrong with a value has a key, of `rsz-model`, `rsz-track` and `rsz-texture` nothing has. That stops when the text changes, a key doesn't.
3. Run `cargo test -p rsz-check`: it looks into the sources of the seven crates of parsers for messages with a key and
   without a row, and for rows whose English text has changed.

In the Polish text `{key}` is an argument as it is; `{n|trójkąt|trójkąty|trójkątów}` a number and the word which goes with
it, for 1, for 2 to 4 (22 to 24...) and for the others; `<what>` an argument which has a Polish word of its own in
`src/texts/terms.rs`, in the case the text needs, or is a fault of an overhead line, a road or a pole from the lists `FAULTS`; and a part in `[[ ]]` is left out when its word isn't there. A message without
a Polish text, or with an unknown word outside of `[[ ]]`, stays in English.

The JSON has for every fault the English text as `target`, the `key` if there is one, and the text in the language as `message`; the same with
`detail` and `explained`.

## The tracks

The rules are those of `rsz_track::check`, a port of the check of the original (`physics.trackcheck`): an EU07 and a coach by themselves have to go
round every curve at its limit without overturning or climbing the rail. The check tells which of them leaves the rails first, and at how many
km/h. A curve without a limit is only a note, for signals and timetables slow trains down there.

The joints are our own. The game joins two ends which are at most 2 cm apart along each axis. Two ends which join nothing and are less than
half a metre apart were surely meant to be joined; each such pair is told once, with the gap and the place. The tracks around a turntable are left out,
and so are closed tracks and pieces which are shorter than a metre or steeper than 1 in 10: sceneries put buffer stops together of those.

Kinks and jumps are our own as well, for the original has no check of them: more than 3° sideways, 15‰ of gradient, 21 mm of cant at a joint, or a
cant which changes by more than 7 mm in a metre. The branch of a switch may leave at an angle. Vehicles are put on their tracks as
the simulation does it and looked at by the rule of the original (`log_foul_vehicles`).

## How far it can be trusted

The original writes what it doesn't find into `errors.txt`. Compared with that file of one scenery (baltyk_skm1, December 2026),
the check found the same 40 pairs of an event and the name it lacks, the same 14 repeated events, 206 repeated names of vehicles
and one of a model, and nothing else of these kinds.

The tracks of all sceneries of an installation of December 2026 (827 631, those which several sceneries share counted for each) were checked in
three programs side by side in under four minutes: 783 straight tracks with a cant, 211 limits too high for their curves, 18 cants too high, 2 tight curves, 13
tracks without a length, 1744 curves without a limit, and 14 joints which don't close, by 2.4 to 43 cm. For `Galicja_poludnie.scn` the first four
come to 381, as `rsz_track::Network::check_tracks` counts them. Three of the joints were looked up in the text: the coordinates do differ.

On the same tracks, each fault counted once: 328 jumps of the gradient, 169 of the
cant, 28 kinks and 125 vehicles foul of a switch. 13 of the kinks are tracks written twice, one over the other, and the text says so. A kink, a jump of
the gradient, one of the cant and two of the tracks laid twice were worked out by hand from the text, and are so.

## Tests

`cargo test -p rsz-check` needs no game. With `RSZ_MASZYNA_DIR` set, `-- --ignored --nocapture` checks an installation and
prints the numbers. `the_tracks` takes a fortieth of the sceneries; `RSZ_PART=1/8` and `RSZ_SCENERY=td` choose others.

## Missing

- When an add-on is checked, sceneries of the installation it may break aren't, unless `--everything` is given.
- A fault in an included file of a scenery is told with the way of the includes which led to it, but of the uses of one template which lack the
  same thing only one way is told.
- A missing model or texture of a scenery is told once for each line, so of a template with its first use only.
- For vehicles and materials the line is found by looking for the name in the text, as the parsers don't give it. When the name is
  written in several places it may be another of them, and one put together from parameters has only the file.
- Files of a vehicle which are only a template for others (`(p1)` in their names) are checked as if they were vehicles.
- Rare messages of the parsers are in English only: those with no row in `src/texts/parsers`, mostly odd values of main
  circuits in `.fiz` files, damaged models and world packages.
- The contents of the files of overhead lines, of scripts, of binary terrain and of height maps aren't read, only looked for.
- With the sample of the terrain only the first three million triangles of a scenery are read.
- The scenery and its trains aren't run: what goes wrong only then isn't seen.
- Joints of roads, and those at crossings and turntables.
- Scenarios which are only there as files kept beside world packages aren't checked by themselves; the maps such packages hold are read.
