# rsz-server

The dedicated server: `rsz-sim` and `rsz-net` without a window, sound or devices, for Windows and Linux. Nobody plays at it: it moves
every train nobody drives, runs the events, the weather and the drivers of the program, and decides who may do what.

- **One file**, `server.toml`, with a comment on every value, made on the first start. The command line counts over it (`rsz-server --help`), and
  `--set section.key=value` reaches everything in it. A name the file shouldn't have is an error, not a silence.
- **Players**: password, being asked first, a role for all and roles of their own by public key, limits of players, crews and bandwidth.
  Chat messages of the server are in Polish, in English or in both.
- **A driver who leaves or is lost**: the train is braked, goes on with the computer, is taken away, or what the player chose counts.
- **Saving**: every few minutes, on another thread; after a crash the next start goes on from the newest save which can be read.
- **Restarts** at times of the day, told to the players before.
- **Commands** on the console, and the same ones through a port on 127.0.0.1 with a token.
- **A log** in files of a limited size, without the addresses of players unless `logging.player_addresses` is on. Not even `RUST_LOG` turns them
  on. What players say to everybody is in it, what they say to a few isn't.

## At home

```sh
rsz-server --write-config        # makes server.toml, and stops
rsz-server                       # makes it if it isn't there, and starts
```

In `server.toml`: `server.content_dirs` is the folder of the MaSzyna installation (nothing is written there) with add-ons after it, or
`content/testowo`; `server.scenery` is a file of its `scenery/`. Relative paths count from where the server is started.

`session.reach` says who gets to it:

| | |
|---|---|
| `local` (the default) | the local network, by the link the server prints; `session.findable = true` lets the game find it there. From outside only with a fixed `session.port` (UDP) opened in the router. |
| `internet` | everybody who has the code of twelve characters. The relays and the public directory of iroh are used. Set a password first. |
| `localhost` | this computer only |

The code and the link stay the same as long as `data/server.key` is kept (and the port, for the link). Keep that file to yourself.

Type `help` for the commands, `stop` or Ctrl+C to stop: the players are told and the state is saved. The next start begins the scenery anew;
`rsz-server --load latest` goes on from where it was, and `load latest` does the same to a running server.

A role of one player goes by their public key, which `players` shows:

```toml
[roles.by_key]
"64 characters" = "moderator"
```

## The control port

`127.0.0.1:48630` by default, never another address. Whoever has the token in `data/control.token` may do everything, so on Linux only the user of the
server can read that file; on Windows the rights of the folder count. Lines of UTF-8, either one command at once or a conversation:

```text
TOKEN <token> status

AUTH <token>
players
exit
```

An answer begins with `OK` or `ERR` and ends with a line `END`. A program in Rust has `rsz_server::ControlClient` for it. A password or a token on the
command line can be seen by others on the same computer: the file is the better place.

## On a Linux server

Nobody has tried this yet: see "Missing".

```sh
cargo build --release -p rsz-server
sudo install -m 0755 target/release/rsz-server /usr/local/bin/
sudo useradd --system --home-dir /var/lib/ruszyna --create-home --shell /usr/sbin/nologin ruszyna
sudo -u ruszyna sh -c 'cd /var/lib/ruszyna && rsz-server --write-config'
sudo -u ruszyna nano /var/lib/ruszyna/server.toml     # content_dirs = ["/opt/maszyna"], scenery, reach, password
```

`/etc/systemd/system/ruszyna-server.service`:

```ini
[Unit]
Description=RuSzyna dedicated server
After=network-online.target
Wants=network-online.target

[Service]
User=ruszyna
WorkingDirectory=/var/lib/ruszyna
ExecStart=/usr/local/bin/rsz-server --no-console
Restart=always
RestartSec=5
KillSignal=SIGTERM
TimeoutStopSec=60
UMask=0077
NoNewPrivileges=true
PrivateTmp=true
ProtectHome=true
ProtectSystem=strict
ReadWritePaths=/var/lib/ruszyna
MemoryMax=4G

[Install]
WantedBy=multi-user.target
```

```sh
sudo systemctl enable --now ruszyna-server
journalctl -u ruszyna-server -f
printf 'TOKEN %s status\n' "$(sudo cat /var/lib/ruszyna/data/control.token)" | nc -N 127.0.0.1 48630
```

Stop it with `systemctl stop`: after the command `stop` systemd would start it again, because of `Restart=always`. That is also what makes
`restart.times` work with `mode = "exit"`. For `reach = "local"` open the UDP port of `session.port` in the firewall; the control port stays closed.

## Tests

@@TESTS@@

## Missing

@@MISSING@@
