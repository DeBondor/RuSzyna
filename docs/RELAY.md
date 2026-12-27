# A relay for RuSzyna

Players whose routers don't let them reach each other straight meet through a relay. It is a program of iroh, `iroh-relay`, and carries packets it can't
read. The public ones of iroh let some 45 KiB in a second through for each host, which is enough for one or two such players. One of our own has the
limit we give it.

The one which is built in is `https://relay.debondor.com:8443/`, in Warsaw, since 28 December 2026. Measured on that day from Poland: 13 ms to it, 24 ms
there and back between two players, and 400 KB of world in 1.4 s, where the public relay took 12 s and 65 to 257 ms.

## What it needs

- a server with a name in the DNS, of the 1.7 line of `iroh-relay`: `cargo install iroh-relay --version 1.7.0 --features server --locked`;
- 443/tcp for the relay and its certificate, 7842/udp by which a player learns their own address, 80/tcp for a look whether the network is
  behind a login page;
- some 40 KB in a second each way for each player behind it.

`/etc/iroh-relay/config.toml`, started with `iroh-relay --config-path /etc/iroh-relay/config.toml`:

```toml
enable_relay = true
enable_quic_addr_discovery = true
enable_metrics = true
http_bind_addr = "[::]:80"
metrics_bind_addr = "127.0.0.1:9090"
relay_urls = ["https://relay.example.org/"]
access = "everyone"

[tls]
https_bind_addr = "[::]:443"
quic_bind_addr = "[::]:7842"
hostname = "relay.example.org"
cert_mode = "LetsEncrypt"
cert_dir = "/var/lib/iroh-relay"
contact = "you@example.org"

[limits]
accept_conn_limit = 20.0
accept_conn_burst = 100

[limits.client.rx]
bytes_per_second = 524288
max_burst_bytes = 1048576
```

Everybody may use it, since its address is in a program everybody has. The limits keep that within bounds.

## Trying it, and building it in

```sh
RSZ_RELAY=https://relay.example.org/ RUST_LOG=info cargo test -p rsz-net --test internet -- --ignored --nocapture
```

The guest of this test has to come in within 6 seconds, by a way which is the address of the relay. Then the address goes into `OWN_RELAYS` in
`crates/rsz-net/src/net/mod.rs`. Older versions of the game reach a host at our relay as well.
