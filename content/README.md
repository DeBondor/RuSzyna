# Testowo

A small world of RuSzyna's own, so that anybody can build, test and try the simulator without an installation of MaSzyna. It
is made from scratch, in the text formats of MaSzyna, by the program in `generator`. The place, the vehicles, their names and
colours are invented. Nothing in it comes from MaSzyna or from any railway.

| Folder | What it is | Licence |
| --- | --- | --- |
| `testowo` | the generated world, laid out like an installation (`scenery`, `models`, `textures`, `dynamic`) | CC0 1.0, see `LICENSE-CC0`; the script `ekran.lua` MPL-2.0 |
| `generator` | the Rust program which writes it | MPL-2.0, see `../LICENSE` |

## Using it

`testowo` stands in for the folder of the installation, so point `RSZ_MASZYNA_DIR` at it. The scenarios, with descriptions in
Polish and English in their headers:

- `scenery/testowo_jazda.scn`, "Pierwsza jazda / First drive": the locomotive TEK4-007 with two coaches as train 101. The exit
  signal clears at 10:03, departure 10:05, arrival at Próbowice 10:10. The timetable is `scenery/te101.txt`.
- `scenery/testowo_spacer.scn`, "Spacer / A walk": on the platform beside train 103, which leaves at 10:15. A freight train
  (602) leaves Próbowice at 10:26.

## What is there

**The line**, 3.9 km, single track. Testowo is at km 0.3 and Próbowice at km 3.35. It has two curves with transitions and
superelevation (600 m to the right, 450 m to the left), climbs of 8 and 10 per mille, a fall of 6, a level crossing at km 1.56
and a tunnel from km 2.08 to 2.20 with cuttings before it. Both stations have a loop (track 2) and a siding (track 3) with
three switches. The main track and the loops are under a catenary with masts, fed by a substation; the sidings have no wire.

**The signals** are worked by memory cells, isolated sections and events: entry and exit signals, distant signals, shunting
signals, speed boards and W4 stop boards. The entry signals clear by themselves when a train comes near and a track is free.
A train closes the crossing by itself. Within 450 m of a station these keys set the rest:

| Key | Event at Testowo (at Próbowice `te_b_...`) | |
| --- | --- | --- |
| 1 | `te_a_wyjazd1` | exit from track 1 |
| 2 | `te_a_wyjazd2` | exit from track 2 |
| 3 | `te_a_manewry` | shunting |
| 4 | `te_a_zwr1_p`, with shift `te_a_zwr1_m` (`te_b_zwr2_...`) | the switch at the far end of the loop |
| 5 | `te_a_zwr3_p`, with shift `te_a_zwr3_m` | the switch of the siding |

A crane stands beside the siding of Testowo. A click on it, or the sixth action of the scenery (shift and 6), lifts its jib and
lets it down again; a click with shift, or the seventh, turns it to the track and back.

`_p` is the straight way of a switch and `_m` the way aside.

**Around it**: station buildings, platforms with edges and stairs, a footbridge with stairs which can be walked over,
shelters, lamps, signs in Polish and English, houses, roads, trees, land with hills.

**The vehicles**, all in `dynamic/testowo`:

| Type | What | Skins |
| --- | --- | --- |
| `tek4` | electric locomotive, two cabs with moving controls and gauges, machine room | `tek4_sliwka`, `tek4_mieta` |
| `twp2a`, `twp2b` | coaches with an open saloon (64 seats) and with compartments (48 seats), doors, steps, gangways | `twp2_wilga` |
| `twe1` | open freight wagon, with coal | `twe1_rdza` |
| `twk1` | covered freight wagon | `twk1_oliwka` |

What can be walked through is written down in the `*.walk.toml` beside the first three.

## Changing it

Never edit `testowo` by hand: change the generator and run it again.

```
cd content/generator
cargo run --release              # writes ../testowo
cargo run --release -- <folder>  # writes another folder
cargo test
```

The generator writes the same bytes every time. It doesn't remove files which it no longer makes; the test
`the_folder_testowo_is_up_to_date` finds them, and also a folder which wasn't written again. The tests read all files back with
the crates of RuSzyna and check that includes, models, textures, events and memory cells are there, that the tracks and wires
are connected, that the controls are in the models, and that somebody can walk from a platform through both coaches to the
other platform, and through the locomotive. All of it has to stay below 5 MB.

Where to look in `generator/src`: `line.rs` (the course of the line), `tracks.rs`, `wires.rs`, `signals.rs`, `terrain.rs`,
`places.rs` (what stands where), `buildings.rs`, `trackside.rs` and `around.rs` (models), `textures.rs` and `signs.rs`,
`vehicles/`, `scenarios.rs`. `crane.rs` writes the one model which bends by bones, `zuraw.ng3d`, in the format EU07M: one skin
of two bones, the clip `Podnoszenie` and the channel `Obrot`.

Conventions: models are authored with x to the right, y forward and z up, as in `.t3d` files. The text files are UTF-8. The
data of the timetables is ASCII, so Próbowice is `Probowice` there.

## Missing

- Files of sounds. The names (`testowo/...`) are in the scenery and in the `.mmd` files, and the game makes most of them itself. What a
  `.mmd` doesn't name has the default names of the original, for which there are no files either.
- A model of the sky; the scenarios say `sky none`.
- The crane has no `.t3d` beside its `.ng3d`: the original shows it only with `modelformat ng3d`.
- It has not been loaded in the original simulator. It keeps to the formats as its source reads them.
- Lower levels of detail: the models have distances from which they vanish, but no simpler forms.
