// SPDX-License-Identifier: MPL-2.0
//! What the panel of a vehicle and the window of the difficulty ask of the running world.

use std::path::PathBuf;

use rsz_core::VehicleId;
use rsz_launcher_core::settings::{PhysicsLog, Rules as Chosen};
use rsz_sim::EndedLog;

use super::RunningWorld;
use crate::session::rules;
use crate::text::{say, say_with};
use crate::world::{News, Own};

/// The folder of the logs among the player's data, named as in the original.
const LOGS: &str = "physicslog";
/// Whether the host chose other rules is looked at once in so many frames: five times a second.
const LOOKED_EVERY: u64 = 10;

impl RunningWorld {
    /// Where the logs go. None: the player has no folder here, or it can't be made.
    fn log_folder(&self) -> Option<PathBuf> {
        let folder = self.data.as_ref()?.subfolder(LOGS);
        let folder = folder.inspect_err(|error| tracing::warn!("the folder of the logs: {error}"));
        Some(folder.ok()?.root().to_owned())
    }

    /// Begins to write down the physics of a vehicle, or ends it.
    pub(super) fn log_physics(&mut self, vehicle: VehicleId, on: bool) {
        let word = if !on {
            self.simulation.end_vehicle_log(vehicle).map(ended)
        } else if let Some(folder) = self.log_folder() {
            let known = self.simulation.vehicles().vehicle(vehicle);
            if known.is_some_and(|known| known.is_replica()) {
                Some(say("inspect.log_elsewhere"))
            } else {
                Some(match self.simulation.log_vehicle(vehicle, &folder) {
                    Ok(path) => say_with("inspect.log_begun", &[("file", &path.display().to_string())]),
                    Err(error) => say_with("inspect.log_failed", &[("reason", &error.to_string())]),
                })
            }
        } else {
            Some(say("inspect.log_no_folder"))
        };
        self.news.extend(word.map(News::Say));
        self.reporter.hurry(&mut self.simulation, self.me);
    }

    /// What the player chose for themselves.
    pub(super) fn take_own(&mut self, own: Own) {
        let [speed, step] = own.brake_keys;
        self.simulation.desks_mut().set_brake_keys(speed, step);
        self.simulation.set_clock_free(!own.clock_of_now);
        if let Some(drive) = &mut self.drive {
            drive.keep_odometers(own.odometer_days);
        }
        let of = match own.physics_log {
            PhysicsLog::Off => rsz_ai::PhysicsLog::Off,
            PhysicsLog::Trains => rsz_ai::PhysicsLog::Trains,
            PhysicsLog::All => rsz_ai::PhysicsLog::All,
        };
        if self.simulation.rules().drivers.physics_log == of {
            return;
        }
        let word = match self.log_folder() {
            None => Some(say("inspect.log_no_folder")),
            Some(folder) => match self.simulation.log_physics(of, &folder) {
                Ok(faults) => {
                    for (file, fault) in faults {
                        tracing::warn!("the log {file}: {fault}");
                    }
                    (of != rsz_ai::PhysicsLog::Off)
                        .then(|| say_with("inspect.log_begun", &[("file", &folder.display().to_string())]))
                }
                Err(error) => Some(say_with("inspect.log_failed", &[("reason", &error.to_string())])),
            },
        };
        self.news.extend(word.map(News::Say));
    }

    /// Other rules for the drive which runs.
    pub(super) fn change_rules(&mut self, chosen: &Chosen) {
        let mut now = self.simulation.rules().clone();
        rules::change(&mut now, chosen);
        match self.simulation.set_rules(now) {
            Ok(()) => {
                self.reporter.rule(&rules::told(self.simulation.rules()));
                tracing::info!("the rules of the drive are others: {chosen:?}");
            }
            Err(why) => self.refuse(why),
        }
    }

    /// The debug mode is switched on, or off again. In a session only who leads it may.
    pub(super) fn switch_debug(&mut self) {
        let mut now = self.simulation.rules().clone();
        now.physics.debug = !now.physics.debug;
        match self.simulation.set_rules(now) {
            Ok(()) => {
                let on = self.simulation.rules().physics.debug;
                self.reporter.debug(on);
                // the page in front has controls which are only there in it
                self.reporter.hurry(&mut self.simulation, self.me);
                self.news.push(News::Say(say(if on {
                    "debug.mode_on"
                } else {
                    "debug.mode_off"
                })));
            }
            Err(why) => self.refuse(why),
        }
    }

    /// After a frame: logs which ended by themselves, and rules the host changed.
    pub(super) fn follow_instructor(&mut self) {
        let over = self.simulation.take_ended_logs();
        self.news
            .extend(over.into_iter().map(|log| News::Say(ended(log))));
        if self.simulation.is_visit() && self.simulation.frames().is_multiple_of(LOOKED_EVERY) {
            self.reporter.debug(self.simulation.rules().physics.debug);
            if self.reporter.rule(&rules::told(self.simulation.rules())) {
                self.news.push(News::Say(say("difficulty.changed_by_host")));
            }
        }
    }
}

fn ended(log: EndedLog) -> rsz_launcher_core::text::Message {
    match log.fault {
        None => say_with("inspect.log_ended", &[("file", &log.path.display().to_string())]),
        Some(fault) => {
            tracing::warn!("the physics log of {}: {fault}", log.name);
            say_with("inspect.log_failed", &[("reason", &fault)])
        }
    }
}
