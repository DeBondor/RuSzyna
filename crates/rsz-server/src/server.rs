// SPDX-License-Identifier: MPL-2.0
//! Core dedicated server runtime: simulation loop, session management, autosave, crash recovery,
//! driver-leave policies, scheduled restarts, and command execution.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rsz_core::glam::DVec3;
use rsz_core::{EventId, PlayerId, TrackId, VehicleId};
use rsz_net::HOST;
use rsz_net::code::{Invitation, SessionCode};
use rsz_net::content::Manifest;
use rsz_net::host::{HostConfig, HostEvent, HostSession};
use rsz_net::message::{ChatScope, RadioSignal, WorldChange};
use rsz_net::net::{Host, NetConfig, Traffic};
use rsz_net::radio::{CHANNELS as RADIO_CHANNELS, RadioKind};
use rsz_net::roles::{Permission, Role};
use rsz_scenery::{TrackKind, Way};
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::net::{HostBridge, Terms, channels};
use rsz_sim::{Action, FRAME, Leaving, Rules, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};
use tokio::sync::{mpsc, oneshot};

use crate::command::{
    AdminCommand, CommandReply, RadioStopTarget, TimeCommand, TrainCommand, WeatherCommand, help_text,
    parse_command,
};
use crate::config::{DriverLeavePolicy, RestartMode, ServerConfig, encode_hex_key};
use crate::control::{ControlServer, PendingCommand, spawn_console};
use crate::log::short_key;
use crate::metrics::{StepMetrics, StepStats, process_memory_bytes};
use crate::persistence::{
    BackgroundSaver, PersistError, RunMarker, latest_valid_autosave, load_bans, load_or_create_key,
    load_or_create_token, load_saved, next_autosave_path, save_bans, save_now,
};
use crate::schedule::{RestartAction, RestartScheduler};

/// Maximum size of a vehicle-set file read by `train put` or `[server].vehicle_set` \[bytes\].
const MAX_VEHICLE_SET_BYTES: usize = 256 * 1024;
/// Target poll interval of the main simulation loop.
const LOOP_POLL: Duration = Duration::from_millis(10);

/// Why the server stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// Stopped by console/control `stop` command or programmatic handle.
    Requested,
    /// Stopped cleanly by an OS signal (`SIGINT` / `SIGTERM`).
    Signal,
    /// Stopped for a scheduled daily restart (`restart.mode = "exit"`).
    ScheduledRestart,
}

/// Errors that can occur when starting the dedicated server.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// Invalid configuration.
    #[error(transparent)]
    Config(#[from] crate::config::ConfigError),
    /// Content folder / VFS error.
    #[error("content error: {0}")]
    Vfs(#[from] rsz_vfs::Error),
    /// Scenery loading error.
    #[error("failed to load scenery: {0}")]
    Load(#[from] rsz_sim::load::LoadError),
    /// Network open error.
    #[error("failed to open network host: {0}")]
    Net(#[from] rsz_net::net::OpenError),
    /// Persistence error.
    #[error(transparent)]
    Persist(#[from] PersistError),
    /// Simulation restore error.
    #[error(transparent)]
    Restore(#[from] rsz_sim::RestoreError),
    /// Control port bind error.
    #[error("failed to bind localhost control port: {0}")]
    Control(std::io::Error),
    /// Vehicle set file error.
    #[error("failed to read vehicle set {path}: {reason}")]
    VehicleSet {
        /// File path.
        path: PathBuf,
        /// Explanation.
        reason: String,
    },
}

/// Snapshot of runtime measurements returned on shutdown or via `status`.
#[derive(Clone, Debug, Default)]
pub struct ServerSummary {
    /// Why the server exited.
    pub reason: Option<StopReason>,
    /// Total frames stepped.
    pub frames: u64,
    /// Step timing statistics.
    pub steps: StepStats,
    /// Total autosaves written in the background.
    pub autosaves: u64,
    /// Whether this boot restored from a crash-recovery autosave.
    pub restored_from_crash: bool,
    /// Process RSS memory \[bytes\] at summary time, if readable.
    pub memory_bytes: Option<u64>,
    /// Final per-player network traffic counters.
    pub traffic: Vec<Traffic>,
}

/// Startup options beyond [`ServerConfig`].
#[derive(Clone, Debug, Default)]
pub struct StartOptions {
    /// Optional explicit save file to restore at startup (`--load`).
    pub load_save: Option<PathBuf>,
    /// Whether to spawn the interactive stdin console reader.
    pub console: bool,
    /// Pre-loaded scenery content (useful in tests to reuse parsed content across restarts).
    pub content: Option<Arc<Content>>,
}

/// Handle to a running dedicated server instance.
pub struct RunningServer {
    /// Direct invitation (public key + addresses).
    pub invitation: Invitation,
    /// Optional 12-character session code (for `Reach::Internet` or custom directory).
    pub code: Option<SessionCode>,
    /// Server public key.
    pub public_key: [u8; 32],
    /// Localhost-only control port address, if enabled.
    pub control_addr: Option<SocketAddr>,
    /// Control port authentication token, if enabled.
    pub control_token: Option<String>,
    /// Whether startup restored from a previous crash autosave.
    pub restored_from_crash: bool,
    stop_flag: Arc<AtomicBool>,
    signal_flag: Arc<AtomicBool>,
    commands: mpsc::Sender<PendingCommand>,
    control: Option<ControlServer>,
    loop_thread: Option<JoinHandle<ServerSummary>>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl RunningServer {
    /// Starts the dedicated server: loads content, restores save if configured, opens the `rsz-net`
    /// host, binds the localhost control port, and spawns the 50 Hz simulation loop.
    pub fn start(config: ServerConfig, options: StartOptions) -> Result<Self, ServerError> {
        config.validate()?;
        let wish = config.wish()?;
        let rules = config.rules();
        let content = match options.content {
            Some(content) => content,
            None => {
                let vfs = build_vfs(&config.server.content_dirs)?;
                tracing::info!(
                    scenery = %config.server.scenery,
                    layers = config.server.content_dirs.len(),
                    "loading scenery"
                );
                Content::load(vfs, &wish, &Watch::new())?
            }
        };

        let start_pos = pick_start_point(&content);
        let (mut simulation, restored_from_crash) =
            init_simulation(&config, &content, &rules, start_pos, options.load_save.as_deref())?;

        // Ensure the internal server authority actor exists so HostBridge::grant_wish and admin
        // commands can act on the simulation even though HostConfig::player is None.
        if simulation.folk().player(HOST).is_none() {
            simulation.enter_alone("Server", start_pos.0, start_pos.1);
        }

        let secret_key = load_or_create_key(&config.session.key_file)?;
        let role_map = config.role_map();
        let (host, bridge) = open_host(&config, &content, &wish, &rules, &mut simulation, start_pos, secret_key, !role_map.is_empty())?;

        let invitation = host.invitation();
        let code = host.code();
        let public_key = match &invitation {
            Invitation::Direct { host, .. } => *host,
            Invitation::Code(_) => [0; 32],
        };

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("rsz-srv-ctl")
            .enable_all()
            .build()
            .map_err(ServerError::Control)?;

        let (cmd_tx, cmd_rx) = mpsc::channel::<PendingCommand>(64);

        let (control, control_addr, control_token) = if config.control.enabled {
            let token = load_or_create_token(config.control.token.as_deref(), &config.control.token_file)?;
            let server = runtime
                .block_on(ControlServer::bind(config.control.port, token.clone(), cmd_tx.clone()))
                .map_err(ServerError::Control)?;
            let addr = server.addr();
            tracing::info!(addr = %addr, "localhost control port listening");
            (Some(server), Some(addr), Some(token))
        } else {
            (None, None, None)
        };

        if options.console {
            spawn_console(cmd_tx.clone());
        }

        let marker = if config.autosave.enabled || config.autosave.restore_after_crash {
            Some(RunMarker::begin(&config.autosave.dir)?)
        } else {
            None
        };

        let stop_flag = Arc::new(AtomicBool::new(false));
        let signal_flag = Arc::new(AtomicBool::new(false));

        let state = ServerLoop {
            config,
            wish,
            rules,
            content,
            start_pos,
            secret_key,
            role_map,
            pending_identities: HashMap::new(),
            simulation,
            host: Some(host),
            bridge,
            restored_from_crash,
            started_at: Instant::now(),
            metrics: StepMetrics::default(),
            saver: BackgroundSaver::start(),
            autosave_seq: 0,
            last_autosave: Instant::now(),
            scheduler: None,
            marker,
            stop_flag: Arc::clone(&stop_flag),
            signal_flag: Arc::clone(&signal_flag),
            stop_reason: None,
            cmd_rx,
        };

        let loop_thread = thread::Builder::new()
            .name("rsz-sim-loop".into())
            .spawn(move || state.run())
            .map_err(ServerError::Control)?;

        tracing::info!(
            invitation = %invitation.link(),
            code = ?code.map(|c| c.to_string()),
            "dedicated server started"
        );

        Ok(Self {
            invitation,
            code,
            public_key,
            control_addr,
            control_token,
            restored_from_crash,
            stop_flag,
            signal_flag,
            commands: cmd_tx,
            control,
            loop_thread: Some(loop_thread),
            runtime: Some(runtime),
        })
    }

    /// Installs Ctrl+C (`SIGINT`) and Unix `SIGTERM` handlers that trigger a clean shutdown.
    pub fn install_signal_handlers(&self) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let stop = Arc::clone(&self.stop_flag);
        let signal = Arc::clone(&self.signal_flag);
        runtime.spawn(async move {
            wait_for_shutdown_signal().await;
            tracing::info!("shutdown signal received, stopping cleanly");
            signal.store(true, Ordering::Release);
            stop.store(true, Ordering::Release);
        });
    }

    /// Sends an administrative command directly to the running server and waits for its reply.
    pub fn command(&self, line: &str) -> Result<CommandReply, String> {
        let (tx, rx) = oneshot::channel();
        self.commands
            .blocking_send(PendingCommand {
                line: line.to_owned(),
                reply: tx,
            })
            .map_err(|_| "server is no longer running".to_owned())?;
        rx.blocking_recv()
            .map_err(|_| "server closed before replying".to_owned())
    }

    /// Requests a clean stop without blocking.
    pub fn request_stop(&self) {
        self.stop_flag.store(true, Ordering::Release);
    }

    /// Requests a clean stop and waits for the server thread, autosaves, and network host to close.
    pub fn stop(mut self) -> ServerSummary {
        self.stop_flag.store(true, Ordering::Release);
        self.wait()
    }

    /// Blocks until the server exits (via `stop`, signal, or scheduled restart) and returns metrics.
    pub fn wait(mut self) -> ServerSummary {
        let summary = self
            .loop_thread
            .take()
            .and_then(|handle| handle.join().ok())
            .unwrap_or_default();
        if let Some(control) = self.control.take() {
            control.close();
        }
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(2));
        }
        summary
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        if let Some(control) = self.control.take() {
            control.close();
        }
        if let Some(handle) = self.loop_thread.take() {
            let _ = handle.join();
        }
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

#[cfg(unix)]
async fn wait_for_shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let mut sigterm = signal(SignalKind::terminate()).ok();
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = async {
            if let Some(ref mut s) = sigterm {
                let _ = s.recv().await;
            } else {
                std::future::pending::<()>().await;
            }
        } => {}
    }
}

#[cfg(not(unix))]
async fn wait_for_shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Builds a layered [`Vfs`] from configured content folders.
pub fn build_vfs(content_dirs: &[PathBuf]) -> Result<Vfs, rsz_vfs::Error> {
    let mut layers = Vec::with_capacity(content_dirs.len());
    for (index, dir) in content_dirs.iter().enumerate() {
        let source = if index == 0 {
            LayerSource::installation(dir)
        } else {
            LayerSource::addon(format!("addon-{index}"), dir)
        };
        layers.push(Arc::new(Layer::scan(source)?));
    }
    Vfs::new(layers)
}

fn pick_start_point(content: &Content) -> (DVec3, f64) {
    if let Some(camera) = content.cameras.values().next() {
        return (camera.position, 0.0);
    }
    if let Some(track) = content
        .network
        .tracks()
        .iter()
        .find(|track| track.way == Way::Rail)
    {
        return (track.middle + DVec3::new(0.0, 1.5, 0.0), 0.0);
    }
    (DVec3::new(0.0, 1.5, 0.0), 0.0)
}

fn init_simulation(
    config: &ServerConfig,
    content: &Arc<Content>,
    rules: &Rules,
    start_pos: (DVec3, f64),
    explicit_load: Option<&Path>,
) -> Result<(Simulation, bool), ServerError> {
    if let Some(path) = explicit_load {
        let saved = load_saved(path)?;
        let sim = Simulation::restore(content, &saved)?;
        tracing::info!(path = %path.display(), frame = sim.frames(), "restored simulation from save");
        return Ok((sim, false));
    }
    if config.autosave.restore_after_crash
        && RunMarker::was_unclean(&config.autosave.dir)
        && let Some((path, saved)) = latest_valid_autosave(&config.autosave.dir)
    {
        match Simulation::restore(content, &saved) {
            Ok(sim) => {
                tracing::warn!(
                    path = %path.display(),
                    frame = sim.frames(),
                    "previous run ended uncleanly; restored latest valid autosave"
                );
                return Ok((sim, true));
            }
            Err(error) => {
                tracing::warn!(
                    path = %path.display(),
                    %error,
                    "latest autosave does not match current scenery; starting fresh"
                );
            }
        }
    }

    let mut simulation = Simulation::new(content, rules.clone());
    simulation.enter_alone("Server", start_pos.0, start_pos.1);

    for path in &config.server.vehicle_set {
        let text = read_vehicle_set_file(path)?;
        if let Err(why) = simulation.act_from_afar(HOST, &Action::Spawn(text)) {
            return Err(ServerError::VehicleSet {
                path: path.clone(),
                reason: format!("failed to place vehicle set: {why:?}"),
            });
        }
        tracing::info!(path = %path.display(), "spawned vehicle set");
    }
    Ok((simulation, false))
}

fn read_vehicle_set_file(path: &Path) -> Result<String, ServerError> {
    let meta = fs::metadata(path).map_err(|error| ServerError::VehicleSet {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })?;
    if meta.len() > MAX_VEHICLE_SET_BYTES as u64 {
        return Err(ServerError::VehicleSet {
            path: path.to_path_buf(),
            reason: format!("file exceeds {MAX_VEHICLE_SET_BYTES} bytes"),
        });
    }
    fs::read_to_string(path).map_err(|error| ServerError::VehicleSet {
        path: path.to_path_buf(),
        reason: error.to_string(),
    })
}

#[allow(clippy::too_many_arguments)]
fn open_host(
    config: &ServerConfig,
    content: &Content,
    wish: &Wish,
    rules: &Rules,
    simulation: &mut Simulation,
    start_pos: (DVec3, f64),
    secret_key: [u8; 32],
    has_role_map: bool,
) -> Result<(Host, HostBridge), ServerError> {
    let terms = Terms::of(wish, rules, simulation.frames());
    let bans = load_bans(&config.session.bans_file)?;
    let host_config = HostConfig {
        player: None,
        password: config.session.password.clone(),
        players: config.session.max_players,
        // Enable JoinRequested notifications internally when fixed roles by key are configured
        // so the server can inspect each player's public key and auto-admit immediately.
        ask: config.session.ask_to_join || has_role_map,
        role: config.session.default_role.into(),
        scenario: config.server.scenery.clone(),
        settings: terms.to_bytes(),
        content: Manifest::default(),
        kept_for: config.session.kept_for_seconds,
        crew: config.session.max_crew,
        player_rate: config.session.player_rate_kbps * 1024.0,
        upload_rate: config.session.upload_rate_kbps * 1024.0,
        state_rate: config.session.state_rate_kbps * 1024.0,
        bans,
        channels: channels(),
        collisions: config.session.collisions,
        ..HostConfig::default()
    };
    let net_config = NetConfig {
        reach: config.session.reach.into(),
        port: config.session.port,
        key: Some(secret_key),
        directory: config.session.directory.clone(),
    };
    let host = Host::open(host_config, net_config)?;
    if config.session.findable
        && let Err(error) = host.set_findable(true)
    {
        tracing::warn!(%error, "could not enable LAN discovery");
    }
    let bridge = {
        let mut session = host.lock();
        register_switch_event_rights(content, &mut session);
        HostBridge::new(simulation, &mut session, terms, start_pos)
    };
    Ok((host, bridge))
}

/// Grants `Permission::Switches` to standard single-switch events (`<track>+`, `<track>-`)
/// so shunters can throw scenery switches cleanly through the map.
fn register_switch_event_rights(content: &Content, session: &mut HostSession) {
    let mut registered = 0usize;
    for track in content.network.tracks() {
        if track.kind == TrackKind::Switch
            && track.way == Way::Rail
            && let Some(name) = track.name.as_deref()
        {
            for suffix in ["+", "-"] {
                if let Some(event) = content.program.event(&format!("{name}{suffix}")) {
                    session.set_event_right(event, Some(Permission::Switches));
                    registered += 1;
                }
            }
        }
    }
    if registered > 0 {
        tracing::debug!(registered, "registered shunter switch event permissions");
    }
}

/// Internal state owned by the dedicated 50 Hz simulation thread.
struct ServerLoop {
    config: ServerConfig,
    wish: Wish,
    rules: Rules,
    content: Arc<Content>,
    start_pos: (DVec3, f64),
    secret_key: [u8; 32],
    role_map: BTreeMap<[u8; 32], Role>,
    /// Recently approved join requests (lowercase name -> public key) for assigning fixed roles.
    pending_identities: HashMap<String, [u8; 32]>,
    simulation: Simulation,
    host: Option<Host>,
    bridge: HostBridge,
    restored_from_crash: bool,
    started_at: Instant,
    metrics: StepMetrics,
    saver: BackgroundSaver,
    autosave_seq: u64,
    last_autosave: Instant,
    scheduler: Option<RestartScheduler>,
    marker: Option<RunMarker>,
    stop_flag: Arc<AtomicBool>,
    signal_flag: Arc<AtomicBool>,
    stop_reason: Option<StopReason>,
    cmd_rx: mpsc::Receiver<PendingCommand>,
}

impl ServerLoop {
    fn run(mut self) -> ServerSummary {
        self.scheduler = Some(RestartScheduler::new(
            &self.config.restart,
            RestartScheduler::now_unix(),
        ));

        while !self.should_stop() {
            let tick_start = Instant::now();

            self.process_commands();
            if self.should_stop() {
                break;
            }
            self.poll_restart();
            if self.should_stop() {
                break;
            }
            self.step_session();
            self.poll_autosave();

            let elapsed = tick_start.elapsed();
            if elapsed < LOOP_POLL {
                thread::sleep(LOOP_POLL - elapsed);
            }
        }

        self.shutdown()
    }

    fn should_stop(&self) -> bool {
        self.stop_reason.is_some() || self.stop_flag.load(Ordering::Acquire)
    }

    fn step_session(&mut self) {
        let Some(host) = self.host.as_ref() else {
            return;
        };
        let mut released_vehicles: Vec<VehicleId> = Vec::new();
        let events: Vec<HostEvent>;
        let step_start = Instant::now();
        let done: u32;
        {
            let mut session = host.lock();
            let before_drivers: Vec<(PlayerId, VehicleId)> = session
                .seats()
                .iter()
                .filter(|seat| session.simulator(seat.vehicle) == seat.player)
                .map(|seat| (seat.player, seat.vehicle))
                .collect();

            done = self.bridge.step(&mut self.simulation, &mut session);
            events = self.bridge.take_events();

            for (_player, vehicle) in before_drivers {
                if session.simulator(vehicle) == HOST {
                    released_vehicles.push(vehicle);
                }
            }
        }
        let step_ms = step_start.elapsed().as_secs_f64() * 1000.0;
        if done > 0 {
            let per_frame = step_ms / f64::from(done);
            for _ in 0..done {
                self.metrics.record(per_frame);
            }
        }
        // Drain simulation happenings so the queue never grows unboundedly.
        let happenings = self.bridge.take_happenings();
        for happening in happenings {
            match happening {
                rsz_sim::Happening::Accident(notice) => {
                    tracing::warn!(?notice, "railway accident occurred");
                }
                rsz_sim::Happening::Script { error: true, text } => {
                    tracing::warn!(%text, "scenery script error");
                }
                _ => {}
            }
        }

        for event in events {
            self.handle_host_event(event);
        }

        if !released_vehicles.is_empty() {
            self.apply_driver_leave_policy(&released_vehicles);
        }
    }

    fn handle_host_event(&mut self, event: HostEvent) {
        let Some(host) = self.host.as_ref() else {
            return;
        };
        match event {
            HostEvent::JoinRequested(request) => {
                let name_key = request.name.to_lowercase();
                let fixed_role = self.role_map.get(&request.identity).copied();
                tracing::info!(
                    request = request.request,
                    player = %request.name,
                    key = %short_key(&request.identity),
                    "join request received"
                );
                if !self.config.session.ask_to_join || fixed_role.is_some() {
                    self.pending_identities.insert(name_key, request.identity);
                    let mut session = host.lock();
                    session.answer_join(request.request, true);
                    // Assign fixed role immediately if the player was added to the roster.
                    if let Some(role) = fixed_role
                        && let Some(player) = session
                            .players()
                            .into_iter()
                            .find(|p| p.name.eq_ignore_ascii_case(&request.name))
                    {
                        session.set_role(player.id, role);
                        tracing::info!(
                            player_id = player.id.0,
                            player = %player.name,
                            ?role,
                            "assigned configured role by public key"
                        );
                    }
                }
            }
            HostEvent::PlayerLost { player } => {
                tracing::info!(player_id = player.0, "player connection lost; holding slot");
            }
            HostEvent::PlayerReturned { player } => {
                tracing::info!(player_id = player.0, "player reconnected");
            }
            HostEvent::PlayerFalters { player } => {
                tracing::warn!(player_id = player.0, "driver silent; server temporarily took train");
            }
            HostEvent::Chat { from, scope, text } => {
                tracing::info!(player_id = from.0, ?scope, message = %text, "chat");
            }
            _ => {}
        }
    }

    fn apply_driver_leave_policy(&mut self, vehicles: &[VehicleId]) {
        let policy = self.config.session.on_driver_leave;
        if policy == DriverLeavePolicy::PlayerChoice {
            return;
        }
        let Some(host) = self.host.as_ref() else {
            return;
        };
        for &vehicle in vehicles {
            match policy {
                DriverLeavePolicy::PlayerChoice => {}
                DriverLeavePolicy::Remove => {
                    let mut session = host.lock();
                    if let Err(why) = self
                        .bridge
                        .act(&mut self.simulation, &mut session, &Action::Remove(vehicle))
                    {
                        tracing::warn!(vehicle = vehicle.0, ?why, "could not remove abandoned train");
                    } else {
                        tracing::info!(vehicle = vehicle.0, "removed train after driver left");
                    }
                }
                DriverLeavePolicy::Brake => {
                    if self.simulation.driver(vehicle).is_some() {
                        self.force_release_mode(vehicle, Leaving::Braked);
                        tracing::info!(vehicle = vehicle.0, "braked train after driver left");
                    }
                }
                DriverLeavePolicy::Ai => {
                    if self.simulation.driver(vehicle).is_none() {
                        self.force_release_mode(vehicle, Leaving::ToComputer);
                        tracing::info!(vehicle = vehicle.0, "handed train to computer driver after driver left");
                    }
                }
            }
        }
    }

    /// Transitions a host-owned vehicle to either `Leaving::Braked` or `Leaving::ToComputer`
    /// through the public cab action API.
    fn force_release_mode(&mut self, vehicle: VehicleId, mode: Leaving) {
        for cab in [1u8, 2, 0] {
            if self
                .simulation
                .act_from_afar(HOST, &Action::TakeCab { vehicle, cab })
                .is_ok()
            {
                let _ = self.simulation.act_from_afar(HOST, &Action::LeaveCab(mode));
                return;
            }
        }
    }

    fn poll_autosave(&mut self) {
        if !self.config.autosave.enabled || self.config.autosave.interval_seconds == 0 {
            return;
        }
        let interval = Duration::from_secs(self.config.autosave.interval_seconds);
        if self.last_autosave.elapsed() < interval {
            return;
        }
        self.last_autosave = Instant::now();
        match self.simulation.save() {
            Ok(saved) => {
                self.autosave_seq += 1;
                let path = next_autosave_path(&self.config.autosave.dir, self.autosave_seq);
                let queued = self.saver.enqueue(
                    saved,
                    path,
                    Some((self.config.autosave.dir.clone(), self.config.autosave.keep)),
                );
                if !queued {
                    tracing::warn!("skipping autosave because previous background write is still busy");
                }
            }
            Err(error) => {
                tracing::error!(%error, "failed to snapshot simulation for autosave");
            }
        }
    }

    fn poll_restart(&mut self) {
        let Some(scheduler) = self.scheduler.as_mut() else {
            return;
        };
        let action = scheduler.poll(RestartScheduler::now_unix());
        match action {
            RestartAction::None => {}
            RestartAction::Warn(seconds) => {
                let message = format!("Scheduled server restart in {seconds} seconds.");
                tracing::info!("{message}");
                if let Some(host) = self.host.as_ref() {
                    host.lock().say(ChatScope::Everybody, &message);
                }
            }
            RestartAction::RestartNow => {
                tracing::info!(mode = ?self.config.restart.mode, "scheduled restart triggered");
                match self.config.restart.mode {
                    RestartMode::Exit => {
                        if let Some(host) = self.host.as_ref() {
                            host.lock().say(ChatScope::Everybody, "Server is restarting now.");
                        }
                        self.stop_reason = Some(StopReason::ScheduledRestart);
                    }
                    RestartMode::Reload => {
                        if let Some(host) = self.host.as_ref() {
                            host.lock()
                                .say(ChatScope::Everybody, "Server is reloading the scenery now.");
                        }
                        if let Err(error) = self.reload_fresh() {
                            tracing::error!(%error, "in-process reload failed; stopping");
                            self.stop_reason = Some(StopReason::ScheduledRestart);
                        } else {
                            self.scheduler = Some(RestartScheduler::new(
                                &self.config.restart,
                                RestartScheduler::now_unix(),
                            ));
                        }
                    }
                }
            }
        }
    }

    fn reload_fresh(&mut self) -> Result<(), ServerError> {
        let mut fresh = Simulation::new(&self.content, self.rules.clone());
        fresh.enter_alone("Server", self.start_pos.0, self.start_pos.1);
        for path in &self.config.server.vehicle_set {
            let text = read_vehicle_set_file(path)?;
            let _ = fresh.act_from_afar(HOST, &Action::Spawn(text));
        }
        self.replace_simulation(fresh)
    }

    fn replace_simulation(&mut self, mut new_sim: Simulation) -> Result<(), ServerError> {
        if new_sim.folk().player(HOST).is_none() {
            new_sim.enter_alone("Server", self.start_pos.0, self.start_pos.1);
        }
        if let Some(old_host) = self.host.take() {
            old_host.close();
        }
        let (host, bridge) = open_host(
            &self.config,
            &self.content,
            &self.wish,
            &self.rules,
            &mut new_sim,
            self.start_pos,
            self.secret_key,
            !self.role_map.is_empty(),
        )?;
        self.simulation = new_sim;
        self.host = Some(host);
        self.bridge = bridge;
        Ok(())
    }

    fn process_commands(&mut self) {
        while let Ok(pending) = self.cmd_rx.try_recv() {
            let reply = match parse_command(&pending.line) {
                Ok(Some(cmd)) => self.execute(cmd),
                Ok(None) => CommandReply::ok(""),
                Err(msg) => CommandReply::err(msg),
            };
            let _ = pending.reply.send(reply);
        }
    }

    fn execute(&mut self, command: AdminCommand) -> CommandReply {
        match command {
            AdminCommand::Players => self.cmd_players(),
            AdminCommand::Kick { target, reason } => self.cmd_kick(&target, &reason),
            AdminCommand::Ban { target, reason } => self.cmd_ban(&target, &reason),
            AdminCommand::Unban { target } => self.cmd_unban(&target),
            AdminCommand::Bans => self.cmd_bans(),
            AdminCommand::Say(message) => {
                if let Some(host) = self.host.as_ref() {
                    host.lock().say(ChatScope::Everybody, &message);
                    tracing::info!(%message, "server broadcast");
                    CommandReply::ok(format!("sent: {message}"))
                } else {
                    CommandReply::err("no active session")
                }
            }
            AdminCommand::Save(path) => self.cmd_save(path),
            AdminCommand::Load(path) => self.cmd_load(&path),
            AdminCommand::Time(time_cmd) => self.cmd_time(time_cmd),
            AdminCommand::Weather(weather_cmd) => self.cmd_weather(weather_cmd),
            AdminCommand::Event(name) => self.cmd_event(&name),
            AdminCommand::Train(train_cmd) => self.cmd_train(train_cmd),
            AdminCommand::RadioStop(target) => self.cmd_radio_stop(target),
            AdminCommand::Role { target, role } => self.cmd_role(&target, role),
            AdminCommand::Status => self.cmd_status(),
            AdminCommand::Stop => {
                self.stop_reason = Some(StopReason::Requested);
                CommandReply::ok("stopping server")
            }
            AdminCommand::Help(topic) => CommandReply::ok(help_text(topic.as_deref())),
        }
    }

    fn cmd_players(&self) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let session = host.lock();
        let players = session.players();
        if players.is_empty() {
            return CommandReply::ok("0 players online");
        }
        let seats = session.seats();
        let mut lines = vec![format!("{} player(s):", players.len())];
        for player in &players {
            let cab = seats
                .iter()
                .find(|seat| seat.player == player.id)
                .map(|seat| {
                    let vname = self
                        .simulation
                        .vehicles()
                        .vehicle(seat.vehicle)
                        .map(|v| v.name().to_owned())
                        .unwrap_or_else(|| format!("#{}", seat.vehicle.0));
                    format!(" cab={vname}")
                })
                .unwrap_or_default();
            let muted = if player.muted { " muted" } else { "" };
            lines.push(format!(
                "  #{} {} role={:?} state={:?} ping={}ms{muted}{cab}",
                player.id.0, player.name, player.role, player.presence, player.ping
            ));
        }
        CommandReply::ok(lines.join("\n"))
    }

    fn resolve_player(session: &HostSession, target: &str) -> Option<(PlayerId, String)> {
        let players = session.players();
        if let Ok(id) = target.parse::<u16>()
            && let Some(found) = players.iter().find(|p| p.id == PlayerId(id))
        {
            return Some((found.id, found.name.to_string()));
        }
        players
            .into_iter()
            .find(|p| p.name.eq_ignore_ascii_case(target))
            .map(|p| (p.id, p.name.to_string()))
    }

    fn cmd_kick(&self, target: &str, reason: &str) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let mut session = host.lock();
        let Some((id, name)) = Self::resolve_player(&session, target) else {
            return CommandReply::err(format!("no player matching '{target}'"));
        };
        if session.kick(id, reason) {
            tracing::info!(player_id = id.0, player = %name, %reason, "kicked player");
            CommandReply::ok(format!("kicked #{}: {name}", id.0))
        } else {
            CommandReply::err(format!("could not kick '{target}'"))
        }
    }

    fn cmd_ban(&self, target: &str, reason: &str) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let mut session = host.lock();
        let Some((id, name)) = Self::resolve_player(&session, target) else {
            return CommandReply::err(format!("no player matching '{target}'"));
        };
        if session.ban(id, reason) {
            let bans = session.bans().to_vec();
            drop(session);
            if let Err(error) = save_bans(&self.config.session.bans_file, &bans) {
                tracing::error!(%error, "failed to persist ban list");
            }
            tracing::info!(player_id = id.0, player = %name, %reason, "banned player");
            CommandReply::ok(format!("banned #{}: {name}", id.0))
        } else {
            CommandReply::err(format!("could not ban '{target}'"))
        }
    }

    fn cmd_unban(&self, target: &str) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let mut session = host.lock();
        let query = target.trim().to_ascii_lowercase();
        let matched: Vec<[u8; 32]> = session
            .bans()
            .iter()
            .filter(|ban| {
                encode_hex_key(&ban.identity).starts_with(&query)
                    || ban.name.to_lowercase() == query
            })
            .map(|ban| ban.identity)
            .collect();
        if matched.is_empty() {
            return CommandReply::err(format!("no ban matching '{target}'"));
        }
        for key in &matched {
            session.unban(key);
        }
        let bans = session.bans().to_vec();
        drop(session);
        if let Err(error) = save_bans(&self.config.session.bans_file, &bans) {
            tracing::error!(%error, "failed to persist ban list");
        }
        tracing::info!(count = matched.len(), "removed ban(s)");
        CommandReply::ok(format!("unbanned {} entry(s)", matched.len()))
    }

    fn cmd_bans(&self) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let session = host.lock();
        let bans = session.bans();
        if bans.is_empty() {
            return CommandReply::ok("no active bans");
        }
        let mut lines = vec![format!("{} ban(s):", bans.len())];
        for ban in bans {
            lines.push(format!(
                "  {} name={} reason={}",
                short_key(&ban.identity),
                ban.name,
                ban.reason
            ));
        }
        CommandReply::ok(lines.join("\n"))
    }

    fn cmd_save(&mut self, path: Option<PathBuf>) -> CommandReply {
        let target = path.unwrap_or_else(|| {
            self.autosave_seq += 1;
            next_autosave_path(&self.config.autosave.dir, self.autosave_seq)
        });
        match self
            .simulation
            .save()
            .map_err(PersistError::from)
            .and_then(|saved| save_now(&saved, &target))
        {
            Ok(bytes) => {
                tracing::info!(path = %target.display(), bytes, "saved simulation state");
                CommandReply::ok(format!("saved {} ({bytes} bytes)", target.display()))
            }
            Err(error) => CommandReply::err(format!("save failed: {error}")),
        }
    }

    fn cmd_load(&mut self, path: &Path) -> CommandReply {
        let saved = match load_saved(path) {
            Ok(saved) => saved,
            Err(error) => return CommandReply::err(format!("load failed: {error}")),
        };
        let restored = match Simulation::restore(&self.content, &saved) {
            Ok(sim) => sim,
            Err(error) => return CommandReply::err(format!("restore failed: {error}")),
        };
        let frame = restored.frames();
        match self.replace_simulation(restored) {
            Ok(()) => {
                tracing::info!(path = %path.display(), frame, "loaded saved simulation");
                CommandReply::ok(format!("loaded {} (frame {frame})", path.display()))
            }
            Err(error) => CommandReply::err(format!("session restart after load failed: {error}")),
        }
    }

    fn cmd_time(&mut self, cmd: TimeCommand) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        match cmd {
            TimeCommand::Show => {
                let time = self.simulation.sky().time();
                let clock = host.lock().world_clock();
                CommandReply::ok(format!(
                    "time {:02}:{:02}:{:04.1} speed={:.2}x paused={} frame={}",
                    time.hour,
                    time.minute,
                    time.second,
                    clock.speed,
                    clock.paused,
                    self.simulation.frames()
                ))
            }
            TimeCommand::SetSeconds(seconds) => {
                let date = self.simulation.sky().world().clock().date();
                let action = Action::Weather(Box::new(rsz_weather::Command::Clock { date, seconds }));
                let mut session = host.lock();
                match self.bridge.act(&mut self.simulation, &mut session, &action) {
                    Ok(()) => CommandReply::ok(format!(
                        "clock set to {:02}:{:02}:{:02}",
                        (seconds as u32) / 3600,
                        ((seconds as u32) / 60) % 60,
                        (seconds as u32) % 60
                    )),
                    Err(why) => CommandReply::err(format!("could not set time: {why:?}")),
                }
            }
            TimeCommand::Speed(speed) => {
                let mut session = host.lock();
                let paused = session.world_clock().paused;
                session.set_clock(speed, paused, None);
                CommandReply::ok(format!("clock speed set to {speed:.2}x"))
            }
            TimeCommand::Pause => {
                let mut session = host.lock();
                let speed = session.world_clock().speed;
                session.set_clock(speed, true, None);
                CommandReply::ok("simulation paused")
            }
            TimeCommand::Resume => {
                let mut session = host.lock();
                let speed = session.world_clock().speed;
                session.set_clock(speed, false, None);
                CommandReply::ok("simulation resumed")
            }
        }
    }

    fn cmd_weather(&mut self, cmd: WeatherCommand) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let weather_cmd = match cmd {
            WeatherCommand::Show => {
                let world = self.simulation.sky().world();
                let told = world.told();
                return CommandReply::ok(format!(
                    "sky={} overcast={:.2} fog={:.0}m temp={:.1}C snow={:.2}m",
                    told.sky.name(),
                    told.overcast,
                    told.fog_range,
                    world.temperature(),
                    world.snow().depth
                ));
            }
            WeatherCommand::Preset { kind, seconds } => rsz_weather::Command::Preset { kind, seconds },
            WeatherCommand::Overcast(value) => rsz_weather::Command::Overcast(value),
            WeatherCommand::Fog(range) => rsz_weather::Command::FogRange(range),
            WeatherCommand::Temperature(temp) => rsz_weather::Command::Temperature(temp),
            WeatherCommand::Text { text, seconds } => rsz_weather::Command::Text { text, seconds },
        };
        let mut session = host.lock();
        match self
            .bridge
            .act(&mut self.simulation, &mut session, &Action::Weather(Box::new(weather_cmd)))
        {
            Ok(()) => CommandReply::ok("weather updated"),
            Err(why) => CommandReply::err(format!("weather command failed: {why:?}")),
        }
    }

    fn cmd_event(&mut self, query: &str) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let event_id = self.resolve_event(query);
        let Some(event_id) = event_id else {
            return CommandReply::err(format!("no event matching '{query}'"));
        };
        let mut session = host.lock();
        match self
            .bridge
            .act(&mut self.simulation, &mut session, &Action::Event(event_id))
        {
            Ok(()) => {
                let name = self
                    .content
                    .program
                    .event_name(event_id)
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| format!("#{}", event_id.0));
                CommandReply::ok(format!("launched event {name} (#{})", event_id.0))
            }
            Err(why) => CommandReply::err(format!("could not launch event: {why:?}")),
        }
    }

    fn resolve_event(&self, query: &str) -> Option<EventId> {
        if let Some(id) = self.content.program.event(query) {
            return Some(id);
        }
        if let Ok(num) = query.parse::<u32>() {
            let id = EventId(num);
            if self.content.program.event_name(id).is_some() {
                return Some(id);
            }
        }
        for idx in 0..self.content.program.event_count() {
            let id = EventId::from(idx);
            if self
                .content
                .program
                .event_name(id)
                .is_some_and(|name| name.eq_ignore_ascii_case(query))
            {
                return Some(id);
            }
        }
        None
    }

    fn resolve_vehicle(&self, query: &str) -> Option<VehicleId> {
        if let Some(id) = self.simulation.vehicles().find(query) {
            return Some(id);
        }
        if let Some(id) = self.simulation.vehicles().find(&query.to_lowercase()) {
            return Some(id);
        }
        if let Ok(num) = query.parse::<u32>() {
            let id = VehicleId(num);
            if self.simulation.vehicles().vehicle(id).is_some() {
                return Some(id);
            }
        }
        self.simulation
            .vehicles()
            .vehicles()
            .find(|v| v.name().eq_ignore_ascii_case(query))
            .map(|v| v.id())
    }

    fn resolve_track(&self, query: &str) -> Option<TrackId> {
        if let Ok(num) = query.parse::<u32>() {
            let id = TrackId(num);
            if self.simulation.network().track(id).is_some() {
                return Some(id);
            }
        }
        for (idx, track) in self.simulation.network().tracks().iter().enumerate() {
            if track
                .name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case(query))
            {
                return Some(TrackId::from(idx));
            }
        }
        None
    }

    fn cmd_train(&mut self, cmd: TrainCommand) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        match cmd {
            TrainCommand::List => {
                let session = host.lock();
                let ids = self.simulation.vehicles().ids();
                if ids.is_empty() {
                    return CommandReply::ok("0 vehicles");
                }
                let mut lines = vec![format!("{} vehicle(s):", ids.len())];
                for id in ids {
                    let Some(vehicle) = self.simulation.vehicles().vehicle(id) else {
                        continue;
                    };
                    let speed = self
                        .simulation
                        .vehicles()
                        .fleet()
                        .vehicle(id)
                        .map_or(0.0, |b| b.state.body.velocity * 3.6);
                    let sim_owner = session.simulator(id);
                    let owner = if sim_owner == HOST {
                        "server".to_owned()
                    } else {
                        format!("player#{}", sim_owner.0)
                    };
                    lines.push(format!(
                        "  #{} {} speed={speed:.1}km/h owner={owner}",
                        id.0,
                        vehicle.name()
                    ));
                }
                CommandReply::ok(lines.join("\n"))
            }
            TrainCommand::Put(spec) => {
                let text = if let Some(path) = spec.strip_prefix("file:") {
                    match read_vehicle_set_file(Path::new(path.trim())) {
                        Ok(text) => text,
                        Err(error) => return CommandReply::err(error.to_string()),
                    }
                } else {
                    let candidate = Path::new(spec.trim());
                    if !spec.contains('\n') && candidate.is_file() {
                        match read_vehicle_set_file(candidate) {
                            Ok(text) => text,
                            Err(error) => return CommandReply::err(error.to_string()),
                        }
                    } else {
                        spec
                    }
                };
                let before = self.simulation.vehicles().ids().len();
                let mut session = host.lock();
                match self
                    .bridge
                    .act(&mut self.simulation, &mut session, &Action::Spawn(text))
                {
                    Ok(()) => {
                        let added = self.simulation.vehicles().ids().len().saturating_sub(before);
                        CommandReply::ok(format!("placed {added} vehicle(s)"))
                    }
                    Err(why) => CommandReply::err(format!("train put failed: {why:?}")),
                }
            }
            TrainCommand::Move {
                vehicle,
                track,
                offset,
            } => {
                let Some(vehicle_id) = self.resolve_vehicle(&vehicle) else {
                    return CommandReply::err(format!("no vehicle matching '{vehicle}'"));
                };
                let Some(track_id) = self.resolve_track(&track) else {
                    return CommandReply::err(format!("no track matching '{track}'"));
                };
                let mut session = host.lock();
                match self.bridge.act(
                    &mut self.simulation,
                    &mut session,
                    &Action::Move {
                        vehicle: vehicle_id,
                        track: track_id,
                        offset,
                    },
                ) {
                    Ok(()) => CommandReply::ok(format!(
                        "moved vehicle #{} to track #{} at {offset:.1}m",
                        vehicle_id.0, track_id.0
                    )),
                    Err(why) => CommandReply::err(format!("train move failed: {why:?}")),
                }
            }
            TrainCommand::Remove { vehicle } => {
                let Some(vehicle_id) = self.resolve_vehicle(&vehicle) else {
                    return CommandReply::err(format!("no vehicle matching '{vehicle}'"));
                };
                let mut session = host.lock();
                // Unseat any player currently aboard this train so removal succeeds cleanly.
                let seated: Vec<PlayerId> = session
                    .seats()
                    .iter()
                    .filter(|seat| session.fleet().are_together(seat.vehicle, vehicle_id))
                    .map(|seat| seat.player)
                    .collect();
                for player in seated {
                    session.unseat(player);
                }
                if session.simulator(vehicle_id) == HOST {
                    // Process any TrainLeft event before removing.
                    let _ = self.bridge.step(&mut self.simulation, &mut session);
                }
                match self
                    .bridge
                    .act(&mut self.simulation, &mut session, &Action::Remove(vehicle_id))
                {
                    Ok(()) => CommandReply::ok(format!("removed train containing #{}", vehicle_id.0)),
                    Err(why) => CommandReply::err(format!("train remove failed: {why:?}")),
                }
            }
        }
    }

    fn cmd_radio_stop(&mut self, target: RadioStopTarget) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let positions: Vec<DVec3> = match target {
            RadioStopTarget::All => {
                let mut places = Vec::new();
                for vehicle in self.simulation.vehicles().vehicles() {
                    let pos = vehicle.state.frame.position;
                    // One stop pulse covers 2 km; avoid redundant duplicates within 500 m.
                    if !places.iter().any(|other: &DVec3| other.distance(pos) < 500.0) {
                        places.push(pos);
                    }
                }
                if places.is_empty() {
                    places.push(self.start_pos.0);
                }
                places
            }
            RadioStopTarget::Vehicle(ref name) => {
                let Some(id) = self.resolve_vehicle(name) else {
                    return CommandReply::err(format!("no vehicle matching '{name}'"));
                };
                let Some(pos) = self
                    .simulation
                    .vehicles()
                    .vehicle(id)
                    .map(|v| v.state.frame.position)
                else {
                    return CommandReply::err(format!("vehicle #{}: position unavailable", id.0));
                };
                vec![pos]
            }
            RadioStopTarget::Position(pos) => vec![pos],
        };
        let mut session = host.lock();
        if matches!(target, RadioStopTarget::All) {
            session.publish(WorldChange::StopAll);
        }
        for pos in &positions {
            let _ = self
                .bridge
                .act(&mut self.simulation, &mut session, &Action::RadioStop(*pos));
            for channel in RADIO_CHANNELS {
                session.send_radio_signal(channel, RadioKind::Station, *pos, RadioSignal::Stop);
            }
        }
        tracing::warn!(zones = positions.len(), "radio-stop transmitted");
        CommandReply::ok(format!("radio-stop sent ({} zone(s))", positions.len()))
    }

    fn cmd_role(&self, target: &str, role: Role) -> CommandReply {
        let Some(host) = self.host.as_ref() else {
            return CommandReply::err("no active session");
        };
        let mut session = host.lock();
        let Some((id, name)) = Self::resolve_player(&session, target) else {
            return CommandReply::err(format!("no player matching '{target}'"));
        };
        session.set_role(id, role);
        tracing::info!(player_id = id.0, player = %name, ?role, "changed player role");
        CommandReply::ok(format!("set role of #{}: {name} to {role:?}", id.0))
    }

    fn cmd_status(&self) -> CommandReply {
        let uptime = self.started_at.elapsed().as_secs();
        let stats = self.metrics.snapshot();
        let time = self.simulation.sky().time();
        let mem = process_memory_bytes()
            .map(|b| format!("{:.1} MiB", b as f64 / (1024.0 * 1024.0)))
            .unwrap_or_else(|| "n/a".into());
        let (players, sent_kib, recv_kib) = match self.host.as_ref() {
            Some(host) => {
                let count = host.lock().players().len();
                let traffic = host.traffic();
                let sent: u64 = traffic.iter().map(|t| t.sent).sum();
                let recv: u64 = traffic.iter().map(|t| t.received).sum();
                (count, sent as f64 / 1024.0, recv as f64 / 1024.0)
            }
            None => (0, 0.0, 0.0),
        };
        CommandReply::ok(format!(
            "server={} scenery={} uptime={}s sim_time={:02}:{:02}:{:02} frames={} ({:.1}s) \
             players={} vehicles={} step_ms=mean:{:.2}/p95:{:.2}/max:{:.2} overruns={} \
             autosaves={} rss={} net_kib=tx:{sent_kib:.1}/rx:{recv_kib:.1}",
            self.config.server.name,
            self.config.server.scenery,
            uptime,
            time.hour,
            time.minute,
            time.second as u32,
            self.simulation.frames(),
            self.simulation.frames() as f64 * FRAME,
            players,
            self.simulation.vehicles().ids().len(),
            stats.mean_ms,
            stats.p95_ms,
            stats.max_ms,
            stats.overruns,
            self.saver.completed(),
            mem,
        ))
    }

    fn shutdown(mut self) -> ServerSummary {
        let reason = self.stop_reason.unwrap_or_else(|| {
            if self.signal_flag.load(Ordering::Acquire) {
                StopReason::Signal
            } else {
                StopReason::Requested
            }
        });
        tracing::info!(?reason, "shutting down dedicated server");

        let traffic = self
            .host
            .as_ref()
            .map(Host::traffic)
            .unwrap_or_default();

        if let Some(host) = self.host.as_ref() {
            host.lock()
                .say(ChatScope::Everybody, "Server is shutting down.");
        }

        // Wait for any in-flight background autosave, then write a final save on clean stop.
        let autosaves = self.saver.completed();
        self.saver.finish();
        if self.config.autosave.enabled {
            self.autosave_seq += 1;
            let final_path = next_autosave_path(&self.config.autosave.dir, self.autosave_seq);
            match self
                .simulation
                .save()
                .map_err(PersistError::from)
                .and_then(|saved| save_now(&saved, &final_path))
            {
                Ok(bytes) => {
                    crate::persistence::prune_autosaves(
                        &self.config.autosave.dir,
                        self.config.autosave.keep,
                    );
                    tracing::info!(path = %final_path.display(), bytes, "final shutdown save written");
                }
                Err(error) => {
                    tracing::error!(%error, "final shutdown save failed");
                }
            }
        }

        if let Some(host) = self.host.take() {
            host.close();
        }
        if let Some(mut marker) = self.marker.take() {
            marker.finish();
        }

        ServerSummary {
            reason: Some(reason),
            frames: self.simulation.frames(),
            steps: self.metrics.snapshot(),
            autosaves,
            restored_from_crash: self.restored_from_crash,
            memory_bytes: process_memory_bytes(),
            traffic,
        }
    }
}
