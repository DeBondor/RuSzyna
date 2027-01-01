# rsz-vehicle-def

The definitions of vehicles of MaSzyna as typed data. Physics, sound, cabs and the launcher take what they need from here and
never see the text of a file. Nothing here simulates, draws or plays anything.

| Files | Module | Result |
| --- | --- | --- |
| `.fiz` | `fiz` | `FizDef`: body, wheels, brakes, couplers, doors, controls, power, engine and all the tables, in the units of the physics |
| `.mmd` | `mmd`, `cab`, `screens`, `sound` | `Mmd`: models and moving parts, places, sounds of the devices, `internaldata:`, the three cabs with their controls, lamps and screens |
| `textures.txt` | `textures` | `VehicleDatabase`: vehicles by folder and type, kinds, skins with groups, pictures and authors, rules of coupling |
| `data/load_weights.txt` | `load` | the weight of a unit of each load |

## Use

```rust
use rsz_text::Diagnostics;
use rsz_vehicle_def::{VehicleSource, read_textures, read_vehicle};

let diagnostics = Diagnostics::default();
let source = VehicleSource { folder: "dynamic/rail/fox/", type_name: "fox1", name: "fox 001", skin: "fox-001" };
let vehicle = read_vehicle(&files, source, Some(&mut random), &diagnostics)?;
println!("{} kg, {}", vehicle.fiz.body.empty_mass, vehicle.mmd.models.main);

let mut database = read_textures("dynamic/rail/fox/", &content, &diagnostics);
database.merge(read_textures("dynamic/rail/fox/", &content_of_an_add_on, &diagnostics));
```

- `files` is any `rsz_text::Files`. Names of files in the result are from the folder of the vehicle unless their comment says
  otherwise.
- A folder is empty or ends with `/`.
- A `.mmd` may draw one of a few includes, so the draws of a vehicle come from the `RandomSource` given. A sound may still hold a
  set of recordings: `Choice::pick` draws from it.
- Faults of the text go to the diagnostics with the file and the line, the most frequent ones with a key for other languages
  (`rsz_text::Message`). A sound which is never closed is told of where it begins. There is a warning where the original reads
  the same without a word, an error where something is lost.
- `VehicleDatabase::merge` keeps what is there and adds what is new, so the add-on which goes first is merged into.

## Tests

`cargo test -p rsz-vehicle-def` needs nothing. The ignored tests read real data and pass without doing anything when their
variables are missing:

- `--test installation` reads every `.fiz`, `.mmd` and `textures.txt` of `RSZ_MASZYNA_DIR` and counts the faults by kinds
  (`RSZ_EVERY_FAULT=1` for each of them);
- `--test snapshots` compares with `tests/unit/data/fiz` of the C++ in `RSZ_CPP_DIR`;
- `--lib fiz::reference` compares every field with the dumps of `tools/cpp-reference` in `RSZ_CPP_PARAMS_DIR` (as read) and
  `RSZ_CPP_SETUP_DIR` (completed).

## Steam locomotives

Sections of ours: the original has a model of a steam locomotive, but nothing in a file for it. With `EngineType=SteamEngine` and a
power above 0 in `Param.`, `SteamLocomotive:` alone gives a vehicle the engine of a Pt31; the others change single figures of it.
Without any of them the vehicle stays what it is in the original. Units are SI, pressures in Pa over the air, temperatures in K.

| Section | What |
| --- | --- |
| `SteamLocomotive:` | `Tender=Own`: water and coal on the vehicle itself, `Tender=Coupled`: in the vehicle coupled to it |
| `SteamTender: Water= Coal=` | in the file of a tender: what it holds when full \[kg\], beside its empty mass `M` |
| `SteamBoiler:`, `SteamSuperheater:`, `SteamRegulator:`, `SteamDraught:`, `SteamFuel:`, `SteamCylinders:`, `SteamValveGear:`, `SteamAuxiliaries:` | the parts of `rsz_steam::Parameters`; a key is the name of its field in capitals: `working_pressure` is `WorkingPressure=` |

The empty mass, the diameter of the coupled wheels and the sand come from `M`, `D` and `SandCap`. The regulator and the reverser have
`MCPN` and `SCPN` notches, 20 without them. Figures nobody could build are an error with the name of the figure.

A cab has `steamregulator:`, `steamreverser:`, `steamcocks_sw:`, `steamblower:`, `steamdampers:`, `steamfiredoor:`, `steamfiring:`,
`steaminjector1:` (live steam), `steaminjector2:` (exhaust steam), `steamblowdown:`, `steamrake_bt:` and `steamfireman_sw:`, and the
gauges `boilerpress:`, `steamchestpress:`, `waterglass:`, `superheat:`, `steamtemp:`, `tenderwater:` and `tendercoal:`.

What its `.mmd` may have for the eyes and the ears; nothing of it is needed. The four prefixes of the original are read there and move
nothing. The submodels are numbered, 1 on the left and 2 on the right, and stand in the model with the right crank straight ahead and
the left one as far behind it as the figures say (90 degrees: straight up). Their pivots have the axes of those of doors: to the left,
up, ahead. They move only in a vehicle with `SteamLocomotive:`.

| In `models:` | What | Its pivot |
| --- | --- | --- |
| `animpistonprefix:` | the piston with its rod and its crosshead | anywhere on it |
| `animconrodprefix:` | the connecting rod, a submodel below its piston | the pin of the crosshead |
| `animexplinkprefix:` | the link of the valve gear | the middle it swings about |
| `animreturnprefix:` | the eccentric rod, a submodel below its link | its pin at the foot of the link |
| `animcouplingrodprefix:` (ours) | the rod which couples the wheels | anywhere on it |
| `steamfire:` (ours) | one submodel, the same name in any of the models: it shines as hot as the fire is, and its light comes into the cab by the firehole door | |

A chimney is a `smokesource_...` submodel as in any vehicle; its steam goes from white to black by the fire, in place of the colour of its file.

The sounds are ours, for the original has none of them, and are written in `sounds:` as any other. The volume goes by the number in the last column
(`amplitudefactor:` and `amplitudeoffset:`, or in one line: `steambeat: file.ogg <range> <factor> <offset>`).

| In `sounds:` | What | By |
| --- | --- | --- |
| `steambeat:` | one beat of the exhaust | how sharp it is, bar |
| `steamblast:` | the steam out of the blast pipe, goes on while it works | its speed, 100 m/s |
| `steamsafetyvalves:`, `steamcocks:` | the safety valves blow off; the cylinder cocks | kg of steam a second |
| `steamblower:`, `steaminjectors:` | the blower; water through the injectors | the share of the most they give |

## Differences from the original

Where the original divides by zero or uses what it never set, there is an error in the diagnostics and a harmless value: a
transmission without its second number has the ratio 1, `ShuntMode=0` and `NominalCoolingPower=0` count as 1, a `DList:` with
`nmax=0` gives no fuel, `InvNo` is limited to 1000. Sizes and positions beyond their table (`MCPN`, `LightsList:`, `CompressorList:`,
`RList:`, `ffList:`) are cut to it with an error, as the newer original does. In the `.mmd`, a volume or a pitch which would be divided by zero is 0, a figure
of `eimscreen:` outside the table is left out, and a sound given again starts from the defaults and not from the earlier one.
In `textures.txt` the kind set by a `!` line ends with its file; an entry without a vehicle is left out. A line may name any number of
vehicles, and each gets all it says; where that comes to some 16 times the size of the file, the rest is left out with a warning.

One key is ours: `ladderprogram: <file>` in `internaldata:` names the ladder program of the controller, beside the vehicle or, with a
folder, from that of the game (`Internal::ladder`).

## Missing

- The `.mmd` is checked against the C++ only by reading the code, by the cases of its unit tests and by looking into every kind
  of fault in the installation. There is no dump of the C++ to compare the fields with, as there is for the `.fiz`.
- What a definition says of a model can't be checked here: whether the submodels are there, and where the pantographs are when
  only the model tells (`Places::Pantographs`).
- `.mat` files of skins, `textures.ini` and `data/sound_overrides.txt` are not read here.
- The text after the author of the photos in `textures.txt` is lost, as in the original, and so are the last two fields of a rule of
  coupling, which the original reads and doesn't use.
- `.fiz` and `.mmd` files are only read, never written.
