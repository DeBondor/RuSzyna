// SPDX-License-Identifier: MPL-2.0
//! The program of the game as a painter in the background: one process which lives as long as there are wishes, and not while the game runs.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::{FromPainter, Painted, Portrait, ToPainter, Wish};
use crate::text::{Failure, Result, say};

/// Without a wish for so long the program is ended.
const IDLE: Duration = Duration::from_secs(60);
/// How often those who wait look whether something else is to be done.
const LOOK: Duration = Duration::from_millis(50);
/// The longest a picture may take, and the first one with the listing of the files.
const LONGEST: [Duration; 2] = [Duration::from_secs(60), Duration::from_secs(240)];
/// How long the program has to end by itself.
const FAREWELL: Duration = Duration::from_secs(2);
/// A wish the program died of so often isn't tried again.
const TRIES: u32 = 2;
/// The program isn't started again after so many deaths without a picture between them.
const DEATHS: u32 = 5;
/// The longest line read of the program, bytes.
const LONGEST_LINE: u64 = 1 << 20;

/// What is started, and for which content. With another one the program is started anew.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// The program of the game.
    pub program: PathBuf,
    /// The folder of MaSzyna.
    pub game: PathBuf,
    /// The folder of the player, if it isn't the usual one.
    pub home: Option<PathBuf>,
    /// Which add-ons there are: another text is another content.
    pub content: String,
}

/// How far a wish is.
#[derive(Debug)]
enum Stage {
    Waits,
    IsPainted,
    Done(Result<Portrait>),
}

#[derive(Debug)]
struct Entry {
    number: u64,
    wish: Wish,
    program: Program,
    askers: usize,
    tries: u32,
    stage: Stage,
}

#[derive(Debug, Default)]
struct State {
    /// The newest wish is the last one.
    entries: Vec<Entry>,
    last_number: u64,
    /// So many games run now.
    held: usize,
    closing: bool,
    /// The program runs.
    alive: bool,
    /// Deaths of the program since the last picture.
    deaths: u32,
    /// What it died of.
    deadly: Vec<Wish>,
    /// Started programs, for tests and the log.
    started: u32,
    worker: Option<JoinHandle<()>>,
    works: bool,
}

#[derive(Debug)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    idle: Duration,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'s>(&self, state: MutexGuard<'s, State>, longest: Duration) -> MutexGuard<'s, State> {
        let waited = self.wake.wait_timeout(state, longest);
        waited.unwrap_or_else(PoisonError::into_inner).0
    }
}

/// Draws the wishes of all threads one after another, the newest first.
#[derive(Debug)]
pub struct Painter(Arc<Shared>);

impl Default for Painter {
    fn default() -> Self {
        Self::with_idle(IDLE)
    }
}

/// Nothing is drawn while there is one of these.
#[derive(Debug)]
pub struct Hold(Arc<Shared>);

impl Drop for Hold {
    fn drop(&mut self) {
        self.0.lock().held -= 1;
    }
}

impl Painter {
    /// One which ends its program after another time without wishes.
    pub fn with_idle(idle: Duration) -> Self {
        Self(Arc::new(Shared {
            state: Mutex::default(),
            wake: Condvar::new(),
            idle,
        }))
    }

    /// Has a checked wish drawn, and waits for it as long as `go_on` says so. The same wish of several threads is drawn once.
    pub fn paint(&self, program: Program, wish: Wish, go_on: &dyn Fn() -> bool) -> Result<Portrait> {
        let shared = &self.0;
        let mut state = shared.lock();
        if state.held > 0 {
            return Err(say!("portrait.playing").into());
        }
        if state.deadly.contains(&wish) {
            return Err(say!("portrait.crashed").into());
        }
        if state.deaths >= DEATHS {
            return Err(say!("portrait.given_up").into());
        }
        let known = state.entries.iter().position(|entry| {
            entry.wish == wish && entry.program == program && !matches!(entry.stage, Stage::Done(_))
        });
        let number = match known {
            Some(place) => {
                // it is wished for now, so it is a new one
                let mut entry = state.entries.remove(place);
                entry.askers += 1;
                let number = entry.number;
                state.entries.push(entry);
                number
            }
            None => {
                state.last_number += 1;
                let number = state.last_number;
                state.entries.push(Entry {
                    number,
                    wish,
                    program,
                    askers: 1,
                    tries: 0,
                    stage: Stage::Waits,
                });
                number
            }
        };
        if !state.works {
            let own = Arc::clone(shared);
            let spawned = std::thread::Builder::new()
                .name("rsz-portraits".into())
                .spawn(move || work(&own));
            match spawned {
                Ok(worker) => (state.works, state.worker) = (true, Some(worker)),
                Err(error) => {
                    state.entries.retain(|entry| entry.number != number);
                    return Err(say!("portrait.not_started", reason = error).into());
                }
            }
        }
        shared.wake.notify_all();
        loop {
            let Some(place) = state.entries.iter().position(|entry| entry.number == number) else {
                return Err(say!("error.cancelled").into());
            };
            let entry = &mut state.entries[place];
            let done = match &entry.stage {
                Stage::Done(done) => Some(done.clone()),
                _ if !go_on() => Some(Err(say!("error.cancelled").into())),
                _ => None,
            };
            if let Some(done) = done {
                entry.askers -= 1;
                if entry.askers == 0 {
                    state.entries.remove(place);
                }
                return done;
            }
            state = shared.wait(state, LOOK);
        }
    }

    /// Ends the program and lets nothing be drawn until what is given back is dropped: for a game which is about to start. All who wait hear
    /// that a game runs.
    pub fn hold(&self) -> Hold {
        let mut state = self.0.lock();
        state.held += 1;
        self.0.wake.notify_all();
        let begun = Instant::now();
        while state.alive && begun.elapsed() < FAREWELL * 2 {
            state = self.0.wait(state, LOOK);
        }
        drop(state);
        Hold(Arc::clone(&self.0))
    }

    /// Whether the program runs now, and how often it was started.
    pub fn runs(&self) -> (bool, u32) {
        let state = self.0.lock();
        (state.alive, state.started)
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        let worker = {
            let mut state = self.0.lock();
            state.closing = true;
            state.worker.take()
        };
        self.0.wake.notify_all();
        if let Some(worker) = worker {
            // it panicked: its program ends with its input
            let _ = worker.join();
        }
    }
}

/// The program which draws.
struct Running {
    of: Program,
    child: Child,
    input: Option<ChildStdin>,
    answers: Receiver<FromPainter>,
    has_painted: bool,
}

impl Running {
    fn start(of: &Program) -> std::io::Result<Self> {
        let mut child = command(of).spawn()?;
        let input = child.stdin.take();
        let output = child.stdout.take().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let (sender, answers) = sync_channel(4);
        let reader = std::thread::Builder::new()
            .name("rsz-portraits-in".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                let mut line = Vec::new();
                loop {
                    line.clear();
                    match (&mut output).take(LONGEST_LINE).read_until(b'\n', &mut line) {
                        Ok(count) if count > 0 && line.ends_with(b"\n") => {}
                        _ => return,
                    }
                    // what a driver or a library prints is no answer
                    if let Ok(answer) = serde_json::from_slice(&line)
                        && sender.send(answer).is_err()
                    {
                        return;
                    }
                }
            });
        if let Err(error) = reader {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(Self {
            of: of.clone(),
            child,
            input,
            answers,
            has_painted: false,
        })
    }

    fn ask(&mut self, id: u64, wish: &Wish) -> std::io::Result<()> {
        let line = ToPainter {
            id,
            wish: wish.clone(),
        };
        let input = self.input.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
        let mut text = serde_json::to_string(&line)?;
        text.push('\n');
        input.write_all(text.as_bytes())?;
        input.flush()
    }

    /// Lets it end by itself, and helps when it doesn't.
    fn end(mut self, at_once: bool) {
        self.input = None;
        let begun = Instant::now();
        while !at_once && begun.elapsed() < FAREWELL {
            match self.child.try_wait() {
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                _ => return,
            }
        }
        // it may have ended this very moment
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn command(of: &Program) -> Command {
    let option = |name: &str, path: &Path| {
        let mut arg = std::ffi::OsString::from(name);
        arg.push(path);
        arg
    };
    let mut command = Command::new(&of.program);
    command
        .arg("--portraits")
        .arg(option("--game=", &of.game))
        .args(of.home.as_deref().map(|home| option("--home=", home)))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    command
}

/// What came of a wish.
enum Outcome {
    Painted(Result<Portrait>),
    /// The program died, or never answered.
    Died(Failure),
    /// Nobody wants it any more, as a game starts or the launcher is closed.
    Dropped,
}

fn paint_with(shared: &Shared, running: &mut Running, number: u64, wish: &Wish) -> Outcome {
    if running.ask(number, wish).is_err() {
        return Outcome::Died(say!("portrait.crashed").into());
    }
    let longest = LONGEST[usize::from(!running.has_painted)];
    let begun = Instant::now();
    loop {
        match running.answers.recv_timeout(LOOK) {
            Ok(answer) if answer.id == number => {
                running.has_painted = true;
                return Outcome::Painted(match answer.what {
                    Painted::Portrait(portrait) if portrait.file.is_file() => Ok(portrait),
                    Painted::Portrait(_) => Err(say!("portrait.crashed").into()),
                    Painted::Fault(message) => Err(message.into()),
                });
            }
            Ok(_) => {}
            Err(RecvTimeoutError::Disconnected) => {
                return Outcome::Died(say!("portrait.crashed").into());
            }
            Err(RecvTimeoutError::Timeout) => {
                let state = shared.lock();
                if state.held > 0 || state.closing {
                    return Outcome::Dropped;
                }
                if begun.elapsed() > longest {
                    return Outcome::Died(say!("portrait.too_slow").into());
                }
            }
        }
    }
}

/// The thread which has the program.
fn work(shared: &Shared) {
    let mut running: Option<Running> = None;
    while let Some((number, wish, program)) = next(shared, &mut running) {
        if running.as_ref().is_some_and(|running| running.of != program)
            && let Some(old) = running.take()
        {
            old.end(false);
        }
        let outcome = match &mut running {
            Some(running) => paint_with(shared, running, number, &wish),
            None => match Running::start(&program) {
                Ok(new) => {
                    let mut state = shared.lock();
                    (state.alive, state.started) = (true, state.started + 1);
                    drop(state);
                    paint_with(shared, running.insert(new), number, &wish)
                }
                Err(error) => Outcome::Died(say!("portrait.not_started", reason = error).into()),
            },
        };
        if !matches!(outcome, Outcome::Painted(_))
            && let Some(old) = running.take()
        {
            old.end(true);
        }
        let mut state = shared.lock();
        state.alive = running.is_some();
        finish(&mut state, number, outcome);
        shared.wake.notify_all();
    }
}

fn finish(state: &mut State, number: u64, outcome: Outcome) {
    let place = state.entries.iter().position(|entry| entry.number == number);
    match outcome {
        Outcome::Painted(done) => {
            state.deaths = 0;
            if let Some(place) = place {
                state.entries[place].stage = Stage::Done(done);
            }
        }
        Outcome::Dropped => {
            if let Some(place) = place {
                state.entries[place].stage = Stage::Waits;
            }
        }
        Outcome::Died(failure) => {
            state.deaths += 1;
            if let Some(place) = place {
                let entry = &mut state.entries[place];
                entry.tries += 1;
                if entry.tries < TRIES {
                    entry.stage = Stage::Waits;
                } else {
                    entry.stage = Stage::Done(Err(failure));
                    let wish = entry.wish.clone();
                    state.deadly.push(wish);
                }
            }
            if state.deaths >= DEATHS {
                refuse(state, "portrait.given_up");
            }
        }
    }
}

/// Tells all who wait that nothing will come.
fn refuse(state: &mut State, key: &str) {
    for entry in &mut state.entries {
        if !matches!(entry.stage, Stage::Done(_)) {
            entry.stage = Stage::Done(Err(say!(key).into()));
        }
    }
}

/// Waits for the next wish. Nothing: the thread is to end, and its program has ended.
fn next(shared: &Shared, running: &mut Option<Running>) -> Option<(u64, Wish, Program)> {
    let since = Instant::now();
    let mut state = shared.lock();
    loop {
        if state.held > 0 {
            refuse(&mut state, "portrait.playing");
            shared.wake.notify_all();
        }
        let ends = state.closing || state.held > 0;
        if !ends && let Some(entry) = (state.entries.iter_mut().rev()).find(|entry| is_waiting(entry)) {
            entry.stage = Stage::IsPainted;
            return Some((entry.number, entry.wish.clone(), entry.program.clone()));
        }
        if ends || since.elapsed() >= shared.idle {
            if let Some(old) = running.take() {
                drop(state);
                old.end(ends);
                state = shared.lock();
                state.alive = false;
                shared.wake.notify_all();
                // something may have been wished for meanwhile
                continue;
            }
            state.works = false;
            return None;
        }
        state = shared.wait(state, LOOK * 4);
    }
}

fn is_waiting(entry: &Entry) -> bool {
    matches!(entry.stage, Stage::Waits)
}
