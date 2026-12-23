# rsz-check

Reads the content of the game with all the parsers of RuSzyna, follows what the files name, and tells what is missing or wrong:
the file and the line, how bad it is, what it means in plain words and, where that can be known, how to repair it. It is a
library for the launcher and a program for authors of add-ons and for us. Nothing is changed and nothing of the content is run.

What is followed:

- vehicles: `.fiz`, `.mmd` and all they include, models, loads, cabs with their controls, lamps and screens, sounds, scripts,
  skins and pictures of `textures.txt`; a file with random choices is read with each of them,
- models: `.e3d` and `.t3d`, their materials and textures,
- sceneries: includes, models, textures, vehicles with their skins and loads, sounds, timetables, scripts, terrain, and the
  names of tracks, events, memory cells, models and power sources, and names used twice,
- materials: the shader and the textures of every season, weather and choice,
- textures: the header, or with `pixels` the whole file.

Names are looked for in the places and the order of the original. The same fault met many times is one fault, and faults alike
are put together in groups. Every fault belongs to the layer its file is in, so those of an add-on stand apart from those of
the installation.

## The program

```text
rsz-check --game D:/MaSzyna                                  the whole installation, without the terrain
rsz-check --game D:/MaSzyna --addon D:/work/my-wagon         an add-on: only its own faults are told
rsz-check --game D:/MaSzyna --only vehicles,models --lang en --groups 50 --places 5
rsz-check --game D:/MaSzyna --scenery baltyk --terrain all --format json --output report.json
rsz-check --game D:/MaSzyna --only sceneries --terrain sample --part 1/8      a part, for eight programs side by side
```

It ends with 0 without errors, 1 with some, 2 if nothing could be checked. `--severity note` shows also the small things.
`RSZ_MASZYNA_DIR` stands for `--game`. The report is never written into the installation.

## The library

```rust
let options = Options { layer: Some("my-wagon".into()), ..Options::default() };
let watch = Watch { progress: Some(&|now| show(now.stage, now.done, now.total)), ..Watch::default() };
let cancel = watch.cancel.clone(); // stops the check from another thread; the report then has what was found
let report = check(&vfs, &options, &watch)?;
for group in report.groups() { /* layer, kind, severity, pattern, faults */ }
report.to_text(&TextOptions::new(Language::Polish));
report.to_json(Language::English)?;
```

`texts` has all the texts in Polish and in English, by keys.

## How far it can be trusted

The original writes what it doesn't find into `errors.txt`. Compared with that file of one scenery (baltyk_skm1, December 2026),
the check found the same 40 pairs of an event and the name it lacks, the same 14 repeated events, 206 repeated names of vehicles
and one of a model, and nothing else of these kinds.

## Tests

`cargo test -p rsz-check` needs no game. With `RSZ_MASZYNA_DIR` set, `-- --ignored --nocapture` checks an installation and
prints the numbers.

## Missing

- An add-on has to be unpacked first (`rsz-addon` does that).
- When an add-on is checked, sceneries of the installation it may break aren't, unless `--everything` is given.
- A fault in an included `.inc` file of a scenery is told with the line of the `.inc`, and with the scenery, but not with the
  line which includes it: the entries of `rsz-scenery` don't say it. The value a parameter gave can be seen in the name.
- For vehicles and materials the line is found by looking for the name in the text, as the parsers don't give it. When the name is
  written in several places it may be another of them, and one put together from parameters has only the file.
- Files of a vehicle which are only a template for others (`(p1)` in their names) are checked as if they were vehicles.
- The explanations of the parsers themselves are in English only.
- The contents of the files of overhead lines, of scripts, of binary terrain and of height maps aren't read, only looked for.
- With the sample of the terrain only the first three million triangles of a scenery are read.
- The scenery and its trains aren't run: what goes wrong only then isn't seen.
- `.ktx` and `.ktx2` textures are only told to be there, as `rsz-texture` doesn't read them.
