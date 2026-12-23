# cpp-reference: the vehicle physics of MaSzyna as the reference for ours

A program which is the C++ physics (`physics/` with `components/`, `etcs/`, `steam/` and the few utilities it needs),
compiled unmodified from `RSZ_CPP_DIR`, without graphics and without the game, with our small stand around it. It loads
vehicles from the `.fiz` files of an installation, couples them into a train, runs a scenario and writes the state of
every vehicle; and it writes every parsed parameter of a definition. The Rust physics is compared with these files.

Only our sources are here. The scenarios name files of the installation, nothing of them is copied. The binary and all
the results go to `D:/ruszyna-target/cpp-reference` and are not committed.

## Use

    . /d/ruszyna-toolchain/env.sh          # g++ of w64devkit; build.sh does it itself when there is no g++
    sh build.sh                            # bin/cpp-reference.exe
    sh run-all.sh                          # all the scenarios to out/, about 20 s
    sh run-all.sh eu07_passenger           # some of them
    sh params-all.sh                       # the parameters of all the definitions to out/params/, about 3 s

    cpp-reference run <scenario.txt> [--out <folder>] [--columns <file>] [--column <pattern>]... [--every <frames>] [--iterations <n>]
    cpp-reference params [<path below dynamic, without .fiz>]... [--out <folder>] [--set-up] [--changed] [--part <i>/<n>]
    cpp-reference operations               # every operation of the scenarios with its arguments

| variable | meaning | default |
| --- | --- | --- |
| `RSZ_CPP_DIR` | the C++ sources, read only | `D:/maszyna-rust-plan/research/maszyna-staging` |
| `RSZ_MASZYNA_DIR` | the installation, read only | `D:/SteamLibrary/steamapps/common/MaSzyna` |
| `RSZ_GLM_DIR` | a folder with `glm/glm.hpp` (a submodule which our copy of the sources lacks) | `ref/glm` of the sources, then `D:/maszyna-mp/src/ref/glm` |
| `RSZ_REF_OUT` | objects, binary, results | `D:/ruszyna-target/cpp-reference` |
| `RSZ_REF_CSV`, `RSZ_REF_COLUMNS`, `RSZ_REF_RUNS` | of `run-all.sh`: folder of the results, list of columns, processes at once | `$RSZ_REF_OUT/out`, `columns.txt`, 8 |
| `RSZ_REF_FILL` | the byte new memory is filled with, see "Values the C++ never sets" | 0 |

Do not run it with the installation as the current folder: the blending of the brakes tries to open a log in `MEDLOGS`
of the current folder.

## A scenario

A text, `#` begins a comment. Numbers can be words where the physics has names: `bh_FB`, `bh_RP`... (positions of the
driver's valve, by the type of the valve), `bdelay_G`, `on`, `off`.

    title EU07 with four coaches
    seed 1                     # of the random numbers
    step 0.01                  # [s] of the physics
    iterations 2               # steps in a frame, so a frame is 0.02 s
    duration 120               # [s]
    every 5                    # frames between the rows of the CSV
    attended 1                 # the vigilance device is acknowledged once a second
    setting physics.collisions=old
    track friction=0.15 dHtrack=0 R=0
    voltage 3300
    weather temperature=15 factor=1
    vehicle pkp/303e_v1/303e name=loco cab=1
    vehicles 4 pkp/11xa_v2/111a_okr name=coach coupling=3 brake=R load=passengers:40
    0 loco Prepare
    5 loco ReleaseBrakes
    12..54/1 loco IncMainCtrl 1
    30 track R=400 dHrail=0.06
    40 voltage 2800
    92 loco BrakeLevelSet bh_FB

The defaults of the first seven lines are those shown, except duration (60).

- `vehicle <path> [key=value]...`: the path below `dynamic/`, without `.fiz`; `cpp:docs/st43_v1/st43` takes it from the
  sources instead. The first vehicle is the front one, X grows forwards. Keys: `name` (else `v1`, `v2`...); `cab` 1 or -1,
  a driver in the front or rear cab; `reversed`; `ready` (1: air in it and the brakes released, 0: as the game places a
  standing vehicle, braked); `speed` [km/h], along X; `load=name:amount`; `brake` G, P, R or M; `coupling`, the bits of the
  coupling with the vehicle before it (`Coupling` of the C++: 1 coupler, 2 brake hose, 4 control, 8 high voltage, 16 gangway, 32 main hose, 64 heating, 128
  permanent); `gap` [m] to it; `pipe`, `mainpipe`, `reservoir`, pressures at the beginning [bar]; `permissive`,
  go on although the parameters do not add up.
- `vehicles <n> <path> ...`: n of them, `name1`, `name2`...
- `voltage`: of the overhead line [V], 0 when there is none given.
- `track`: `friction` (of dry rails, 0.25 when not given), `dHtrack` (as the physics takes it: positive descends along X), `R` [m], `dHrail` (cant [m]),
  `Width`, `Velmax`, `QualityFlag`, `DamageFlag`, `CategoryFlag`, `snow`, `snow_density`. The whole train is on the same
  track; a change comes to all of it at once.
- `weather`: `temperature`, `factor` (`Global.FrictionWeatherFactor`), and for `physics.weather=on` `rain`, `snow`,
  `wind_along`, `wind_across`, `water`, `dirt`, `ice`, `leaves`, `since_wheels`.
- `setting`: `physics.collisions` old, monitor or new; `physics.derailment`; `couplerphysics`; `physics.weather`;
  `physics.snow`; `physics.sleepheld`; `physics.pipewake`; `friction`; `crashdamage`. The others have the defaults of the
  C++ (`utilities/Globals.h`), `eu07.ini` is not read.
- `<time> <target> <operation> [arguments]`: once at the time [s], or `10..40/2` from 10 s to 40 s every 2 s. The target is
  the name of a vehicle, `*` for all, or `track`, `voltage`, `weather` with new values. The operations are the methods of
  `physics::Vehicle` by their names (`cpp-reference operations` lists all 93 of them), with a few of the experiment:
  `FillPipe`, `FillMainPipe`, `FillMainReservoir`, `ForceEmptiness`, `SetBrakeStatus`, `dizel_HeatSet`, `Attach`,
  `Dettach`.
- `Prepare` is a driver who starts the vehicle up, a round of switches each second until it is ready, and `ReleaseBrakes`
  a release of all the brakes of the train. What they do goes to the CSV of the operations, so a program compared with
  this one can repeat the operations without having the driver.
- `steam` in place of vehicles: the locomotive of `physics/steam` alone, `<time> steam <control> <value>`, and
  `<time> steam speed <km/h> <s>`, the speed of the wheels given.

## What comes out

`<scenario>.csv`: `frame,time,vehicle,position` and the values, a row for every vehicle at frame 0 (before the first step)
and every `every` frames. `position` is the way along X of the centre of the vehicle [m], summed from what
`ComputeMovement()` returns. The other columns are members of `physics::Vehicle` by their C++ names, `Couplers.0` is the
front, `Couplers.1` the rear. Numbers are the shortest text which reads back to the same bits (`std::to_chars`), `float`
members as floats, flags and enumerations as numbers, commas in texts as `;`. An empty cell: the vehicle has no such part.

`columns.txt` picks 550 to 690 of the 3500 values; without `--columns` all of them are written. The units are those of the
C++: `Vel` [km/h], `travelSpeed` [m/s, along the vehicle's own axis], pressures [bar] over the atmosphere, reservoir `Vol` as
the C++ keeps it, forces [N], currents [A].

| what | columns |
| --- | --- |
| speed, acceleration | `Vel`, `travelSpeed`, `accS`, `accSVBased`, `accN` |
| forces | `ft` (traction), `Ff`, `FStand`, `FTrain`, `FTotal`, `Fw`, `Mw`, `brakes.unitForce`, `brakingForce`, `Couplers.*.CForce` |
| wheels | `nrotValue`, `slippingWheels`, `sandDose`, `wheelsetForceShares.*`, `wheelsetAdhesion.*` |
| motors | `Im`, `Itot`, `EngineVoltage`, `Vadd`, `Vhyp`, `RunningTraction.TractionVoltage`, `inductionMotor.*` |
| controllers | `mainCtrlPos`, `MainCtrlActualPos`, `scndCtrlPos`, `ScndCtrlActualPos`, `brakes.handlePosition*`, `brakes.independentPosition` |
| air | `brakePipe.*`, `mainPipe.*`, `air.*`, `brakes.cylinderPressure`, `brakes.distributor.*` (reservoirs, valve states), `brakes.driverValve.*` |
| engine | `enrot`, `diesel.*`, `diesel.heat.*` (temperatures), `dieselGovernor.*`, `dieselGenerator.*`, `dieselMainCircuit.*`, `torqueConverter.*` |
| relays, contactors | `lineBreaker.*`, `lineContactors.*`, `protection.*`, `FuseFlag`, `ResistorsFlag`, `shuntRelay.*`, `converter.*` |

`<scenario>.ops.csv`: `frame,time,vehicle,operation,arguments,result`, every operation carried out, before the step of
that frame; `result` is what the method returned. `<scenario>.log`: a summary of every vehicle.

`params/<path>.txt`: every value of the vehicle as `key=value` right after `.fiz` was read; with `--set-up` after
`CheckLocomotiveParameters()` as well, `--changed` only what differs from a vehicle with nothing read. `index.<i>.csv` tells
for every definition whether it was loaded, whether the parameters add up, and the warnings.

## The order of calls

A frame, as in `vehicle_table::update()` and `TDynamicObject::Update()` (one thread, no `physics.lod`, no coarse road steps):

1. The operations of the scenario at this time, in the order of the lines. Then, once a second, the driver: the vigilance
   device, and `Prepare`.
2. For every vehicle `ComputeConstans()`; then the neighbours and the distances of the couplers.
3. `iterations - 1` times: `ComputeTotalForce(dt)` for all; `FastComputeMovement(dt, ...)` for all the awake
   (`PhysicActivation`), its way added to `MoveLength` as `TDynamicObject::FastMove()` does (the vehicle itself is moved in 5);
   `UpdatePipeCouplers(all, dt)`.
4. `ComputeTotalForce(dt)` for all.
5. For every awake vehicle, one after another: `SetRunningWeather`; `SetInsideConsist`; the voltages of the pantographs and
   `SetSupplyVoltage`; `AtpPersonDriving`; with a driver in it `SetEquivalentPipePressure` (the mean of the pipe pressures by
   the lengths), then for a diesel with the integrated controller `CheckEIMIC`, `CheckSpeedCtrl`, `SetEimicReal`,
   `SendCtrlToNext`, and for the asynchronous drive `ConsistBrakeBlending::Update`; `SetRoadSimple(false)`; the main switch off
   when there is no battery; `ComputeMovement(dt, frame, ...)`; the vehicle moved by `MoveLength` and this way together.
6. `UpdatePipeCouplers(all, dt)`.

A step acts on the neighbours (forces of the couplers, collisions), so the order of the vehicles in the list matters.
`FastComputeMovement` leaves out the acceleration across the track and the vertical one, the checks for a derailment (it adds
up the distance for them) and the security devices; collisions and what `compute_movement_()` does (engines, doors,
compressors) it does too.
A vehicle is set up as in `TDynamicObject::Init()` (`src/world.cpp`).

## Random numbers

One `std::mt19937`, seeded with `seed` before the first vehicle is loaded; vehicles are loaded in the order of the list.
`params` seeds it with 1 before every definition. `Random(a, b)` is `std::uniform_real_distribution` of libstdc++: two draws
`x`, `y` of 32 bits, `a + (b - a) * ((x + y * 2^32) / 2^64)`. What draws: the reading of the brakes (`Random(10)` twice, for
`controlReservoirPressure`), `CheckLocomotiveParameters()` (`Random(0, 0.2)` for each of the three brake delays), the rocking
of folding doors, the breaking of an overstretched coupling with `crashdamage`. The game itself gives the vehicles random
engines by groups when there are many.

## Numbers

GCC 14.1, `-O2 -msse2 -mfpmath=sse -ffp-contract=off -fno-fast-math`: doubles as IEEE 754 has them, nothing fused. `exp`,
`pow`, `sin` and the like are those of mingw-w64, linked statically; a Rust program for `x86_64-pc-windows-gnu` links the
same family, one for `msvc` does not, and may differ in the last bits. So may the game, which is built with MSVC. A comparison
should allow for this by a tolerance, growing in time where the state feeds back.

Two runs give the same files to the last bit.

### Values the C++ never sets

Memory comes filled with zeros here (`src/memory.cpp`), so a value read before it is set is the same in every run. A run with
`RSZ_REF_FILL=205` shows them: `modernWpierListSize`, `Lights.0.17`, `Lights.1.17`, `CommandIn.Location.*` of every vehicle;
`HeatingPowerSource.RPowerCable.SteamPressure`; `HeatingPowerSource.EngineGenerator.voltage` and `.revolutions`;
`HeatingPowerSource.RHeater.Grate.*` and `.Boiler.*`; `RAccumulator.MaxCapacity` of `LightPowerSource` and
`EnginePowerSource`. Of the columns written by default only the two of `EngineGenerator` are among them, in the row of frame 0;
nothing else in the scenarios changes.

## What it is made of

- `shim/` comes before the C++ tree among the include folders and takes the place of five headers: `stdafx.h` (the standard
  library and GLM only), `vehicle/DynObj.h`, `simulation/simulation.h`, `scene/scenenodegroups.h`, `scene/scenelayers.h`.
  `utilities/Globals.h` is the real one. `src/stubs.cpp` has the log, the timers and the settings object.
- `src/world.*` is the train and the frame, `src/commands.*` the operations, `src/driver.*` the start up, `src/scenario.*` the
  text, `src/run.*` and `src/trace.*` the run and its CSV, `src/steam.cpp` the steam locomotive, `src/params.*` the dump.
- `src/reflect.*` walks over every member of the structures, by the lists of `src/fields_*.inc`. When the C++ changes, make
  them anew with `fields/generate.py` (from the debugging information of `fields/probe.cpp`); a member which has gone
  is an error of the compiler, a new one is not.

Private members are read with `-fno-access-control`, for our own files only; the C++ is compiled without it.

## The scenarios

| scenario | what it is |
| --- | --- |
| `buffing_legacy` | Loose shunting at 6 km/h with the old collisions: two wagons roll onto two others, and are coupled by hand after |
| `collision` | An EU07 at 45 km/h runs into three standing wagons; two of them loaded, their hand brakes on |
| `coupler_model` | The physical model of the couplings (couplerphysics=yes): a train stretched and buffed by the locomotive |
| `derailment` | An EU07 with two coaches at 110 km/h into a curve of 170 m, limit 40 km/h: the criteria of the derailment |
| `e186_freight` | E186 (TRAXX) with fifteen container and coal wagons: power, electrodynamic braking, the voltage failing for a while |
| `elf_run` | Elf 22WE, asynchronous with the integrated controller: power, coasting, braking by the same lever |
| `emergency_brake` | Ten coaches at 100 km/h, the alarm chain pulled in one, and the emergency position of the handle |
| `en57_run` | EN57: automatic start, field shunting, coasting, the electropneumatic brake, the doors |
| `ep09_express` | EP09 with six coaches with disc brakes (KE), running at 120 km/h into a curve with cant, electrodynamic and pneumatic braking |
| `et22_double_headed` | Two ET22 at the head, each with its driver, and one pushing at the end without being coupled |
| `et41_heavy` | ET41, two sections in multiple unit, with a coal train uphill: the relays of the second section by the control cable |
| `eu07_passenger` | EU07 with four coaches: resistors, series and parallel, field shunting, coasting, service braking to a stop |
| `eu07_wheelslip` | EU07 slipping on wet rails uphill with six wagons, sand, the anti-slip brake, then the emergency position of the handle |
| `freight30_brakes` | Thirty wagons with four kinds of distributors behind an ET22 at 70 km/h: braking in steps, full, released, again |
| `impuls_run` | Impuls 31WE, asynchronous: full power, the speed control, blended braking to a stop |
| `railbus_810` | Railbus 810 (diesel with a torque converter): the gears up, coasting, the brake |
| `road_bus` | A car and a bus (diesels with automatic gears) on a road with a slope, then the brakes |
| `sa134_railcar` | SA134 (diesel railcar with a hydrodynamic gear and the integrated controller): two sections |
| `sm03_mechanical` | SM03 (small diesel with a mechanical gear) with two wagons, the hand brake at the end |
| `sm31_shunting` | SM31 (diesel-electric, the definition of the sources with its own governor and cooling): a heavy start |
| `sm41_circuit` | SM41 with the grouped main circuit of physics/components/sm41 (the definition of the sources): every position, field shunting |
| `sm42_shunting` | SM42 shunting: pulls three wagons, brakes by the independent brake, reverses, lets the wagons go |
| `sn61_railcar` | SN61 (diesel railcar with a mechanical gear and a clutch): the gears changed by the driver |
| `sp32_circuit` | SP32 with the grouped main circuit of physics/components/sp32 (the definition of the sources): every position, field shunting |
| `st43_circuit` | ST43 with the grouped main circuit of physics/components/st43 (the definition of the sources): every position, field shunting |
| `st44_freight` | ST44 (diesel-electric) with twenty wagons: the engine started, all the positions, the brake |
| `steam_pt31` | The Pt31 of physics/steam, stepped alone with the speed of its wheels given: the start, cut-off shortened, steam shut |
| `su46_passenger` | SU46 (diesel-electric) with three double-deck coaches in frost: the heating from the locomotive, the start, the brake |
| `tem2_heat` | TEM2 (diesel-electric) holding a train up a slope: heavy current at low speed, the field shunting not reached |
| `uncoupling` | A train at 40 km/h uncoupled in the middle while the buffers are pressed: the front part pulls away, the alarm chain stops the back part |
| `vectron_run` | Vectron with four coaches: power on a falling line, a voltage dip, braking |
| `weather_model` | The weather in the physics (physics.weather=on): wet and iced rails, a side wind, snow in the brakes, EP08 slipping and braking |

The installation has no `.fiz` with a steam engine, and none with the grouped main circuits of SM41, SP32 and ST43: the first
is run as a module, the others from the `docs/` of the C++.

## What it does not do

- The arms of the pantographs do not move: a raised one is at the wire at once. The wire has one voltage, without a network.
- No AI, no signals: ETCS and SHP get no balises. No buffer stops, no contacts of vehicles off the track (`vehicle/`), no
  road traffic.
- No loading and unloading, no kinematic (`physics.lod`) consists.
- `physics.derailment` takes vehicles off the track, but how they go on from there is `vehicle/derailmotion` with the
  track, which is not driven here.
- The steam locomotive of the C++ becomes NaN when its regulator is shut at speed: with the scenario going on to
  120 s it happened at 97 s, at 61 km/h, with steps of 10, 5 and 2.5 ms alike. `steam_pt31` ends before.
