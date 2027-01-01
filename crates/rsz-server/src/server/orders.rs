// SPDX-License-Identifier: MPL-2.0
//! Carries out the commands of the console and of the control port.

use std::path::Path;

use rsz_net::message::ChatScope;
use rsz_sim::FRAME;

use super::StopReason;
use super::run::ServerLoop;
use super::setup::load_simulation;
use crate::command::{AdminCommand, CommandReply, help_text, parse_command};
use crate::control::PendingCommand;
use crate::metrics::process_memory_bytes;
use crate::persistence::save_path;
use crate::texts::Said;

impl From<Result<String, String>> for CommandReply {
    fn from(done: Result<String, String>) -> Self {
        match done {
            Ok(text) => Self::ok(text),
            Err(text) => Self::err(text),
        }
    }
}

impl ServerLoop {
    /// Does one command and answers it. A save is answered once it's written.
    pub(super) fn command(&mut self, pending: PendingCommand) {
        let PendingCommand { line, reply } = pending;
        let answer = match parse_command(&line) {
            Ok(Some(AdminCommand::Save(path))) => {
                let path = path.map(|path| save_path(&self.config.autosave.dir, &path));
                return self.save(path, Some(reply), false);
            }
            Ok(Some(command)) => self.execute(command),
            Ok(None) => CommandReply::ok(""),
            Err(why) => CommandReply::err(why),
        };
        // whoever asked may be gone
        let _ = reply.send(answer);
    }

    fn execute(&mut self, command: AdminCommand) -> CommandReply {
        match command {
            AdminCommand::Players => self.list_players(),
            AdminCommand::Kick { target, reason } => self.kick(&target, &reason),
            AdminCommand::Ban { target, reason } => self.ban(&target, &reason),
            AdminCommand::Unban { target } => self.unban(&target),
            AdminCommand::Bans => self.list_bans(),
            AdminCommand::Mute { target, muted } => self.mute(&target, muted),
            AdminCommand::Requests => return self.list_requests(),
            AdminCommand::Answer { target, admit } => self.answer(&target, admit),
            AdminCommand::Role { target, role } => self.give_role(&target, role),
            AdminCommand::Say(text) => self.tell_everybody(&text),
            // answered by the thread which writes
            AdminCommand::Save(_) => Err("not now".into()),
            AdminCommand::Load(path) => self.load(&path),
            AdminCommand::Time(command) => self.time(command),
            AdminCommand::Weather(command) => self.weather(command),
            AdminCommand::Event(name) => self.event(&name),
            AdminCommand::Train(command) => self.train(command),
            AdminCommand::Lamp { model, lamp, state } => self.lamp(&model, lamp, state),
            AdminCommand::Obstacle(command) => self.obstacle(command),
            AdminCommand::RadioStop(target) => self.radio_stop(&target),
            AdminCommand::Status => Ok(self.status()),
            AdminCommand::Stop => {
                self.stop = Some(StopReason::Requested);
                Ok("the server stops".into())
            }
            AdminCommand::Help(topic) => Ok(help_text(topic.as_deref())),
        }
        .into()
    }

    fn tell_everybody(&self, text: &str) -> Result<String, String> {
        let live = self.live.as_ref().ok_or("there is no session")?;
        live.host.lock().say(ChatScope::Everybody, text);
        tracing::info!(%text, "said to everybody");
        Ok("said".into())
    }

    fn load(&mut self, wanted: &Path) -> Result<String, String> {
        let dir = &self.config.autosave.dir;
        let path = if wanted == Path::new("latest") {
            wanted.to_path_buf()
        } else {
            save_path(dir, wanted)
        };
        let (simulation, remarks) = load_simulation(dir, &self.setup.content, &path)
            .map_err(|error| format!("load failed: {error}"))?;
        let frame = simulation.frames();
        self.go_on_with(simulation, Said::Reloading)
            .map_err(|error| format!("the session can't be opened again, the server stops: {error}"))?;
        tracing::info!(path = %path.display(), frame, "goes on from a save");
        let told = format!("goes on from {} at frame {frame}", path.display());
        Ok(std::iter::once(told)
            .chain(remarks)
            .collect::<Vec<_>>()
            .join("\n"))
    }

    fn status(&self) -> String {
        const MIB: f64 = 1024.0 * 1024.0;
        let steps = self.metrics.snapshot();
        let time = self.simulation.sky().time();
        // the session and the lines one after another: `traffic` takes the session by itself
        let players = self.live.as_ref().map_or(0, |live| {
            let session = live.host.lock();
            session.players().len()
        });
        let traffic = self.live.as_ref().map(|live| live.host.traffic());
        let traffic = traffic.unwrap_or_default();
        let sent: u64 = traffic.iter().map(|line| line.sent).sum();
        let received: u64 = traffic.iter().map(|line| line.received).sum();
        let memory = process_memory_bytes().map_or("unknown".to_owned(), |bytes| {
            format!("{:.0}MiB", bytes as f64 / MIB)
        });
        [
            format!("name: {}", self.config.server.name),
            format!("scenery: {}", self.setup.content.scenery),
            format!(
                "time: {:02}:{:02}:{:02}, up {} s, frame {} ({:.0} s simulated)",
                time.hour,
                time.minute,
                time.second as u32,
                self.started.elapsed().as_secs(),
                self.simulation.frames(),
                self.simulation.frames() as f64 * FRAME
            ),
            format!(
                "players: {players}, vehicles: {}",
                self.simulation.vehicles().ids().len()
            ),
            format!(
                "frame: mean {:.2} ms, 95% {:.2} ms, longest {:.2} ms, {} over 20 ms",
                steps.mean_ms, steps.p95_ms, steps.max_ms, steps.overruns
            ),
            format!(
                "saves: {} autosaves, the simulation stood still for {:.1} ms at most",
                self.saver.completed(),
                self.longest_save_ms
            ),
            format!("memory: {memory}"),
            format!(
                "network: {:.1} MiB sent, {:.1} MiB received over the present lines",
                sent as f64 / MIB,
                received as f64 / MIB
            ),
            format!("restored after a crash: {}", self.restored_from_crash),
        ]
        .join("\n")
    }
}
