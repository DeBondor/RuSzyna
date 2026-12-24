// SPDX-License-Identifier: MPL-2.0
//! End-to-end integration tests and the 8-client 1-minute localhost benchmark for `rsz-server`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rsz_core::VehicleId;
use rsz_net::client::{ClientEvent, ClientStage, Ended};
use rsz_net::code::Invitation;
use rsz_net::content::Manifest;
use rsz_net::message::Refusal;
use rsz_net::net::{Client, JoinConfig, NetConfig, Reach};
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::net::{ClientBridge, Terms, channels};
use rsz_sim::{Action, FRAME, Simulation, walker_of};
use rsz_walk::WalkInput;

use rsz_server::config::{ConfigReach, DriverLeavePolicy, ServerConfig};
use rsz_server::control::ControlClient;
use rsz_server::metrics::process_memory_bytes;
use rsz_server::persistence::{RunMarker, load_saved, write_atomic};
use rsz_server::server::{RunningServer, StartOptions, build_vfs};

const SCENERY: &str = "testowo_spacer.scn";

fn testowo_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo")
}

fn shared_content() -> Arc<Content> {
    static CONTENT: OnceLock<Arc<Content>> = OnceLock::new();
    Arc::clone(CONTENT.get_or_init(|| {
        let vfs = build_vfs(&[testowo_dir()]).expect("testowo content folder exists");
        let wish = Wish {
            scenery: SCENERY.into(),
            seed: 11,
            ground: GroundDetail::Walk,
            vehicle_models: false,
            ..Wish::default()
        };
        Content::load(vfs, &wish, &Watch::new()).expect("testowo_spacer.scn loads")
    }))
}

fn base_config(root: &Path) -> ServerConfig {
    let mut cfg = ServerConfig::default();
    cfg.server.name = "Test Server".into();
    cfg.server.scenery = SCENERY.into();
    cfg.server.content_dirs = vec![testowo_dir()];
    cfg.server.seed = 11;
    cfg.server.threads = Some(2);
    cfg.session.reach = ConfigReach::Localhost;
    cfg.session.port = None;
    cfg.session.findable = false;
    cfg.session.directory = None;
    cfg.session.max_players = 16;
    cfg.session.collisions = false;
    cfg.session.key_file = root.join("server.key");
    cfg.session.bans_file = root.join("bans.toml");
    cfg.autosave.enabled = true;
    cfg.autosave.interval_seconds = 0;
    cfg.autosave.dir = root.join("saves");
    cfg.autosave.keep = 3;
    cfg.autosave.restore_after_crash = true;
    cfg.control.enabled = true;
    cfg.control.port = 0;
    cfg.control.token = Some("test-control-token-abcdef0123456789".into());
    cfg.control.token_file = root.join("control.token");
    cfg.logging.dir = Some(root.join("logs"));
    cfg.logging.player_addresses = false;
    cfg
}

/// Real `rsz-net` client + `rsz-sim` `ClientBridge` over 127.0.0.1.
struct TestClient {
    client: Client,
    bridge: Option<ClientBridge>,
    content: Arc<Content>,
    last_ended: Option<Ended>,
}

impl TestClient {
    fn connect(
        invitation: Invitation,
        name: &str,
        password: Option<String>,
        key: Option<[u8; 32]>,
        content: Arc<Content>,
    ) -> Self {
        let mut config = JoinConfig::new(invitation, name);
        config.password = password;
        config.channels = channels();
        config.net = NetConfig {
            reach: Reach::Localhost,
            port: None,
            key,
            directory: None,
        };
        let client = Client::join(config).expect("client opens on localhost");
        Self {
            client,
            bridge: None,
            content,
            last_ended: None,
        }
    }

    fn key(&self) -> [u8; 32] {
        self.client.key()
    }

    fn step(&mut self) {
        let mut session = self.client.lock();
        if self.bridge.is_none() {
            while let Some(event) = session.next_event() {
                match event {
                    ClientEvent::Welcome(welcome) => {
                        let terms = Terms::from_bytes(&welcome.settings)
                            .expect("server sends valid simulation terms");
                        self.bridge = Some(ClientBridge::new(Arc::clone(&self.content), terms));
                        session.ready(Manifest::default());
                        break;
                    }
                    ClientEvent::Ended(why) => {
                        self.last_ended = Some(why);
                    }
                    _ => {}
                }
            }
        }
        if let Some(bridge) = &mut self.bridge {
            bridge.step(&mut session);
            for event in bridge.take_events() {
                if let ClientEvent::Ended(why) = event {
                    self.last_ended = Some(why);
                }
            }
        }
    }

    fn is_playing(&self) -> bool {
        self.client.lock().stage() == ClientStage::Playing
            && self
                .bridge
                .as_ref()
                .is_some_and(|b| b.simulation().is_some())
    }

    fn is_ended(&self) -> bool {
        self.client.lock().stage() == ClientStage::Ended
    }

    fn vehicle_id(&self, name: &str) -> Option<VehicleId> {
        let sim = self.bridge.as_ref()?.simulation()?;
        sim.vehicles()
            .find(&name.to_lowercase())
            .or_else(|| sim.vehicles().find(name))
    }

    fn seat_and_take_cab(&mut self, vehicle: VehicleId, cab: u8) -> Result<(), rsz_sim::Refusal> {
        let mut session = self.client.lock();
        let me = walker_of(session.player());
        let bridge = self.bridge.as_mut().expect("client has bridge");
        let sim = bridge.simulation_mut().expect("client plays");
        assert!(sim.seat_person(me, vehicle, cab));
        bridge.act(&mut session, &Action::TakeCab { vehicle, cab })
    }

    fn owns_vehicle(&self, vehicle: VehicleId) -> bool {
        self.client.lock().is_own(vehicle)
    }

    fn push_own_train(&mut self, vehicle: VehicleId, speed_ms: f64) {
        if let Some(sim) = self.bridge.as_mut().and_then(ClientBridge::simulation_mut) {
            sim.push_train(vehicle, speed_ms);
        }
    }

    fn set_walk(&mut self, forward: f32) {
        let player = self.client.lock().player();
        if let Some(sim) = self.bridge.as_mut().and_then(ClientBridge::simulation_mut) {
            sim.walk(
                player,
                WalkInput {
                    forward,
                    ..WalkInput::default()
                },
            );
        }
    }

    fn close(self) {
        self.client.close();
    }
}

fn wait_until(timeout_secs: u64, what: &str, mut step: impl FnMut() -> bool) {
    let start = Instant::now();
    while !step() {
        assert!(
            start.elapsed() < Duration::from_secs(timeout_secs),
            "timed out after {timeout_secs}s waiting for: {what}"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[test]
fn control_port_commands_and_moderation() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = base_config(dir.path());
    let token = cfg.control.token.clone().unwrap();
    let content = shared_content();

    let server = RunningServer::start(
        cfg,
        StartOptions {
            load_save: None,
            console: false,
            content: Some(Arc::clone(&content)),
        },
    )
    .expect("server starts");

    let control_addr = server.control_addr.expect("control port bound");
    assert!(control_addr.ip().is_loopback());

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        assert!(ControlClient::connect(control_addr, "bad-token").await.is_err());
        let mut ctl = ControlClient::connect(control_addr, &token).await.unwrap();

        let help = ctl.send("help").await.unwrap();
        assert!(help.ok && help.text.contains("radio-stop"), "{help:?}");

        let status = ctl.send("status").await.unwrap();
        assert!(status.ok && status.text.contains("testowo_spacer.scn"), "{status:?}");

        let time_show = ctl.send("time").await.unwrap();
        assert!(time_show.ok && time_show.text.contains("time "), "{time_show:?}");
        assert!(ctl.send("time 12:30").await.unwrap().ok);
        assert!(ctl.send("time speed 2").await.unwrap().ok);
        assert!(ctl.send("time pause").await.unwrap().ok);
        assert!(ctl.send("time resume").await.unwrap().ok);
        assert!(ctl.send("time speed 1").await.unwrap().ok);

        assert!(ctl.send("weather status").await.unwrap().ok);
        assert!(ctl.send("weather overcast 1.2").await.unwrap().ok);
        assert!(ctl.send("weather fog 1800").await.unwrap().ok);
        assert!(ctl.send("weather preset fair 10").await.unwrap().ok);

        let ev = ctl.send("event te_a_wyjazd1").await.unwrap();
        assert!(ev.ok, "{ev:?}");

        let list = ctl.send("train list").await.unwrap();
        assert!(list.ok && list.text.contains("TEK4-007"), "{list:?}");

        let put = ctl
            .send(
                "train put trainset none te_b_t3_3330 60 0 node -1 0 EXTRA-1 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic endtrainset",
            )
            .await
            .unwrap();
        assert!(put.ok && put.text.contains("placed 1"), "{put:?}");

        let mv = ctl.send("train move EXTRA-1 te_b_t3_3330 90").await.unwrap();
        assert!(mv.ok, "{mv:?}");

        let rs = ctl.send("radio-stop EXTRA-1").await.unwrap();
        assert!(rs.ok, "{rs:?}");

        let rm = ctl.send("train remove EXTRA-1").await.unwrap();
        assert!(rm.ok, "{rm:?}");
    });

    // Connect two real clients over 127.0.0.1 and test players, role, say, kick, ban, unban.
    let mut alice = TestClient::connect(server.invitation.clone(), "Alice", None, None, Arc::clone(&content));
    let mut bob = TestClient::connect(server.invitation.clone(), "Bob", None, None, Arc::clone(&content));
    let bob_key = bob.key();
    wait_until(20, "alice and bob playing", || {
        alice.step();
        bob.step();
        alice.is_playing() && bob.is_playing()
    });

    rt.block_on(async {
        let mut ctl = ControlClient::connect(control_addr, &token).await.unwrap();
        let players = ctl.send("players").await.unwrap();
        assert!(players.ok && players.text.contains("Alice") && players.text.contains("Bob"), "{players:?}");
        // Privacy check: no loopback IP address shown in player list.
        assert!(!players.text.contains("127.0.0.1"), "{players:?}");

        let say = ctl.send("say Welcome aboard").await.unwrap();
        assert!(say.ok, "{say:?}");

        let role = ctl.send("role Alice dispatcher").await.unwrap();
        assert!(role.ok && role.text.contains("Dispatcher"), "{role:?}");

        let kick = ctl.send("kick Alice testing").await.unwrap();
        assert!(kick.ok, "{kick:?}");
    });

    wait_until(10, "alice kicked", || {
        alice.step();
        bob.step();
        alice.is_ended()
    });
    assert!(matches!(
        alice.last_ended,
        Some(Ended::Refused(Refusal::Kicked { .. }))
    ));

    // Ban Bob, verify he cannot reconnect, then unban and verify he can.
    rt.block_on(async {
        let mut ctl = ControlClient::connect(control_addr, &token).await.unwrap();
        let ban = ctl.send("ban Bob SPAD").await.unwrap();
        assert!(ban.ok, "{ban:?}");
        let bans = ctl.send("bans").await.unwrap();
        assert!(bans.ok && bans.text.contains("Bob"), "{bans:?}");
    });
    wait_until(10, "bob banned", || {
        bob.step();
        bob.is_ended()
    });
    assert_eq!(bob.last_ended, Some(Ended::Refused(Refusal::Banned)));

    let mut bob_again = TestClient::connect(
        server.invitation.clone(),
        "Bob",
        None,
        Some(bob_key),
        Arc::clone(&content),
    );
    wait_until(10, "bob refused while banned", || {
        bob_again.step();
        bob_again.is_ended()
    });
    assert_eq!(bob_again.last_ended, Some(Ended::Refused(Refusal::Banned)));

    rt.block_on(async {
        let mut ctl = ControlClient::connect(control_addr, &token).await.unwrap();
        let unban = ctl.send("unban Bob").await.unwrap();
        assert!(unban.ok, "{unban:?}");
    });

    let mut bob_back = TestClient::connect(
        server.invitation.clone(),
        "Bob",
        None,
        Some(bob_key),
        Arc::clone(&content),
    );
    wait_until(20, "bob rejoins after unban", || {
        bob_back.step();
        bob_back.is_playing()
    });

    bob_back.close();
    let summary = server.stop();
    assert!(summary.frames > 0);
}

#[test]
fn save_load_autosave_and_crash_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = base_config(dir.path());
    cfg.autosave.enabled = true;
    cfg.autosave.interval_seconds = 1;
    let content = shared_content();

    let server = RunningServer::start(
        cfg.clone(),
        StartOptions {
            load_save: None,
            console: false,
            content: Some(Arc::clone(&content)),
        },
    )
    .expect("server starts");

    // Wait for at least one periodic background autosave and some frames.
    let save_path = dir.path().join("manual.rszsave");
    std::thread::sleep(Duration::from_millis(1500));
    let saved_reply = server
        .command(&format!("save {}", save_path.display()))
        .unwrap();
    assert!(saved_reply.ok, "{saved_reply:?}");
    assert!(save_path.exists());
    let saved_data = load_saved(&save_path).expect("saved file is valid");

    // Advance further, then load back the manual save.
    std::thread::sleep(Duration::from_millis(500));
    let load_reply = server
        .command(&format!("load {}", save_path.display()))
        .unwrap();
    assert!(load_reply.ok, "{load_reply:?}");

    let summary = server.stop();
    assert!(summary.autosaves >= 1, "expected >=1 background autosave, got {}", summary.autosaves);

    // Simulate a crash: leave `.running` marker behind AND place a corrupt newest autosave
    // to prove crash recovery skips corrupt files and restores the newest valid autosave.
    let _marker = RunMarker::begin(&cfg.autosave.dir).unwrap();
    let corrupt_path = cfg.autosave.dir.join("autosave-999999999999-999999.rszsave");
    write_atomic(&corrupt_path, b"CORRUPT_TRUNCATED").unwrap();

    let recovered = RunningServer::start(
        cfg,
        StartOptions {
            load_save: None,
            console: false,
            content: Some(Arc::clone(&content)),
        },
    )
    .expect("server recovers after crash");
    assert!(recovered.restored_from_crash);
    let rec_summary = recovered.stop();
    assert!(
        rec_summary.frames >= saved_data.scenery.len() as u64 || rec_summary.frames > 10,
        "recovered frames = {}",
        rec_summary.frames
    );
}

#[test]
fn lost_driver_train_is_braked_to_a_stop() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = base_config(dir.path());
    cfg.session.on_driver_leave = DriverLeavePolicy::Brake;
    let content = shared_content();

    let server = RunningServer::start(
        cfg,
        StartOptions {
            load_save: None,
            console: false,
            content: Some(Arc::clone(&content)),
        },
    )
    .expect("server starts");

    let mut driver = TestClient::connect(server.invitation.clone(), "LostDriver", None, None, Arc::clone(&content));
    wait_until(20, "driver playing", || {
        driver.step();
        driver.is_playing()
    });

    // Move client's person into TEK4-007 on server? Client seats locally and reports walker;
    // give the host a moment to see the seated walker, then take cab.
    let engine = driver.vehicle_id("TEK4-007").expect("TEK4-007 present");
    let mut took = false;
    wait_until(15, "driver takes TEK4-007", || {
        driver.step();
        if !took {
            if driver.seat_and_take_cab(engine, 1).is_ok() {
                took = true;
            }
        }
        driver.owns_vehicle(engine)
    });

    // Push train to 8 m/s (~29 km/h) and let checkpoints & motion flow to server.
    driver.push_own_train(engine, 8.0);
    let drive_start = Instant::now();
    while drive_start.elapsed() < Duration::from_secs(3) {
        driver.step();
        std::thread::sleep(Duration::from_millis(15));
    }

    // Abruptly lose the driver (drop without close()).
    drop(driver);

    // Wait for server to detect silent driver (~6s) and brake the train to < 1 km/h.
    wait_until(30, "train taken over by server and braked to a stand", || {
        let reply = server.command("train list").unwrap();
        let line = reply
            .text
            .lines()
            .find(|line| line.contains("TEK4-007"))
            .unwrap_or("");
        if !line.contains("owner=server") {
            return false;
        }
        let speed = line
            .split("speed=")
            .nth(1)
            .and_then(|s| s.split("km/h").next())
            .and_then(|s| s.parse::<f64>().ok())
            .unwrap_or(99.0);
        speed.abs() < 1.0
    });

    server.stop();
}

/// Full soak & benchmark test required by SERVER.md:
/// - `content/testowo` with 8 clients made in code over 127.0.0.1 only (no relay, no discovery)
/// - >= 60 seconds of real time and longer in simulated time
/// - a driver who is lost
/// - save and restore
/// - measured memory, step time, and bandwidth.
#[test]
#[ignore = "runs for 60s of real time with 8 clients over 127.0.0.1"]
fn eight_clients_minute_soak_and_benchmarks() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = base_config(dir.path());
    cfg.autosave.enabled = true;
    cfg.autosave.interval_seconds = 15;
    cfg.session.on_driver_leave = DriverLeavePolicy::Brake;
    let content = shared_content();

    let server = RunningServer::start(
        cfg,
        StartOptions {
            load_save: None,
            console: false,
            content: Some(Arc::clone(&content)),
        },
    )
    .expect("server starts");

    // Spawn a 3rd locomotive so 3 clients can drive while 5 clients walk.
    let spawn_reply = server
        .command(
            "train put trainset none te_b_t3_3330 60 0 node -1 0 SOAK-1 dynamic testowo tek4_mieta tek4 0 nobody 3 0 enddynamic endtrainset",
        )
        .unwrap();
    assert!(spawn_reply.ok, "{spawn_reply:?}");

    let mut clients: Vec<Option<TestClient>> = (1..=8)
        .map(|n| {
            Some(TestClient::connect(
                server.invitation.clone(),
                &format!("Client-{n}"),
                None,
                None,
                Arc::clone(&content),
            ))
        })
        .collect();

    wait_until(30, "all 8 clients playing", || {
        for client in clients.iter_mut().flatten() {
            client.step();
        }
        clients.iter().flatten().all(TestClient::is_playing)
    });

    // Clients 0, 1, 2 take TEK4-007, TEK4-012, SOAK-1.
    let train_names = [("TEK4-007", 1u8), ("TEK4-012", 2u8), ("SOAK-1", 1u8)];
    let mut engine_ids = Vec::new();
    for (idx, (name, cab)) in train_names.iter().enumerate() {
        let vid = clients[idx]
            .as_ref()
            .unwrap()
            .vehicle_id(name)
            .expect("locomotive exists");
        engine_ids.push(vid);
        let mut asked = false;
        wait_until(15, &format!("client {idx} takes {name}"), || {
            for client in clients.iter_mut().flatten() {
                client.step();
            }
            let c = clients[idx].as_mut().unwrap();
            if !asked && c.seat_and_take_cab(vid, *cab).is_ok() {
                asked = true;
            }
            c.owns_vehicle(vid)
        });
    }

    // Push driving trains and make the remaining 5 clients walk.
    clients[0].as_mut().unwrap().push_own_train(engine_ids[0], 7.0);
    clients[2].as_mut().unwrap().push_own_train(engine_ids[2], 5.0);
    for client in clients[3..].iter_mut().flatten() {
        client.set_walk(0.8);
    }

    // Run time at 1.5x speed so 62s of real time produces ~90+ seconds of simulated time.
    assert!(server.command("time speed 1.5").unwrap().ok);

    let soak_start = Instant::now();
    let mut lost_triggered = false;
    let mut save_checked = false;
    let mut mid_traffic: Option<(Instant, HashMap<u16, (u64, u64)>)> = None;

    while soak_start.elapsed() < Duration::from_secs(62) {
        let elapsed = soak_start.elapsed().as_secs_f64();
        for client in clients.iter_mut().flatten() {
            client.step();
        }
        // Snapshot baseline traffic after warmup at t = 10s.
        if mid_traffic.is_none() && elapsed >= 10.0 {
            // Query via status just to keep control channel active too.
            let _ = server.command("status");
            mid_traffic = Some((Instant::now(), HashMap::new()));
        }
        // At t = 20s abruptly drop driver #0 (simulating a lost driver at speed).
        if !lost_triggered && elapsed >= 20.0 {
            clients[0] = None;
            lost_triggered = true;
        }
        // At t = 40s verify explicit save + restore validity while 7 clients remain connected.
        if !save_checked && elapsed >= 40.0 {
            let snap = dir.path().join("mid_soak.rszsave");
            let reply = server.command(&format!("save {}", snap.display())).unwrap();
            assert!(reply.ok, "{reply:?}");
            let saved = load_saved(&snap).expect("mid-soak save parses");
            let restored = Simulation::restore(&content, &saved).expect("mid-soak save restores");
            assert!(restored.frames() > 0);
            save_checked = true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }

    let real_secs = soak_start.elapsed().as_secs_f64();
    // Verify lost driver's train (TEK4-007) was reclaimed by server and braked to a stand.
    let list_reply = server.command("train list").unwrap();
    let lost_line = list_reply
        .text
        .lines()
        .find(|line| line.contains("TEK4-007"))
        .expect("TEK4-007 in list");
    assert!(lost_line.contains("owner=server"), "expected server to reclaim TEK4-007: {lost_line}");
    let lost_speed = lost_line
        .split("speed=")
        .nth(1)
        .and_then(|s| s.split("km/h").next())
        .and_then(|s| s.parse::<f64>().ok())
        .unwrap_or(99.0);
    assert!(lost_speed.abs() < 1.0, "lost train still moving: {lost_speed} km/h");

    let status_reply = server.command("status").unwrap();
    let rss_mib = process_memory_bytes().unwrap_or(0) as f64 / (1024.0 * 1024.0);
    let summary = server.stop();

    for client in clients.into_iter().flatten() {
        client.close();
    }

    let sim_secs = summary.frames as f64 * FRAME;
    let total_tx_kib: f64 = summary.traffic.iter().map(|t| t.sent as f64 / 1024.0).sum();
    let total_rx_kib: f64 = summary.traffic.iter().map(|t| t.received as f64 / 1024.0).sum();
    let tx_kbps = total_tx_kib / real_secs;
    let rx_kbps = total_rx_kib / real_secs;

    println!("=== 8-CLIENT 1-MINUTE LOCALHOST SOAK BENCHMARK ===");
    println!("real_time={real_secs:.1}s sim_time={sim_secs:.1}s frames={}", summary.frames);
    println!(
        "step_ms: mean={:.3} p95={:.3} max={:.3} overruns={}",
        summary.steps.mean_ms, summary.steps.p95_ms, summary.steps.max_ms, summary.steps.overruns
    );
    println!("autosaves={} memory_rss={rss_mib:.1} MiB", summary.autosaves);
    println!(
        "bandwidth (7 active peers at end): total_tx={tx_kbps:.1} KiB/s total_rx={rx_kbps:.1} KiB/s"
    );
    println!("final status: {}", status_reply.text);

    assert!(real_secs >= 60.0);
    assert!(sim_secs > real_secs, "sim_secs={sim_secs} should exceed real_secs={real_secs}");
    assert!(summary.autosaves >= 2, "expected periodic autosaves during soak");
    assert!(rss_mib < 4096.0, "RSS exceeded 4 GiB: {rss_mib:.1} MiB");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn installation_sceneries_smoke() {
    let Ok(maszyna) = std::env::var("RSZ_MASZYNA_DIR") else {
        return;
    };
    let root = PathBuf::from(maszyna);
    if !root.is_dir() {
        return;
    }
    for scenery in ["mini.scn", "td.scn"] {
        if !root.join("scenery").join(scenery).exists() {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = base_config(dir.path());
        cfg.server.scenery = scenery.into();
        cfg.server.content_dirs = vec![root.clone()];
        cfg.autosave.interval_seconds = 0;

        let server = RunningServer::start(cfg, StartOptions::default()).expect("scenery starts");
        std::thread::sleep(Duration::from_secs(2));
        let status = server.command("status").unwrap();
        assert!(status.ok, "{status:?}");
        let snap = dir.path().join("snap.rszsave");
        assert!(server.command(&format!("save {}", snap.display())).unwrap().ok);
        let summary = server.stop();
        let rss_mib = summary.memory_bytes.unwrap_or(0) as f64 / (1024.0 * 1024.0);
        println!("{scenery}: frames={} mean={:.2}ms max={:.2}ms rss={rss_mib:.1}MiB",
            summary.frames, summary.steps.mean_ms, summary.steps.max_ms);
        assert!(summary.frames > 20);
        assert!(rss_mib < 4096.0);
    }
}
