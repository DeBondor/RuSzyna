# rsz-net

Multiplayer over iroh (QUIC between two public keys, with hole punching). The machine of a driver simulates their own
train; the host, or a server nobody plays at, simulates everything else and decides who may do what. All the others see
a train a moment in the past, moved smoothly between two reports.

The crate knows nothing of the simulation: a train is a number, a place and a speed, its state some bytes, and a switch,
a signal or an event a number with values.

- **Joining.** A code of twelve characters which can be read aloud, or a link with an address and key. The code is a slow
  hash of the host's public key, so nobody else can answer to it. Password, being asked first, a comparison of the
  protocol and of the files with an explanation of what differs, the state of the world in pieces, coming back to the
  same place within a minute.
- **Trains.** Seats and couplings decide whose a train is. Taking over, handing over, coupling and uncoupling move the
  simulation from one machine to another with the state of the vehicles. When a driver is lost, the host takes the train.
- **What moves.** Snapshots by datagrams, near trains more often than far ones, within a limit for each player and one
  for all. Late reports are bridged by the speed and the acceleration, and the error is worn off, not jumped over.
- **What happens.** Switches, signals, memory cells, events, vehicles, weather and the clock, in order and surely.
- **People.** Walkers relative to what they stand on, controls worked by passengers, roles and permissions, kick, ban,
  mute, chat, radio with channels and range, voice frames which are not looked into.
- **Hostile input.** Sizes and counts are checked before anything is allocated, each message for whether its sender may
  send it now, and what a player claims about their train for whether it is possible. Rates are limited.

`HostSession` and `ClientSession` are plain machines of states: bytes and the time go in, bytes and events come out.
`Host` and `Client` run them on sockets, `VirtualNet` on a simulated bad network in virtual time.

## Use

```rust,no_run
use rsz_net::{Client, ClientEvent, Host, HostConfig, HostEvent, Invitation, JoinConfig, NetConfig};

# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let (vehicles, packed_world, packed_train) = (vec![], vec![], vec![]);
# let manifest = rsz_net::content::Manifest::default();
// the host
let host = Host::open(HostConfig::default(), NetConfig::default())?;
println!("{}", host.invitation().link());
let mut session = host.lock(); // only for a moment: the network waits meanwhile
session.set_fleet(vehicles);
while let Some(event) = session.next_event() {
    match event {
        // the changes published after begin_world() are kept and sent after the state
        HostEvent::WorldWanted if session.begin_world() => session.finish_world(packed_world.clone()),
        HostEvent::TrainWanted { vehicle, .. } => {
            let train = session.fleet().members(vehicle).to_vec();
            session.grant_train(&train, None, packed_train.clone());
        }
        _ => {}
    }
}
// and at each step: report_train(), report_levels() for what is simulated here, publish() for what has happened
drop(session);

// a player
let client = Client::join(JoinConfig::new(Invitation::parse("the code or the link")?, "Name"))?;
let mut session = client.lock();
while let Some(event) = session.next_event() {
    match event {
        ClientEvent::Welcome(_) => session.ready(manifest.clone()), // once the scenery is loaded
        ClientEvent::World(_state) => {}                            // unpack it
        ClientEvent::TrainGranted { .. } => {}                      // simulate it from now on
        _ => {}
    }
}
for (_train, _shown) in session.replicas().trains() {
    // draw it _shown.from_anchor metres from the place _shown.anchor
}
# Ok(())
# }
```

A client also sends `checkpoint()` whenever `wants_checkpoint()` says so: from it the host goes on if the driver is lost.
On `HandOver` and `TrainLost` it answers with `hand_over()`.

## Tests

```sh
cargo test -p rsz-net
cargo test -p rsz-net --test sessions -- --ignored --nocapture          # 200 random sessions on bad lines, 60-75 s
cargo test -p rsz-net --test localhost -- --ignored --nocapture forty   # all trains near each other
```

Nothing leaves the computer: the real endpoints bind to 127.0.0.1, without relays, and the directory of the codes is a
small imitation in the test.

Measured on one computer (optimised dev build): a host and 8 clients, 40 trains of 5 vehicles, all moving at a constant
speed, one voice on the radio, 3 MB of world for each who joins. UDP payload with the overhead of QUIC:

| | trains on a circle of 3 km radius | of 400 m radius |
|---|---|---|
| to each player | 10-14 KiB/s | 37-42 KiB/s |
| from the host to all | 107 KiB/s | 328 KiB/s |
| from each player | 3-7 KiB/s | 3-8 KiB/s |
| shown in the past, median / 95 % | 286 / 451 ms | 132 / 171 ms |
| error of the place shown, worst | 2 mm | 2 mm |

The errors are this small because the speeds are constant. In the 200 random sessions (delay, loss, doubling,
reordering, broken connections) all machines agreed in the end. Of 9640 changes of the simulating machine, 11 grants
reached a client without a state, because nobody had one any more; the client then goes on from what it shows.

## Missing

Never tried:

- the internet: hole punching, relays, the public directory of the codes, routers. Everything ran on 127.0.0.1;
- loss and delay on real sockets: only `VirtualNet` has them, and it doesn't imitate the congestion control of QUIC;
- sessions of hours, and more than 8 clients on sockets.

Not there:

- finding games in the local network (mDNS), and a code together with an address: without the directory it takes the link;
- another code for a running session: it follows from the key. Password, asking and bans keep people out;
- compression of the states: the game has to do it;
- the voice codec, microphone and loudspeaker: only the frames, their order and the jitter buffer are here;
- collisions between trains of two players: nobody decides about them here.

Known weaknesses:

- a lost driver is noticed after up to 15 s of silence; until then the train is carried on by its last speed, with less
  and less trust;
- on a loss the host always takes the train, even if somebody else sits in the cab, who has to ask for it then;
- after a coupling or uncoupling which gives a train another reference vehicle, its replica begins anew, and may be
  missing until the first report;
- while the clock of the world stands, walkers aren't passed on;
- several misbehaving connections lock out everybody behind the same address for ten minutes;
- the ranges of handheld and station radios are assumed, not taken from anywhere;
- about 330 public fields and variants have no doc comment of their own, where the name was thought to say it.
