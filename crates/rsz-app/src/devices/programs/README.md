# The door for other programs

A dispatcher's program, a panel of one's own or a tool reads the state of the game and gives commands. It takes the place of the window
messages (`multiplayer`, `input/messaging.cpp`) and of ZeroMQ (`WITH_ZMQ`, `input/zmq_input.cpp`) of MaSzyna.

- **Shut until the player opens it**: Pause, Devices, Other programs; or in `keys.toml`:

  ```toml
  [programs]
  enabled = true
  port = 40755
  ```
- **This computer only.** It listens on `127.0.0.1` and nowhere else.
- **A word to get in.** The game writes one nobody guesses to `programs-token.txt` in the folder of the settings, beside `keys.toml`. A
  player may write another one there of 16 letters or more. The page of the devices shows where the file is.
- **The rights of the player**, no more: a command for the cab needs the player to sit in it, and what a session forbids them is forbidden
  here. A switch, an event, an order, the clock and the weather go by the right alone, not by what the player's person can reach.
- When a program goes, what it held is let go.

## Lines

An object of JSON to a line, in UTF-8, over TCP; or the same objects as text messages of a WebSocket, on the same port. A line has at most
64 KiB. Eight programs may be there at a time.

Every question has `do`, and may have an `id`, a number or a short text, which comes back with the answer. An answer has `"ok": true`, or
`"ok": false` with a word in `error` and a sentence in `text`. Unknown fields are refused, so a slip of the pen isn't passed over.

```text
> {"id": 1, "do": "hello", "token": "…", "name": "My panel"}
< {"id": 1, "ok": true, "game": "RuSzyna", "version": "0.1.0", "protocol": 1}
> {"id": 2, "do": "command", "name": "batterytoggle"}
< {"id": 2, "ok": true}
> {"id": 3, "do": "watch", "what": ["drive", "events"], "every": 0.1}
< {"id": 3, "ok": true}
< {"tell": "drive", "drive": {"velocity": 0.0, "pipe_pressure": 5.0, …}}
< {"tell": "events", "events": {"name": "te_a_wyjazd1", "by": null}}
```

`hello` has to be the first line, within ten seconds. After a wrong word the connection is over. A program which doesn't read what it is
told is shown out.

| `do` | with | what |
| --- | --- | --- |
| `hello` | `token`, `name` | comes in; the player reads the name |
| `ping` | | nothing, to see whether somebody is there |
| `commands` | | all commands with `name`, `takes_value` and what they are called in `en` and `pl` |
| `get` | `what` | reads a topic once |
| `watch` | `what`: a list, `every`: seconds, 0.2 if left out | tells of these topics from now on and of no others; an empty list ends it |
| `vehicle` | `name` | everything about a vehicle; `*` is the one the player drives |
| `track`, `section` | `name` | whether it is `taken` |
| `cell` | `name` | the `text` and the two `values` of a memory cell |
| `command` | `name`, `phase`, `value` | a command for the cab. `phase` is `click` (if left out), `press` or `release`. A command which `takes_value` needs `value`: a position from 0, or 0 to 1 |
| `power` | `share` | a lever which gives the power as a share, 0 to 1, for vehicles without positions |
| `event` | `name` | sets off an event of the scenery: that is how signals are set |
| `order` | `vehicle`, `text`, `values`: two numbers | an order for a driver of the computer, in the words of the sceneries, such as `SetVelocity` |
| `switch` | `track`, `path`: 0 or 1 | throws a switch |
| `mend` | `track` | mends a switch which was run through |
| `time` | `seconds` since midnight | sets the clock; the date stays |
| `weather` | `text` | a METAR report, or entries of a weather section |
| `pause` | `on` | lets the time stand or go. The player ends it by opening and closing the menu |
| `speed` | `value` | how fast the time goes, 1 to 60 |
| `radio_stop` | | the radio-stop from the vehicle the player drives |
| `faults` | `vehicle`, `faults`: a list | breaks the equipment of the whole train, and mends what isn't in the list: `differential_relay`, `control`, `converter`, `compressor`, `camshaft`, `emergency_brake` |

| topic | what | when watched |
| --- | --- | --- |
| `scenery` | the `file` and the version of the `game` | every so often |
| `clock` | `date`, `time`, `seconds` since midnight, `since_start`, `paused`, `speed` | every so often |
| `drive` | the cab of the player: lamps, gauges, levers; `null` without one | every so often |
| `trains` | vehicles with a driver: train, place, speed, limit, track, sections, orders, next station | every so often |
| `vehicles` | all: name, place, speed | every so often |
| `tracks`, `sections` | name, `taken` | all at first, then those which changed |
| `switches` | name, `path`, `moving`, `run_through`, `taken` | all at first, then those which changed |
| `signals` | name, place, `aspect`, `speed`, its memory cell, the `events` which set it | all at first, then those which changed |
| `events` | read: all names. Watched: `name` of one which runs, and the vehicle it is `by` | at once |
| `messages` | words of the scenery to the player | at once |

The names of vehicles, tracks and events come in small letters, as the simulation has them; in a question any letters do. Aspects are `stop`, `stop_then_go`, `go`, `go_to_stop`, `shunting`, `shunting_stop`, `crossing` and `unknown`. Speeds are in km/h, pressures in bar,
places in metres, east being `-x` and north `+z`. The map which knows the signals is made when somebody asks for it first; in a large scenery
the answer takes a second then.

Words in `error`: `who_are_you`, `known_already`, `not_understood`, `too_long`, `too_much`, `not_ready` (still loading), `no_such_thing`,
`impossible`, `not_for_a_cab`, and those of the game when it refuses something: `no_cab`, `not_allowed`, `occupied`, `damaged`, `nothing_to_do`, …

## Instead of the window messages

| message to the game | here | message from the game | here |
| --- | --- | --- | --- |
| 0 version | `hello` | 0 | its answer |
| 1 scenery | `get scenery` | 1 | its answer |
| 2 event | `event`; of any kind, not only of those which set off others | 2 event ran | `watch events` |
| 3 order for a driver | `order` | | |
| 4 is a track free | `track` | 4 free | its answer, also when it is taken |
| 5 time and pause | `time`, `pause` | 5 time and pause | `watch clock` |
| 6 a vehicle | `vehicle` | 7 its numbers | its answer |
| 6 without a name | `get trains` | 6 names of drivers' vehicles | its answer |
| 8 all taken tracks | `get tracks`, `watch tracks` | 8 | with those which are free again |
| 9 all taken sections | `get sections`, `watch sections` | 9, 10, 11 | with those which are free again |
| 10 one section | `section` | 10 free, 11 taken | its answer |
| 11 | did nothing | | |
| 12 vehicles with drivers | `get trains`, `watch trains` | 12, at most 31 of them | its answer, all of them |
| 13 faults | `faults` | 13 | `vehicle` has `faults` |

## Instead of ZeroMQ

| there | here |
| --- | --- |
| `REG_SOPI` with an interval and names | `watch` with `drive` and `every`. All values come, by the same names: `shp`, `alerter`, `velocity`, `hv_current_1`, `time_minute_of_month`, … |
| `SOPI_DATA`, numbers as `float` | `{"tell": "drive", …}`, lamps as `true` and `false` |
| `REG_SIPO name/v`, then `SIPO_DATA` | `command` with `value` |
| `name/i`, an impulse | `command` with `press`, then with `release` |
| `one/other`, a switch | `command one`, or `command other` |
| `UNCF_SIPO` | not needed: every line says what it is about |

An example in Python without any library is [`tools/programs/panel.py`](../../../../../tools/programs/panel.py).
