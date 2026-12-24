// SPDX-License-Identifier: MPL-2.0
//! A server, players, and waiting for something.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rsz_core::VehicleId;
use rsz_net::client::{ClientEvent, ClientSession, ClientStage, Ended};
use rsz_net::code::Invitation;
use rsz_net::content::Manifest;
use rsz_net::net::{Client, JoinConfig, NetConfig, Reach};
use rsz_server::config::{ConfigReach, ServerConfig};
use rsz_server::server::{RunningServer, StartOptions, build_vfs};
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::net::{ClientBridge, Terms, channels};
use rsz_sim::{Action, Simulation, walker_of};

pub const SCENERY: &str = "testowo_spacer.scn";
pub const TOKEN: &str = "a-token-for-the-tests-0123456789";
/// An engine more, on a track which is free.
pub const EXTRA: &str = "trainset none te_b_t3_3330 60 0 node -1 0 EXTRA-1 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic endtrainset";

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
    let line = list.lines().find(|line| line.contains(&format!(" {name} ")))?;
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
                    session.ready(Manifest::default());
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

    pub fn is_out(&self) -> bool {
        self.client.lock().stage() == ClientStage::Ended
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

    /// Sits down in a cab and has the train in the end. The person is put there on their own machine; the server believes it, for it's
    /// the first it hears of them, or not at once.
    pub fn drive(&mut self, name: &str, cab: u8) -> VehicleId {
        let vehicle = self.vehicle(name);
        let me = walker_of(self.client.lock().player());
        assert!(self.simulation_mut().seat_person(me, vehicle, cab));
        let mut asked = Instant::now() - Duration::from_secs(9);
        until(30, "a train is given over", || {
            if asked.elapsed() > Duration::from_secs(2) {
                asked = Instant::now();
                let simulation = self.simulation_mut();
                simulation.seat_person(me, vehicle, cab);
                let _ = self.act(&Action::TakeCab { vehicle, cab });
            }
            self.step();
            self.has(vehicle)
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
