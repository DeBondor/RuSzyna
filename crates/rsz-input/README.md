# rsz-input

Turns the keyboard, the mouse, gamepads, joysticks and home-built desks into what the player wants to do. A part of
RuSzyna, ported from the input of [MaSzyna](https://github.com/MaSzyna-EU07/maszyna) (MPL-2.0).

- All 477 commands of MaSzyna with their names, and actions for a player with a body: walking, talking, chat, map. Each has a
  name and a description in Polish and English.
- Two contexts, at the controls and on foot. The same key may do something else in each; `InputConfig::overlaps()` lists where
  it does. Keys which collide within a context are listed by `KeyMap::conflicts()`.
- The default keys of MaSzyna, with modifiers. The player's `eu07_input-keyboard.ini`, `-mouse.ini`, `-gamepad.ini`,
  `-uart.ini` and the desk settings of `eu07.ini` can be taken over.
- Settings in TOML; the file holds only what differs from the defaults. `src/config.rs` shows an example. A fault in it is
  reported with its line and the rest still counts.
- The mouse on the controls of a cab: clicking, holding, dragging handles. Without the cursor all of it is for the control in the middle of
  the picture, also for somebody who stands in the cab (`Input::set_at_hand`).
- Gamepads by `gilrs`: dead zones, curves, calibration, buttons which change what the sticks do.
- Desks on a serial port with the protocol of MaSzyna, and desks with a PoKeys55 card on USB: lamps and needles out, train brake,
  independent brake and controller in. `card_link.rs` has the thread, `pokeys.rs` the talk, `usb_card.rs` the real device.
- The lamps of Caps Lock and Scroll Lock as those of the cab (`feedbackmode` 1 and 2): `LockLamps` says how they should be.
- The wheel over a control of the cab works that control (`Input::scroll_on`): more, on or up away from the player. Beside the controls it
  is the master controller, as in MaSzyna.
- `IniFile` reads a file of the player with those it takes in by `include`, with parameters; `IniFile::trace` tells of a warning in which
  file it is.
- "Press a key to bind" for the launcher: `KeyCapture`, `PadCapture`, `CalibrationRecorder`, and `KeyMapper`, the whole window
  for changing keys without its picture: the list, the clashes, the question when a key is taken.
- Named layouts to choose from at the first start: `KeyLayout::ALL`. `Laptop` does without a number pad and has no key twice.
- Changing files without losing what the player wrote in them: `InputConfig::update_toml` for the settings, `KeyboardFile` for
  `eu07_input-keyboard.ini`. The latter also takes keys from RuSzyna to MaSzyna.
- Head tracking from OpenTrack ("UDP over network", port 4242) or a joystick, with smoothing, a dead zone, limits and a middle
  to set. When the packets stop the view goes back to the middle and returns without a jump. Hears this computer only, unless
  `from_network` is set.
- Motion platforms with the packet of MaSzyna, by UDP or TCP, sent from a thread of its own. Off until the player switches it on
  and types an address.

## Use

```rust
let (config, warnings) = InputConfig::from_toml(&text);
let mut input = Input::new(config);
let mut pads = GilrsPads::new()?;
input.connect_desk(Box::new(SerialPorts));

// for every event of the window
if let Some(key) = Key::from_code(&format!("{:?}", winit_key_code)) {
    input.key(key, pressed);
}
input.mouse_moved(dx, dy);

// for every picture
while let Some(request) = input.take_pick_request() {
    input.picked(request, control_under_cursor(), &cab);
}
for event in input.poll(tick, &pads.pads(), &cab, desk_state) {
    // event.action, event.phase, event.value
}
```

Beside that, for each picture:

```rust
let mut head = HeadTracking::new(config.head.clone());
let pose = head.poll(real_dt, &pads.pads());
// camera.position += camera.axes * pose.offset; view = pose.rotation().inverse() * view

if config.motion.enabled {
    let mut platform = MotionPlatform::start(config.motion.clone())?;   // once
    platform.update(tick, vehicle.as_ref());                            // a MotionState
}
```

In the launcher:

```rust
config.set_layout(KeyLayout::Laptop);
let mut mapper = KeyMapper::new(config);
mapper.start(Context::Driving, Command::BatteryToggle, KeyChange::Replace)?;
if let Some(Mapped::Taken { chord, holders }) = mapper.key(key, pressed) {
    mapper.answer(Answer::Take);            // or Share, or Leave
}
let text = mapper.config().update_toml(&old_text)?;
```

The application hides the cursor and holds it in place while `is_cursor_grabbed()`, calls `set_context()` when the player sits
down or stands up, `set_suspended()` while a menu or the chat is open, and `focus_lost()` when the window loses the focus.
Whoever runs the simulation passes the commands of each player through a `ContinuousCommands`, which keeps brakes moving
between the press and the release of a key.

## Different from MaSzyna on purpose

- A key keeps its action from press to release. There, letting Shift go before the key can leave a brake moving.
- A gamepad axis ends its command when the mode changes or the pad is unplugged, and a lever acts only when it moves.
- Dragging a handle past its end and back moves it at once. The dynamic brake can be dragged.
- `alarmchainoff` switches the alarm chain off; there it switches it on.
- Brake levers of a desk beyond their range count as its end. Pins above 127 are refused.
- A needle of a PoKeys55 card beyond its end stays there; in MaSzyna it begins anew. The card is asked again every second when it is
  lost, and the game isn't paused for it. Its independent brake lever works any kind of handle, not `FD1` alone.
- The lamps of the keyboard are left alone unless the player wants them; MaSzyna uses them without being asked.

- The first two packets for a motion platform have no accelerations from positions. There the vehicle seems to come from the
  origin of the world, which throws the seat about. Packets with a NaN aren't sent. A lost connection is tried again.
- A motion platform taken over from `eu07.ini` stays off until the player confirms its address.

## Keys MaSzyna has none for

The 28 commands of a steam locomotive (`steamblowerincrease` and the others after `radiatorfantoggle`) are RuSzyna's own. Eight of them
have keys at first, which are free in both layouts and do nothing in other cabs. The other levers are worked with the mouse, and a player can
give them keys. The regulator is the master controller and the cut-off the second one, on their usual keys.

| Keys | |
| --- | --- |
| Ctrl+Q, Ctrl+Shift+Q | blower: more, less |
| Ctrl+; Ctrl+Shift+; | live steam injector: more, less |
| Shift+U, Ctrl+Shift+U | fire door: open, close |
| Ctrl+X | cylinder cocks |
| Ctrl+Shift+S | the fireman takes over, or leaves it to the driver |

A left click at the controls which meets none of them comes out as `PlayerAction::Use`, with a first value of 1 while Shift is held and a second one of 1, which the key has not: in the
views from outside it is for the scenery.

Ctrl+C turns the wipers on and faster, Ctrl+Shift+C slower and off, in both layouts. `KeyboardFile` writes none of these keys into a file for MaSzyna unless the
player changed them.

## The laptop layout

Whatever isn't listed is where it is in MaSzyna: the reverser on D and R, SHP on the space bar, doors on `,` and `.`, lights on Y,
U and I.

| Keys | |
|---|---|
| 1 2 3 4 5 6 | train brake: charging, release, first service, service, full service, emergency |
| 7 8 | train brake step by step: less, more |
| 9 0 | independent brake: less, more; quickly with Ctrl+Shift+A and Ctrl+A |
| - = | controller: less, more; with Ctrl the second controller, with Shift quickly |
| Backspace | bail off; with Shift the wheel spin brake, with Ctrl the brake handle off |
| \\ | dynamic brake: more; with Ctrl less, with Shift quickly |
| K | couple; Shift uncouple, Ctrl and Ctrl+Shift the coupler adapter |
| Shift+J, Ctrl+J | hand brake: more, less |
| Ctrl+Shift+N, Ctrl+Shift+M | cab behind, cab in front |
| Ctrl+, Ctrl+. | radio channel: down, up |

## Kept from MaSzyna although it is wrong

A packet for a motion platform takes the time of one picture for the time since the last packet. With an `interval` longer than a
picture, accelerations from positions come out several times too large, so the interval is 0 unless the player sets one.
When the vehicle turns past the south one packet has a huge speed of the yaw.

## Tests

`cargo test -p rsz-input` opens no device. `cargo test -p rsz-input --test installation -- --ignored --nocapture` reads the
files of the installation in `RSZ_MASZYNA_DIR`. Sockets are only opened on this computer, on ports the system gives.

`tests/reference.rs` compares with `motiontelemetry.cpp` and `headtrack.cpp`, compiled unchanged with stand-ins for the rest of the
game: the packets to the bit, the head to 1e-6. `tests/reference/generate.cpp` says how to make the numbers. The GLM library is
not in the sources, so its few functions are written out in `surroundings.h`.

## Missing

- **No PoKeys55 card was there to try.** The packets were compared with the C++ by reading and tested with a stand-in, and the finding of
  the device on USB has never run. As in MaSzyna the switches of such a desk come as keys, since the card is a keyboard for them.
- Desks on the printer port (`feedbackmode 3`): they need a driver of their own.
- Controllers for virtual reality were never tried: the table and the picking (`xr`) ran with a stand-in only.
- The keys and the mouse of the scenery editor, and the keys MaSzyna handles outside its bindings: windows on F1 to F12, camera
  places on Ctrl with a digit, going along the train with `[` and `]`.
- Writing `eu07_input-mouse.ini`, `-gamepad.ini` and `-uart.ini`.
- Head tracking with a real OpenTrack and a motion platform with a real seat haven't been tried. The directions of OpenTrack are taken
  as right, up, back, left, up, left; if one is wrong, a negative number in `movement_scale` or `rotation_scale` turns it.
- The texts of `HeadTracking::fault` and `MotionStatus::Failed` are in English or in the language of the system.
- `include` in the importer of `rsz-launcher-core`, which reads the files as they are: it should read them through `IniFile`.
- The repeat rate and delay of the keyboard set in Windows. `mouse.repeat_interval` is set by hand; the delay is 0.25 s.
- `uartdebug`, the log of all bytes.
- The gamepad and the serial port were tested with stand-ins only, not with real devices.
