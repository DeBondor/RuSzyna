# rsz-diagnostics

Local diagnostic channel and scripted input for testing and driving a running RuSzyna instance.

Ported from MaSzyna's `application/diagnosticserver.{h,cpp}`, `application/diagnosticchannel.{h,cpp}`,
`application/scriptedinput.{h,cpp}`, and `docs/diagnostics.md`, with authentication token support,
per-connection rate limits, structured simulation/vehicle/frame-time queries, and non-blocking
condition waits.

## What is here

- `DiagnosticServer` (`src/server.rs`): non-blocking `127.0.0.1`-only TCP server running on one
  background thread. Off unless explicitly opened, supports optional `auth <token>` authentication
  with constant-time comparison, drops HTTP request lines on first contact, enforces line-size
  (64 KiB), pending-queue, outgoing-buffer, connection-count, and token-bucket rate limits.
- `DiagnosticChannel` (`src/channel.rs`): main-thread frame pump (`pump(&mut dyn Subject)`) that
  never blocks a frame. Releases held keys, mouse buttons, and simulation commands automatically
  when a client disconnects, enables cab picking mode (`Shift+Alt`) before mouse actions in driver
  mode, holds the mouse for 5 seconds after channel mouse actions, and evaluates pending `wait`
  conditions across frames.
- `Subject` (`src/subject.rs`): game-independent trait for state snapshots (window, framebuffer,
  cursor, picking, camera, folders, simulation, vehicle, frame timings), screenshots, keys, mouse,
  text, simulation commands, camera teleport, log reading, named value queries, and quitting.
- `ScriptedInput` and `InputScript` (`src/script.rs`): self-test script parser and frame-stepped
  runner supporting `#` comments, `wait`, `screenshot`, `log`, `quit`, input commands, `command`,
  and `camera`.
- `tools/diagnostics/ruszyna_mcp.py`: standard-library-only MCP JSON-RPC 2.0 stdio bridge for
  RuSzyna, plus `tools/diagnostics/test_ruszyna_mcp.py`.

## Protocol summary

One UTF-8 command per line (`\n` or `\r\n`), one line of JSON back:

- `auth <token>`
- `state`, `vehicle`, `simulation`, `frame_times`, `value <key>`, `log [lines [contains]]`
- `screenshot`, `camera <x> <y> <z>`, `quit`
- `mouse <x> <y>`, `button <left|right|middle> [press|release]`, `wheel <offset>`, `leave`, `softcursor <0|1>`
- `press <key>`, `release <key>`, `tap <key>`, `type <text>`
- `command <name> [param1 [param2 [tap|press|release]]]`
- `wait frames <n>` or `wait <key> <==|!=|<|<=|>|>=|contains> <expected> [timeout_secs]`

The game joins it behind the Cargo feature `diagnostics` of `rsz-app`: `--diagnostics-port`, `--diagnostics-token`, `--input-script`.

## Missing

- `editorscript` lines in self-test scripts are logged and ignored because RuSzyna has no scenery editor.
