// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/command.cpp (command_queue)
//! What the devices give, and the commands which go on working while they are held.

use crate::action::Action;
use crate::command::{Command, Mode};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// The part of a press an event stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Phase {
    /// The key went down, or a control was given a value.
    Press,
    /// The key is still down.
    Repeat,
    /// The key was let go.
    Release,
}

/// One thing the player did.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InputEvent {
    /// What the player wants.
    pub action: Action,
    /// Whether it begins, goes on or ends.
    pub phase: Phase,
    /// The parameters of the action (`param1` and `param2` in the C++). Zero for actions which take none.
    pub value: [f64; 2],
}

impl InputEvent {
    /// An event without parameters.
    pub fn new(action: impl Into<Action>, phase: Phase) -> Self {
        Self {
            action: action.into(),
            phase,
            value: [0.0; 2],
        }
    }

    /// A value given to an action.
    pub fn value(action: impl Into<Action>, value: [f64; 2]) -> Self {
        Self {
            action: action.into(),
            phase: Phase::Press,
            value,
        }
    }

    /// The command of the event, if it is one.
    pub fn command(&self) -> Option<Command> {
        match self.action {
            Action::Command(command) => Some(command),
            Action::Player(_) => None,
        }
    }
}

/// Keeps the commands working which work as long as they are held, like the moving of a brake handle.
///
/// Whoever runs the simulation has one for each player: it passes the commands of the player through [`Self::admit`], and in
/// every step carries out what [`Self::active`] gives, with [`Phase::Repeat`] and the length of the step.
#[derive(Clone, Debug, Default)]
pub struct ContinuousCommands {
    active: BTreeSet<Command>,
}

impl ContinuousCommands {
    /// Takes note of a command. Returns whether it is to be carried out now: repeats coming from the keyboard are not,
    /// since the steps of the simulation repeat a continuous command by themselves.
    pub fn admit(&mut self, command: Command, phase: Phase) -> bool {
        if command.info().mode == Mode::OneOff {
            return true;
        }
        match phase {
            Phase::Press => {
                self.active.insert(command);
            }
            Phase::Release => {
                self.active.remove(&command);
            }
            Phase::Repeat => return false,
        }
        true
    }

    /// The commands held now, in a fixed order.
    pub fn active(&self) -> impl Iterator<Item = Command> + '_ {
        self.active.iter().copied()
    }

    /// Lets go of everything, for a player who left.
    pub fn clear(&mut self) {
        self.active.clear();
    }
}

/// Repeats a held control at a steady rate, however fast the pictures are drawn.
#[derive(Clone, Debug)]
pub(crate) struct Repeater {
    pub(crate) interval: f64,
    accumulator: f64,
}

/// How long a held control waits before it starts to repeat, in seconds.
const REPEAT_DELAY: f64 = 0.25;
/// No more repeats than this in one call, whatever the rate and the time that passed.
const MOST_REPEATS: u32 = 32;

impl Default for Repeater {
    fn default() -> Self {
        Self {
            interval: 0.075,
            accumulator: 0.0,
        }
    }
}

impl Repeater {
    /// A control was pressed: the first repeat waits.
    pub(crate) fn restart(&mut self) {
        self.accumulator = -REPEAT_DELAY;
    }

    /// The number of repeats due after `dt` seconds, at `rate` times the usual rate.
    pub(crate) fn advance(&mut self, dt: f64, rate: f64) -> u32 {
        let interval = (self.interval / rate).max(0.001);
        self.accumulator += dt.max(0.0);
        let mut due = 0;
        while self.accumulator > interval {
            self.accumulator -= interval;
            due += 1;
            if due == MOST_REPEATS {
                self.accumulator = 0.0;
            }
        }
        due
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_continuous_command_works_from_press_to_release() {
        let mut held = ContinuousCommands::default();
        assert!(held.admit(Command::TrainBrakeIncrease, Phase::Press));
        assert!(held.admit(Command::HornLowActivate, Phase::Press));
        assert_eq!(held.active().collect::<Vec<_>>(), [Command::TrainBrakeIncrease]);
        assert!(!held.admit(Command::TrainBrakeIncrease, Phase::Repeat));
        assert!(held.admit(Command::MasterControllerIncrease, Phase::Repeat));
        assert!(held.admit(Command::TrainBrakeIncrease, Phase::Release));
        assert_eq!(held.active().count(), 0);
    }

    #[test]
    fn repeats_wait_and_then_come_at_a_steady_rate() {
        let mut repeater = Repeater::default();
        repeater.restart();
        let early: u32 = (0..30).map(|_| repeater.advance(0.01, 1.0)).sum();
        assert_eq!(early, 0);
        let one_second: u32 = (0..100).map(|_| repeater.advance(0.01, 1.0)).sum();
        assert_eq!(one_second, 14);
        // a long pause doesn't pour out repeats
        assert_eq!(repeater.advance(1000.0, 1.0), MOST_REPEATS);
        assert_eq!(repeater.advance(0.01, 1.0), 0);
    }
}
