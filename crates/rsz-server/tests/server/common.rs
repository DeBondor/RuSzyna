// SPDX-License-Identifier: MPL-2.0
//! A server, players, and waiting for something.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rsz_core::glam::DVec3;
use rsz_core::{Frame, VehicleId};
use rsz_launcher_core::sessions::answer;
use rsz_net::client::{ClientEvent, ClientSession, ClientStage, Ended};
use rsz_net::code::Invitation;
use rsz_net::net::{Client, JoinConfig, NetConfig, Reach};
use rsz_server::config::{ConfigReach, ServerConfig};
use rsz_server::server::{RunningServer, StartOptions, build_vfs};
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::net::{ClientBridge, Terms, channels};
use rsz_sim::{Action, Simulation, walker_of};

pub const SCENERY: &str = "testowo_spacer.scn";
pub const TOKEN: &str = "a-token-for-the-tests-0123456789";
/// An engine without a driver on the free track beside the platform where players come in (that is at 84 m), for `train put`: its name, and how far along the track.
pub fn engine(name: &str, along: u32) -> String {
    format!(
        "trainset none te_a_t2_0359 {along} 0 node -1 0 {name} dynamic testowo tek4_mieta tek4 0 nobody 0 0 enddynamic endtrainset"
    )
}

pub fn testowo() -> PathBuf {
    let content = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
    std::path::absolute(content).unwrap()
}

/// The scenery, read once for the servers and the players of all tests.
pub fn content() -> Arc<Content> {
    static CONTENT: OnceLock<Arc<Content>> = OnceLock::new();
    let read = || {
        let wish = Wish {
            scenery: SCENERY.into(),
            seed: 11,
            ground: GroundDetail::Walk,
            vehicle_models: false,
            ..Wish::default()
        };
        Content::load(build_vfs(&[testowo()]).unwrap(), &wish, &Watch::new()).unwrap()
    };
    Arc::clone(CONTENT.get_or_init(read))
}

/// A server for tests, with all it keeps under `root`.
pub fn config(root: &Path) -> ServerConfig {
    let mut config = ServerConfig::default();
    config.server.name = "Testowo".into();
    config.server.content_dirs = vec![testowo()];
    config.server.seed = 11;
    config.server.threads = Some(1);
    config.session.reach = ConfigReach::Localhost;
    config.session.key_file = root.join("server.key");
    config.session.bans_file = root.join("bans.toml");
    config.session.kept_for_seconds = 60.0;
    config.autosave.interval_seconds = 0;
    config.autosave.dir = root.join("saves");
    config.autosave.keep = 3;
    config.control.port = 0;
    config.control.token = Some(TOKEN.into());
    config.control.token_file = root.join("control.token");
    config.logging.dir = Some(root.join("logs"));
    config
}

pub fn start(config: ServerConfig) -> RunningServer {
    // what is written down, for whoever looks for a fault: RUST_LOG=rsz_sim=debug, and `--nocapture`
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();
    let options = StartOptions {
        content: Some(content()),
        ..StartOptions::default()
    };
    RunningServer::start(config, options).expect("the server starts")
}

/// Gives a command which has to succeed.
pub fn order(server: &RunningServer, line: &str) -> String {
    let reply = server.command(line).unwrap();
    assert!(reply.ok, "{line}: {}", reply.text);
    reply.text
}

/// What `train list` says of a vehicle: how fast it goes \[km/h\], and who drives it.
pub fn seen_in(list: &str, name: &str) -> Option<(f64, String)> {
    let name = format!(" {} ", name.to_lowercase());
    let line = list.lines().find(|line| line.contains(&name))?;
    let after = |key: &str| line.split(key).nth(1);
    let speed = after("speed=")?.split("km/h").next()?.parse().ok()?;
    Some((speed, after("driver=")?.trim().to_owned()))
}

/// Somebody who plays, with a simulation of their own.
pub struct Guest {
    pub client: Client,
    bridge: Option<ClientBridge>,
    pub ended: Option<Ended>,
    /// What was said in the chat.
    pub heard: Vec<String>,
}

impl Guest {
    pub fn join(invitation: &Invitation, name: &str, key: Option<[u8; 32]>) -> Self {
        let mut config = JoinConfig::new(invitation.clone(), name);
        config.channels = channels();
        config.net = NetConfig {
            reach: Reach::Localhost,
            port: None,
            key,
            directory: None,
            ..NetConfig::default()
        };
        Self {
            client: Client::join(config).expect("a socket on 127.0.0.1"),
            bridge: None,
            ended: None,
            heard: Vec::new(),
        }
    }

    fn take(&mut self, event: ClientEvent) {
        match event {
            ClientEvent::Ended(why) => self.ended = Some(why),
            ClientEvent::Chat { text, .. } => self.heard.push(text.to_string()),
            _ => {}
        }
    }

    pub fn step(&mut self) {
        let mut events = Vec::new();
        let mut session = self.client.lock();
        if self.bridge.is_none() {
            while let Some(event) = session.next_event() {
                if let ClientEvent::Welcome(welcome) = &event {
                    let terms = Terms::from_bytes(&welcome.settings).expect("the terms are told");
                    assert_eq!(terms.scenery, SCENERY);
                    self.bridge = Some(ClientBridge::new(content(), terms));
                    session.ready(answer(&welcome.content, &content().files, "", &[]));
                    break;
                }
                events.push(event);
            }
        }
        if let Some(bridge) = &mut self.bridge {
            bridge.step(&mut session);
            assert!(bridge.failure().is_none(), "{:?}", bridge.failure());
            events.extend(bridge.take_events());
        }
        drop(session);
        events.into_iter().for_each(|event| self.take(event));
    }

    pub fn is_playing(&self) -> bool {
        self.client.lock().stage() == ClientStage::Playing && self.simulation().is_some()
    }

    /// Whether it is over and why has been told. The session alone may end between two steps, before anybody has read the reason.
    pub fn is_out(&self) -> bool {
        self.ended.is_some()
    }

    pub fn number(&self) -> u16 {
        self.client.lock().player().0
    }

    pub fn simulation(&self) -> Option<&Simulation> {
        self.bridge.as_ref()?.simulation()
    }

    pub fn simulation_mut(&mut self) -> &mut Simulation {
        let bridge = self.bridge.as_mut().expect("let in");
        bridge.simulation_mut().expect("plays")
    }

    pub fn vehicle(&self, name: &str) -> VehicleId {
        let vehicles = self.simulation().expect("plays").vehicles();
        let found = vehicles
            .find(name)
            .or_else(|| vehicles.find(&name.to_lowercase()));
        found.unwrap_or_else(|| panic!("there is no {name}"))
    }

    pub fn has(&self, vehicle: VehicleId) -> bool {
        self.client.lock().is_own(vehicle)
    }

    pub fn act(&mut self, action: &Action) -> Result<(), rsz_sim::Refusal> {
        let mut session = self.client.lock();
        self.bridge.as_mut().expect("let in").act(&mut session, action)
    }

    pub fn with_session<T>(&mut self, what: impl FnOnce(&mut ClientSession) -> T) -> T {
        what(&mut self.client.lock())
    }

    /// Goes to a vehicle, sits down in a cab of it and has the train in the end. The server checks how fast somebody goes: so the way is made
    /// at the pace of a runner, and only the climb into the cab is left out.
    pub fn drive(&mut self, name: &str, cab: u8) -> VehicleId {
        let vehicle = self.vehicle(name);
        let me = walker_of(self.client.lock().player());
        let side = if cab == 2 { -3.0 } else { 3.0 };
        let mut asked = Instant::now();
        until(60, "a train is given over", || {
            if asked.elapsed() > Duration::from_millis(700) {
                asked = Instant::now();
                let simulation = self.simulation_mut();
                let feet = simulation.folk().feet(me).expect("somebody is there");
                let pose = simulation.vehicles().vehicle(vehicle).unwrap().state.frame.pose();
                let way = pose.to_parent(DVec3::new(2.3, 0.6, side)) - feet;
                tracing::debug!(%feet, %way, "on the way");
                if way.length() > 2.5 {
                    let next = feet + way.clamp_length_max(2.4);
                    simulation.place_person(me, Frame::World, next, 0.0);
                } else {
                    simulation.seat_person(me, vehicle, cab);
                }
            }
            self.step();
            let is_seated = self
                .simulation()
                .and_then(|simulation| simulation.folk().walker(me))
                .is_some_and(|walker| walker.frame == Frame::Vehicle(vehicle));
            // the server has to have seen them there
            if is_seated && asked.elapsed() > Duration::from_millis(500) {
                let done = self.act(&Action::TakeCab { vehicle, cab });
                tracing::debug!(?done, "the cab is asked for");
            }
            // the state of the train has come too, and not only the word that it's theirs
            let player = self.client.lock().player();
            let sits = |simulation: &Simulation| simulation.desks().of_player(player) == Some(vehicle);
            self.has(vehicle) && self.simulation().is_some_and(sits)
        });
        vehicle
    }

    /// Plays on for some time.
    pub fn play(&mut self, seconds: f64) {
        let begun = Instant::now();
        while begun.elapsed().as_secs_f64() < seconds {
            self.step();
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

/// Joins and waits until the world is there.
pub fn guest(server: &RunningServer, name: &str, key: Option<[u8; 32]>) -> Guest {
    let mut guest = Guest::join(&server.invitation, name, key);
    until(30, "somebody plays", || {
        guest.step();
        guest.is_playing()
    });
    guest
}

pub fn until(seconds: u64, what: &str, mut done: impl FnMut() -> bool) {
    let begun = Instant::now();
    while !done() {
        assert!(
            begun.elapsed().as_secs() < seconds,
            "not within {seconds} s: {what}"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
