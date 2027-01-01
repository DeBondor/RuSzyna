# rsz-net

Multiplayer over iroh (QUIC between two public keys, with hole punching). The machine of a driver simulates their own
train; the host, or a server nobody plays at, simulates everything else and decides who may do what. All the others see
a train a moment in the past, moved smoothly between two reports. A game calls `replicas_mut().show_trains_at(..)` with the moment of each of its
frames, or the trains tremble by as much as its frames come early and late.

The crate knows nothing of the simulation but the weather: a train is a number, a place and a speed, its state some
bytes, and a switch, a signal or an event a number with values.

- **Joining.** A code of twelve characters which can be read aloud, a link with an address and key, or a list of the games in the
  local network. Password, being asked first, a comparison of the protocol, of the channels and of the files with an explanation
  of what differs, coming back to the same place within a minute.
- **The state of the world** comes packed, in chunks named by their hashes, and only those which aren't there yet: whoever lost the
  connection in the middle, or comes back a minute later, gets the rest, even though the world has gone on.
- **Trains.** Seats and couplings decide whose a train is. Taking over, handing over, coupling and uncoupling move the
  simulation from one machine to another with the state of the vehicles.
- **What moves.** Snapshots by datagrams, near trains more often than far ones, within a limit for each player and one
  for all. Late reports are bridged by the speed and the acceleration, and the error is worn off, not jumped over. Trains near
  an own one are shown at the present.
  That a train stopped is told again until it is known. When the line gets worse or better, the time others are shown at goes slower or
  faster so gently that no train is seen to jerk. What goes into which packet doesn't depend on chance: the same line gives the same ride.
- **What happens.** Switches, signals, memory cells, events, vehicles and the clock, in order and surely. A wish which isn't granted
  comes back with the reason.
- **The weather** is the same on every machine to the bit: the host tells its `Setup`, each `Command` with the step it holds from, and
  its state to who joins. `WeatherKeeper` goes back and does the steps again for a command which came late.
- **Channels** carry the bytes of other crates, which nobody looks into here: animals, scripts, cars and what the game adds. Each has a
  version, and says who may send on it.
- **People.** Walkers relative to what they stand on, also while the world stands in a pause; controls worked by passengers, roles and
  permissions, kick, ban, mute, chat, radio with channels and range, voices.
- **Hostile input.** Sizes and counts are checked before anything is allocated, each message for whether its sender may
  send it now, and what a player claims about their train for whether it is possible. Rates are limited, and what a large thing grows to
  when it is unpacked counts as well.
- **The door.** One address has a quarter of the room for handshakes at most, and all who come through relays half of it. A line is closed
  five seconds after its last words whether the other side reads or not. Wrong passwords: five in ten minutes for each key and each address;
  those whose address isn't known are in [Behind a relay](#behind-a-relay).
- **What was taken from a player** (a role, a permission, their voice) stays taken when they leave and come in again with the same key.
  What was given to them beyond the others is gone.
- **The same player twice** (the same key from a second game, or from the same one started again after it hung): the later one stays. The
  earlier is closed with `CloseReason::Replaced` and doesn't come back by itself, or the two would push each other out without end. If that
  word doesn't reach it, it is sent away when it tries to come back while the later one is there.

`HostSession` and `ClientSession` are plain machines of states: bytes and the time go in, bytes and events come out.
`Host` and `Client` run them on sockets, `VirtualNet` on a simulated bad network in virtual time.

## Use

```rust,no_run
use rsz_net::{Client, ClientEvent, Host, HostConfig, HostEvent, Invitation, JoinConfig, NetConfig};
use rsz_net::{ChannelId, WeatherKeeper, WeatherNews, WorldState};
use rsz_net::weather::step_at;
use rsz_weather::{Setup, Stations};

# fn main() -> Result<(), Box<dyn std::error::Error>> {
# let (vehicles, tracks, animals, packed_train) = (vec![], vec![], vec![], vec![]);
# let (setup, change) = (Setup::default(), vec![]);
# let manifest = rsz_net::content::Manifest::default();
// the host
let host = Host::open(HostConfig::default(), NetConfig::default())?;
println!("{}", host.invitation().link());
let mut weather = WeatherKeeper::of(&setup, Stations::builtin());
let mut session = host.lock(); // only for a moment: the network waits meanwhile
session.set_fleet(vehicles);
session.set_weather(setup, weather.state());
while let Some(event) = session.next_event() {
    match event {
        // the changes published after begin_world() are kept and sent after the state
        HostEvent::WorldWanted if session.begin_world() => {
            session.keep_weather(weather.state());
            let state = WorldState::default()
                .with(ChannelId::TRACKS, 1, tracks.clone())
                .with(ChannelId::ANIMALS, 1, animals.clone());
            // better packed on another thread: state.pack(). If it can't be made at all: abandon_world(), or nobody else can join
            session.finish_world(state);
        }
        HostEvent::TrainWanted { vehicle, .. } => {
            let train = session.fleet().members(vehicle).to_vec();
            session.grant_train(&train, None, packed_train.clone());
        }
        HostEvent::Weather(news) => weather.take(news),
        _ => {}
    }
}
// at each step: report_train(), report_levels() for what is simulated here, publish() for what has happened
weather.advance_to(step_at(session.world_time()));
session.tell(ChannelId::ANIMALS, change); // each of them, in order
session.show(ChannelId::TRAFFIC, 7, None, vec![1, 2, 3]); // the newest of the car 7 is enough
drop(session);

// a player
let client = Client::join(JoinConfig::new(Invitation::parse("the code or the link")?, "Name"))?;
let mut session = client.lock();
while let Some(event) = session.next_event() {
    match event {
        ClientEvent::Welcome(_) => session.ready(manifest.clone()), // once the scenery is loaded
        ClientEvent::Weather(news) => {
            if let WeatherNews::Setup(setup) = &news {
                weather = WeatherKeeper::of(setup, Stations::builtin());
            }
            weather.take(news);
        }
        ClientEvent::World(state) => drop(state.section(ChannelId::TRACKS, 1).map(<[u8]>::to_vec)),
        ClientEvent::TrainGranted { .. } => {} // simulate it from now on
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
On `HandOver` and `TrainLost` it answers with `hand_over()`. The host calls `keep_weather()` whenever `wants_weather()` says so.

### Which way for what

| | way | who joins gets it by |
|---|---|---|
| each of it counts, in order with all the rest | `publish()`, `tell()` | a section of the state |
| only the newest counts: cars, clouds of steam | `show()`, `hide()`, up to 512 bytes | by itself |
| the weather | `publish(WorldChange::Weather(command))` | `set_weather()`, `keep_weather()` |

The bytes of a channel come from strangers: `postcard::from_bytes`, and then the checks of the crate they belong to.

### Orders of the map

`Order::change()` of `rsz-map` goes to `ClientSession::change()`. What the role allows comes to the host's game as `HostEvent::Asked`, and
the game either publishes it or says why not with `refuse_order()`: only the game knows whether a vehicle stands on the switch. The
random choice of an event is drawn by the host whatever the client says, and nobody sets off an event in the name of another train.

**A shunter** has `Permission::Switches`, and a switch thrown past the scenery's own event leaves the cells the signals read as they
were. So a shunter should work the scenery's events too, but only those which throw one switch and do nothing else:
`Switch::events` of `rsz-map` knows them. The host says so once for each: `set_event_right(event, Some(Permission::Switches))`. Everything
else stays with the dispatcher. `None` is for what stands about for everybody.

### Trains of two players which meet

- **A hit.** Whoever's simulation notices it first carries out its own idea of it at once and calls `report_contact()`. The host checks
  whether it can have been, its game says how hard it was (`HostEvent::Contact`, `decide_contact()`; without an answer the masses and
  speeds decide after 0.1 s), and everybody gets the same verdict. `Struck::left` is what is still to be done to the own train. Both
  get the same impulse, so the momentum is kept whatever each has felt before. Meanwhile each sees the other train where it is by its
  last report. `HostConfig::collisions: false` lets trains go through each other, which is better on a public server.
- **A coupling** is carried out by the host if the other driver has opened their cab, has let the player (`allow_coupling()`), or the
  player is a shunter. If not, the machine which had coupled already is told how it really is, and the other driver is asked
  (`CouplingAsked`). The older seat has both trains then; until the state is there (one way there and one back) the vehicles
  which change hands go on as they did.
- **A driver who falls silent** is shown as `Presence::Faltering` after 2.5 s, and after 6 s the host takes the train. If they are
  heard again while the connection lives (15 s), they drive on with the state of their own machine. A game which hangs while its line
  lives loses the train after 8 s, until it goes on.

### Voices

`Talker` is the key: it says when the microphone is to be open and gives the frames their numbers. Nothing goes out unless it is held,
and never longer than a minute. A frame is what `SpeechEncoder` of `rsz-audio` made; the host sends it to those near
(60 m), aboard the same train, or on the channel in reach. On the other side `VoiceBuffer` puts them in order for a `SpeechDecoder`.

### The local network

`Host::set_findable(true)` and `Search::begin()`: neither happens until the player asks for it. A host then listens at one of the UDP
ports 48620 to 48623 and answers whoever asks from a local address. It tells its public key, the name of the scenario without the
folder, how many play and whether there is a password; no names of people or computers. The one who asks sends a random number.

### Behind a relay

Whoever can't be reached straight (a router which gives every destination another port, as many mobile networks do) goes through a public relay of
iroh. Two things about them, measured on 27 December 2026:

- They let some 45 KiB in a second through for each host, all its players together. At 38 KiB/s the way there and back took 64 ms, at 46 0.8 s, at 54
  5 s with a part lost, and then the connection breaks. So all who are behind a relay get `HostConfig::relay_rate` together, 34 KiB/s, for
  what moves and for the state of the world: 400 KB of it take 12 s.
- iroh finds the nearest one by UDP, which the relays in Europe and Asia didn't answer, though they carry everything else: players in Poland met in
  America. `net::nearest` measures again and keeps the host reachable at the nearest one; the note under the code leads there.

- A relay of our own (`NetConfig::relays`, built in as `net::OWN_RELAYS`) goes before the public ones, and gets `HostConfig::own_relay_rate`. When it doesn't
  answer, everything goes as without it. [How one is set up](../../docs/RELAY.md).

The log of the host says by which way each player comes.

**Passwords and bans.** Somebody behind a relay has no address, and a new key is made in no time. So all whose address isn't known share
one limit for wrong passwords: ten at once, and then one every six seconds, 600 in an hour whatever the number of keys. It locks nobody
out: once the ten are used up those who come wait in a row of 24, at most two and a half minutes, and see that they are waited with. A
friend needn't wait who is reached straight meanwhile (`set_place()`: the limit of the address holds for them then), or who gave the right
password before in this session. Whoever floods the row keeps the others waiting longer, or out of it: as many come through as the share of
the tries they make. At this rate all numbers of four digits are tried in 17 hours, and so is a list of ten thousand common passwords.
A ban holds the key, and for ten minutes the address, if there is one. Behind a relay it is the key only: then a password, or
being asked first, keeps somebody out.

## Tests

```sh
cargo test -p rsz-net
cargo test -p rsz-net --test sessions -- --ignored --nocapture          # 200 random sessions on bad lines
cargo test -p rsz-net --test localhost -- --ignored --nocapture forty   # all trains near each other
cargo test -p rsz-net --test strangers                                  # an hour of tried passwords, in virtual time
cargo test -p rsz-net --test crowd -- --nocapture                       # 16 players: the numbers below
RUST_LOG=info cargo test -p rsz-net --test internet -- --ignored --nocapture  # over the public relays and the public directory
RSZ_RELAY=https://relay.example.org/ RUST_LOG=info cargo test ...             # the same over a relay of our own
```

Apart from the last one nothing leaves the computer: the real endpoints and the search bind to 127.0.0.1, without relays, and the directory of the codes is a
small imitation in the test.

**16 players, 8 of them driving 8 vehicles each**, on `VirtualNet`: 150 to 180 ms each way, 5 % of the packets lost. With 60 cars, the
weather, animals, switches, two voices half of the time, and people walking. Bytes with 50 for the overhead of each datagram, over 20 s:

| | trains 3 km apart | all in one station |
|---|---|---|
| to each player | 3.1-10.9 KiB/s | 14.4-18.6 KiB/s |
| from each player | 2.6-3.7 KiB/s, with a voice up to 6.9 | 2.7-3.7 KiB/s, with a voice up to 6.3 |
| from the host to all | 105 KiB/s | 268 KiB/s |
| error of the place of a train, worst | 6 mm | 5 mm |
| a walker is seen behind by, at 1.4 m/s | 0.66 m | 0.67 m |

In the end all had the same weather to the bit, the same switches, notes and cars, and nobody was taken for silent.

**A host and 8 clients on real sockets**, 40 trains of 5 vehicles, all moving at a constant speed, one voice on the radio, 3 MB of world for
each who joins. UDP payload with the overhead of QUIC:

| | trains on a circle of 3 km radius | of 400 m radius |
|---|---|---|
| to each player | 10-14 KiB/s | 37-41 KiB/s |
| from the host to all | 105 KiB/s | 323 KiB/s |
| from each player | 3-7 KiB/s | 3-7 KiB/s |
| shown in the past, median / 95 % | 286 / 452 ms | 130 / 193 ms |
| error of the place shown, worst | 2 mm | 5 mm |

The errors are this small because the speeds are constant.

| Measured on `VirtualNet` | |
|---|---|
| two trains meet at 12 to 15 m/s, 150 ms each way | one verdict; they were 5 to 8 cm into each other at most; the momentum kept to 1e-9 |
| coupling on to another player's train, 150 ms each way | the state of its vehicles was there after 0.83 s |
| a driver whose line is cut | noticed after 6.1 s; had the train back 0.2 s after the line |
| a line with 20 % loss and a gap of 5 s in every minute, 15 minutes | no train taken |
| a state of 2 MB, the line broken at 60 % | 1.29 MB before, 0.82 MB after it; 2.6 KB for one who is back a moment later |
| 200 random sessions with couplings, handovers and broken lines | all machines agreed; of 9605 changes of the simulating machine 7 came without a state, because nobody had one any more |

## Missing

Never tried:

- hole punching through all kinds of routers;
- the search in a real local network: the broadcast itself, firewalls, several networks at once. IPv6 isn't searched;
- loss and delay on real sockets: only `VirtualNet` has them, and it doesn't imitate the congestion control of QUIC;
- sessions of hours, and more than 8 clients on sockets;
- two real simulations which run into each other: the tests have trains which are a place and a speed.

Not there:

- another code for a running session: it follows from the key. Password, asking and bans keep people out;
- pushing: a train which leans on the one of another player without being coupled is a row of small hits, two in a second at most;
- routes of a dispatcher: only the events and switches of the scenery are ordered;
- echo and noise of a microphone are nobody's business here, and a lost frame isn't sent again.

Known weaknesses:

- a client tries a new connection only after 15 s of silence;
- when a driver is lost the host always takes the train, even if somebody else sits in the cab, who has to ask for it then;
- after an uncoupling which gives a part of a train a reference vehicle of its own, that part has no replica until its first report, a few
  tenths of a second: the game leaves the vehicles where they were;
- a table of climates which isn't the built-in one has to be the same on all machines; nothing here checks it;
- several misbehaving connections, or five wrong passwords, lock out everybody behind the same address for ten minutes;
- the ranges of handheld and station radios are assumed, not taken from anywhere;
- somebody who stands still and whose last report was lost is known to the host a second later;
- not all public fields and variants have a doc comment of their own, where the name was thought to say it.
