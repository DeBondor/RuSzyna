# Lua in sceneries

A scenery can say in Lua what its events, memory cells and launchers say, and more. This document describes every function a
script has, each with an example. All the examples are run by a test (`crates/rsz-sim/tests/scenery_lua.rs`), which compares what
they print with the comments beginning with `-->`.

```text
lua station.lua
```

in the `.scn` runs `scenery/station.lua` once, before the first step of the simulation. The functions and variables it leaves
behind live as long as the scenery. Several files run in the order of their lines and share their global variables.

## Rules

- **Objects.** An object of the simulation is a *handle*, which the `find` functions and the launchers give. Two handles of one
  object are equal. Everywhere but in `eu07.events` the name of an object does as well as its handle: `eu07.cell.get("cell1")`.
  Names aren't case-sensitive.
- **When the script runs** all of the scenery is there, its vehicles too. MaSzyna runs it where the `lua` line stands and finds
  only what stands above. A script for both looks for things in a function which runs later, by a launcher or by an event
  `onstart`.
- **Errors.** An object which isn't there, or isn't there any more, is an error of the script, never a crash: `pcall` catches it,
  `eu07.exists` asks before. An error nobody catches stops the function it happened in and is written to the log; the other
  functions of the script go on.
- **Time** is that of the simulation, also in `os.time`, `os.date` and `os.clock`. It stands still in a pause.
- **Chance.** `eu07.random` and `math.random` repeat with the session: the same drive gives the same numbers on every machine.
- **Budget.** The functions of all scripts have 5 million instructions or 0.1 s of a step together; what is left over waits for
  the next step. A single run which takes more than 20 million instructions or 2 s is stopped. Lua 5.1, without `io`, `require`,
  `load` and `debug`; `crates/rsz-script/README.md` has all limits.
- **A saved drive** has the scripts in it: their variables, the events and the launchers they made, the parts they move.
- **In a session** only the leading machine runs scripts. The others see what the scripts do, as they see what events do.
- **Units.** Positions are metres in the world of the scenery, `y` up. Speeds are km/h.

## The station of the examples

Two pieces of track of 500 m along `z` and a set of points: `track1`, `track2`, `points1`. The first two are the isolated circuits
`circuit1` and `circuit2`. There are the memory cells `cell1` (`SetVelocity 40 0`) and `cell2`, the models `signal1` (its first
lamp lit) and `gate1`, the sound `bell1`, the power source `station1` with the wire `wire1`, a disconnector `switch1`, and the
events `lamp_green` and `gate_opens`. A locomotive `ENGINE` with a driver and a wagon `WAGON` with 20 t of coal roll at 20 km/h
along `track1`, 10 m before its end. The files are in `crates/rsz-sim/tests/fixtures/script/`.

An example which needs more of the scenery says so above it, in a block of its own.

## Events by their names

The scenery's events and those of scripts have the same names and can set each other off.

### `eu07.events.event_create(name, delay, random_delay, handler)`

Makes an event, whose function gets the event and the vehicle which set it off, or `nil`. It gives the handle. The delay is in
seconds, to which up to `random_delay` seconds are added. An event named `onstart` runs when the simulation starts. Like every
event it does nothing until something sets it off.

```lua
eu07.events.event_create("onstart", 0, 0, function(event, vehicle)
	print(eu07.name(event), vehicle) --> onstart nil
end)
```

The scenery sets it off by its name, wherever a name of an event stands: in a `multiple`, in a launcher, at a track, or by a name
the simulation looks for, as `circuit2:busy`, `track1:event2` or `gate1.arm:done`.

```scenery
event morning multiple 0 none lamp_green ring_twice endevent
node -1 0 here eventlauncher 0 0 0 -1 none 1000 morning end
```

```lua
eu07.events.event_create("ring_twice", 0, 0, function()
	print("the scenery called")
end)
--> the scenery called
```

```lua
eu07.events.event_create("circuit2:busy", 0, 0, function(_, vehicle)
	print("a train comes") --> a train comes
end)
eu07.events.event_create("track1:event2", 0, 0, function(_, vehicle)
	print(eu07.name(vehicle)) --> engine
end)
```

### `eu07.events.event_find(name)`

An event by its name, of the scenery or of a script. One which isn't there is `nil`, and an error in the log.

```lua
print(eu07.events.event_find("lamp_green") ~= nil) --> true
print(eu07.events.event_find("nothing")) --> nil
--> error: missing event: nothing
```

### `eu07.events.event_exists(name)`

Whether there is an event of this name.

```lua
print(eu07.events.event_exists("lamp_green")) --> true
```

### `eu07.events.event_getname(event)`

Its name.

```lua
print(eu07.events.event_getname(eu07.events.event_find("LAMP_GREEN"))) --> lamp_green
```

### `eu07.events.event_dispatch(event, vehicle, delay)`

Sets an event off, for a vehicle or for `nil`, after so many seconds more than its own delay. Both may be left out.

```lua
local event = eu07.events.event_find("lamp_green")
eu07.events.event_dispatch(event, nil, 1)
eu07.launch.after(2, function()
	print(unpack(eu07.model.lights("signal1"), 1, 3)) --> 0 1 0
end)
```

### `eu07.events.event_dispatch_n(name, vehicle, delay)`

The same by the name.

```lua
eu07.events.event_dispatch_n("gate_opens")
eu07.launch.after(1, function()
	print(eu07.model.part("gate1", "arm").angle_y > 10) --> true
end)
```

## Launchers

What a launcher of the scenery does, and what only events of tracks and circuits could. Each calls a function of the script with
itself and the vehicle it happened by, if there is one, and stays until it is stopped or the drive ends; `eu07.launch.after` goes
once. What is so already when the launcher is made doesn't count: `enter` is called for the next vehicle.

### `eu07.launch.add(description, handler)`

A launcher as in the scenery. The table has a place, `x`, `y`, `z` and `radius` in metres, in which somebody has to be, or none;
and what sets it off: `key`, a character (a capital one with shift), `radio`, a call by radio, 1 or 3, `once`, `every` so many
seconds, or `hour` and `minute`. With `cell` it goes off only while that memory cell has this `text`, `value1` and `value2`, as
far as they are given. At a place it is a player who has to be there, and with `by_train = true` the train a player drives.

```lua
eu07.launch.add({ every = 1, cell = "cell2", text = "ready", value1 = 2 }, function(launcher)
	print("ready") --> ready
	eu07.launch.stop(launcher)
end)
eu07.launch.after(2, function()
	eu07.cell.set("cell2", { text = "ready", value1 = 2 })
end)
eu07.launch.add({ x = 0, y = 0, z = 495, radius = 200, key = "k" }, function()
	print("somebody near the gate pressed K")
end)
```

### `eu07.launch.at(hour, minute, handler)`

Every day at this time.

```lua
eu07.launch.at(10, 0, function()
	print("ten o'clock") --> ten o'clock
end)
```

### `eu07.launch.every(seconds, handler)`

Again and again.

```lua
local times = 0
eu07.launch.every(1, function(launcher)
	times = times + 1
	print("tick", times)
	if times == 2 then
		eu07.launch.stop(launcher)
	end
end)
--> tick 1
--> tick 2
```

### `eu07.launch.after(seconds, handler, vehicle)`

Once, after so many seconds. The vehicle may be left out; the function gets it.

```lua
eu07.launch.after(1.5, function(_, vehicle)
	print(eu07.name(vehicle)) --> wagon
end, "WAGON")
```

### `eu07.launch.enter(track, handler)`

A vehicle comes onto the track.

```lua
eu07.launch.enter("track2", function(_, vehicle)
	print(eu07.name(vehicle))
end)
--> engine
--> wagon
```

### `eu07.launch.leave(track, handler)`

A vehicle has left the track.

```lua
eu07.launch.leave("track1", function(_, vehicle)
	print(eu07.name(vehicle))
end)
--> engine
--> wagon
```

### `eu07.launch.taken(circuit, handler)`

The first axle comes onto an isolated circuit. The function gets the vehicle.

```lua
eu07.launch.taken("circuit2", function(_, vehicle)
	print("taken by", eu07.name(vehicle)) --> taken by engine
end)
```

### `eu07.launch.freed(circuit, handler)`

The last axle has left it.

```lua
eu07.launch.freed("circuit1", function()
	print("the line is clear") --> the line is clear
end)
```

### `eu07.launch.ran(event, handler)`

An event ran, of the scenery or of a script.

```lua
eu07.launch.ran("lamp_green", function()
	print("the lamp is green now") --> the lamp is green now
end)
eu07.events.event_dispatch_n("lamp_green")
```

### `eu07.launch.changed(cell, handler)`

A memory cell holds something else than in the step before.

```lua
eu07.launch.changed("cell1", function()
	print(eu07.cell.get("cell1").value1) --> 60
end)
eu07.launch.after(1, function()
	eu07.cell.set("cell1", { value1 = 60 })
end)
```

### `eu07.launch.clicked(model, handler)`

A player points at the model and clicks.

```lua
eu07.launch.clicked("gate1", function()
	eu07.events.event_dispatch_n("gate_opens")
end)
```

### `eu07.launch.stop(launcher)`

Ends a launcher. One which has ended already is an error; `eu07.exists` tells.

```lua
local launcher = eu07.launch.every(1, function()
	print("never")
end)
eu07.launch.stop(launcher)
print(eu07.exists(launcher)) --> false
print(pcall(eu07.launch.stop, launcher) == false) --> true
```

## Any object

### `eu07.exists(object)`

Whether the object of a handle is still there.

```lua
local cell = eu07.cell.find("cell1")
print(eu07.exists(cell)) --> true
```

### `eu07.name(object)`

Its name, or `nil` if it has none.

```lua
print(eu07.name(eu07.track.find("TRACK1"))) --> track1
```

### `eu07.position(object)`

Where it is: `x`, `y` and `z`, of a track its middle. Events, circuits and power sources are nowhere: `nil`.

```lua
print(eu07.position(eu07.model.find("signal1"))) --> 3 0 480
print(eu07.position(eu07.events.event_find("lamp_green"))) --> nil
```

## Memory cells

### `eu07.cell.find(name)`

A memory cell, or `nil`.

```lua
print(eu07.cell.find("cell1") ~= nil, eu07.cell.find("nothing")) --> true nil
```

### `eu07.cell.get(cell)`

What it holds: a table with `text`, `value1` and `value2`.

```lua
local held = eu07.cell.get("cell1")
print(held.text, held.value1, held.value2) --> SetVelocity 40 0
```

### `eu07.cell.set(cell, values)`

Writes it, as `updatevalues`. What isn't in the table stays.

```lua
eu07.cell.set("cell1", { value1 = 20 })
local held = eu07.cell.get("cell1")
print(held.text, held.value1) --> SetVelocity 20
```

### `eu07.cell.add(cell, values)`

Adds to its numbers and puts the text at the end of its text, as `addvalues`.

```lua
eu07.cell.set("cell2", { text = "a", value1 = 1 })
eu07.cell.add("cell2", { text = "b", value1 = 2 })
local held = eu07.cell.get("cell2")
print(held.text, held.value1) --> ab 3
```

### `eu07.cell.copy(from, to, parts)`

Copies a cell into another one, as `copyvalues`: all of it, or the parts which are `true` in the table.

```lua
eu07.cell.copy("cell1", "cell2", { value1 = true })
local held = eu07.cell.get("cell2")
print(held.text, held.value1) --> none 40
```

### `eu07.cell.send(cell, vehicle)`

Gives what it holds to the driver of a vehicle as a command, as `getvalues`. Whether there was something to give.

```lua
eu07.launch.after(1, function()
	print(eu07.cell.send("cell1", "ENGINE")) --> true
end)
```

### `eu07.cell.log(cell)`

Writes it to the log, as `logvalues`.

```lua
eu07.cell.log("cell1")
--> Memcell cell1: [SetVelocity] [40.00] [0.00]
```

## Models

### `eu07.model.find(name)`

A model of the scenery, or `nil`.

```lua
print(eu07.model.find("signal1") ~= nil) --> true
```

### `eu07.model.lights(model)`

A list of the states of its eight lamps: 0 off, 1 on, 2 blinking, and the others of an event `lights`.

```lua
print(unpack(eu07.model.lights("signal1"))) --> 1 0 0 0 0 0 0 0
```

### `eu07.model.set_lights(model, states)`

Sets the lamps, as `lights`. Those left out of the list, or `nil` in it, stay.

```lua
eu07.model.set_lights("signal1", { 0, 1 })
print(unpack(eu07.model.lights("signal1"), 1, 3)) --> 0 1 0
```

### `eu07.model.skin(model, slot)`

Its replaceable texture of this number, 1 to 4, or `nil`.

```lua
print(eu07.model.skin("gate1", 1), eu07.model.skin("gate1", 2)) --> gate_red nil
```

### `eu07.model.set_skin(model, slot, texture)`

Gives it another texture, as `texture`.

```lua
eu07.model.set_skin("gate1", 1, "gate_green")
print(eu07.model.skin("gate1", 1)) --> gate_green
```

### `eu07.model.show(model, visible)`

Shows or hides it, as `visible`.

```lua
eu07.model.show("gate1", false)
print(eu07.model.is_shown("gate1")) --> false
```

### `eu07.model.is_shown(model)`

Whether it is shown.

```lua
print(eu07.model.is_shown("gate1")) --> true
```

### `eu07.model.turn(model, submodel, x, y, z, speed)`

Turns a part to these angles, at so many degrees a second, as `animation ... rotate`. Without a speed it is there at once. When it
has arrived, the event `<model>.<submodel>:done` is called.

```lua
eu07.events.event_create("gate1.arm:done", 0, 0, function()
	print("open", eu07.model.part("gate1", "arm").angle_y) --> open 90
end)
eu07.model.turn("gate1", "arm", 0, 90, 0, 60)
```

### `eu07.model.shift(model, submodel, x, y, z, speed)`

Shifts a part by so many metres, at so many metres a second, as `animation ... translate`.

```lua
eu07.model.shift("gate1", "lock", 0, 0.5, 0, 1)
eu07.launch.after(1, function()
	print(eu07.model.part("gate1", "lock").shift_y) --> 0.5
end)
```

### `eu07.model.part(model, submodel)`

How a part moved by an event or a script is now: a table with `angle_x`, `angle_y`, `angle_z`, `shift_x`, `shift_y`, `shift_z` and
`moving`.

```lua
eu07.model.turn("gate1", "arm", 0, 90, 0, 10)
eu07.launch.after(1, function()
	local part = eu07.model.part("gate1", "arm")
	print(part.moving, part.angle_y > 5 and part.angle_y < 15) --> true true
end)
```

### `eu07.model.play(model, clip, pace)`

Plays an animation of the model by its name, at this pace; 1 without one.

```lua
eu07.model.play("gate1", "opening", 0.5)
```

### `eu07.model.stop(model)`

Stops it.

```lua
eu07.model.play("gate1", "opening")
eu07.model.stop("gate1")
```

### `eu07.model.set_channel(model, channel, value)`

Sets a channel of its animation, a number the model turns into a movement.

```lua
eu07.model.set_channel("gate1", "height", 0.75)
print(eu07.model.channel("gate1", "height")) --> 0.75
```

### `eu07.model.channel(model, channel)`

What a channel was set to, or `nil`.

```lua
print(eu07.model.channel("gate1", "height")) --> nil
```

## Sounds

### `eu07.sound.find(name)`

A sound of the scenery, or `nil`.

```lua
print(eu07.sound.find("bell1") ~= nil) --> true
```

### `eu07.sound.play(sound)`

Plays it once.

```lua
eu07.sound.play("bell1")
```

### `eu07.sound.loop(sound)`

Plays it until it is stopped.

```lua
eu07.sound.loop("bell1")
eu07.launch.after(2, function()
	eu07.sound.stop("bell1")
end)
```

### `eu07.sound.stop(sound)`

Stops it.

```lua
eu07.sound.stop("bell1")
```

### `eu07.sound.radio(sound, channel)`

Plays it in the radios which listen to this channel.

```lua
eu07.sound.radio("bell1", 3)
```

## Tracks

### `eu07.track.find(name)`

A track, or `nil`.

```lua
print(eu07.track.find("track1") ~= nil) --> true
```

### `eu07.track.kind(track)`

What it is: `plain`, `switch`, `turntable` or `crossing`; and for what: `rail`, `road` or `water`.

```lua
print(eu07.track.kind("points1")) --> switch rail
```

### `eu07.track.is_free(track)`

Whether no vehicle stands on it.

```lua
print(eu07.track.is_free("track1"), eu07.track.is_free("points1")) --> false true
```

### `eu07.track.vehicles(track)`

A list of the vehicles on it.

```lua
for _, vehicle in ipairs(eu07.track.vehicles("track1")) do
	print(eu07.name(vehicle))
end
--> engine
--> wagon
```

### `eu07.track.length(track)`

Metres.

```lua
print(eu07.track.length("track1")) --> 500
```

### `eu07.track.limit(track)`

Its speed limit in km/h, or `nil` if it has none.

```lua
print(eu07.track.limit("track1"), eu07.track.limit("track2")) --> nil 60
```

### `eu07.track.set_limit(track, speed)`

Sets it, as `trackvel`; below 0 there is none, 0 stops the trains.

```lua
eu07.track.set_limit("track2", 30)
print(eu07.track.limit("track2")) --> 30
```

### `eu07.track.state(track)`

How a switch lies: 0 straight on, 1 to the branch, and whether it was run through from the wrong way.

```lua
print(eu07.track.state("points1")) --> 0 false
```

### `eu07.track.throw(track, state, speed, lag)`

Throws a switch, as `switch`. How fast it moves and how far one blade lags behind the other may be given.

```lua
eu07.track.throw("points1", 1)
print(eu07.track.state("points1")) --> 1 false
```

### `eu07.track.buckle(track, bend)`

Buckles the rails, as `trackbuckle`: `amplitude` and `length` in metres, `centre`, how far along the track, `side` `"left"` or
`"right"`. All but the first may be left out.

```lua
eu07.track.buckle("track2", { amplitude = 0.05, length = 20, centre = 250, side = "left" })
```

### `eu07.track.show(track, visible)`

Shows or hides it, as `visible`.

```lua
eu07.track.show("points1", true)
```

### `eu07.track.friction()`

How well the wheels hold on all tracks: 1 on dry ones.

```lua
print(eu07.track.friction()) --> 1
```

### `eu07.track.set_friction(friction)`

Sets it, as `friction`.

```lua
eu07.track.set_friction(0.5)
print(eu07.track.friction()) --> 0.5
```

## Isolated circuits

### `eu07.circuit.find(name)`

An isolated circuit, or `nil`.

```lua
print(eu07.circuit.find("circuit1") ~= nil) --> true
```

### `eu07.circuit.is_free(circuit)`

Whether no axle is on it.

```lua
print(eu07.circuit.is_free("circuit1"), eu07.circuit.is_free("circuit2")) --> false true
```

### `eu07.circuit.axles(circuit)`

How many axles are on it. As in the original each vehicle has two, its first and its last.

```lua
print(eu07.circuit.axles("circuit1")) --> 4
```

## The overhead line

### `eu07.line.find_source(name)`

A power source, or `nil`.

```lua
print(eu07.line.find_source("station1") ~= nil) --> true
```

### `eu07.line.find_wire(name)`

A span of wire, or `nil`.

```lua
print(eu07.line.find_wire("wire1") ~= nil) --> true
```

### `eu07.line.voltage(source)`

The nominal voltage of a source, the one it had when a vehicle last drew from it, 0 before that, both in volts, and whether its
breaker is open.

```lua
eu07.launch.after(1, function()
	print(eu07.line.voltage("station1")) --> 3300 0 false
end)
```

### `eu07.line.set_voltage(source, voltage)`

Sets the nominal voltage, as `voltage`; 0 switches it off.

```lua
eu07.line.set_voltage("station1", 0)
print((eu07.line.voltage("station1"))) --> 0
```

### `eu07.line.show(wire, visible)`

Shows or hides a wire, as `visible`.

```lua
eu07.line.show("wire1", false)
```

### `eu07.line.disconnector(name, state)`

Puts a disconnector of the overhead line made by types into the state `"closed"`, `"open"` or `"earthed"`, as `disconnector`.

```lua
eu07.line.disconnector("switch1", "open")
```

## Vehicles

### `eu07.vehicle.find(name)`

A vehicle, or `nil`.

```lua
print(eu07.vehicle.find("ENGINE") ~= nil, eu07.vehicle.find("nothing")) --> true nil
```

### `eu07.vehicle.all()`

A list of all vehicles.

```lua
print(#eu07.vehicle.all()) --> 2
```

### `eu07.vehicle.type(vehicle)`

The name of its type, that of its file.

```lua
print(eu07.vehicle.type("WAGON")) --> wagon
```

### `eu07.vehicle.length(vehicle)`

Metres, with the adapters on its couplers.

```lua
print(eu07.vehicle.length("ENGINE")) --> 14
```

### `eu07.vehicle.engine(vehicle)`

Its engine, as `EngineType` has it: `None`, `ElectricSeriesMotor`, `DieselEngine`, `SteamEngine`, `WheelsDriven`, `Dumb`,
`DieselElectric`, `ElectricInductionMotor` or `Main`.

```lua
print(eu07.vehicle.engine("ENGINE"), eu07.vehicle.engine("WAGON")) --> SteamEngine None
```

### `eu07.vehicle.speed(vehicle)`

km/h, whichever way it goes.

```lua
eu07.launch.after(0.1, function()
	local speed = eu07.vehicle.speed("ENGINE")
	print(speed > 15 and speed < 25) --> true
end)
```

### `eu07.vehicle.cabs(vehicle)`

Whether it has a front cab, whether it has a rear one, and in which somebody sits: 0 the front one, 1 the rear one, or `nil`.

```lua
eu07.launch.after(0.5, function()
	print(eu07.vehicle.cabs("ENGINE")) --> true true 0
	print(eu07.vehicle.cabs("WAGON")) --> false false nil
end)
```

### `eu07.vehicle.coupled(vehicle, end)`

What is coupled to its front, 0, or its rear, 1: the vehicle, which end of that one, and the couplings as the number the scenery
has. Nothing if there is nothing.

```lua
local other, its_end, couplings = eu07.vehicle.coupled("ENGINE", 1)
print(eu07.name(other), its_end, couplings) --> wagon 0 3
print((eu07.vehicle.coupled("ENGINE", 0))) --> nil
```

### `eu07.vehicle.train(vehicle)`

A list of all vehicles coupled with it, from the front.

```lua
for number, vehicle in ipairs(eu07.vehicle.train("WAGON")) do
	print(number, eu07.name(vehicle))
end
--> 1 engine
--> 2 wagon
```

### `eu07.vehicle.track(vehicle)`

The track its middle is on.

```lua
print(eu07.name(eu07.vehicle.track("ENGINE"))) --> track1
```

### `eu07.vehicle.load(vehicle)`

What it carries, or `nil`, how much of it and how much at most.

```lua
print(eu07.vehicle.load("WAGON")) --> coal 20 40
```

### `eu07.vehicle.power(vehicle)`

The power of its engines in kW; 0 of one without them.

```lua
print(eu07.vehicle.power("ENGINE"), eu07.vehicle.power("WAGON")) --> 800 0
```

### `eu07.vehicle.destination(vehicle)`

What its signs show: the station and the train.

```lua
local station, train = eu07.vehicle.destination("ENGINE")
print(station == "", train == "") --> true true
```

### `eu07.vehicle.direction(vehicle)`

1 if it stands with its front towards the end of its track, -1 if towards the start.

```lua
print(eu07.vehicle.direction("ENGINE")) --> 1
```

### `eu07.vehicle.driver(vehicle)`

The vehicle in which the driver sits who drives this one, or `nil`.

```lua
eu07.launch.after(0.5, function()
	print(eu07.name(eu07.vehicle.driver("WAGON"))) --> engine
end)
```

### `eu07.vehicle.has_player(vehicle)`

Whether a player drives it.

```lua
eu07.launch.after(0.5, function()
	print(eu07.vehicle.has_player("ENGINE")) --> false
end)
```

## Drivers

### `eu07.driver.order(vehicle, command, value1, value2, x, y, z)`

Gives the driver of a vehicle a command, as `putvalues`: `SetVelocity`, `ShuntVelocity`, `Change_direction`, `Timetable:<file>`,
`Emergency_brake`, `Radio_channel` and the others a memory cell can have. A computer driver weighs a speed against the signals and
the timetable. Where nobody drives the vehicle does what it can by itself. The place, that of the vehicle if it is left out, is
where the command holds from.

```lua
eu07.launch.after(0.5, function()
	eu07.driver.order("ENGINE", "Emergency_brake", 1)
end)
eu07.launch.after(20, function()
	print(eu07.vehicle.speed("ENGINE") < 1) --> true
end)
```

### `eu07.driver.seat(vehicle, place)`

Puts a computer driver into the `"front"` or the `"rear"` cab of a vehicle nobody drives, or takes the one it has away with
`"none"`, as the command `Crew:` does. Where a player sits, or another driver already, nothing happens.

```lua
eu07.driver.seat("ENGINE", "none")
eu07.launch.after(0.5, function()
	eu07.driver.seat("ENGINE", "rear")
end)
eu07.launch.after(1, function()
	print(select(3, eu07.vehicle.cabs("ENGINE"))) --> 1
end)
```

### `eu07.driver.timetable(vehicle, text, speed, minutes)`

Gives the driver a timetable, the text of a timetable file. They start with this speed limit; 0, and none without one, waits for
the departure. All times are moved by so many minutes. `true`, or `nil` and what is wrong; then they keep the one they have.

```lua
local text = [[
 _______________________________________________________________________
[ Rodzaj i numer pociagu                         | 101                  ]
[________________________________________________|______________________]
[                                                | First                ]
[ Relacja pociagu                                | Second               ]
[________________________________________________|______________________]
[ Wymagany % masy hamujacej / max predkosc       | 65% / 80             ]
[________________________________________________|______________________]
[ Seria i obciazenie lokomotywy                  | ENGINE 80            ]
[________________________________________________|______________________]
[   0.4 |    80 | First                            1      | |      ]
[       |       | R1,H                             1  10.05 |      ]
[       |       |----------------------------------1--------|------]
[   3.4 |       | Second                           1  10.10 |      ]
[       |       | R1,H                             1      | |      ]
[_______|_______|__________________________________1________|______]
]]
eu07.launch.after(0.5, function()
	print(eu07.driver.timetable("ENGINE", text, 0, 2)) --> true
	print(eu07.driver.timetable("WAGON", text)) --> nil the vehicle has no driver
end)
eu07.launch.after(2, function()
	local train = eu07.driver.train("ENGINE")
	print(train.name, train.next_station) --> 101 First
end)
```

### `eu07.driver.train(vehicle)`

What a driver knows of their train, or `nil` in a vehicle without one: a table with its `name`, whether it is driven `by_player`,
how many `stations_left`, `next_station` and whether it `stops_next`, `station_after_next` and `stops_after_next`,
`brake_release`, how far off a vehicle in the way is, `obstacle`, or `nil`.

```lua
eu07.launch.after(0.5, function()
	local train = eu07.driver.train("ENGINE")
	print(train.by_player, train.stations_left, train.next_station) --> false 0 nil
	print(eu07.driver.train("WAGON")) --> nil
end)
```

### `eu07.driver.departure(vehicle)`

Seconds until the train leaves by its timetable; below 0 it is late. `nil` in a vehicle without a driver.

```lua
eu07.launch.after(0.5, function()
	print(eu07.driver.departure("ENGINE"), eu07.driver.departure("WAGON")) --> 0 nil
end)
```

## Weather and screen

### `eu07.weather.now()`

The weather: a table with its `kind`, `overcast` (0 to 2), `visibility` in metres, `temperature` in degrees Celsius, `rain` and
`snow`, how hard they fall, `snow_depth` in metres, `wind` in m/s and `wind_from` in degrees from the north, `season`, `is_day`
and `report`, the same as an airport tells it.

```lua
local now = eu07.weather.now()
print(now.is_day, now.wind_from >= 0 and now.wind_from < 360) --> true true
```

### `eu07.weather.set_overcast(overcast)`

0 a clear sky, 1 an overcast one, and on to 2 rain or snow.

```lua
eu07.weather.set_overcast(1)
eu07.launch.after(1, function()
	print(eu07.weather.now().overcast) --> 1
end)
```

### `eu07.weather.set_visibility(metres)`

10 to 25000 m.

```lua
eu07.weather.set_visibility(300)
eu07.launch.after(1, function()
	print(eu07.weather.now().visibility) --> 300
end)
```

### `eu07.weather.set(text, seconds)`

Another weather, which comes within so many seconds, by a report of an airport or by the entries of a `weather` section of a
scenery.

```lua
eu07.weather.set("temperature 5 precipitation rain 0.8")
eu07.launch.after(1, function()
	local now = eu07.weather.now()
	print(now.temperature, now.rain > 0) --> 5 true
end)
print(pcall(eu07.weather.set, "nonsense") == false) --> true
```

### `eu07.screen.message(text)`

A text on the screens of the players, as `message`.

```lua
eu07.screen.message("The line is closed.")
```

## Time and chance

### `eu07.clock.now()`

Seconds since the simulation began.

```lua
eu07.launch.after(2, function()
	print(eu07.clock.now() >= 2 and eu07.clock.now() < 2.1) --> true
end)
```

### `eu07.clock.time()`

The time of the day: hour, minute, second.

```lua
eu07.launch.after(2.5, function()
	print(eu07.clock.time()) --> 10 0 2
end)
```

### `eu07.clock.date()`

Year, month, day.

```lua
print(eu07.clock.date()) --> 2026 6 15
```

### `eu07.random(from, to)`

A number between the two, never the second one.

```lua
local number = eu07.random(5, 10)
print(number >= 5 and number < 10) --> true
```

## Files

### `eu07.read_file(name)`

The text of a file below the folder of the sceneries, or `nil` if there is none.

```lua
print(eu07.read_file("arrivals.txt"))
--> 1012
--> 1020
```

### `eu07.write_file(name, text)`

Writes a file into the folder the scenery has for its own data. That is outside of the game's folder, and nothing else is reached.

```lua
eu07.write_file("visits.txt", "7")
print(eu07.read_data_file("visits.txt")) --> 7
```

### `eu07.read_data_file(name)`

Reads one of them, or gives `nil`.

```lua
print(eu07.read_data_file("never_written.txt")) --> nil
```

## The functions of the original

`eu07.events` is what MaSzyna has. These functions take handles only, and do nothing for a `nil` vehicle. The newer ones above say
the same with names.

### `eu07.events.writelog(text)`

Writes to the log, as `print`.

```lua
eu07.events.writelog("all is well") --> all is well
```

### `eu07.events.writeerrorlog(text)`

Writes an error to the log.

```lua
eu07.events.writeerrorlog("all is lost") --> error: all is lost
```

### `eu07.events.random(from, to)`

As `eu07.random`.

```lua
print(eu07.events.random(2, 2)) --> 2
```

### `eu07.events.track_find(name)`

```lua
print(eu07.events.track_find("track1") == eu07.track.find("track1")) --> true
```

### `eu07.events.track_isoccupied(track)`

```lua
print(eu07.events.track_isoccupied(eu07.events.track_find("points1"))) --> false
```

### `eu07.events.track_isoccupied_n(name)`

```lua
print(eu07.events.track_isoccupied_n("points1")) --> false
```

### `eu07.events.isolated_find(name)`

```lua
print(eu07.events.isolated_find("circuit1") == eu07.circuit.find("circuit1")) --> true
```

### `eu07.events.isolated_isoccupied(circuit)`

```lua
print(eu07.events.isolated_isoccupied(eu07.events.isolated_find("circuit2"))) --> false
```

### `eu07.events.isolated_isoccupied_n(name)`

```lua
print(eu07.events.isolated_isoccupied_n("circuit2")) --> false
```

### `eu07.events.isolated_getlength(name)`

The length of all tracks of a circuit, metres.

```lua
print(eu07.events.isolated_getlength("circuit1")) --> 500
```

### `eu07.events.memcell_find(name)`

```lua
print(eu07.events.memcell_find("cell1") == eu07.cell.find("cell1")) --> true
```

### `eu07.events.memcell_read(cell)`

A table with `str`, `num1` and `num2`.

```lua
local held = eu07.events.memcell_read(eu07.events.memcell_find("cell1"))
print(held.str, held.num1, held.num2) --> SetVelocity 40 0
```

### `eu07.events.memcell_read_n(name)`

```lua
print(eu07.events.memcell_read_n("cell1").str) --> SetVelocity
```

### `eu07.events.memcell_update(cell, values)`

Writes all three; what isn't in the table becomes empty or 0.

```lua
local cell = eu07.events.memcell_find("cell1")
eu07.events.memcell_update(cell, { str = "SetVelocity", num1 = 60, num2 = 20 })
print(eu07.events.memcell_read(cell).num1) --> 60
```

### `eu07.events.memcell_update_n(name, values)`

```lua
eu07.events.memcell_update_n("cell2", { str = "free", num1 = 0, num2 = 0 })
print(eu07.events.memcell_read_n("cell2").str) --> free
```

### `eu07.events.model_settexture_n(name, slot, texture)`

```lua
eu07.events.model_settexture_n("gate1", 1, "gate_green")
print(eu07.model.skin("gate1", 1)) --> gate_green
```

### `eu07.events.spawn_trainset(text)`

Puts a train on a track: a `trainset` as the scenery has them.

```lua
eu07.events.spawn_trainset([[
trainset none track1 100 0
node -1 0 SECOND dynamic made none wagon 0 nobody 0 0 enddynamic
endtrainset]])
eu07.launch.after(1, function()
	print(eu07.name(eu07.vehicle.find("SECOND"))) --> second
end)
```

### `eu07.events.dynobj_getname(vehicle)`

```lua
print(eu07.events.dynobj_getname(eu07.vehicle.find("WAGON"))) --> wagon
```

### `eu07.events.train_getname(vehicle)`

The name of the train the driver of a vehicle has by the timetable.

```lua
print(eu07.events.train_getname(eu07.vehicle.find("ENGINE"))) --> none
```

### `eu07.events.dynobj_putvalues(vehicle, values)`

As `eu07.driver.order`, with a table.

```lua
eu07.launch.after(0.5, function()
	eu07.events.dynobj_putvalues(eu07.vehicle.find("ENGINE"), { str = "Emergency_brake", num1 = 1, num2 = 0 })
end)
eu07.launch.after(20, function()
	print(eu07.vehicle.speed("ENGINE") < 1) --> true
end)
```

### `eu07.events.dynobj_getnextisolated(vehicle, end)`

The next isolated circuit from the front, 0, or the rear, 1, of a vehicle on, along the tracks as the switches lie.

```lua
print(eu07.events.dynobj_getnextisolated(eu07.vehicle.find("ENGINE"), 0)) --> circuit2
```

### `eu07.events.dynobj_settimetable(vehicle, text, speed, minutes)`

As `eu07.driver.timetable`.

```lua
print(eu07.events.dynobj_settimetable(eu07.vehicle.find("WAGON"), "")) --> nil the vehicle has no driver
```

### `eu07.events.dynobj_getcabs(vehicle)`

As `eu07.vehicle.cabs`.

```lua
eu07.launch.after(0.5, function()
	print(eu07.events.dynobj_getcabs(eu07.vehicle.find("ENGINE"))) --> true true 0
end)
```

### `eu07.events.dynobj_getlength(vehicle)`

As `eu07.vehicle.length`.

```lua
print(eu07.events.dynobj_getlength(eu07.vehicle.find("WAGON"))) --> 12
```

### `eu07.events.dynobj_getenginetype(vehicle)`

As `eu07.vehicle.engine`.

```lua
print(eu07.events.dynobj_getenginetype(eu07.vehicle.find("ENGINE"))) --> SteamEngine
```

### `eu07.events.dynobj_getvelocity(vehicle)`

As `eu07.vehicle.speed`.

```lua
eu07.launch.after(0.5, function()
	print(eu07.events.dynobj_getvelocity(eu07.vehicle.find("ENGINE")) > 1) --> true
end)
```

### `eu07.events.dynobj_getcoupler(vehicle, end)`

As `eu07.vehicle.coupled`.

```lua
local other = eu07.events.dynobj_getcoupler(eu07.vehicle.find("ENGINE"), 1)
print(eu07.name(other)) --> wagon
```
