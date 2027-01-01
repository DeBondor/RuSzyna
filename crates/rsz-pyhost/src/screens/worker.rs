// SPDX-License-Identifier: MPL-2.0
//! The thread of the game which talks to one host: starts it, gives it work, answers what it asks for, and starts it
//! again.

use std::collections::{HashSet, VecDeque};
use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::board::{Job, LogLine, Outcome};
use super::growth::Growth;
use super::text::{Cause, Darkness};
use super::{HostState, Shared};
use crate::content::random;
use crate::pictures::{Pictures, Region};
use crate::protocol::{LONGEST_ORDER, LONGEST_REPORT, Order, Report, receive, send};
use crate::sys::{self, Process, ProcessLimits};

/// The memory pictures can have; it is only used as far as there are pictures.
const PICTURES: usize = 512 << 20;
/// A host without a screen is ended after so long.
const IDLE: Duration = Duration::from_secs(30);
/// The time between two writings of the files of the scripts to the disk.
const SAVING: Duration = Duration::from_secs(10);
/// The most lines a script may write for one picture.
const MOST_LINES: usize = 20;
/// How long a process which is ending may take to be gone.
const ENDING: Duration = Duration::from_secs(1);
/// The pause before a lost process is started again.
const PAUSE: Duration = Duration::from_millis(500);
/// A host which was given up for it was lost too often begins anew after so long: perhaps the computer was busy with other things. Each time
/// after twice as long ...
const AGAIN: Duration = Duration::from_secs(30);
/// ... up to this.
const LONGEST_AGAIN: Duration = Duration::from_secs(600);

/// A process which runs.
struct Running {
    input: File,
    output: File,
    pictures: Arc<Pictures>,
    process: Arc<Process>,
    /// The renderers it has made.
    loaded: HashSet<u32>,
    growth: Growth,
}

enum Task {
    Start,
    Draw(Job),
    Rest,
    Quit,
}

/// Why a host doesn't start.
enum NoStart {
    /// It never will.
    Never(Darkness),
    /// It may the next time.
    Perhaps(String),
}

pub(super) struct Worker {
    shared: Arc<Shared>,
    host: usize,
    running: Option<Running>,
    losses: VecDeque<Instant>,
    /// When it begins anew after it was given up, and how long it waits the next time.
    again: Option<Instant>,
    wait: Duration,
    saved: Instant,
}

impl Worker {
    pub fn new(shared: Arc<Shared>, host: usize) -> Self {
        Self {
            shared,
            host,
            running: None,
            losses: VecDeque::new(),
            again: None,
            wait: AGAIN,
            saved: Instant::now(),
        }
    }

    /// The work of the thread.
    pub fn run(mut self) {
        loop {
            match self.next() {
                Task::Quit => break,
                Task::Rest => {
                    self.end();
                    self.save();
                    self.shared.set_state(self.host, HostState::Resting);
                }
                Task::Start => self.start_or_give_up(),
                Task::Draw(job) => {
                    let begin = Instant::now();
                    let (screen, outcome) = (job.screen, self.draw(job));
                    let now = Instant::now();
                    self.shared.board().finish(screen, outcome, now - begin, now);
                    if now.saturating_duration_since(self.saved) > SAVING {
                        self.save();
                    }
                }
            }
        }
        self.end();
        self.save();
    }

    fn next(&mut self) -> Task {
        let shared = Arc::clone(&self.shared);
        let mut board = shared.board();
        let mut idle = None;
        loop {
            if shared.is_quitting() {
                return Task::Quit;
            }
            let is_used = board.is_used(self.host);
            match &self.running {
                None if is_used && !board.has_given_up(self.host) => return Task::Start,
                None if is_used && self.again.is_some_and(|again| again <= Instant::now()) => {
                    self.again = None;
                    board.revive(self.host);
                    return Task::Start;
                }
                Some(_) => {
                    let now = Instant::now();
                    if let Some(job) = board.pick(self.host, now) {
                        return Task::Draw(job);
                    }
                    if is_used {
                        idle = None;
                    } else if now.saturating_duration_since(*idle.get_or_insert(now)) >= IDLE {
                        return Task::Rest;
                    }
                }
                None => {}
            }
            let until_again = self
                .again
                .filter(|_| is_used)
                .map(|again| again.saturating_duration_since(Instant::now()));
            board = shared.wait(board, idle.map(|_| IDLE).or(until_again));
        }
    }

    fn log(&self, script: &str, fault: bool, text: impl Into<String>) {
        self.shared.board().log(LogLine {
            script: script.to_owned(),
            fault,
            text: text.into(),
        });
    }

    fn save(&mut self) {
        self.saved = Instant::now();
        for error in self.shared.library.kept.save() {
            self.log("", true, error);
        }
    }

    fn end(&mut self) {
        if let Some(running) = self.running.take() {
            running.process.end();
            // until then its memory counts, and its copy of the interpreter is in use
            running.process.ending(ENDING);
            self.shared.hosts_alive(-1);
        }
    }

    fn start_or_give_up(&mut self) {
        self.shared.set_state(self.host, HostState::Starting);
        match self.start() {
            Ok(()) => {}
            Err(NoStart::Never(darkness)) => self.give_up(darkness),
            Err(NoStart::Perhaps(reason)) => self.lose(&reason),
        }
    }

    fn give_up(&self, darkness: Darkness) {
        self.shared
            .set_state(self.host, HostState::GivenUp(darkness.clone()));
        self.shared.board().give_up(self.host, darkness);
    }

    /// Counts a process which is gone. Too many, and there will be no other.
    fn lose(&mut self, reason: &str) {
        self.end();
        let now = Instant::now();
        let limits = &self.shared.settings.limits;
        self.losses.push_back(now);
        while self
            .losses
            .front()
            .is_some_and(|&loss| now.saturating_duration_since(loss) > limits.within)
        {
            self.losses.pop_front();
        }
        self.shared.count_loss(self.host);
        if self.losses.len() > limits.restarts as usize {
            let detail = format!(
                "the process of the screens was lost {} times in {} minutes, the last time because {reason}",
                self.losses.len(),
                limits.within.as_secs().div_ceil(60),
            );
            self.losses.clear();
            self.give_up(Darkness::new(Cause::Host, detail));
            self.again = Some(now + self.wait);
            self.wait = (self.wait * 2).min(LONGEST_AGAIN);
        } else {
            self.log(
                "",
                true,
                format!("the process of the screens is started again: {reason}"),
            );
            self.shared.set_state(self.host, HostState::Starting);
            std::thread::sleep(PAUSE);
        }
    }

    fn start(&mut self) -> Result<(), NoStart> {
        let shared = Arc::clone(&self.shared);
        let settings = &shared.settings;
        if !settings.program.is_file() {
            let detail = format!("there is no {}", settings.program.display());
            return Err(NoStart::Never(Darkness::new(Cause::Host, detail)));
        }
        let mut is_second = false;
        loop {
            let ready = shared.interpreter().map_err(NoStart::Never)?;
            let places = [&ready.library, &ready.home, &ready.canary];
            let arguments: Vec<&OsStr> = places
                .into_iter()
                .chain(&ready.modules)
                .map(|path| path.as_os_str())
                .collect();
            let limits = ProcessLimits {
                memory: settings.limits.memory,
                time: settings.limits.load,
                processor: settings.limits.processor,
            };
            // nothing is started without the sandbox
            let mut started = sys::start(&settings.program, &arguments, limits, PICTURES)
                .map_err(|error| NoStart::Never(Darkness::new(Cause::Sandbox, error)))?;
            let process = Arc::new(started.process);
            shared.watchdog.watch(self.host, &process, settings.limits.load);
            let report = receive::<Report>(&mut started.output, LONGEST_REPORT);
            let is_late = shared.watchdog.release(self.host);
            match report {
                Ok(Report::Ready { python, pillow }) if !is_late => {
                    shared.set_state(self.host, HostState::Running { python, pillow });
                    shared.hosts_alive(1);
                    self.running = Some(Running {
                        input: started.input,
                        output: started.output,
                        pictures: Arc::new(Pictures::new(started.pictures)),
                        growth: Growth::from(process.usage().memory),
                        process,
                        loaded: HashSet::new(),
                    });
                    return Ok(());
                }
                Ok(Report::Unable {
                    confined: false,
                    reason,
                }) => {
                    return Err(NoStart::Never(Darkness::new(Cause::Sandbox, reason)));
                }
                Ok(Report::Unable { reason, .. }) => {
                    // perhaps the copy is damaged
                    process.ending(ENDING);
                    if is_second || !shared.renew_interpreter() {
                        return Err(NoStart::Never(Darkness::new(Cause::Interpreter, reason)));
                    }
                    self.log("", true, format!("the interpreter is copied anew: {reason}"));
                    is_second = true;
                }
                _ if is_late => return Err(NoStart::Perhaps("it took too long to start".to_owned())),
                Ok(_) => {
                    return Err(NoStart::Perhaps(
                        "it said something else than that it is ready".to_owned(),
                    ));
                }
                Err(error) => {
                    let reason = process.ending(ENDING).unwrap_or_else(|| error.to_string());
                    return Err(NoStart::Perhaps(reason));
                }
            }
        }
    }

    fn draw(&mut self, job: Job) -> Outcome {
        let shared = Arc::clone(&self.shared);
        let limits = &shared.settings.limits;
        let Some(running) = &mut self.running else {
            return Outcome::Failed {
                loading: false,
                reason: "there is no process".to_owned(),
            };
        };
        let time = if running.loaded.insert(job.renderer) {
            limits.load
        } else {
            limits.draw
        };
        let (script, screen, renderer) = (job.script.clone(), job.screen, job.renderer);
        shared.watchdog.watch(self.host, &running.process, time);
        let result = running.converse(&shared, job, self.host);
        let is_late = shared.watchdog.release(self.host);
        let (cause, reason) = match result {
            Ok(outcome) if !is_late => {
                let usage = running.process.usage();
                shared.set_usage(self.host, usage);
                running.growth.count(renderer, screen, usage.memory);
                if usage.memory >= limits.memory / 10 * 9 {
                    let reason = format!(
                        "the process had {} MiB, most of it for this script",
                        usage.memory >> 20
                    );
                    let largest = running.growth.largest().unwrap_or(screen);
                    self.lose("it had no memory left");
                    shared
                        .board()
                        .strike(largest, Darkness::new(Cause::Crash, reason), Instant::now());
                } else if let Err(error) = running.process.allow_time(limits.load, usage) {
                    self.lose(&error.to_string());
                }
                // the picture is there all the same
                return outcome;
            }
            Ok(_) | Err(_) if is_late => (
                Cause::Hang,
                format!("{script} gave no picture in {} s", time.as_secs_f32()),
            ),
            Ok(outcome) => return outcome,
            Err(error) => {
                let ending = running
                    .process
                    .ending(ENDING)
                    .unwrap_or_else(|| error.to_string());
                (
                    Cause::Crash,
                    format!("the process was lost while {script} was drawing: {ending}"),
                )
            }
        };
        if self.running.is_some() {
            self.lose(&reason);
        }
        Outcome::Lost(Darkness::new(cause, reason))
    }
}

impl Running {
    /// Orders a picture and answers until it is there.
    fn converse(&mut self, shared: &Shared, job: Job, host: usize) -> io::Result<Outcome> {
        let forgotten = shared.board().take_forgotten(host);
        if !forgotten.is_empty() {
            for renderer in &forgotten {
                self.loaded.remove(renderer);
                self.growth.forget(*renderer);
            }
            send(&mut self.input, &Order::Forget(forgotten), LONGEST_ORDER)?;
        }
        let Job {
            renderer,
            script,
            values,
            ..
        } = job;
        send(
            &mut self.input,
            &Order::Draw {
                renderer,
                script: script.clone(),
                values,
            },
            LONGEST_ORDER,
        )?;
        let mut place: Option<Region> = None;
        let mut lines = 0;
        let mut log = |fault: bool, text: String| {
            lines += 1;
            if lines <= MOST_LINES {
                shared.board().log(LogLine {
                    script: script.clone(),
                    fault,
                    text,
                });
            }
        };
        loop {
            let answer = match receive::<Report>(&mut self.output, LONGEST_REPORT)? {
                Report::Read(path) => Order::Content(shared.library.read(&path)),
                Report::Font(name) => Order::Content(shared.library.font(&name)),
                Report::Random(count) => Order::Content(random(count)),
                Report::Look(path) => Order::Kind(shared.library.look(&path)),
                Report::List(path) => Order::Names(shared.library.names(&path)),
                Report::Keep { path, content } => {
                    if let Err(reason) = shared.library.kept.keep(&path, content) {
                        log(true, format!("'{path}' isn't kept: {reason}"));
                    }
                    continue;
                }
                Report::Log { fault, text } => {
                    log(fault, text);
                    continue;
                }
                Report::Place { width, height } => {
                    place = self.pictures.take(width, height);
                    Order::Place(place.as_ref().map(Region::offset))
                }
                Report::Drawn {
                    width,
                    height,
                    commands,
                } => {
                    let Some(region) = place.filter(|region| region.is_for(width, height)) else {
                        return Err(io::Error::other("it gave a picture nobody asked for"));
                    };
                    return Ok(Outcome::Drawn {
                        picture: crate::Picture::new(region),
                        commands,
                    });
                }
                Report::Failed { loading, reason } => return Ok(Outcome::Failed { loading, reason }),
                Report::Ready { .. } | Report::Unable { .. } => {
                    return Err(io::Error::other("it said something out of place"));
                }
            };
            send(&mut self.input, &answer, LONGEST_ORDER)?;
        }
    }
}
