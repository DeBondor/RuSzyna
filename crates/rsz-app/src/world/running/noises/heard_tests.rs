// SPDX-License-Identifier: MPL-2.0
//! What people in and beside a train hear of it, measured in the mixer: whoever drives, an assistant who stands in the cab, and passengers
//! in the cars behind, on the machine which moves the train and on that of somebody else in the session. No device is opened.
//!
//! With a train of an installation: `cargo test -p rsz-app --lib heard_tests -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`.
//! `RSZ_HEARD` names a file which gets the tables.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

use rsz_core::glam::DQuat;
use rsz_net::content::Manifest;
use rsz_net::roles::Role;
use rsz_net::virtual_net::{LineQuality, VirtualNet};
use rsz_net::{ClientConfig, HostConfig, HostSession};
use rsz_sim::net::{ClientBridge, HostBridge, Stage, Terms, channels};
use rsz_sim::{FRAME, walker_of};
use rsz_vehicle_def::cab::CabPlace;
use rsz_walk::VehicleMotion;

use super::*;
use crate::camera::{Shot, View};
use crate::content::files::{mount, own_world};
use crate::content::{Content, Watch, Wish};
use crate::sound::Sound;
use crate::sound::ears::listener;
use crate::sound::running::RunningSound;
use crate::world::WorldSound;
use crate::world::running::kinds::Kinds;
use crate::world::running::{making, panel};
use crate::world::scene::{Scene, VehicleScene, VehicleShake};

mod told;

/// Of the host.
const HOST: PlayerId = PlayerId(0);
/// Somebody without a desk.
const NOBODY: PlayerId = PlayerId(99);
/// A sound this loud is heard, -60 dB.
const HEARD: f64 = 1e-3;
const RATE: f64 = 48_000.0;
/// The first part of the drive.
const BEGIN: &str = "begin";

/// How loud each sound was in each part of the drive.
type Levels = BTreeMap<(&'static str, String), f64>;

/// Somebody who listens.
struct Listener {
    /// What the player here works, if anything.
    me: PlayerId,
    /// Where their head is.
    vehicle: VehicleId,
    head: DVec3,
    ears: Arc<Ears>,
    noises: Noises,
    sound: Sound,
    world: RunningSound,
    /// The energy by the parts of the drive and the sounds.
    energy: Levels,
}

impl Listener {
    fn new(content: &Arc<Content>, me: PlayerId, (vehicle, head): (VehicleId, DVec3)) -> Self {
        let ears = Arc::new(Ears::default());
        Self {
            me,
            vehicle,
            head,
            noises: Noises::new(Arc::clone(&ears), content.files.clone(), 1),
            world: RunningSound::new(content, Arc::clone(&ears)),
            ears,
            sound: Sound::new(Some(content.files.clone())),
            energy: Levels::new(),
        }
    }

    /// A frame of the simulation as they hear it.
    fn hear(
        &mut self,
        simulation: &mut Simulation,
        happenings: &[Happening],
        scene: &mut Scene,
        part: &'static str,
    ) {
        let around = Around {
            me: self.me,
            feet: (Frame::Vehicle(self.vehicle), self.head - DVec3::Y * 1.6),
        };
        for happening in happenings {
            self.noises.hear(simulation, &around, happening);
        }
        self.noises.frame(simulation, &around);
        scene.noises = self.noises.scene();
        let pose = scene.vehicle(self.vehicle).expect("their vehicle").motion.pose;
        let shot = Shot {
            position: pose.to_parent(self.head),
            rotation: pose.rotation * DQuat::from_rotation_y(std::f64::consts::PI),
            inside: Some(self.vehicle),
            view: View::Eyes,
            follows: None,
        };
        let audio = &mut self.sound.audio;
        audio.set_listener(listener(scene, &shot));
        self.world.update(audio, scene, FRAME);
        audio.update(FRAME);
        audio.bank().wait();
        // a click may be over in this very frame
        self.world.take_energies(audio);
        let mut frames = vec![0.0; (FRAME * RATE) as usize * 2];
        audio.render(&mut frames);
        for (_, name, energy) in self.world.take_energies(audio) {
            *self.energy.entry((part, name)).or_default() += energy;
        }
        assert!(self.ears.get().is_some());
    }
}

/// Which machine moves the train.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Driver {
    Host,
    Guest,
}

/// Two machines in a session, with a train one of them moves and people who listen at both.
struct Play {
    content: Arc<Content>,
    kinds: Kinds,
    net: VirtualNet,
    simulation: Simulation,
    host: HostBridge,
    client: ClientBridge,
    driver: Driver,
    lead: VehicleId,
    /// Those at the machine which moves the train, and those at the other one.
    listeners: [Vec<Listener>; 2],
    part: &'static str,
    /// Seconds of each part.
    times: BTreeMap<&'static str, f64>,
    /// What the host sent to the guest and the guest to the host in each part, bytes.
    sent: BTreeMap<&'static str, [usize; 2]>,
}

const PEOPLE: [&str; 4] = [
    "driver",
    "assistant",
    "passenger, next car",
    "passenger, middle car",
];

impl Play {
    fn new(files: Vfs, scenery: &str, train: &[&str], driver: Driver) -> Self {
        let wish = Wish {
            scenery: scenery.into(),
            seed: 1,
            ..Wish::default()
        };
        let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
        let simulated = making::read(&content, &Watch::default()).expect("the simulation can read it");
        let rules = crate::session::rules::of(&Default::default()).for_session();
        let mut simulation = Simulation::new(&simulated, rules.clone());
        let find = |simulation: &Simulation, name: &str| {
            let id = simulation.vehicles().find(&name.to_lowercase());
            id.unwrap_or_else(|| panic!("no {name}"))
        };
        let ids: Vec<VehicleId> = train.iter().map(|name| find(&simulation, name)).collect();
        let lead = ids[0];
        let start = (
            simulation
                .vehicles()
                .vehicle(lead)
                .expect("it")
                .state
                .frame
                .position
                + DVec3::X * 3.0,
            0.0,
        );
        simulation.enter_alone("Host", start.0, start.1);
        simulation.step();
        let terms = Terms::of(&content.simulated_wish, &rules, simulation.frames());
        let config = HostConfig {
            identity: [200; 32],
            session: 77,
            player: Some("Host".into()),
            players: 4,
            role: Role::Moderator,
            scenario: scenery.into(),
            settings: terms.to_bytes(),
            channels: channels(),
            ..HostConfig::default()
        };
        let mut session = HostSession::new(config, 0.0);
        let mut host = HostBridge::new(&mut simulation, &mut session, terms.clone(), start);
        host.pack_at_once();
        let mut net = VirtualNet::new(session, 5);
        let config = ClientConfig {
            name: "Guest".into(),
            identity: [1; 32],
            host: [200; 32],
            channels: channels(),
            ..ClientConfig::default()
        };
        net.join(config, LineQuality::GOOD);
        let mut client = ClientBridge::new(simulated, terms);
        let mut is_ready = false;
        for _ in 0..6000 {
            net.step(0.01);
            host.step(&mut simulation, &mut net.host);
            let session = &mut net.clients[0].session;
            if session.stage() == rsz_net::ClientStage::Loading && !is_ready {
                is_ready = true;
                session.ready(Manifest::default());
            }
            client.step(session);
            assert!(client.failure().is_none(), "{:?}", client.failure());
            if client.stage() == Stage::Playing && client.simulation().is_some() {
                break;
            }
        }
        assert!(client.simulation().is_some(), "the guest plays");
        let kinds = Kinds::new(&content);
        // the people in the cab, and those among the passengers
        let mmd = &simulation.vehicles().vehicle(lead).expect("it").stock.mmd;
        let cab = mmd.cabs.get(CabPlace::Front).expect("a cab");
        let middle = |axis: usize| f64::from(cab.room[0][axis] + cab.room[1][axis]) * 0.5;
        let in_cab = |x: f64| (lead, DVec3::new(x, middle(1) + 1.6, middle(2)));
        let seat = |at: usize| (ids[at.min(ids.len() - 1)], DVec3::new(0.4, 2.3, 1.0));
        let heads = [in_cab(0.5), in_cab(-0.5), seat(1), seat(2)];
        let listeners = [true, false].map(|drives| {
            let people = heads.into_iter().enumerate();
            let people = people.map(|(at, head)| {
                let me = match (drives && at == 0, driver) {
                    (false, _) => NOBODY,
                    (true, Driver::Host) => HOST,
                    (true, Driver::Guest) => net.clients[0].session.player(),
                };
                Listener::new(&content, me, head)
            });
            people.collect()
        });
        let mut play = Self {
            content,
            kinds,
            net,
            simulation,
            host,
            client,
            driver,
            lead,
            listeners,
            part: "ready",
            times: BTreeMap::new(),
            sent: BTreeMap::new(),
        };
        play.take_cab();
        // the guest rides along: who is far away isn't told of what is only heard in the cab
        let me = walker_of(play.net.clients[0].session.player());
        assert!(play.simulation.seat_person(me, lead, 1));
        let own = play.client.simulation_mut().expect("it plays");
        assert!(own.seat_person(me, lead, 1));
        play.quietly(0.5);
        play
    }

    fn take_cab(&mut self) {
        let (lead, cab) = (self.lead, 1);
        let action = Action::TakeCab { vehicle: lead, cab };
        match self.driver {
            Driver::Host => {
                assert!(self.simulation.seat_person(walker_of(HOST), lead, cab));
                self.simulation.act(HOST, &action).expect("the cab is free");
            }
            Driver::Guest => {
                let me = self.net.clients[0].session.player();
                assert!(self.simulation.seat_person(walker_of(me), lead, cab));
                let own = self.client.simulation_mut().expect("it plays");
                assert!(own.seat_person(walker_of(me), lead, cab));
                self.quietly(1.0);
                let session = &mut self.net.clients[0].session;
                self.client.act(session, &action).expect("the cab is free");
            }
        }
        for _ in 0..1000 {
            self.quietly(0.01);
            if self.of_driver().desks().get(lead).is_some() {
                return;
            }
        }
        panic!("the train doesn't come");
    }

    /// The simulation of the machine which moves the train.
    fn of_driver(&self) -> &Simulation {
        match self.driver {
            Driver::Host => &self.simulation,
            Driver::Guest => self.client.simulation().expect("it plays"),
        }
    }

    fn advance(&mut self) {
        self.net.step(0.01);
        self.host.step(&mut self.simulation, &mut self.net.host);
        self.client.step(&mut self.net.clients[0].session);
    }

    /// The time goes on, and nobody listens.
    fn quietly(&mut self, seconds: f64) {
        for _ in 0..(seconds * 100.0).round().max(1.0) as u32 {
            self.advance();
        }
        self.host.take_happenings();
        self.client.take_happenings();
    }

    fn scene(content: &Arc<Content>, kinds: &mut Kinds, simulation: &Simulation) -> Scene {
        let vehicles = simulation.view().vehicles().filter_map(|seen| {
            let motion = simulation.vehicles().motion(seen.id())?;
            Some(VehicleScene {
                id: seen.id(),
                name: seen.name().into(),
                kind: kinds.find(content, seen.vehicle())?,
                motion: VehicleMotion {
                    pose: seen.pose,
                    velocity: motion.velocity,
                    angular_velocity: motion.angular_velocity,
                    acceleration: motion.acceleration,
                },
                shake: VehicleShake::default(),
                parts: Arc::default(),
                doors: Arc::default(),
                coupled: [None; 2],
                lamps: Arc::default(),
                works: Arc::default(),
            })
        });
        let mut scene = Scene {
            vehicles: vehicles.collect(),
            ..Scene::default()
        };
        scene.vehicles.sort_by_key(|vehicle| vehicle.id);
        scene
    }

    /// The time goes on by a frame, and everybody listens.
    fn frame(&mut self) {
        let before = self.net.traffic(0);
        self.advance();
        self.advance();
        let after = self.net.traffic(0);
        let sent = self.sent.entry(self.part).or_default();
        *sent = [sent[0] + after.0 - before.0, sent[1] + after.1 - before.1];
        *self.times.entry(self.part).or_default() += FRAME;
        let happenings = [self.host.take_happenings(), self.client.take_happenings()];
        let guest = self.client.simulation_mut().expect("it plays");
        let machines = [&mut self.simulation, guest].into_iter().zip(happenings);
        for ((simulation, happenings), drives) in
            machines.zip([Driver::Host, Driver::Guest].map(|own| own == self.driver))
        {
            let mut scene = Self::scene(&self.content, &mut self.kinds, simulation);
            // the nearest to the cab says last which cabs are listened to: one machine has one player in the game
            for listener in self.listeners[usize::from(!drives)].iter_mut().rev() {
                listener.hear(simulation, &happenings, &mut scene, self.part);
            }
        }
    }

    fn go(&mut self, part: &'static str, seconds: f64) {
        self.part = part;
        for _ in 0..(seconds / FRAME).round() as u32 {
            self.frame();
        }
    }

    fn key(&mut self, command: Command, phase: Phase) {
        let action = Action::cab(command, phase);
        let done = match self.driver {
            Driver::Host => self.simulation.act(HOST, &action),
            Driver::Guest => {
                let session = &mut self.net.clients[0].session;
                self.client.act(session, &action)
            }
        };
        done.expect("the desk is theirs");
    }

    fn press(&mut self, command: Command, seconds: f64) {
        self.key(command, Phase::Press);
        self.go(self.part, seconds);
        self.key(command, Phase::Release);
        self.go(self.part, 0.06);
    }

    /// The passengers open or shut the doors of all cars, wherever they may.
    fn by_passengers(&mut self, open: bool) {
        let train = self.simulation.vehicles();
        let train = train.train(self.lead, End::Front, Couplings::COUPLER);
        for (vehicle, _) in train {
            let kind = self.simulation.view().kind(vehicle);
            let Some(kind) = kind.filter(|kind| kind.has_walk()) else {
                continue;
            };
            let openings = (0_u16..).zip(&kind.walk().openings);
            let of_side = openings.filter(|(_, own)| matches!(own.kind, OpeningKind::Side(_)));
            for opening in of_side.map(|(number, _)| number).collect::<Vec<_>>() {
                let action = Action::Door {
                    vehicle,
                    opening,
                    open,
                };
                let _ = self.host.order(&mut self.simulation, &mut self.net.host, &action);
            }
        }
    }

    fn speed(&self) -> f64 {
        let body = self.of_driver().vehicles().fleet().vehicle(self.lead);
        body.map_or(0.0, |body| body.state.body.speed)
    }

    /// Does what the assistant says until the train goes so fast \[km/h\].
    fn obey(&mut self, part: &'static str, seconds: f64, speed: f64) -> bool {
        self.part = part;
        let mut held: Option<Command> = None;
        for _ in 0..(seconds * 5.0) as u32 {
            let is_fast = self.speed() >= speed;
            let (lead, driver) = (self.lead, self.driver);
            let (simulation, me) = match driver {
                Driver::Host => (&mut self.simulation, HOST),
                Driver::Guest => {
                    let me = self.net.clients[0].session.player();
                    (self.client.simulation_mut().expect("it plays"), me)
                }
            };
            let advice = simulation.advise(me, rsz_cab::guide::Goal::Moving);
            let advice = advice.map(|advice| panel::advice(simulation, lead, advice));
            let command = advice.and_then(|advice| advice.command);
            let wanted = command.filter(|(_, hold)| *hold && !is_fast).map(|own| own.0);
            if held != wanted {
                if let Some(command) = held {
                    self.key(command, Phase::Release);
                }
                if let Some(command) = wanted {
                    self.key(command, Phase::Press);
                }
                held = wanted;
            }
            if is_fast {
                return true;
            }
            if let Some((command, false)) = command {
                self.press(command, 0.06);
            }
            self.go(part, 0.2);
        }
        false
    }

    /// How loud each sound was, by the parts of the drive.
    fn levels(&self, is_elsewhere: bool, who: usize) -> Levels {
        let energy = &self.listeners[usize::from(is_elsewhere)][who].energy;
        energy
            .iter()
            .map(|((part, name), energy)| {
                let samples = self.times[part] * RATE;
                ((*part, name.clone()), (energy / samples).sqrt())
            })
            .filter(|((part, _), level)| *level > 0.0 && *part != BEGIN)
            .collect()
    }

    /// The sounds as a table: decibels at each of the eight listeners.
    fn table(&self) -> String {
        let all = [false, true].map(|elsewhere| {
            let people = 0..PEOPLE.len();
            people.map(|who| self.levels(elsewhere, who)).collect::<Vec<_>>()
        });
        let mut rows: BTreeSet<&(&'static str, String)> = BTreeSet::new();
        for levels in all.iter().flatten() {
            let heard = levels.iter().filter(|(_, level)| **level > HEARD);
            rows.extend(heard.map(|(row, _)| row));
        }
        let mut text = format!(
            "{:?} drives; dB, first where the train is moved, then at the other machine: {}\n",
            self.driver,
            PEOPLE.join(" | ")
        );
        for row in rows {
            let _ = write!(text, "{:9} {:34}", row.0, row.1);
            for levels in &all {
                for level in levels {
                    let _ = match level.get(row).filter(|level| **level > HEARD * 0.1) {
                        Some(level) => write!(text, " {:6.1}", 20.0 * level.log10()),
                        None => write!(text, "      -"),
                    };
                }
                text.push_str("  |");
            }
            text.push('\n');
        }
        text
    }

    fn tell(&self) {
        let table = self.table();
        let rates = self.sent.iter().map(|(part, sent)| {
            let seconds = self.times[part];
            let [to, from] = sent.map(|bytes| bytes as f64 / seconds);
            format!("{part} {to:.0} and {from:.0} ({seconds:.0} s)")
        });
        let rates = rates.collect::<Vec<_>>().join(", ");
        let table = format!("{table}to the guest and from them, bytes a second: {rates}\n\n");
        println!("{table}");
        if let Some(file) = std::env::var_os("RSZ_HEARD") {
            use std::io::Write as _;
            let file = std::fs::OpenOptions::new().create(true).append(true).open(file);
            let _ = file.map(|mut file| file.write_all(table.as_bytes()));
        }
    }
}

fn own_files() -> Vfs {
    mount(&own_world().expect("our own world"), None, None, false).expect("its files")
}

/// The drive of the comparison: made ready, pulled away, up to a speed, braked, stood, the doors opened and closed after their signal.
fn drive(play: &mut Play, speed: f64) {
    // the sources are made little by little as one comes, so nothing is compared of the first moment
    play.go(BEGIN, 1.0);
    assert!(play.obey("ready", 240.0, 5.0), "it doesn't move");
    play.obey("pull away", 60.0, speed);
    println!("{:.1} km/h", play.speed());
    play.go("ride", 3.0);
    play.part = "brake";
    for _ in 0..30 {
        play.press(Command::MasterControllerDecrease, 0.02);
    }
    play.press(Command::TrainBrakeFullService, 0.2);
    for _ in 0..60 {
        play.go("brake", 1.0);
        if play.speed() < 0.1 {
            break;
        }
    }
    // the last of the brakes, which the other machine hears a moment later
    play.go("stand", 1.5);
    play.part = "doors";
    for command in [Command::DoorPermitLeft, Command::DoorPermitRight] {
        play.press(command, 1.0);
    }
    play.by_passengers(true);
    play.go("doors", 5.0);
    play.part = "close";
    play.press(Command::DoorCloseAll, 1.0);
    play.by_passengers(false);
    play.go("close", 6.0);
}

/// What everybody has to hear, whoever drives and wherever they listen.
fn check(play: &Play, of_passengers: &[(&str, &str)]) {
    let decibels = |level: f64| 20.0 * level.log10();
    for (who, person) in PEOPLE.iter().enumerate() {
        let (here, there) = (play.levels(false, who), play.levels(true, who));
        let mut missing = Vec::new();
        for ((part, name), level) in here.iter().filter(|(_, level)| **level > HEARD) {
            let other = there.get(&(*part, name.clone())).copied().unwrap_or(0.0);
            // the other machine sees the train a moment later, so a part of the drive has some of the one before it there, and what
            // sounds for a moment only, as the buzzer till it is acknowledged, may be shorter or longer by a tenth of a second
            let is_short = name.contains("Gauge") || name.contains("Lamp");
            let slack = if is_short || ["ready", "brake", "stand"].contains(part) {
                15.0
            } else {
                3.0
            };
            if (decibels(other.max(1e-9)) - decibels(*level)).abs() > slack {
                missing.push(format!(
                    "{part} {name} {:.1} and {:.1}",
                    decibels(*level),
                    decibels(other.max(1e-9))
                ));
            }
        }
        assert!(
            missing.is_empty(),
            "the {person} at the other machine hears otherwise: {missing:#?}"
        );
        if who >= 2 {
            for (part, name) in of_passengers {
                let level = there.get(&(*part, (*name).to_owned())).copied().unwrap_or(0.0);
                assert!(
                    level > HEARD,
                    "the {person} doesn't hear {name} as they {part}: {:.1}",
                    decibels(level)
                );
            }
        }
    }
    // who stands beside the driver hears what the driver does
    for is_elsewhere in [false, true] {
        let (driver, beside) = (play.levels(false, 0), play.levels(is_elsewhere, 1));
        for ((part, name), level) in driver.iter().filter(|(_, level)| **level > 3.0 * HEARD) {
            let other = beside.get(&(*part, name.clone())).copied().unwrap_or(0.0);
            assert!(
                other > level * 0.2,
                "{part} {name}: {level} for the driver, {other} beside them"
            );
        }
        let clicks = beside
            .iter()
            .filter(|((_, name), level)| name.starts_with("cab ") && **level > 0.1 * HEARD);
        let clicks: BTreeSet<&str> = clicks.map(|((_, name), _)| &**name).collect();
        assert!(clicks.len() >= 3, "of the cab they only hear {clicks:?}");
    }
}

fn testowo(driver: Driver) {
    let train = ["TEK4-007", "TWP2-011", "TWP2-012"];
    let mut play = Play::new(own_files(), "testowo_jazda.scn", &train, driver);
    drive(&mut play, 30.0);
    play.tell();
    check(
        &play,
        &[
            ("pull away", "tractionmotor:"),
            ("pull away", "converter:"),
            ("ride", "outernoise:"),
            ("doors", "dooropen:"),
            ("close", "doorclose:"),
        ],
    );
}

#[test]
fn a_train_of_the_host_is_heard_by_everybody() {
    testowo(Driver::Host);
}

#[test]
fn a_train_of_the_guest_is_heard_by_everybody() {
    testowo(Driver::Guest);
}

/// The train of the scenery `wrzosy_rpj69110.scn`.
const IMPULS: [&str; 5] = ["45WE-019A", "45WE-019B", "45WE-019C", "45WE-019D", "45WE-019E"];

/// The scenery `td.scn` of the installation with that train, in a folder of its own.
fn with_impuls(game: &Path) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let bytes = std::fs::read(game.join("scenery/td.scn")).expect("the scenery");
    let train: Vec<String> = (IMPULS.iter().enumerate())
        .map(|(at, name)| {
            let kind = &name[name.len() - 1..];
            let who = if at == 0 { "headdriver" } else { "nobody" };
            let couplings = if at == 4 { 39 } else { 255 };
            format!("node -1 0 {name} dynamic pkp\\impuls_v1 {name} 45WE-{kind}_KD 0 {who} {couplings} 0 enddynamic")
        })
        .collect();
    let mut text = Vec::new();
    let mut is_done = false;
    for line in bytes.split(|byte| *byte == b'\n') {
        let start = String::from_utf8_lossy(&line[..line.len().min(80)]).to_lowercase();
        let is_own = start.starts_with("node") && start.contains(" dynamic ");
        if is_own && !is_done {
            is_done = true;
            text.extend(train.join("\n").bytes());
        } else if !is_own {
            text.extend_from_slice(line);
        }
        text.push(b'\n');
    }
    std::fs::create_dir_all(folder.path().join("scenery")).expect("a folder in it");
    std::fs::write(folder.path().join("scenery/rsz_heard.scn"), text).expect("the file");
    folder
}

fn impuls(driver: Driver) {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let game = Path::new(&game);
    let folder = with_impuls(game);
    let files = mount(game, Some(folder.path()), None, false).expect("its files");
    let mut play = Play::new(files, "rsz_heard.scn", &IMPULS, driver);
    drive(&mut play, 40.0);
    play.tell();
    check(
        &play,
        &[
            ("pull away", "tractionmotor:"),
            ("pull away", "inverter:"),
            ("pull away", "converter:"),
            ("ride", "outernoise:"),
            ("doors", "doorpermit:"),
            ("doors", "dooropen:"),
            // the beeping of these doors is in the recording of their closing
            ("close", "doorclose:"),
        ],
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_impuls_of_the_host_is_heard_by_everybody() {
    impuls(Driver::Host);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_impuls_of_the_guest_is_heard_by_everybody() {
    impuls(Driver::Guest);
}
