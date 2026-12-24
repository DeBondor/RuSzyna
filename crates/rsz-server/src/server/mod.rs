// SPDX-License-Identifier: MPL-2.0
//! The server as a whole: starting it, talking to it from the program around it, and stopping it.

mod leaving;
mod orders;
mod players;
mod run;
mod setup;
mod world;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use rsz_net::code::{Invitation, SessionCode};
use rsz_net::net::Traffic;
use rsz_sim::load::{Content, Watch};
use tokio::sync::{mpsc, oneshot};

use crate::command::CommandReply;
use crate::config::ServerConfig;
use crate::control::{ControlServer, PendingCommand, spawn_console};
use crate::metrics::StepStats;
use crate::persistence::{FolderLock, PersistError, RunMarker, load_or_create_key, load_or_create_token};
use run::{Flags, ServerLoop};
use setup::{Setup, build_simulation};

pub use setup::build_vfs;

/// Why the server stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// By the command `stop`, or by the program around it.
    Requested,
    /// By a signal of the system.
    Signal,
    /// For a restart at its time, with `restart.mode = "exit"`.
    ScheduledRestart,
    /// The session couldn't be opened again after a state was loaded. The next start goes on from the last save.
    Failed,
}

/// Why the server doesn't start.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The configuration.
    #[error(transparent)]
    Config(#[from] crate::config::ConfigError),
    /// The folders with content.
    #[error("content error: {0}")]
    Vfs(#[from] rsz_vfs::Error),
    /// The scenery.
    #[error("failed to load scenery: {0}")]
    Load(#[from] rsz_sim::load::LoadError),
    /// The network.
    #[error("failed to open network host: {0}")]
    Net(#[from] rsz_net::net::OpenError),
    /// Files of the server.
    #[error(transparent)]
    Persist(#[from] PersistError),
    /// The save it is to go on from.
    #[error(transparent)]
    Restore(#[from] rsz_sim::RestoreError),
    /// The control port.
    #[error("failed to open the control port on 127.0.0.1: {0}")]
    Control(std::io::Error),
    /// The threads of the server.
    #[error("failed to start a thread: {0}")]
    Thread(std::io::Error),
    /// A file with vehicles.
    #[error("vehicle set {path}: {reason}")]
    VehicleSet {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        reason: String,
    },
}

/// What was measured from the start to the end.
#[derive(Clone, Debug, Default)]
pub struct ServerSummary {
    /// Why it stopped. None: it broke down.
    pub reason: Option<StopReason>,
    /// The number of the last frame.
    pub frames: u64,
    /// How long the frames took.
    pub steps: StepStats,
    /// The longest the simulation stood still for an autosave \[ms\]. Writing it doesn't count, for that is done beside.
    pub longest_save_ms: f64,
    /// Autosaves written while it ran.
    pub autosaves: u64,
    /// It went on from an autosave after a crash.
    pub restored_from_crash: bool,
    /// Memory held at the end \[bytes\].
    pub memory_bytes: Option<u64>,
    /// What went over the lines of those who were there at the end.
    pub traffic: Vec<Traffic>,
}

/// What a start needs besides the configuration.
#[derive(Clone, Debug, Default)]
pub struct StartOptions {
    /// Go on from this save, or from the newest autosave with `latest`.
    pub load_save: Option<PathBuf>,
    /// Read commands from the standard input.
    pub console: bool,
    /// The scenery, if it is read already.
    pub content: Option<Arc<Content>>,
}

/// A server which runs. Dropping it stops it as `stop` does.
pub struct RunningServer {
    /// The link with the key and the addresses.
    pub invitation: Invitation,
    /// The code others join by, where there is a directory of codes.
    pub code: Option<SessionCode>,
    /// The public key.
    pub public_key: [u8; 32],
    /// Where the control port is, always on 127.0.0.1.
    pub control_addr: Option<SocketAddr>,
    /// What it asks for.
    pub control_token: Option<String>,
    /// It goes on from an autosave after a crash.
    pub restored_from_crash: bool,
    flags: Flags,
    commands: mpsc::Sender<PendingCommand>,
    control: Option<ControlServer>,
    loop_thread: Option<JoinHandle<ServerSummary>>,
    runtime: Option<tokio::runtime::Runtime>,
}

impl RunningServer {
    /// Reads the scenery or takes the save, opens the session and the control port, and begins to simulate.
    pub fn start(config: ServerConfig, options: StartOptions) -> Result<Self, ServerError> {
        config.validate()?;
        let wish = config.wish()?;
        // before anything is read or written there
        let lock = FolderLock::take(&config.autosave.dir)?;
        let secret_key = load_or_create_key(&config.session.key_file)?;
        let control_token = if config.control.enabled {
            let given = config.control.token.as_deref();
            Some(load_or_create_token(given, &config.control.token_file)?)
        } else {
            None
        };
        let content = match options.content {
            Some(content) => content,
            None => {
                let files = build_vfs(&config.server.content_dirs)?;
                tracing::info!(scenery = %config.server.scenery, "reading the scenery");
                Content::load(files, &wish, &Watch::new())?
            }
        };
        let (mut simulation, restored_from_crash) =
            build_simulation(&config, &content, options.load_save.as_deref())?;
        let mut setup = Setup::new(&config, content, wish, secret_key, &simulation);
        let live = setup.open(&config, &mut simulation)?;

        let invitation = live.host.invitation();
        let code = live.host.code();
        let public_key = match &invitation {
            Invitation::Direct { host, .. } => *host,
            Invitation::Code(_) => [0; 32],
        };

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("rsz-control")
            .enable_all()
            .build()
            .map_err(ServerError::Thread)?;
        let (commands, inbox) = mpsc::channel::<PendingCommand>(64);
        let control = match &control_token {
            Some(token) => {
                let port = ControlServer::bind(config.control.port, token.clone(), commands.clone());
                Some(runtime.block_on(port).map_err(ServerError::Control)?)
            }
            None => None,
        };
        let control_addr = control.as_ref().map(ControlServer::addr);
        if options.console {
            spawn_console(commands.clone());
        }

        let marker = RunMarker::begin(&config.autosave.dir)?;
        let flags = Flags::default();
        let state = ServerLoop::new(
            config,
            setup,
            simulation,
            live,
            restored_from_crash,
            (lock, marker),
            flags.clone(),
            inbox,
        )?;
        let loop_thread = thread::Builder::new()
            .name("rsz-sim-loop".into())
            .spawn(move || state.run())
            .map_err(ServerError::Thread)?;
        Ok(Self {
            invitation,
            code,
            public_key,
            control_addr,
            control_token,
            restored_from_crash,
            flags,
            commands,
            control,
            loop_thread: Some(loop_thread),
            runtime: Some(runtime),
        })
    }

    /// Lets the signals of the system stop the server as it should be: Ctrl+C and SIGTERM, on Windows also the closing of its window and
    /// the end of the system.
    pub fn install_signal_handlers(&self) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        let flags = self.flags.clone();
        runtime.spawn(async move {
            wait_for_signal().await;
            tracing::info!("the system asks the server to stop");
            flags.signal.store(true, Ordering::Release);
            flags.stop.store(true, Ordering::Release);
        });
    }

    /// Gives a command as if it were typed on the console, and waits for the answer.
    pub fn command(&self, line: &str) -> Result<CommandReply, String> {
        let (reply, answer) = oneshot::channel();
        let command = PendingCommand {
            line: line.to_owned(),
            reply,
        };
        self.commands
            .blocking_send(command)
            .map_err(|_| "the server doesn't run any more".to_owned())?;
        answer
            .blocking_recv()
            .map_err(|_| "the server stopped before it answered".to_owned())
    }

    /// Asks the server to stop, and doesn't wait.
    pub fn request_stop(&self) {
        self.flags.stop.store(true, Ordering::Release);
    }

    /// Stops the server: the players are told, the last save is written.
    pub fn stop(self) -> ServerSummary {
        self.request_stop();
        self.wait()
    }

    /// Waits until the server stops by itself, a command or a signal.
    pub fn wait(mut self) -> ServerSummary {
        self.join()
    }

    fn join(&mut self) -> ServerSummary {
        let summary = self
            .loop_thread
            .take()
            .and_then(|thread| thread.join().ok())
            .unwrap_or_default();
        if let Some(control) = self.control.take() {
            control.close();
        }
        if let Some(runtime) = self.runtime.take() {
            // the answer to `stop` has to be out
            runtime.shutdown_timeout(Duration::from_millis(500));
        }
        summary
    }
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        self.request_stop();
        self.join();
    }
}

#[cfg(unix)]
async fn wait_for_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let Ok(mut terminate) = signal(SignalKind::terminate()) else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = terminate.recv() => {}
    }
}

#[cfg(windows)]
async fn wait_for_signal() {
    use tokio::signal::windows;
    let (Ok(mut close), Ok(mut shutdown), Ok(mut stop)) = (
        windows::ctrl_close(),
        windows::ctrl_shutdown(),
        windows::ctrl_break(),
    ) else {
        let _ = tokio::signal::ctrl_c().await;
        return;
    };
    tokio::select! {
        _ = tokio::signal::ctrl_c() => {}
        _ = close.recv() => {}
        _ = shutdown.recv() => {}
        _ = stop.recv() => {}
    }
}
