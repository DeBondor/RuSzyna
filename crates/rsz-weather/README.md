# rsz-weather

The weather and the sky as part of the simulation, without drawing: one state, stepped with steps of its own, the same on every
computer from the same seed and commands.

A port of `environment/` of MaSzyna: `weather.cpp`, `psychrometry.h`, `climate.cpp`, `climatestations.cpp`, `railsurface.cpp`,
`snowcover.cpp`, `sun.cpp`, `moon.cpp`, `georeference.cpp`, `liveweather.cpp`, `liveweatherreport.cpp`, with the sky dome's mean
colours, the light and the wind of `simulationenvironment.cpp`. It is described there in `docs/weather.md`. The formulas by which
the weather acts on wheels, brakes and current collectors are in `rsz_dynamics::weather`; this crate gives them their numbers.

## Use

```rust
let mut setup = Setup { seed, place: header.georeference.and_then(Setup::place_of), ..Setup::default() };
setup.take_scenery(&items);                       // weather ... endweather, atmo ... endatmo, time ... endtime
let (mut world, faults) = World::new(&setup, Stations::builtin());

world.advance(PHYSICS_DT);                        // every step of the simulation
world.apply(&Command::Preset { kind: Some(Kind::Blizzard), seconds: 600.0 })?;       // the panel
world.apply(&Command::Text { text: "24012G20MPS 3000 -SN OVC010 M02/M03".into(), seconds: 120.0 })?;
world.apply(&Command::Railhead { part: RailPart::Leaves, share: 0.5 })?;                // one thing on the rails alone

let around = world.around();                      // for a vehicle: rain, snow, temperature, wind, density of the air
let grip = adhesion_factor(&settings, world.railhead(), washed, None);
let gust = world.wind().at(DVec2::new(x, z));     // the wind with its gusts at a point, now
let view = world.view();                          // everything a renderer draws from
let snapshot = world.snapshot();                  // for whoever joins, and for a saved drive
```

| Who | takes |
|---|---|
| vehicles (`rsz-dynamics`) | `around()`, `railhead()`, `snow().wire_ice_for_contact()`; in a tunnel `around().in_tunnel()` and `Railhead::default()` |
| the snow on a track (`rsz-track`) | `snow().brought`, `depth`, `drift` |
| drivers, roads | `friction()`, `light().level` |
| events and scripts of a scenery | `told()`; their memory cells of the weather are `Command::Overcast` (clouds), `Command::FogRange` (visibility) and `Command::Text` (a report or entries of a weather section) |
| a renderer | `view()`: cloud layers and how far they have drifted, haze and ground fog, what falls and how hard, wind and gusts, snow, water and ice, sun, moon and light with their directions, mean colours of the sky |
| a session | the host sends its `Setup`, then every `Command` with the step it holds from; to somebody joining a `Snapshot` (756 bytes with `postcard` at its largest) |

Units are SI, temperatures degrees Celsius, directions degrees; heights of clouds and fog count from `View::ground`. A wind which is
*described* says where it blows **from**, clockwise from the north; a wind as a *vector* points where it blows **to**, x to the west
and z to the north. Every field says its unit.

The steps are 0.1 s for the conditions, the clouds and the wind, 1 s for the snow and the rails, 5 s for the light. A step with all
of them took about 4 µs, the light about 0.1 ms when somebody asks for it (`test` profile, on a machine busy with other work).

### Live weather

`live` has no network code and is **off until `Live::allow(true)`**: ask the player before the first connection. Somebody else
implements `live::Source` (start a request, look whether the answer came). A request holds the coordinates rounded to a hundredth of
a degree (about 1 km) and the names of the fields, nothing else; the sender must add no header that tells about the player. Questions
are 1 to 5 minutes apart by the real clock, none in a pause. In a session the host alone asks and sends the commands on.

The service is Open-Meteo. By its terms as `docs/weather.md` of the original gives them (not read again by us): free for
non-commercial use, up to 10 000 questions a day, 5 000 an hour, 600 a minute; the data under CC BY 4.0, so **`live::CREDIT` has to be
shown** where the live weather is used.

## Where the numbers of the climate come from

All of them are in `src/climate/normals.rs`, which nothing else depends on but for two functions. Another table replaces that file,
or is read at run time from a text by `Stations::parse` (`climate/stations.txt` of an installation; `rsz-sim` does it). The machines of a session need the same table, or the host sends
`Command::Weather` and not `Command::Preset`.

| Numbers | Where from, as far as the files of the original tell |
|---|---|
| temperatures, precipitation, days with it, wind, humidity, cloudiness, fog, storms, snow of 57 stations, by month | The normals 1991-2020 made by its `tools/weather/imgw_normals.py` from the monthly data of the synoptic stations IMGW-PIB publishes at danepubliczne.imgw.pl; taken over from `environment/climatestations.cpp` as they are |
| days with precipitation | No measurement: the script adds the larger of the days with rain and with snow to half of the smaller |
| values a station has no data for | Set by the script: humidity 80%, wind 3.5 m/s, precipitation 45 mm, 9 wet days, no snow, 3 days with fog, 1 with a storm, cloudiness 5.5 eighths. Czestochowa has the ones for fog, storms, clouds and snow |
| coordinates and heights of the stations | Written by hand in the script, approximate |
| wind roses | Not data: "typical ones of the lowlands of central Poland" of the original, no source given, the same for every station |
| how a kind of weather differs from the mean of its month (`climate/day.rs`) | Chosen by the authors of the original |

**Terms.** The rules of use of IMGW-PIB (https://danepubliczne.imgw.pl/regulations, read on 23 December 2026, sections 3 and 5) let
anybody use the published data free of charge for private, non-profit purposes, and those of high value for any purpose. Uses named
in section 3, business among them, may need an agreement. Whoever uses the data has to show both of these sentences on the work,
word for word; they are `climate::CREDIT`, and the credits of the game have to show it:

> Źródłem pochodzenia danych jest Instytut Meteorologii i Gospodarki Wodnej – Państwowy Instytut Badawczy.
> Dane Instytutu Meteorologii i Gospodarki Wodnej – Państwowego Instytutu Badawczego zostały przetworzone.

## Checked against the C++

`tests/reference/build.sh` compiles the original files as they are and runs them; `tests/reference/README.md` says how. The original
generator of random numbers is exchanged for ours, so that both draw the same.

| What | Result |
|---|---|
| a year in steps of a minute, 115 numbers every hour, in six places (none, 52.2 N 21 E, 49.3 N 19.95 E, 54.4 N 18.6 E, 51.1 N 17 E, 54.1 N 22.9 E); another weather every six hours, every fourth time an overcast by hand | 95 of the 115 numbers the same to the bit in all 52 560 hours: conditions, temperatures, moisture, wind, gusts, clouds, snow, ice of the wires, sun and moon |
| the same, water and ice on the rails, friction | at most 5.8e-6, 1.8e-6 and 2.9e-6 apart (the original takes the height of the sun with the temperature of the step before) |
| the same, colours and level of the light | at most 5.8e-5 apart (the last bits of `pow` and `acos`) |
| every kind of weather in every month at 57 stations and the stand-in, with 3 seeds: 25 056 weathers, their weights and draws | the same to the bit |
| 10 302 places over Poland from the map | at most 3.6e-15 degrees apart |
| 20 000 made-up answers of Open-Meteo, with missing and absurd numbers | the same reports, the same 1 625 refused |
| the tests of the original with their generator and hashes: 6 000 airport reports read, 20 000 written, 1 500 changes of the weather | the same hashes (of the reports: since hail is read, MaSzyna #1367) |
| its 3 000 texts of a weather section | the hash of its code with our generator, which some of the texts draw from |

24 hours of the year are kept in `tests/reference/year.txt` and checked in every run of the tests.

On an installation all 161 sceneries were read and made a weather, by their own words and by
the climate, which was then run for ten minutes. Every one has an `atmo`, 151 a time, none a `weather` section. 133 draw the fog
between two numbers, 65 draw the clouds, 15 begin with rain or snow. 39 say where they are on the map: 21 get the climate of
Czestochowa, 12 of Krosno, 4 of Siedlce, one each of Elblag and Plock; the others that of the middle of Poland. (`tests/installation.rs`,
50 to 130 s for a quarter, four side by side; most of it is reading the sceneries.)

## Different on purpose

- The day has steps of its own, and the same ones on every machine. The original steps with the frames.
- The original counts 31 January wrongly as "0 February" in one place, and shows another phase of the moon on 4 May as a joke.
  Neither is here.
- The setting `gfx.moonlight` is the renderer's; the light is that of its value 1.
- The request for the live weather has two decimals of a degree, not four.
- The pressure in a report (`Q1013`, `A2992`) is kept in `Conditions::pressure` and goes to the vehicles, where a steam engine works
  against it. The original steps over it. It is the pressure at sea level as reported; the height of the line isn't taken off. A state
  without a pressure is written byte for byte as before there was one; one with a pressure can't be read by an older program.
- Numbers which are none, or absurd ones, from a file, a command or the network are held to what a weather can be.
- `Wind::at` makes the wind itself gust over the land (0.8 to 1.5 of it). The original has the same field of gusts, but bends only
  trees and grass by it. `wind::over_land` is the same for who has only the `View`.

Kept as it is there: the sky is that of 52 N 19 E for every scenery unless `Setup::observer` says otherwise; the light of the moon is
far stronger than a real one; without a described dew point the temperature alone tells snow from rain; reports count with their wind
and dew point only where the full weather is on (`Setup::full`).

## Missing

- Network code for `live::Source`, the question to the player and the credit: `rsz-app`.
- The window of the panel, and the texts of it (`weather.preset.<Kind::name()>` and so on) in both languages: `rsz-app`.
- Drawing of any of it, puddles, the water of lakes, the snow each track and each roof holds: `rsz-render`, `rsz-track`.
- The live weather has no pressure: the question to Open-Meteo doesn't ask for it.
- Weather differing from place to place: there is one for the whole scenery, as in the original.
- `gfx.*` and `physics.*` settings of the original are not read here; `Setup::physics` takes them.
