// SPDX-License-Identifier: MPL-2.0
//! How evenly trains are seen to go, picture by picture, alone and in a session. The machines work as the game does: each takes a
//! frame of the simulation about every 20 ms by its own clock, now a little earlier and now a little later, and draws its pictures between the
//! last two as if they had come evenly.
#![cfg(feature = "net")]

mod common;

use common::{WALK, content, run, vehicle, wish};
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_net::content::Manifest;
use rsz_net::roles::Role;
use rsz_net::virtual_net::{LineQuality, VirtualNet};
use rsz_net::{ClientConfig, ClientStage, HostConfig, HostSession};
use rsz_sim::net::{ClientBridge, HostBridge, Terms, beat, channels};
use rsz_sim::{Action, FRAME, Rules, Simulation};

const START: (DVec3, f64) = (DVec3::new(-4.1, 1.2, 53.0), 0.0);
/// The fastest of the drive \[m/s\].
const FAST: f64 = 8.0;
/// Pulling away, going evenly, braking, standing \[s\].
const PHASES: [f64; 4] = [8.0, 6.0, 8.0, 3.0];

/// Chance which is the same each time.
struct Dice(u64);

impl Dice {
    fn unit(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) as f64 / (1_u64 << 31) as f64
    }
}

/// The host and two guests: the host and the first guest each drive a train, the other guest looks on.
struct Play {
    net: VirtualNet,
    host: (Simulation, HostBridge),
    guests: Vec<(Option<Simulation>, ClientBridge)>,
    dice: Dice,
    /// Beats done, and when the last one was \[s\].
    beats: u64,
    /// Beats of the guests who play which weren't one frame.
    odd: u32,
}

impl Play {
    fn new(line: LineQuality, seed: u64) -> Self {
        let rules = Rules {
            threads: Some(1),
            ..Rules::default().for_session()
        };
        let mut simulation = Simulation::new(&content(WALK), rules.clone());
        run(&mut simulation, 2.0);
        simulation.enter_alone("Host", START.0, START.1);
        simulation.step();
        let terms = Terms::of(&wish(WALK), &rules, simulation.frames());
        let config = HostConfig {
            identity: [200; 32],
            session: 77,
            player: Some("Host".into()),
            players: 4,
            role: Role::Moderator,
            scenario: WALK.into(),
            settings: terms.to_bytes(),
            channels: channels(),
            ..HostConfig::default()
        };
        let mut session = HostSession::new(config, 0.0);
        let mut host = HostBridge::new(&mut simulation, &mut session, terms, START);
        host.pack_at_once();
        let mut play = Self {
            net: VirtualNet::new(session, seed),
            host: (simulation, host),
            guests: Vec::new(),
            dice: Dice(3),
            beats: 0,
            odd: 0,
        };
        for _ in 0..2 {
            play.join(line);
        }
        play
    }

    fn join(&mut self, line: LineQuality) {
        let index = self.guests.len();
        let number = index as u8 + 1;
        let config = ClientConfig {
            name: format!("P{number}"),
            identity: [number; 32],
            host: [200; 32],
            channels: channels(),
            ..ClientConfig::default()
        };
        self.net.join(config, line);
        for _ in 0..3000 {
            self.step();
            if self.net.clients[index].session.stage() == ClientStage::Loading {
                break;
            }
        }
        let session = &mut self.net.clients[index].session;
        let welcome = session.welcome().expect("let in");
        let terms = Terms::from_bytes(&welcome.settings).expect("the terms are told");
        self.guests.push((None, ClientBridge::new(content(WALK), terms)));
        session.ready(Manifest::default());
        for _ in 0..2000 {
            self.step();
            if self.guests[index].0.is_some() {
                return;
            }
        }
        panic!("guest {index} doesn't play");
    }

    /// A beat of every machine: at its moment, or up to 5 ms late.
    fn step(&mut self) {
        self.beats += 1;
        let at = self.beats as f64 * FRAME + 0.005 * self.dice.unit();
        // datagrams are sent and taken between the beats, too
        let middle = 0.5 * (at + self.net.now);
        self.net.step(middle - self.net.now);
        self.net.step(at - self.net.now);
        self.host.1.step_to(&mut self.host.0, &mut self.net.host, beat);
        for (client, (simulation, bridge)) in self.net.clients.iter_mut().zip(&mut self.guests) {
            match simulation {
                Some(simulation) => {
                    let done = bridge.step_with(simulation, &mut client.session, beat);
                    self.odd += u32::from(done != 1);
                }
                None => {
                    bridge.step(&mut client.session);
                    *simulation = bridge.take_simulation();
                }
            }
        }
    }

    /// A guest takes the cab of a train the way the game does: the host sits them there, and what they told of their place before
    /// that comes too late doesn't count.
    fn take(&mut self, index: usize, name: &str) {
        self.guests[index]
            .1
            .begin_in(&mut self.net.clients[index].session, name);
        let mut seated = None;
        for _ in 0..500 {
            self.step();
            seated = self.guests[index].1.take_seated();
            if seated.is_some() {
                break;
            }
        }
        let (vehicle, cab) = seated.expect("there is a place");
        let (simulation, bridge) = &mut self.guests[index];
        let own = simulation.as_mut().expect("it plays");
        let session = &mut self.net.clients[index].session;
        assert_eq!(
            bridge.act_with(own, session, &Action::TakeCab { vehicle, cab }),
            Ok(())
        );
        for _ in 0..500 {
            self.step();
            if self.net.clients[index].session.is_own(vehicle) {
                return;
            }
        }
        panic!("the train doesn't come");
    }

    /// The simulation of a machine: the host is 0.
    fn of(&self, machine: usize) -> &Simulation {
        match machine.checked_sub(1) {
            None => &self.host.0,
            Some(guest) => self.guests[guest].0.as_ref().expect("it plays"),
        }
    }
}

/// How fast the trains go so long after the beginning \[m/s\].
fn driven(time: f64) -> f64 {
    let braking = PHASES[0] + PHASES[1];
    if time < PHASES[0] {
        FAST * time / PHASES[0]
    } else {
        (FAST * (1.0 - (time - braking) / PHASES[2])).clamp(0.0, FAST)
    }
}

/// The ways of a train on a machine, frame by frame \[m\].
#[derive(Default)]
struct Way {
    last: Option<DVec3>,
    gone: Vec<f64>,
}

impl Way {
    /// The way is counted from `origin`, which is the same for all who see the train.
    fn follow(&mut self, simulation: &Simulation, vehicle: VehicleId, origin: DVec3) {
        let frame = simulation.vehicles().vehicle(vehicle).expect("there").state.frame;
        let step = (frame.position - self.last.unwrap_or(origin)).dot(frame.front);
        self.gone.push(self.gone.last().unwrap_or(&0.0) + step);
        self.last = Some(frame.position);
    }

    /// Where it is on a picture \[m\].
    fn at(&self, time: f64) -> f64 {
        let place = time / FRAME;
        let first = (place as usize).min(self.gone.len() - 2);
        let share = (place - first as f64).clamp(0.0, 1.0);
        self.gone[first] + (self.gone[first + 1] - self.gone[first]) * share
    }

    /// How far the pictures between two moments are off an even movement by the two before: the RMS and the most \[mm\].
    fn uneven(&self, from: f64, to: f64, mut picture: impl FnMut() -> f64) -> (f64, f64) {
        let (mut time, mut before) = (from, None::<f64>);
        let (mut sum, mut most, mut count) = (0.0, 0.0_f64, 0);
        while time < to {
            let passed = picture();
            let speed = (self.at(time + passed) - self.at(time)) / passed;
            if let Some(before) = before {
                let off = 1000.0 * (speed - before) * passed;
                sum += off * off;
                most = most.max(off.abs());
                count += 1;
            }
            before = Some(speed);
            time += passed;
        }
        ((sum / f64::from(count.max(1))).sqrt(), most)
    }
}

struct Seen {
    who: &'static str,
    /// Of each of pulling away, going evenly and braking, the RMS and the most off \[mm\].
    phases: [(f64, f64); 3],
    /// How much farther it was seen to go than it went \[mm\].
    beyond: f64,
    /// How long after it happened it is seen, while the train goes evenly \[ms\].
    late: f64,
}

/// Drives both trains, and says how evenly each is seen, and how many beats of the guests weren't one frame.
fn watch(line: LineQuality, seed: u64) -> (Vec<Seen>, u32) {
    let mut play = Play::new(line, seed);
    let of_guest = vehicle(&play.host.0, "TEK4-007");
    let of_host = vehicle(&play.host.0, "TEK4-012");
    play.take(0, "TEK4-007");
    // the other guest has come just now and catches up
    for _ in 0..50 {
        play.step();
    }
    // of a train one vehicle is told of, and the others follow it as if they were joined by rods: they are off by the play of the
    // couplers, some 15 mm, on any line
    let fleet = play.net.host.fleet();
    let told = |vehicle: VehicleId| fleet.train_of(vehicle).expect("in a train");
    let (of_guest, of_host) = (told(of_guest), told(of_host));
    let views = [
        ("the host's own train", 0, of_host),
        ("a guest's own train", 1, of_guest),
        ("the host sees a guest", 0, of_guest),
        ("a guest sees the host", 1, of_host),
        ("a guest sees another guest", 2, of_guest),
    ];
    // the same train on its own machine
    let own_of = [0, 1, 1, 0, 1];
    let mut ways: Vec<Way> = views.iter().map(|_| Way::default()).collect();
    let origins: Vec<DVec3> = (views.iter().zip(own_of))
        .map(|((_, _, vehicle), own)| {
            let vehicle = play.of(own).vehicles().vehicle(*vehicle).expect("there");
            vehicle.state.frame.position
        })
        .collect();
    let whole: f64 = PHASES.iter().sum();
    play.odd = 0;
    for beat in 0..(whole / FRAME) as u32 {
        let speed = driven(f64::from(beat) * FRAME);
        play.host.0.push_train(of_host, speed);
        let guest = play.guests[0].0.as_mut().expect("it plays");
        guest.push_train(of_guest, speed);
        play.step();
        for ((way, (_, machine, vehicle)), origin) in ways.iter_mut().zip(views).zip(&origins) {
            way.follow(play.of(machine), vehicle, *origin);
        }
    }
    let mut seen = Vec::new();
    let farthest = |way: &Way| way.gone.iter().copied().fold(0.0, f64::max);
    for ((way, (who, ..)), own) in ways.iter().zip(views).zip(own_of) {
        // what is shown is up to half a second old
        let from = [0.0, PHASES[0] + 1.0, PHASES[0] + PHASES[1]];
        let to = [PHASES[0], PHASES[0] + PHASES[1], whole];
        let mut all = [(0.0_f64, 0.0_f64); 3];
        for rate in [60.0, 100.0, 144.0, 0.0] {
            let mut dice = Dice(9);
            let mut phases = [(0.0, 0.0); 3];
            for (index, phase) in phases.iter_mut().enumerate() {
                *phase = way.uneven(from[index], to[index], || {
                    if rate > 0.0 {
                        1.0 / rate
                    } else {
                        0.005 + 0.02 * dice.unit()
                    }
                });
                all[index] = (all[index].0.max(phase.0), all[index].1.max(phase.1));
            }
        }
        let evenly = (from[1] / FRAME) as usize..(to[1] / FRAME) as usize;
        let behind: f64 = (evenly.clone())
            .map(|beat| ways[own].gone[beat] - way.gone[beat])
            .sum();
        let late = 1000.0 * behind / FAST / evenly.len() as f64;
        let (way, own) = (farthest(way), farthest(&ways[own]));
        let beyond = 1000.0 * (way - own);
        seen.push(Seen {
            who,
            phases: all,
            beyond,
            late,
        });
    }
    (seen, play.odd)
}

/// The same for several lines at once.
fn watch_many(line: LineQuality, seeds: std::ops::RangeInclusive<u64>) -> Vec<(u64, Vec<Seen>, u32)> {
    let left = std::sync::Mutex::new(seeds);
    // read once for all
    content(WALK);
    std::thread::scope(|scope| {
        let work = || {
            let mut all = Vec::new();
            loop {
                let Some(seed) = left.lock().expect("no panic").next() else {
                    return all;
                };
                let (seen, odd) = watch(line, seed);
                all.push((seed, seen, odd));
            }
        };
        let threads: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
        let mut all: Vec<_> = threads
            .into_iter()
            .flat_map(|one| one.join().expect("it goes"))
            .collect();
        all.sort_by_key(|(seed, ..)| *seed);
        all
    })
}

/// How much farther than it went a train may be seen \[mm\].
///
/// Beside a train of one's own the others are shown as of now and not as of a moment ago, so for the 0.1 s and more which the news takes
/// they are seen to go on as they did: by then a train which begins to brake with 1 m/s2 is some 6 mm behind that, on any line.
/// The other guest drives nothing and sees what has happened, but not to the millimetre: a place is told by two numbers, each to 1 mm,
/// and a train which stands isn't moved for an error below 5 mm (`WEAR_SLACK`), as that would be seen. The most of 200 bad lines was
/// 1.8 mm.
fn most_beyond(who: &str) -> f64 {
    match who {
        "a guest sees another guest" => 3.0,
        "the host sees a guest" => 10.0,
        _ => 5.0,
    }
}

#[test]
fn trains_of_others_go_evenly_on_a_good_line() {
    for seen in watch(LineQuality::GOOD, 5).0 {
        let who = seen.who;
        let [away, even, braking] = seen.phases;
        assert!(even.1 < 0.6 && even.0 < 0.1, "{who}: {even:?}");
        assert!(away.1 < 2.0 && braking.1 < 1.5, "{who}: {away:?}, {braking:?}");
        assert!(
            seen.beyond < most_beyond(who),
            "{who}: {} mm too far",
            seen.beyond
        );
    }
}

/// What of the limits of a bad line doesn't hold.
fn over_the_limits(seen: &[Seen], odd: u32) -> Vec<String> {
    let mut over = Vec::new();
    if odd > 0 {
        over.push(format!("{odd} beats of a guest weren't one frame"));
    }
    for one in seen {
        let who = one.who;
        let [away, even, braking] = one.phases;
        if even.1 >= 3.0 || even.0 >= 0.3 {
            over.push(format!("{who}, going evenly: {even:.2?}"));
        }
        if away.1 >= 4.0 || braking.1 >= 4.0 {
            over.push(format!("{who}, away and braking: {away:.2?}, {braking:.2?}"));
        }
        if one.beyond >= most_beyond(who) {
            over.push(format!("{who}: {:.2} mm too far", one.beyond));
        }
    }
    over
}

#[test]
fn trains_of_others_go_evenly_on_bad_lines() {
    for (seed, seen, odd) in watch_many(LineQuality::BAD, 1..=8) {
        let over = over_the_limits(&seen, odd);
        assert!(over.is_empty(), "line {seed}: {over:#?}");
    }
}

#[test]
fn the_same_line_shows_the_same() {
    let numbers = || {
        let (seen, odd) = watch(LineQuality::BAD, 5);
        let all = seen.iter().map(|one| (one.phases, one.beyond, one.late));
        (all.collect::<Vec<_>>(), odd)
    };
    assert_eq!(numbers(), numbers());
}

/// As a table: beats which weren't a frame, and of each view the most off in pulling away, going evenly and braking, how much too far \[mm\]
/// and how late \[ms\].
#[test]
#[ignore = "a measurement of some 20 s"]
fn many_bad_lines() {
    let (mut over_them, all) = (0, watch_many(LineQuality::BAD, 1..=40));
    for (seed, seen, odd) in &all {
        let views = seen.iter().map(|seen| {
            let [away, even, braking] = seen.phases;
            let (beyond, late) = (seen.beyond, seen.late);
            format!(
                "{:5.1} {:5.1} {:5.1} {beyond:5.1} {late:4.0}",
                away.1, even.1, braking.1
            )
        });
        println!("{seed:3} odd {odd} | {}", views.collect::<Vec<_>>().join(" | "));
        let over = over_the_limits(seen, *odd);
        over_them += u32::from(!over.is_empty());
        for one in over {
            println!("    over the limits: {one}");
        }
    }
    println!("{over_them} of {} lines over the limits", all.len());
}
