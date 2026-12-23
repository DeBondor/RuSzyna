// SPDX-License-Identifier: MPL-2.0
//! The weather of a session: the same on every machine to the bit.
//!
//! The weather follows from its [`Setup`] and from the [`Command`]s between its steps (`rsz-weather`). So the host tells the setup,
//! every command with the step of the simulation it holds from, and to whoever joins the state of a moment and the commands since.
//!
//! A command holds from a moment a little ahead, so that it's mostly there in time. For one which comes late a [`WeatherKeeper`]
//! goes back to a state it has kept and does the steps since then once more.

use crate::packet::MAX_TIME;
use crate::wire::{WireError, check};
use rsz_core::PHYSICS_DT;
use rsz_weather::{Command, Setup, Snapshot, Stations, World};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// The largest setup which is told, as bytes of a message: the words of a scenery can be many.
pub const MAX_SETUP: usize = 64 * 1024;
/// The largest command.
pub const MAX_COMMAND: usize = 12 * 1024;
/// A command holds from so far ahead, s of the session.
pub(crate) const LEAD: f64 = 0.3;

/// How many steps of the simulation the world has done at this time of it: a command of step `n` is carried out when `n` steps
/// are done, before the next one.
pub fn step_at(world: f64) -> u64 {
    // a step which has just been reached isn't to be missed by the last bit of the number
    (world.max(0.0) / PHYSICS_DT + 1e-4) as u64
}

/// How the weather was at a moment, and by which of the commands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WeatherState {
    /// So many steps were done.
    pub step: u64,
    /// So many commands were carried out: they are in it, whatever step they hold from.
    pub commands: u64,
    pub state: Box<Snapshot>,
}

/// What the host tells of the weather.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum WeatherNews {
    /// What the weather is made of at the start: a new `WeatherKeeper` is made of it (`WeatherKeeper::of()`).
    Setup(Box<Setup>),
    State(WeatherState),
    /// A change, the `number`th one from the start, which holds from this step. The steps never go back from one to the next.
    Command {
        number: u64,
        step: u64,
        command: Command,
    },
}

fn size<T: Serialize>(value: &T) -> usize {
    postcard::experimental::serialized_size(value).unwrap_or(usize::MAX)
}

pub(crate) fn check_command(command: &Command) -> Result<(), WireError> {
    check(size(command) <= MAX_COMMAND, "command of the weather")
}

impl WeatherNews {
    pub(crate) fn check(&self) -> Result<(), WireError> {
        let is_step = |step: u64| check(step as f64 <= MAX_TIME / PHYSICS_DT, "step");
        match self {
            WeatherNews::Setup(setup) => {
                check(size(setup) <= MAX_SETUP, "setup of the weather")?;
                check(setup.seconds.is_finite(), "time")
            }
            WeatherNews::State(state) => is_step(state.step),
            WeatherNews::Command { step, command, .. } => {
                is_step(*step)?;
                check_command(command)
            }
        }
    }
}

/// What the host has told of the weather, for whoever joins.
#[derive(Debug, Default)]
pub(crate) struct WeatherLog {
    setup: Option<Setup>,
    state: Option<WeatherState>,
    commands: VecDeque<(u64, u64, Command)>,
    /// The number and the step of the last command.
    last: (u64, u64),
}

impl WeatherLog {
    /// So many commands are kept: a player who joins gets them all.
    const MOST: usize = 256;
    /// The game is asked for a state after so many commands, or so many steps.
    const ENOUGH: usize = 32;
    const LONG_AGO: u64 = 30_000;

    pub fn start(&mut self, setup: Setup, state: WeatherState) {
        self.last = (state.commands, state.step);
        self.setup = Some(setup);
        self.state = Some(state);
        self.commands.clear();
    }

    pub fn is_started(&self) -> bool {
        self.setup.is_some()
    }

    /// The state of a later moment: the commands which are in it needn't be told any more.
    pub fn keep(&mut self, state: WeatherState) {
        if self.state.as_ref().is_none_or(|known| state.step >= known.step) && state.commands <= self.last.0 {
            self.commands.retain(|(number, ..)| *number > state.commands);
            self.state = Some(state);
        }
    }

    pub fn wants_state(&self, step: u64) -> bool {
        self.is_started()
            && (self.commands.len() >= Self::ENOUGH
                || self
                    .state
                    .as_ref()
                    .is_some_and(|known| step.saturating_sub(known.step) > Self::LONG_AGO))
    }

    /// Enters a command which is to hold from the step `wanted`. None if there is no weather yet, or the game hasn't given a state for
    /// too long.
    pub fn add(&mut self, wanted: u64, command: Command) -> Option<WeatherNews> {
        if !self.is_started() || self.commands.len() >= Self::MOST {
            return None;
        }
        // in the order they were given, whatever the clock has done meanwhile
        let (number, step) = (self.last.0 + 1, wanted.max(self.last.1));
        self.last = (number, step);
        self.commands.push_back((number, step, command.clone()));
        Some(WeatherNews::Command {
            number,
            step,
            command,
        })
    }

    /// Everything somebody who joins has to know. Without `setup` for one who has it already.
    pub fn news(&self, with_setup: bool) -> Vec<WeatherNews> {
        let setup = self
            .setup
            .iter()
            .filter(|_| with_setup)
            .map(|setup| WeatherNews::Setup(Box::new(setup.clone())));
        let state = self.state.iter().cloned().map(WeatherNews::State);
        let commands = self
            .commands
            .iter()
            .map(|(number, step, command)| WeatherNews::Command {
                number: *number,
                step: *step,
                command: command.clone(),
            });
        setup.chain(state).chain(commands).collect()
    }
}

/// The weather of one machine, kept in step with the others. The host has one as well.
#[derive(Debug)]
pub struct WeatherKeeper {
    world: World,
    step: u64,
    /// So many commands are carried out: always the first ones.
    done: u64,
    /// Those which wait for their step, and those which may be needed again: number, step, command.
    commands: VecDeque<(u64, u64, Command)>,
    /// States of the past, the oldest first.
    marks: VecDeque<WeatherState>,
    in_step: bool,
}

impl WeatherKeeper {
    /// A state is kept so often, steps, and so many of them.
    const MARK_EVERY: u64 = 100;
    const MOST_MARKS: usize = 40;
    /// More steps at once than this aren't done one by one.
    const MOST_STEPS: u64 = 60_000;
    const MOST_COMMANDS: usize = 1024;

    /// `world` as it is at the start, when `step` steps of the simulation are done.
    pub fn new(world: World, step: u64) -> Self {
        let mut keeper = Self {
            world,
            step,
            done: 0,
            commands: VecDeque::new(),
            marks: VecDeque::new(),
            in_step: true,
        };
        keeper.marks.push_back(keeper.state());
        keeper
    }

    /// The weather a setup makes. All machines of a session need the same table of climates.
    pub fn of(setup: &Setup, stations: Stations) -> Self {
        Self::new(World::new(setup, stations).0, 0)
    }

    /// The weather as it is after the last step done.
    pub fn world(&self) -> &World {
        &self.world
    }

    /// The steps done.
    pub fn step(&self) -> u64 {
        self.step
    }

    /// How it is now: for `HostSession::set_weather()` and `keep_weather()`.
    pub fn state(&self) -> WeatherState {
        WeatherState {
            step: self.step,
            commands: self.done,
            state: Box::new(self.world.snapshot()),
        }
    }

    /// Whether it's the weather of the host to the bit as far as it's known. If it isn't, `ClientSession::ask_weather()` puts it right.
    pub fn is_in_step(&self) -> bool {
        self.in_step
    }

    /// Takes over what the host tells. For a setup a new keeper is to be made (`of()`); this one takes no notice of it.
    pub fn take(&mut self, news: WeatherNews) {
        match news {
            WeatherNews::Setup(_) => {}
            WeatherNews::State(state) => self.restore(state),
            WeatherNews::Command {
                number,
                step,
                command,
            } => self.command(number, step, command),
        }
    }

    /// Goes on from a state of the host, to the step reached here. One no weather has changes nothing.
    fn restore(&mut self, state: WeatherState) {
        let target = self.step;
        if self.world.restore((*state.state).clone()).is_err() {
            self.in_step = false;
            return;
        }
        (self.step, self.done) = (state.step, state.commands);
        self.commands.retain(|(number, ..)| *number > state.commands);
        self.marks = VecDeque::from([state]);
        self.in_step = true;
        self.carry_out_due();
        self.advance_to(target);
    }

    /// A command which holds from `step`. A late one is carried out at its place all the same.
    fn command(&mut self, number: u64, step: u64, command: Command) {
        let (last, after) = self
            .commands
            .back()
            .map_or((self.done, 0), |(number, step, _)| (*number, *step));
        if number <= last.max(self.done) {
            return;
        }
        if number > last.max(self.done) + 1 || self.commands.len() >= Self::MOST_COMMANDS {
            // one is missing
            self.in_step = false;
        }
        if self.commands.len() >= Self::MOST_COMMANDS {
            return;
        }
        let step = step.max(after);
        self.commands.push_back((number, step, command));
        if step >= self.step {
            self.carry_out_due();
            return;
        }
        let Some(mark) = self.marks.iter().rposition(|mark| mark.step <= step) else {
            // older than anything known here
            self.in_step = false;
            self.carry_out_due();
            return;
        };
        let target = self.step;
        self.marks.truncate(mark + 1);
        if let Some(mark) = self.marks.back()
            // it was a sound one when it was taken
            && self.world.restore((*mark.state).clone()).is_ok()
        {
            (self.step, self.done) = (mark.step, mark.commands);
        }
        self.carry_out_due();
        self.advance_to(target);
    }

    /// Carries out the commands which hold by now.
    fn carry_out_due(&mut self) {
        let from = self.commands.partition_point(|(number, ..)| *number <= self.done);
        for (number, step, command) in self.commands.iter().skip(from) {
            if *step > self.step {
                break;
            }
            // all the machines refuse the same ones
            if let Err(error) = self.world.apply(command) {
                tracing::warn!(%error, "a command of the weather changes nothing");
            }
            self.done = *number;
        }
    }

    /// The older the marks are, the further apart they may be: those of the last seconds are close to each other, and there is one
    /// of ten minutes ago too, for whoever has just come and gets the commands of these minutes one after another.
    fn thin_out_marks(&mut self) {
        let step = |mark: Option<&WeatherState>| mark.map_or(0, |mark| mark.step);
        if self.step - step(self.marks.front()) > Self::MOST_STEPS {
            self.marks.pop_front();
        }
        if self.marks.len() <= Self::MOST_MARKS {
            return;
        }
        let needless = (1..self.marks.len() - 1).find(|place| {
            let (before, after) = (step(self.marks.get(place - 1)), step(self.marks.get(place + 1)));
            4 * (after - before) <= self.step - after
        });
        self.marks.remove(needless.unwrap_or(0));
    }

    /// Does the steps up to `step`. It never goes back.
    pub fn advance_to(&mut self, step: u64) {
        let steps = step.saturating_sub(self.step);
        if steps > Self::MOST_STEPS {
            // the clock was set, or the machine slept: it's near enough until the host is asked
            self.world.advance((steps - Self::MOST_STEPS) as f64 * PHYSICS_DT);
            self.step += steps - Self::MOST_STEPS;
            self.in_step = false;
        }
        while self.step < step {
            self.world.advance(PHYSICS_DT);
            self.step += 1;
            self.carry_out_due();
            if self.step.is_multiple_of(Self::MARK_EVERY) {
                self.marks.push_back(self.state());
                self.thin_out_marks();
                let needless = self.marks.front().map_or(0, |oldest| oldest.commands);
                self.commands.retain(|(number, ..)| *number > needless);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rsz_core::Rng;
    use rsz_weather::{Date, Kind};

    fn world() -> World {
        let setup = Setup {
            seed: 5,
            ..Setup::default()
        };
        World::new(&setup, Stations::builtin()).0
    }

    fn any_command(rng: &mut Rng) -> Command {
        let seconds = rng.range(0.0, 20.0) as f32;
        match (rng.unit() * 6.0) as u32 {
            0 => Command::Preset {
                kind: Some(Kind::Blizzard),
                seconds,
            },
            1 => Command::Preset { kind: None, seconds },
            2 => Command::Overcast(rng.range(0.0, 2.0) as f32),
            3 => Command::FogRange(rng.range(50.0, 20_000.0) as f32),
            4 => Command::Temperature(rng.range(-20.0, 30.0) as f32),
            _ => Command::Text {
                text: "24012G20MPS 3000 -SN OVC010 M02/M03".into(),
                seconds,
            },
        }
    }

    #[test]
    fn whatever_comes_late_the_weather_is_the_same_to_the_bit() {
        let mut rng = Rng::named(3, "late weather");
        let mut host = WeatherKeeper::new(world(), 0);
        let mut client = WeatherKeeper::new(world(), 0);
        let mut log = WeatherLog::default();
        log.start(Setup::default(), host.state());
        let mut underway: Vec<(u64, WeatherNews)> = Vec::new();
        for step in 0..12_000_u64 {
            if rng.unit() < 0.004 && step < 11_000 {
                let ahead = if rng.unit() < 0.3 { 0 } else { 30 };
                let news = log.add(step + ahead, any_command(&mut rng)).unwrap();
                host.take(news.clone());
                // half of them come after the step they hold from; they keep their order, as in one stream
                let last = underway.last().map_or(0, |(comes, _)| *comes);
                let latest = 60.0 + 600.0 * rng.unit();
                let comes = last.max(step + rng.range(1.0, latest) as u64);
                underway.push((comes, news));
            }
            underway.retain(|(comes, news)| {
                if *comes == step {
                    client.take(news.clone());
                }
                *comes > step
            });
            host.advance_to(step);
            // in frames of several steps
            if step % 3 == 0 {
                client.advance_to(step);
            }
            if log.wants_state(step) || step % 5000 == 77 {
                log.keep(host.state());
            }
        }
        host.advance_to(12_000);
        client.advance_to(12_000);
        assert!(underway.is_empty() && client.is_in_step());
        assert_eq!(client.state(), host.state());
        assert!(host.state().commands > 20);
        // whoever joins now has it too, also one who is told all of it twice
        let mut late = WeatherKeeper::of(&Setup::default(), Stations::builtin());
        late.advance_to(12_000);
        for news in log.news(true).into_iter().chain(log.news(false)) {
            assert_eq!(news.check(), Ok(()));
            late.take(news);
        }
        assert_eq!(late.state(), host.state());
        assert_ne!(host.world().snapshot(), world().snapshot());
    }

    fn told(number: u64, step: u64, command: Command) -> WeatherNews {
        WeatherNews::Command {
            number,
            step,
            command,
        }
    }

    #[test]
    fn what_is_too_late_is_noticed() {
        let mut keeper = WeatherKeeper::new(world(), 0);
        let mut host = WeatherKeeper::new(world(), 0);
        // minutes late is not too late
        keeper.advance_to(50_000);
        keeper.take(told(1, 100, Command::Overcast(1.5)));
        host.take(told(1, 100, Command::Overcast(1.5)));
        host.advance_to(50_000);
        assert!(keeper.is_in_step() && keeper.marks.len() <= WeatherKeeper::MOST_MARKS);
        assert_eq!(keeper.state(), host.state());
        // a quarter of an hour is
        keeper.advance_to(100_000);
        keeper.take(told(2, 9_000, Command::Overcast(0.2)));
        assert!(!keeper.is_in_step());
        host.take(told(2, 50_000, Command::Overcast(0.2)));
        host.advance_to(99_000);
        keeper.take(WeatherNews::State(host.state()));
        host.advance_to(100_000);
        assert!(keeper.is_in_step());
        assert_eq!(keeper.state(), host.state());
        // one which has never come
        keeper.take(told(4, 100_100, Command::Overcast(0.5)));
        assert!(!keeper.is_in_step());
        // a clock which leaps by years costs no years
        keeper.advance_to(u64::MAX / 2);
        assert!(!keeper.is_in_step() && keeper.step() == u64::MAX / 2);
    }

    #[test]
    fn a_change_in_a_pause_is_seen_at_once_and_once() {
        let mut keeper = WeatherKeeper::new(world(), 0);
        let mut log = WeatherLog::default();
        log.start(Setup::default(), keeper.state());
        keeper.advance_to(500);
        keeper.take(log.add(500, Command::Temperature(-7.0)).unwrap());
        assert_eq!(keeper.world().temperature(), -7.0);
        log.keep(keeper.state());
        // a draw: twice it would be another weather
        let preset = Command::Preset {
            kind: None,
            seconds: 0.0,
        };
        keeper.take(log.add(500, preset).unwrap());
        let mut late = WeatherKeeper::new(world(), 0);
        late.advance_to(500);
        log.news(false).into_iter().for_each(|news| late.take(news));
        assert_eq!(late.state(), keeper.state());
        assert_eq!(log.news(true).len(), 3);
    }

    #[test]
    fn steps_count_by_the_time() {
        assert_eq!((step_at(-1.0), step_at(0.0), step_at(0.0099)), (0, 0, 0));
        assert!((1..100_000_u64).all(|step| step_at(step as f64 * PHYSICS_DT) == step));
        assert_eq!(step_at(f64::NAN), 0);
    }

    #[test]
    fn too_much_of_it_is_refused() {
        let command = Command::Text {
            text: "x".repeat(MAX_COMMAND),
            seconds: 0.0,
        };
        assert!(check_command(&command).is_err());
        let setup = Setup {
            section: vec!["word".into(); MAX_SETUP],
            ..Setup::default()
        };
        assert!(WeatherNews::Setup(Box::new(setup)).check().is_err());
        assert!(
            told(1, u64::MAX, Command::Full(true)).check().is_err()
        );
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(400))]
        #[test]
        fn any_weather_of_a_stranger_can_be_stepped(bytes in proptest::collection::vec(any::<u8>(), 1..900), kind in 0_u8..3, inner in 0_u8..11) {
            let mut bytes = bytes;
            bytes.insert(0, kind);
            if kind == 2 {
                // the first command, at step 3
                bytes.splice(1..1, [1, 3, inner]);
            }
            if let Ok((news, _)) = postcard::take_from_bytes::<WeatherNews>(&bytes)
                && news.check().is_ok()
            {
                if let WeatherNews::Setup(setup) = &news {
                    let mut strange = WeatherKeeper::of(setup, Stations::builtin());
                    strange.advance_to(20);
                }
                let mut keeper = WeatherKeeper::new(world(), 0);
                keeper.advance_to(5);
                keeper.take(news);
                keeper.advance_to(120);
            }
        }

        /// Sound in its form, absurd in its numbers.
        #[test]
        fn a_setup_with_any_numbers_makes_a_weather(seed in any::<u64>(), seconds in any::<f64>(), temperature in any::<f32>(),
            ground in any::<f32>(), year in any::<i32>(), month in any::<u8>(), day in any::<u8>(), words in proptest::collection::vec("[a-z0-9.-]{0,8}", 0..12)) {
            let setup = Setup { seed, seconds, temperature, ground, date: Date { year, month, day }, section: words, ..Setup::default() };
            let news = WeatherNews::Setup(Box::new(setup.clone()));
            if news.check().is_ok() {
                let mut keeper = WeatherKeeper::of(&setup, Stations::builtin());
                keeper.advance_to(30);
            }
        }
    }
}
