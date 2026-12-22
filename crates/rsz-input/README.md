# rsz-input

Turns the keyboard, the mouse, gamepads, joysticks and home-built desks into what the player wants to do. A part of
RuSzyna, ported from the input of [MaSzyna](https://github.com/MaSzyna-EU07/maszyna) (MPL-2.0).

- All 461 commands of MaSzyna with their names, and actions for a player with a body: walking, talking, chat, map. Each has a
  name and a description in Polish and English.
- Two contexts, at the controls and on foot. The same key may do something else in each; `InputConfig::overlaps()` lists where
  it does. Keys which collide within a context are listed by `KeyMap::conflicts()`.
- The default keys of MaSzyna, with modifiers. The player's `eu07_input-keyboard.ini`, `-mouse.ini`, `-gamepad.ini`,
  `-uart.ini` and the desk settings of `eu07.ini` can be taken over.
- Settings in TOML; the file holds only what differs from the defaults. `src/config.rs` shows an example. A fault in it is
  reported with its line and the rest still counts.
- The mouse on the controls of a cab: clicking, holding, dragging handles.
- Gamepads by `gilrs`: dead zones, curves, calibration, buttons which change what the sticks do.
- Desks on a serial port with the protocol of MaSzyna.
- "Press a key to bind" for the launcher: `KeyCapture`, `PadCapture`, `CalibrationRecorder`.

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

## Tests

`cargo test -p rsz-input` opens no device. `cargo test -p rsz-input --test installation -- --ignored --nocapture` reads the
files of the installation in `RSZ_MASZYNA_DIR`.

## Missing

- PoKeys55 desks, desks on the printer port, the lamps of the keyboard (`feedbackmode`), input by ZeroMQ and by window
  messages.
- Controllers for virtual reality.
- The keys and the mouse of the scenery editor, and the keys MaSzyna handles outside its bindings: windows on F1 to F12, camera
  places on Ctrl with a digit, going along the train with `[` and `]`.
- Writing `eu07_input-*.ini`. Settings are written as TOML only.
- `include` in the ini files.
- The repeat rate and delay of the keyboard set in Windows. `mouse.repeat_interval` is set by hand; the delay is 0.25 s.
- `uartdebug`, the log of all bytes.
- The gamepad and the serial port were tested with stand-ins only, not with real devices.
