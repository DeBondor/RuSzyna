# rsz-server

Headless dedicated server for RuSzyna: runs `rsz-sim` and `rsz-net` without a window, graphics, sound, or input devices, on Windows and Linux.

## What it provides

- **One commented TOML configuration file** (`server.toml`), written automatically on the first start, with every key overridable on the command line (`rsz-server --help`).
- **Multiplayer hosting** over `rsz-net` (iroh QUIC): scenery, optional extra vehicle sets, layered content folders (installation + add-ons), password, roles (default role and per-public-key fixed roles), player/crew/bandwidth limits, difficulty (`easy` / `usual` / `real`), collisions off by default for public servers, and configurable policy for abandoned trains (`brake`, `ai`, `remove`, or `player_choice`).
- **Interactive console and localhost-only control port** (`127.0.0.1` only, authenticated with a random 64-character token):
  `players`, `kick`, `ban`, `unban`, `bans`, `say`, `save`, `load`, `time`, `weather`, `event`, `train list/put/move/remove`, `radio-stop`, `role`, `status`, `stop`, `help`.
- **Hitch-free autosave and crash recovery**: periodic saves snapshot in memory and write/rotate atomically on a dedicated background thread; an unclean-shutdown marker (`.running`) triggers automatic restore of the newest valid autosave on the next start.
- **Clean shutdown and scheduled restarts**: handles `Ctrl+C` (`SIGINT`) and Unix `SIGTERM` cleanly (warns players, writes a final save, removes the crash marker, closes the session), and supports daily scheduled restart times with countdown warnings.
- **Rotating privacy-safe logs**: size-based rotation (`server.log`, `server.log.1`..`.N`) that omits player IP addresses unless `logging.player_addresses = true`.

## Running at home

1. Generate the default configuration file:
   ```sh
   rsz-server --write-config --config server.toml
   ```
2. Edit `server.toml`:
   - Point `server.content_dirs` at your MaSzyna installation folder (read-only) plus any add-on folders, or keep `["content/testowo"]` for the built-in test scenery.
   - Set `server.scenery` (for example `testowo_spacer.scn` or a scenery from your installation).
   - For friends over the internet, leave `session.reach = "internet"` (prints a 12-character session code and direct link).
   - For a home LAN without relays, set `session.reach = "local"` and `session.findable = true`.
   - Set `session.password` if you want a private server.
3. Start the server:
   ```sh
   rsz-server --config server.toml
   ```
   Type `help` in the terminal for console commands, or press `Ctrl+C` / type `stop` to shut down cleanly.

### Talking to the localhost control port

The control port binds strictly to `127.0.0.1` (default port `48630`) and requires the token stored in `data/control.token` (or `control.token` in `server.toml`).

Session mode (newline-delimited UTF-8):
```text
AUTH <token>
players
status
exit
```

One-shot mode:
```text
TOKEN <token> status
```

Every reply begins with `OK ...` or `ERR ...` and ends with a line containing `END`.

## Running on a Linux server (systemd)

Build a release binary on Linux:
```sh
cargo build --release -p rsz-server
```

Create a dedicated system user and directories:
```sh
sudo useradd --system --home-dir /var/lib/ruszyna --create-home --shell /usr/sbin/nologin ruszyna
sudo mkdir -p /etc/ruszyna /var/lib/ruszyna/data /opt/maszyna
sudo install -m 0755 target/release/rsz-server /usr/local/bin/rsz-server
sudo -u ruszyna /usr/local/bin/rsz-server --write-config --config /etc/ruszyna/server.toml
```

Edit `/etc/ruszyna/server.toml` (set `content_dirs = ["/opt/maszyna"]`, `scenery = "..."`, `restart.mode = "exit"`, and paths under `/var/lib/ruszyna/data`). Mount `/opt/maszyna` read-only if possible.

Install `/etc/systemd/system/ruszyna-server.service`:
```ini
[Unit]
Description=RuSzyna Dedicated Server
After=network-online.target
Wants=network-online.target

[Service]
Type=simple
User=ruszyna
Group=ruszyna
WorkingDirectory=/var/lib/ruszyna
ExecStart=/usr/local/bin/rsz-server --config /etc/ruszyna/server.toml --no-console
Restart=always
RestartSec=5
KillSignal=SIGTERM
TimeoutStopSec=30

# Hardening
NoNewPrivileges=true
PrivateTmp=true
ProtectSystem=strict
ProtectHome=true
ReadOnlyPaths=/opt/maszyna /etc/ruszyna
ReadWritePaths=/var/lib/ruszyna
MemoryMax=4G

[Install]
WantedBy=multi-user.target
```

Enable and start the service:
```sh
sudo systemctl daemon-reload
sudo systemctl enable --now ruszyna-server
sudo journalctl -u ruszyna-server -f
```

To send an administrative command locally on the server:
```sh
TOKEN=$(sudo cat /var/lib/ruszyna/data/control.token)
printf 'TOKEN %s status\n' "$TOKEN" | nc -q 1 127.0.0.1 48630
```

## Dependencies

`rsz-server` does not pull in graphics (`wgpu`, `winit`), audio (`cpal`, `symphonia`), or input-device (`gilrs`, `serialport`) crates. Check with:
```sh
cargo tree -p rsz-server --edges normal
```

## Tests and measurements

```sh
cargo test -p rsz-server
cargo test -p rsz-server --test server eight_clients_minute_soak_and_benchmarks -- --ignored --nocapture
RSZ_MASZYNA_DIR=/path/to/MaSzyna cargo test -p rsz-server --test server installation_sceneries_smoke -- --ignored --nocapture
```

Measured numbers will be recorded here after the soak run completes.

## Missing

- **Linux build and execution**: code is written portably without platform-specific `unsafe` (using `tokio::signal` for `SIGINT`/`SIGTERM`, `/proc/self/status` for Linux RSS, and `0o600` permissions on key/token files on Unix), but a native Linux build and systemd run could not be tested on this Windows machine.
- **Non-standard switch event permissions**: `rsz-server` automatically grants `Permission::Switches` to `<track>+` and `<track>-` events for all rail switches, matching standard MaSzyna naming; non-standard single-switch events detected only by scanning raw scenery `Entry` items (as in `rsz-map`) are not registered because `Content` drops raw entries after loading.
- **Internet / relay / NAT traversal soak**: all automated tests run over `127.0.0.1` with `Reach::Localhost` (no relays, no public discovery).
- **Direct operator approval commands for `ask_to_join`**: when `session.ask_to_join = true`, players listed in `roles.by_key` are admitted automatically; interactive `admit`/`deny` console commands for unknown join requests are not yet added.
