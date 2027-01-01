// SPDX-License-Identifier: MPL-2.0
//! The library for the game: the screens, who draws them, and what came of it.

mod board;
mod growth;
mod text;
mod watchdog;
mod worker;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use self::board::Board;
pub use self::board::{LogLine, Refresh, ScreenCommand, ScreenId, ScreenRequest, ScreenState, Timing};
pub use self::text::{Cause, Darkness, Language};
use self::watchdog::Watchdog;
use self::worker::Worker;
use crate::content::{Content, Library};
use crate::kept::KeptFiles;
use crate::pictures::Picture;
use crate::runtime::{Interpreter, InterpreterError, Ready};
use crate::sys::Usage;
use crate::values::Values;

/// What a host may use.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Memory of a process, bytes.
    pub memory: u64,
    /// Time to start, and to draw the first picture of a script, which loads its fonts and pictures.
    pub load: Duration,
    /// Time for every other picture.
    pub draw: Duration,
    /// The share of the processor a process may have, in thousandths of one core.
    pub processor: u32,
    /// So often a process may be lost and started again
    pub restarts: u32,
    /// within so long, before it is given up.
    pub within: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            memory: 768 << 20,
            load: Duration::from_secs(20),
            draw: Duration::from_secs(4),
            processor: 1250,
            restarts: 5,
            within: Duration::from_secs(600),
        }
    }
}

/// Where things are, and how much there may be of them.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The program `rsz-pyhost`.
    pub program: PathBuf,
    /// The installation of MaSzyna, whose interpreter is used. Nothing is written there.
    pub installation: PathBuf,
    /// A folder of ours for the copy of the interpreter, some 36 MB.
    pub cache: PathBuf,
    /// The folders with the fonts of the system, for a screen which names one the game doesn't have.
    pub fonts: Vec<PathBuf>,
    /// The processes among which the screens are spread. Each draws one picture at a time.
    pub hosts: usize,
    /// The most screens drawn at once; the others keep their last picture.
    pub most_at_once: usize,
    /// What a process may use.
    pub limits: Limits,
}

impl Settings {
    /// The usual ones, with the program beside that of the game.
    pub fn new(installation: impl Into<PathBuf>, cache: impl Into<PathBuf>) -> Self {
        let beside = std::env::current_exe().ok();
        let beside = beside.as_deref().and_then(Path::parent).unwrap_or(Path::new("."));
        let cores = std::thread::available_parallelism().map_or(1, std::num::NonZero::get);
        Self {
            program: beside.join(if cfg!(windows) {
                "rsz-pyhost.exe"
            } else {
                "rsz-pyhost"
            }),
            installation: installation.into(),
            cache: cache.into(),
            fonts: fonts_of_the_system(),
            hosts: (cores / 4).clamp(1, 3),
            most_at_once: 12,
            limits: Limits::default(),
        }
    }
}

/// Where Windows has its fonts: for everybody, and for this player.
fn fonts_of_the_system() -> Vec<PathBuf> {
    [("WINDIR", "Fonts"), ("LOCALAPPDATA", "Microsoft/Windows/Fonts")]
        .into_iter()
        .filter_map(|(variable, folder)| Some(PathBuf::from(std::env::var_os(variable)?).join(folder)))
        .filter(|folder| folder.is_absolute())
        .collect()
}

/// What a process of the screens does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HostState {
    /// There is no screen for it, so it doesn't run.
    #[default]
    Resting,
    /// It is being started.
    Starting,
    /// It runs.
    Running {
        /// The version of Python.
        python: String,
        /// The version of Pillow.
        pillow: String,
    },
    /// It isn't started any more, for this reason.
    GivenUp(Darkness),
}

/// A process of the screens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostStatus {
    /// What it does.
    pub state: HostState,
    /// What it had used after its last picture.
    pub usage: Usage,
    /// How often it was lost since the beginning.
    pub losses: u32,
}

/// What the threads have in common.
struct Shared {
    settings: Settings,
    library: Library,
    board: Mutex<Board>,
    wake: Condvar,
    quit: AtomicBool,
    watchdog: Watchdog,
    interpreter: Mutex<Option<Result<Ready, Darkness>>>,
    status: Mutex<Vec<HostStatus>>,
    alive: AtomicIsize,
}

impl Shared {
    fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'a>(&self, board: MutexGuard<'a, Board>, time: Option<Duration>) -> MutexGuard<'a, Board> {
        match time {
            Some(time) => {
                self.wake
                    .wait_timeout(board, time)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => self.wake.wait(board).unwrap_or_else(PoisonError::into_inner),
        }
    }

    fn is_quitting(&self) -> bool {
        self.quit.load(Ordering::Acquire)
    }

    fn hosts_alive(&self, more: isize) {
        self.alive.fetch_add(more, Ordering::AcqRel);
    }

    /// The copy of the interpreter. The first host makes it, the others wait for it.
    fn interpreter(&self) -> Result<Ready, Darkness> {
        let mut known = self.interpreter.lock().unwrap_or_else(PoisonError::into_inner);
        known.get_or_insert_with(|| self.prepare()).clone()
    }

    fn prepare(&self) -> Result<Ready, Darkness> {
        let interpreter = Interpreter::find(&self.settings.installation);
        interpreter
            .and_then(|interpreter| interpreter.prepare(&self.settings.cache))
            .map_err(|error| {
                let cause = match error {
                    InterpreterError::Sandbox(_) => Cause::Sandbox,
                    _ => Cause::Interpreter,
                };
                Darkness::new(cause, error)
            })
    }

    /// Throws the copy away and makes it again, unless another host runs on it.
    fn renew_interpreter(&self) -> bool {
        let mut known = self.interpreter.lock().unwrap_or_else(PoisonError::into_inner);
        if self.alive.load(Ordering::Acquire) > 0 {
            return false;
        }
        if let Some(Ok(ready)) = known.take() {
            ready.discard();
        }
        true
    }

    fn with_status(&self, host: usize, change: impl FnOnce(&mut HostStatus)) {
        if let Some(status) = self
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_mut(host)
        {
            change(status);
        }
    }

    fn set_state(&self, host: usize, state: HostState) {
        self.with_status(host, |status| status.state = state);
    }

    fn set_usage(&self, host: usize, usage: Usage) {
        self.with_status(host, |status| status.usage = usage);
    }

    fn count_loss(&self, host: usize) {
        self.with_status(host, |status| status.losses += 1);
    }
}

/// The screens of the game.
///
/// No call waits for a script, a process or a disk: they leave orders and take what is finished. In a frame:
///
/// 1. [`due`](Self::due) says which screens want values, and [`submit`](Self::submit) gives them;
/// 2. [`take_pictures`](Self::take_pictures) gives the pictures finished meanwhile, to be copied to the graphics card;
/// 3. [`take_commands`](Self::take_commands) gives what the screens want done in the train.
///
/// Dropping it ends the processes and waits until they are gone.
pub struct Screens {
    shared: Arc<Shared>,
    threads: Vec<JoinHandle<()>>,
}

impl Screens {
    /// Makes ready to draw. The processes are started when there is a screen for them. What goes wrong is told by
    /// [`state`](Self::state): this never fails.
    ///
    /// The scripts read the files of the game through `content`, and find what they write in `kept`.
    pub fn new(settings: Settings, content: Arc<dyn Content>, kept: KeptFiles) -> Self {
        let hosts = settings.hosts.clamp(1, 16);
        let shared = Arc::new(Shared {
            board: Mutex::new(Board::new(hosts, settings.most_at_once)),
            library: Library {
                content,
                kept: Arc::new(kept),
                fonts: settings.fonts.clone(),
            },
            wake: Condvar::new(),
            quit: AtomicBool::new(false),
            watchdog: Watchdog::new(hosts),
            interpreter: Mutex::new(None),
            status: Mutex::new(vec![HostStatus::default(); hosts]),
            alive: AtomicIsize::new(0),
            settings,
        });
        let mut threads = Vec::new();
        let mut spawn = |name: String, work: Box<dyn FnOnce() + Send>| {
            match std::thread::Builder::new().name(name).spawn(work) {
                Ok(thread) => threads.push(thread),
                Err(error) => {
                    // a host nobody serves, or one nobody watches, must not have screens
                    let mut board = shared.board();
                    for host in 0..hosts {
                        board.give_up(host, Darkness::new(Cause::Host, &error));
                    }
                }
            }
        };
        let watcher = Arc::clone(&shared);
        spawn(
            "screens watchdog".to_owned(),
            Box::new(move || watcher.watchdog.run()),
        );
        for host in 0..hosts {
            let worker = Worker::new(Arc::clone(&shared), host);
            spawn(format!("screens {host}"), Box::new(move || worker.run()));
        }
        Self { shared, threads }
    }

    /// Adds a screen.
    pub fn add(&self, request: ScreenRequest) -> ScreenId {
        let id = self.shared.board().add(request);
        self.shared.wake.notify_all();
        id
    }

    /// Removes a screen. Its last picture stays as long as somebody has it.
    pub fn remove(&self, id: ScreenId) {
        self.shared.board().remove(id);
        self.shared.wake.notify_all();
    }

    /// How much a screen matters now, say the part of the view it takes. For 0 or less it isn't drawn.
    pub fn set_priority(&self, id: ScreenId, priority: f32) {
        self.shared.board().set_priority(id, priority);
    }

    /// The player has touched the screen there. Both numbers go from 0 to 1, as the coordinates of its texture. The
    /// script gets the point with the next values.
    pub fn touch(&self, id: ScreenId, point: [f32; 2]) {
        self.shared.board().touch(id, point);
    }

    /// The screens which want values now, those which matter most first.
    pub fn due(&self, now: Instant) -> Vec<ScreenId> {
        let mut board = self.shared.board();
        board.try_late_ones(Instant::now());
        board.due(now)
    }

    /// Gives a screen its values and orders the picture. Several screens of one vehicle can share the values.
    pub fn submit(&self, id: ScreenId, state: Arc<Values>, now: Instant) {
        if self.shared.board().submit(id, state, now).is_some() {
            self.shared.wake.notify_all();
        }
    }

    /// The pictures finished since the last call.
    pub fn take_pictures(&self) -> Vec<(ScreenId, Picture)> {
        self.shared.board().take_pictures()
    }

    /// The last picture of a screen.
    pub fn picture(&self, id: ScreenId) -> Option<Picture> {
        self.shared.board().picture(id)
    }

    /// What the screens want done in the train which is driven, since the last call.
    pub fn take_commands(&self) -> Vec<ScreenCommand> {
        self.shared.board().take_commands()
    }

    /// The lines for the log since the last call: faults, and what the scripts print.
    pub fn take_log(&self) -> Vec<LogLine> {
        self.shared.board().take_log()
    }

    /// How a screen is; nothing for one which was removed.
    pub fn state(&self, id: ScreenId) -> Option<ScreenState> {
        self.shared.board().state(id)
    }

    /// How long its pictures take.
    pub fn timing(&self, id: ScreenId) -> Option<Timing> {
        self.shared.board().timing(id)
    }

    /// How the processes are.
    pub fn status(&self) -> Vec<HostStatus> {
        self.shared
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Tries everything again which was given up, when the player asks for it.
    pub fn retry(&self) {
        // a thread which holds it is just trying again, and may take a second
        if let Ok(mut known) = self.shared.interpreter.try_lock()
            && matches!(*known, Some(Err(_)))
        {
            *known = None;
        }
        self.shared.board().retry();
        self.shared.wake.notify_all();
    }
}

impl Drop for Screens {
    fn drop(&mut self) {
        {
            // under the lock, so that no thread is between asking and waiting
            let _board = self.shared.board();
            self.shared.quit.store(true, Ordering::Release);
        }
        self.shared.watchdog.stop();
        self.shared.wake.notify_all();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}
