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
use rsz_sim::{Action, FRAME, Rules, Simulation, walker_of};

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
}

impl Play {
    fn new(line: LineQuality) -> Self {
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
            net: VirtualNet::new(session, 5),
            host: (simulation, host),
            guests: Vec::new(),
            dice: Dice(3),
            beats: 0,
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
                    bridge.step_with(simulation, &mut client.session, beat);
                }
                None => {
                    bridge.step(&mut client.session);
                    *simulation = bridge.take_simulation();
                }
            }
        }
    }

    fn take(&mut self, index: usize, vehicle: VehicleId, cab: u8) {
        let me = walker_of(self.net.clients[index].session.player());
        assert!(self.host.0.seat_person(me, vehicle, cab));
        let own = self.guests[index].0.as_mut().expect("it plays");
        assert!(own.seat_person(me, vehicle, cab));
        for _ in 0..50 {
            self.step();
        }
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
    fn follow(&mut self, simulation: &Simulation, vehicle: VehicleId) {
        let frame = simulation.vehicles().vehicle(vehicle).expect("there").state.frame;
        let step = self
            .last
            .map_or(0.0, |last| (frame.position - last).dot(frame.front));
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
}

/// Drives both trains, and says how evenly each is seen.
fn watch(line: LineQuality, name: &str) -> Vec<Seen> {
    let mut play = Play::new(line);
    let of_guest = vehicle(&play.host.0, "TEK4-007");
    let of_host = vehicle(&play.host.0, "TEK4-012");
    play.take(0, of_guest, 1);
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
    let whole: f64 = PHASES.iter().sum();
    for beat in 0..(whole / FRAME) as u32 {
        let speed = driven(f64::from(beat) * FRAME);
        play.host.0.push_train(of_host, speed);
        let guest = play.guests[0].0.as_mut().expect("it plays");
        guest.push_train(of_guest, speed);
        play.step();
        for (way, (_, machine, vehicle)) in ways.iter_mut().zip(views) {
            way.follow(play.of(machine), vehicle);
        }
    }
    let mut seen = Vec::new();
    let farthest = |way: &Way| way.gone.iter().copied().fold(0.0, f64::max);
    for ((way, (who, ..)), own) in ways.iter().zip(views).zip(own_of) {
        // what is shown is up to half a second old
        let from = [0.0, PHASES[0] + 1.0, PHASES[0] + PHASES[1]];
        let to = [PHASES[0], PHASES[0] + PHASES[1], whole];
        let mut all = [(0.0_f64, 0.0_f64); 3];
        for (rate, name_of_rate) in [(60.0, "60"), (100.0, "100"), (144.0, "144"), (0.0, "uneven")] {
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
            println!(
                "{name:4} | {who:26} | {name_of_rate:6} | {}",
                phases
                    .map(|(rms, most)| format!("{rms:7.2} {most:7.2}"))
                    .join(" | ")
            );
        }
        let (way, own) = (farthest(way), farthest(&ways[own]));
        let beyond = 1000.0 * (way - own);
        println!("{name:4} | {who:26} | went {way:.3} m, {beyond:.2} mm too far");
        seen.push(Seen {
            who,
            phases: all,
            beyond,
        });
    }
    seen
}

/// Beside a train of one's own the others are shown as of now and not as of a moment ago, so they are seen to brake before anybody knows
/// how that ends. The other guest drives nothing.
fn most_beyond(who: &str) -> f64 {
    if who == "a guest sees another guest" {
        1.0
    } else {
        25.0
    }
}

#[test]
fn trains_of_others_go_evenly_on_a_good_line() {
    for seen in watch(LineQuality::GOOD, "good") {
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

#[test]
fn trains_of_others_go_evenly_on_a_bad_line() {
    for seen in watch(LineQuality::BAD, "bad") {
        let who = seen.who;
        let [away, even, braking] = seen.phases;
        assert!(even.1 < 3.0 && even.0 < 0.3, "{who}: {even:?}");
        assert!(away.1 < 4.0 && braking.1 < 4.0, "{who}: {away:?}, {braking:?}");
        assert!(
            seen.beyond < most_beyond(who),
            "{who}: {} mm too far",
            seen.beyond
        );
    }
}
