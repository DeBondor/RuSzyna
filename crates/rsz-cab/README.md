# rsz-cab

The driver's cab: what the controls of a `.mmd` do when somebody works them, how they and the needles then stand, which lamps are
lit, what is heard, and what the screens are told. It is `TTrain` of the original. It draws nothing, plays nothing and reads no
devices.

```text
 commands of rsz-input ──► Cab::receive ──► VehicleCommands of rsz-physics ──► the vehicles of the Fleet
                             Cab::update ◄── their state ──────────────────────────┘
                                  │
      poses, lamps, light ◄───────┼───────► sounds, the state for the screens, orders for the network, requests to the world
```

## Use

```
use std::sync::Arc;
use rsz_cab::guide::Goal;
use rsz_cab::{Cab, CabInput, CabKit, CabParts, CabSettings, Crew, Surroundings};
use rsz_input::{Command, Phase};
use rsz_physics::rig::Rig;
use rsz_vehicle_def::mmd::Mmd;

let mut rig = Rig::new();
let vehicle = rig.wagon("the vehicle");
let mmd = Mmd::default();

// once for each kind of vehicle: its cabs, with the submodels of their models (`CabParts::of_vehicle`)
let kit = CabKit::new(&mmd, |_place, _cab| CabParts::everything());
// somebody sits down
let settings = CabSettings::default();
let mut cab = Cab::enter(&mut rig.fleet, vehicle, Arc::clone(&kit), Crew::Person, settings).unwrap();

// a key, a click (`Cab::clicked` gives its command) or a lever of a desk
cab.receive(&CabInput::new(Command::BatteryToggle, Phase::Press), &mut rig.fleet);
cab.receive(&CabInput::new(Command::BatteryToggle, Phase::Release), &mut rig.fleet);

// once a frame, before the physics
cab.update(&mut rig.fleet, &Surroundings::default(), 0.016);

for pose in cab.poses() { /* turn or slide the submodel, show or hide it */ }
for cue in cab.noise_mut().take_cues() { /* `Cab::sound(cue.source)` tells which sound and where */ }
for order in cab.take_orders() { /* done already; another computer does the same */ }
for request in cab.take_requests() { /* `rsz_cab::carry_out`, and the rest by the game */ }
for screen in cab.screens_mut().iter_mut().filter(|screen| screen.is_due()) { screen.draw(); }

// for a newcomer: the next thing to do, the control which does it, and what stands in its way
let advice = cab.advise(Goal::Moving, &mut rig.fleet).unwrap();
println!("{}", advice.step.text(rsz_input::Language::English).description);
```

| of the cab | what |
| --- | --- |
| `Cab::enter`, `move_to`, `show`, `let_go` | sitting down, going to another vehicle, looking at another cab, letting go of everything |
| `take_over`, `give_away` | the train from the program to the person and back |
| `clicked`, `input_state`, `controls`, `place_of` | a submodel to its commands; where the levers are, for `rsz-input`; what there is, and where |
| `clamp_inside`, `is_inside` | how far the head can go |
| `poses`, `light`, `light_level`, `panel` | for the eye |
| `noise`, `sound` | for the ear. `noise().cues()` keeps the last of them for several who hear; a cab entered with `Crew::Listener` is only heard and never gives a command |
| `screens`, `screen_state` | for the scripts; `screen_state(..).values()` has the names of `docs/python_var_doc.md` |
| `desk_state` | the lamps and the needles of a real desk, for `rsz_input::Input::poll` |
| `driving_aid`, `meters`, `tachometer` | numbers for a panel beside the picture |
| `condition`, `obstacles`, `advise` | for a newcomer |
| `memory`, `from_memory` | all of it for a saved drive: levers, needles on their way, lamps, timers, dice. It goes on to the bit |

## Who does what

- The **commands** work on the vehicle the driver sits in, on the one with the motors, or on the one with the pantographs
  (`Units`), as each does in the original. In a multiple unit these are different vehicles.
- **Orders** are the `VehicleCommand`s a command became. They are done when `receive` returns. In multiplayer either the commands
  or the orders are sent: the orders are fewer to trust, for the host can check each of them against the vehicle.
- **Requests** are what the vehicles alone can't do: lamps of the whole train, couplings, the radio, the program taking over,
  going to another vehicle. `carry_out` does those `rsz_vehicle::world::VehicleWorld` can.
- A command without a control in the cab does nothing where that is so in the original (a horn without its lever, a light without
  its switch), and works where it does there (the battery, the reverser, the brakes).

- The **driver** of the vehicle (`VehicleState::driver`) is set by whoever puts people into the world, not here. Without one the physics
  doesn't work out the demand of a joint controller, and a modern unit gets no power.

## The assistant

`Cab::advise` looks at the vehicle, not at what was done before, so it can be asked at any moment, and leaves nothing out if
something fails: a relay which drops sends the driver back to the step which resets it. The steps are in the order the driver of the
program works through, with the conditions of his hints. `Advice::act` says what the hands do: a press, a hold as long as the advice
stays the same, or nothing. `Advice::control` is the control to be shown, none where the cab has no control for it and the key
works all the same. `Cab::obstacles` says why one control does nothing.

A steam locomotive with the figures of its engine has steps of its own: with the fireman at work the driver waits for steam, opens
the cylinder cocks, puts the screw all the way out, opens the regulator, and on the way shuts the cocks and shortens the cut-off.
Alone they are led through the water, the coal, the dampers and the blower first.

All texts are in English and in Polish, by keys: `cab.control.*`, `cab.lamp.*`, `cab.step.*`, `cab.obstacle.*`, `cab.condition.*`.
`guide::all_texts` gives all but the last, which have numbers in them.

## Different from the original, on purpose

- A front cab is read with the controls of the rear one after its own. Where those have no submodels, the original loses the
  controls it had; here they stay.
- The state is written by commands only, so the switches of the original which it wrote into the vehicle directly are orders too.
- The releaser works in a steam locomotive with the figures of its engine too: an FV4a unlocks a brake pipe under 2.75 bar only by it.
- A clicked needle is known, so that it can be explained. It gives no command.
- `Cab::let_go` lets go of buttons, too, not only of what goes on by itself: a window which loses the keyboard doesn't leave the
  horn on.

- The ignition key goes back when it is let go. In the original it stays turned after `linebreakerclose`, and starts the engine again
  once that is stopped.
- The ignition key and the switch of the automatic sanding can be clicked.

## Missing

- **The broadcast receiver** (L12) is on, tuned and loud, but no station is played from here.
- **The assistant** leads to a moving train. It doesn't drive on, doesn't stop, doesn't couple, and can't release the brakes of the other
  vehicles: it says so. It leaves out the ETCS mission start and the generator set of a dual-mode vehicle.
- The steps for road vehicles are none of their own.

## The real thing

On an installation with 1125 vehicles with a cab (3326 cabs, 51124 controls and needles, 2312 screens) every cab is built and lives for a
moment without a fault. Led by the assistant alone, an electric locomotive (`303e`) moves 22 s after the battery, a three-car unit
(`6baiii_led`, `6bsiii`, `6bbiii_led`) after 102 s and a diesel shunter (`6da`) after 39 s. Of one vehicle with motors from each of 69
folders, put alone under the wire, 54 get moving. The rest are cars which need the others of their unit, a crane, a steam engine, and an
old definition with its pressures in MPa.

## Tests

`cargo test -p rsz-cab` works on the locomotive of `content/testowo`, which is also brought from cold to moving by somebody who only
does what the assistant says. With `RSZ_MASZYNA_DIR` set, `-- --ignored` builds every cab of an installation
(`tests/installation.rs`) and does the same with an electric locomotive, a multiple unit and a diesel shunter (`tests/driving.rs`).
