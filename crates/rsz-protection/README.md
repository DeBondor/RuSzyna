# rsz-protection

The train protection a vehicle carries, independent of the vehicle: a port of `physics/etcs/`,
`physics/components/securitysystem.cpp`, `physics/atp.h`, `physics/components/atp.cpp` and `atpunit.h` of MaSzyna, with the parts
of `vehicle/cab/` which turn its state into lamps, sounds and the values of the cab screens.

| Part | What |
|---|---|
| `SecuritySystem` | the vigilance device (CA, the Sifa pedal) and the cab signal of SHP: buttons, delays, lamps, buzzers, braking |
| `RadioStop` | the emergency brake of a radio-stop |
| `Atp` | the units which read the points along the track: SHP and the ETCS |
| `etcs::EtcsOnboard` | the ETCS on board: levels, modes, start of a mission, supervision, trip, override, brake test |
| `etcs::Supervisor`, `BrakingCurve` | the braking curves and the speed and distance monitoring alone |
| `etcs_screen_values` | the `etcs_*` values the scripts of the cab screens read |
| `etcs::EtcsSounds`, `VigilanceLamp` | the sounds of the display, the blinking of the lamp |
| `TrainProtection` | all of it together, stepped in the order the vehicle did it |
| `speed_in_force` | the speed for a train of the track, restrictions, signal and timetable |

## Use

```rust
use rsz_protection::{ProtectionConfig, ProtectionInputs, Telegram, TrainProtection};

// the keys of the `Security:` section of the vehicle, its highest speed, its length, whether it has a train brake
let (config, faults) = ProtectionConfig::from_keys(|key| section.get(key), 160.0, 16.0, true);
let mut protection = TrainProtection::new(&config);
protection.security.set_enabled(true); // a cab activated

// the antenna, `config.atp.antenna_location` from the end of the vehicle, ran over a resonator
protection.read(&Telegram::shp());
// each step
let outputs = protection.update(&ProtectionInputs { speed, travel_speed, powered, cab, ..Default::default() }, dt);
if outputs.emergency_brake { /* vent the brake pipe */ }
```

A balise group comes as `Telegram::etcs(message)`, a message of the radio block centre by `atp.etcs_radio`, the command
`etcsdmi;<request>;<value>` of a screen as `DriverRequest::from_command`. All state is `Serialize`/`Deserialize` and goes on the
same after it's read back; `SecuritySystem::snapshot`/`restore` keep the list of numbers of MaSzyna's own snapshots.

## Checked against the C++

`tests/reference` holds what the C++ printed over random runs, and the driver which printed it; `tests/reference.rs` makes the
same runs. The tests of MaSzyna for this code are ported with their tolerances. `cargo test -- --ignored` reads the
`Security:` sections and the scripts of the screens of a real installation (`RSZ_MASZYNA_DIR`).

## Different from MaSzyna on purpose

- "None" is an `Option`, where the C++ has a negative number: there a text of the track, an area of the mode profile or a stop
  before a crossing whose place falls at a negative place of the odometer was taken for none.
- The speed profile leaves out places behind the start of the odometer or not a number; a braking curve has at most 4000 points;
  1000 things of the track of each kind are kept.
- A key of the definition which isn't a number keeps the default and gives a `ConfigFault`; the C++ made it 0. Text after a number
  is left out as there, with a fault.
- `restore` takes no state with a cab other than -1, 0 and 1.
- The braking curves aren't saved, they are made again of the rest of the state.

## Missing

Of the line, not of the train:

- what a balise group or the radio block centre tells: `vehicle/etcstrackside.{h,cpp}`, `vehicle/etcsroute.{h,cpp}`,
  `world/EtcsBalise.{h,cpp}`, `world/TrackPoint.{h,cpp}`, `world/TrackPointDefinition.{h,cpp}`. The caller makes the `EtcsMessage`
- signals and interlocking: all of `signalling/` but the speed in force and the restrictions of `indication.h` and
  `signallingsystem.cpp`

Of the vehicle, the driver or the sound:

- the place of the antenna along the track, the points it runs over and the messages of the radio block centre each 2 s:
  `vehicle/dynamic/movement.cpp`
- the brake handle, the venting of the pipe, the traction and the pantographs which follow the outputs
- the computer driver acknowledging and minding the alarms: `vehicle/ai/situation.cpp`, `vehicle/ai/speedtable.cpp`
- the key `EmergencyBrakeWarningSignal`, which is of the horn

MaSzyna has no systems but SHP and the ETCS (no LZB, PZB, EVM and the like), so there are none here.
