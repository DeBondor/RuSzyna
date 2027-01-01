# rsz-panels

Pure data models, fixed-capacity rolling graphs, interactive command dispatch and bilingual (English/Polish)
text tables for the debug, weather physics, vehicle, vehicle list and performance panels. No windowing,
rendering or graphics types live here: every page is returned as structured `Page` data (`Section`, `Row`,
`Value`, `State`, `Table`, `Graph`, `CommandItem`) for a UI crate (`rsz-app`) to draw.

Ported from MaSzyna:
- `application/driveruipanels.cpp` (debug pages: vehicle, engine, brakes, driver, couplers, power grid,
  event queue, scenario; OpenGL-specific renderer diagnostics omitted),
- `application/editoruipanels.cpp` (`memcells_panel`, embedded by the debug window),
- `widgets/weatherphysics.cpp` (all 13 switches, 27 numeric parameters, snow time scale, open-air railhead
  and snow/ice state, and per-vehicle weather state),
- `widgets/vehicleparams.cpp` (vehicle parameters, mini state indicators, and the actions repair, tend and
  shift),
- `widgets/vehiclelist.cpp` (driven-trains or all-vehicles list with timetable name, speed and status),
- `widgets/perfgraphs.cpp` (rolling timing graphs and summary statistics for frame/subsystem timers).

## How to use

```rust,no_run
use rsz_panels::{Context, Language, PageKind, Panels, translate};
# fn demo(sim: &mut rsz_sim::Simulation, me: rsz_core::PlayerId) {
let mut panels = Panels::new();
panels.set_open(PageKind::Vehicle, true);

let ctx = Context { player: Some(me), debug_mode: true, ..Context::default() };

// After each frame: no work while the page is closed.
panels.record_vehicle(sim, &ctx);

for page in panels.build_open(sim, &ctx) {
    let _title = translate(page.title_key, Language::English).unwrap_or(page.title_key);
    // Draw sections, rows, tables, graphs and controls. `Value::text` writes a value as the language does.
    // What the player changes: `item.command.with_number(0.5)`, then `panels.apply(sim, me, &ctx, &command)`.
}
# }
```

`rsz-app` has the window for it: `world/running/panels.rs` makes the pages, `screens/debug.rs` draws them.

## Who may change what

`PanelCommand::right` says which right of `rsz-sim` a command needs, the one the same thing needs from the map, from the panel of a vehicle
or from the weather. `Panels::apply` refuses without it, and `Panels::build` shows the control as one which can't be used.

| command | right |
| --- | --- |
| repair, tend, shift, back to the start | `Spawn` |
| radio-stop, writing into a memory cell | `Events` |
| model and parameters of the couplers, damage by crashes, physics of the weather | `Instruct`, which only who leads has |
| fog, temperature, clouds, pace of the snow, rails | `Weather` |
| day and time | `Time` |
| search, filters, selection, graphs | none |

A guest of a session changes nothing of the world from here, whatever their role. The world is given by the trait `Hands`: a game with a
session gives its own, so that the actions go the way of all others (`Action`, `Rules`) and the other machines hear of them.

## Pages

- `PageKind::Vehicle`: actions, identity, mass and load, the 18 letters of the devices, transfers, controllers, motion, energy, mini
  indicators, graphs of the lateral acceleration and its jerk.
- `PageKind::Engine`: induction motors (`EIMC`/`EIMS`), generator set, diesel engine, hydraulic transmission.
- `PageKind::Brakes`: controls, cylinders, pipes, tanks, pressures along the train, blending, the brakes in the weather.
- `PageKind::Driver`: orders, distances, velocities, accelerations, braking, flags and the scan table of the driver of the program.
- `PageKind::Couplers`: the nearest coupler, its model and its parameters.
- `PageKind::Power`: power sources with their fuses, feeders and breakers of the new DC supply, transfers of the vehicle.
- `PageKind::Events`: the queue, by name and by the vehicle an event runs for. Ignored events are left out, as in the original.
- `PageKind::Cells`: memory cells with their tracks, and an editor.
- `PageKind::WeatherPhysics`, `Scenario`, `VehicleList`, `Performance`.

A vehicle another machine moves is known here only by what is seen of it. Its pages show what that machine told
(`Simulation::look_at`, `inspect`), and say so where nothing can be known, in place of zeros.

## Missing

- **Rails in the open air**: `rsz_weather::Command` has none for `World::railhead`, so the four values are shown and can't be changed
  (`CommandOutcome::Unsupported`).
- **Cumulative contact breaks of a pantograph**: `WorldVehicle` doesn't count them.
- **OpenGL figures of the renderer** of the original, which ours doesn't have.
- The fog goes to 25 000 m, as far as `rsz-weather` takes it; the slide of the original goes to 50 000 m.
