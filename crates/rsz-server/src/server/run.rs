// SPDX-License-Identifier: MPL-2.0
//! The loop of the server: the simulation goes on to the time of the session, commands are carried out, and now and then it's saved.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use rsz_net::message::ChatScope;
use rsz_sim::{Action, Happening, Refusal, Simulation};
use tokio::sync::mpsc;

use super::leaving::Abandoned;
use super::players::Roster;
use super::setup::{Live, Setup, fresh_simulation};
use super::{ServerError, ServerSummary, StopReason};
use crate::config::{RestartMode, ServerConfig};
use crate::control::PendingCommand;
use crate::metrics::{StepMetrics, process_memory_bytes};
use crate::persistence::{BackgroundSaver, FolderLock, RunMarker, Waiting, next_autosave_path};
use crate::schedule::{RestartAction, RestartScheduler};
use crate::texts::Said;

/// How often the server looks for something to do: twice in a frame.
const ROUND: Duration = Duration::from_millis(10);
/// So long the next session waits for the port of the last one, and so long between two tries.
const PORT_WAIT: Duration = Duration::from_secs(5);
const PORT_PAUSE: Duration = Duration::from_millis(100);
/// How often the list of the players is looked over.
const ROSTER_EVERY: Duration = Duration::from_millis(250);
/// Done at once, so many frames are half a second the simulation is behind its time.
const MANY_FRAMES: u32 = 25;
/// How often it's said that the computer is too slow.
const SLOW_EVERY: Duration = Duration::from_secs(60);
/// Commands carried out before the simulation goes on.
const MOST_COMMANDS: usize = 16;

/// How the server is asked to stop from another thread.
#[derive(Clone, Debug, Default)]
pub(super) struct Flags {
    pub stop: Arc<AtomicBool>,
    pub signal: Arc<AtomicBool>,
}

/// All that belongs to the thread of the simulation.
pub(super) struct ServerLoop {
    pub(super) config: ServerConfig,
    pub(super) setup: Setup,
    pub(super) simulation: Simulation,
    /// None only while another state is being loaded, and if the session couldn't be opened after it.
    pub(super) live: Option<Live>,
    pub(super) roster: Roster,
    abandoned: Abandoned,
    pub(super) restored_from_crash: bool,
    pub(super) started: Instant,
    pub(super) metrics: StepMetrics,
    pub(super) longest_save_ms: f64,
    pub(super) saver: BackgroundSaver,
    saves: u64,
    saved_at: Instant,
    looked_at: Instant,
    slow_at: Option<Instant>,
    scheduler: RestartScheduler,
    marker: RunMarker,
    // the folder is let go of after everything is written
    _lock: FolderLock,
    flags: Flags,
    pub(super) stop: Option<StopReason>,
    inbox: mpsc::Receiver<PendingCommand>,
}

impl ServerLoop {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: ServerConfig,
        setup: Setup,
        simulation: Simulation,
        live: Live,
        restored_from_crash: bool,
        (lock, marker): (FolderLock, RunMarker),
        flags: Flags,
        inbox: mpsc::Receiver<PendingCommand>,
    ) -> Result<Self, ServerError> {
        Ok(Self {
            roster: Roster::new(&config, &live.host),
            scheduler: RestartScheduler::new(&config.restart, RestartScheduler::now_unix()),
            config,
            setup,
            simulation,
            live: Some(live),
            abandoned: Abandoned::default(),
            restored_from_crash,
            started: Instant::now(),
            metrics: StepMetrics::default(),
            longest_save_ms: 0.0,
            saver: BackgroundSaver::start().map_err(ServerError::Thread)?,
            saves: 0,
            saved_at: Instant::now(),
            looked_at: Instant::now(),
            slow_at: None,
            marker,
            _lock: lock,
            flags,
            stop: None,
            inbox,
        })
    }

    pub fn run(mut self) -> ServerSummary {
        while !self.is_over() {
            let begun = Instant::now();
            self.do_commands();
            self.keep_schedule();
            if self.is_over() {
                break;
            }
            self.go_on();
            if self.looked_at.elapsed() >= ROSTER_EVERY {
                self.looked_at = Instant::now();
                self.look_over_players();
            }
            self.save_by_time();
            thread::sleep(ROUND.saturating_sub(begun.elapsed()));
        }
        self.shut_down()
    }

    fn is_over(&self) -> bool {
        self.stop.is_some() || self.flags.stop.load(Ordering::Acquire)
    }

    /// Takes the simulation on to the time of the session, and does what came from the players.
    fn go_on(&mut self) {
        let Some(live) = &mut self.live else { return };
        let (begun, done) = {
            let mut session = live.host.lock();
            // the wait for the network isn't work
            let begun = Instant::now();
            let done = live.bridge.step(&mut self.simulation, &mut session);
            self.abandoned.look_after(
                &mut live.bridge,
                &mut self.simulation,
                &mut session,
                self.config.session.on_driver_leave,
                Duration::from_secs_f64(self.config.session.kept_for_seconds),
            );
            (begun, done)
        };
        if done > 0 {
            let each = begun.elapsed().as_secs_f64() * 1000.0 / f64::from(done);
            (0..done).for_each(|_| self.metrics.record(each));
        }
        if done >= MANY_FRAMES && self.slow_at.is_none_or(|at| at.elapsed() >= SLOW_EVERY) {
            self.slow_at = Some(Instant::now());
            tracing::warn!(
                "the simulation is behind its time: this computer is too slow or too busy for the scenery"
            );
        }
        for happening in live.bridge.take_happenings() {
            match happening {
                Happening::Accident(notice) => tracing::warn!(?notice, "an accident"),
                Happening::Script { error: true, text } => tracing::warn!(%text, "a script of the scenery"),
                _ => {}
            }
        }
        let events = live.bridge.take_events();
        for event in events {
            self.hear(event);
        }
    }

    /// Does something to the world in the name of the server, wherever the train it's about moves.
    pub(super) fn act(&mut self, action: &Action) -> Result<(), String> {
        let live = self.live.as_mut().ok_or("there is no session")?;
        let mut session = live.host.lock();
        live.bridge
            .act(&mut self.simulation, &mut session, action)
            .map_err(|why: Refusal| why.text()[0].to_owned())
    }

    /// Says something to everybody in the chat.
    pub(super) fn say(&self, said: Said<'_>) {
        if let Some(live) = &self.live {
            let text = said.text(self.config.server.language);
            live.host.lock().say(ChatScope::Everybody, &text);
        }
    }

    // --- saving ------------------------------------------------------------------------------------------------------

    /// Takes the state, and gives it to the thread which writes. `path`: none for an autosave. `is_last`: waits for its turn.
    pub(super) fn save(&mut self, path: Option<PathBuf>, waiting: Option<Waiting>, is_last: bool) {
        let begun = Instant::now();
        let saved = self.simulation.save();
        self.longest_save_ms = self.longest_save_ms.max(begun.elapsed().as_secs_f64() * 1000.0);
        let dir = &self.config.autosave.dir;
        match saved {
            Ok(saved) => {
                let rotation = path.is_none().then(|| (dir.clone(), self.config.autosave.keep));
                self.saves += 1;
                let path = path.unwrap_or_else(|| next_autosave_path(dir, self.saves));
                if !self.saver.write(saved, path, rotation, waiting, is_last) {
                    tracing::warn!("a save is left out: the one before is still being written");
                }
            }
            Err(error) => {
                tracing::error!(%error, "the state can't be saved");
                if let Some(waiting) = waiting {
                    let _ = waiting.send(crate::CommandReply::err(format!("save failed: {error}")));
                }
            }
        }
    }

    fn save_by_time(&mut self) {
        let autosave = &self.config.autosave;
        let every = Duration::from_secs(autosave.interval_seconds);
        if autosave.enabled && !every.is_zero() && self.saved_at.elapsed() >= every {
            self.saved_at = Instant::now();
            self.save(None, None, false);
        }
    }

    // --- restarts ----------------------------------------------------------------------------------------------------

    fn keep_schedule(&mut self) {
        match self.scheduler.poll(RestartScheduler::now_unix()) {
            RestartAction::None => {}
            RestartAction::Warn(seconds) => {
                tracing::info!(seconds, "a restart is near");
                self.say(Said::RestartIn(seconds));
            }
            RestartAction::RestartNow => match self.config.restart.mode {
                RestartMode::Exit => self.stop = Some(StopReason::ScheduledRestart),
                RestartMode::Reload => {
                    self.scheduler =
                        RestartScheduler::new(&self.config.restart, RestartScheduler::now_unix());
                    match fresh_simulation(&self.config, &self.setup.content) {
                        Ok(simulation) => {
                            if let Err(error) = self.go_on_with(simulation, Said::RestartNow) {
                                tracing::error!(%error, "the session can't be opened again");
                            }
                        }
                        Err(error) => tracing::error!(%error, "the scenery isn't begun anew"),
                    }
                }
            },
        }
    }

    /// Goes on with another simulation in a new session: everybody has to load the world anew. If the session can't be opened, the server
    /// stops, and what was played before is what the next start goes on from.
    pub(super) fn go_on_with(
        &mut self,
        mut simulation: Simulation,
        said: Said<'_>,
    ) -> Result<(), ServerError> {
        self.say(said);
        // the new session reads them from the file
        self.keep_bans();
        if let Some(live) = self.live.take() {
            // its port has to be free for the next one
            live.host.close();
        }
        match self.open_again(&mut simulation) {
            Ok(live) => {
                self.simulation = simulation;
                self.live = Some(live);
                self.abandoned = Abandoned::default();
                self.roster.begin_anew();
                Ok(())
            }
            Err(error) => {
                self.stop = Some(StopReason::Failed);
                Err(error)
            }
        }
    }

    /// Opens the next session at the port of the last one. The system may give it back a moment later, and that's no reason to stop.
    fn open_again(&mut self, simulation: &mut Simulation) -> Result<Live, ServerError> {
        let until = Instant::now() + PORT_WAIT;
        loop {
            match self.setup.open(&self.config, simulation) {
                Err(ServerError::Net(error)) if Instant::now() < until => {
                    tracing::debug!(%error, "the port isn't free yet");
                    thread::sleep(PORT_PAUSE);
                }
                Err(ServerError::Net(error)) if self.setup.take_any_port(&self.config) => {
                    tracing::warn!(%error, "somebody else has the port now: the links to the session change");
                }
                opened => return opened,
            }
        }
    }

    // --- commands and the end ----------------------------------------------------------------------------------------

    fn do_commands(&mut self) {
        for _ in 0..MOST_COMMANDS {
            if self.is_over() {
                return;
            }
            let Ok(pending) = self.inbox.try_recv() else {
                return;
            };
            self.command(pending);
        }
    }

    fn shut_down(mut self) -> ServerSummary {
        let by_flag = if self.flags.signal.load(Ordering::Acquire) {
            StopReason::Signal
        } else {
            StopReason::Requested
        };
        let reason = self.stop.unwrap_or(by_flag);
        tracing::info!(?reason, "the server stops");
        self.say(match reason {
            StopReason::ScheduledRestart => Said::RestartNow,
            _ => Said::Stopping,
        });
        let traffic = self
            .live
            .as_ref()
            .map(|live| live.host.traffic())
            .unwrap_or_default();
        self.keep_bans();
        // the players needn't wait for the disk
        if let Some(live) = self.live.take() {
            live.host.close();
        }
        let is_kept = if self.config.autosave.enabled {
            let (reply, answer) = tokio::sync::oneshot::channel();
            self.save(None, Some(reply), true);
            answer.blocking_recv().is_ok_and(|reply| reply.ok)
        } else {
            true
        };
        // a state which was lost here is to be found again by the next start
        if is_kept && reason != StopReason::Failed {
            self.marker.finish();
        }
        ServerSummary {
            reason: Some(reason),
            frames: self.simulation.frames(),
            steps: self.metrics.snapshot(),
            longest_save_ms: self.longest_save_ms,
            autosaves: self.saver.finish(),
            restored_from_crash: self.restored_from_crash,
            memory_bytes: process_memory_bytes(),
            traffic,
        }
    }
}
