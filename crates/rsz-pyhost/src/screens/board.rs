// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/screens.cpp, scripting/PyInt.cpp
//! Who is drawn when: the screens with their times, faults and pictures. Nothing here waits or talks to a process.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::text::{Cause, Darkness};
use crate::pictures::Picture;
use crate::values::Values;

/// The most points of a screen kept until its next picture.
const MOST_TOUCHES: usize = 64;
/// The most commands waiting for the game.
const MOST_COMMANDS: usize = 256;
/// The most lines waiting for the log of the game.
const MOST_LINES: usize = 500;
/// So often a script may fail in a row before it is asked less often, or, for a picture drawn once, no more.
const PATIENCE: u32 = 3;
/// The time between two attempts of a script which fails again and again.
const PAUSE: Duration = Duration::from_secs(5);
/// So often a script may take the process with it.
const MOST_STRIKES: u32 = 2;
/// After so long without trouble the past is forgotten.
const FORGIVEN: Duration = Duration::from_secs(600);
/// A screen which is off for its script took too long is tried once more after so long: the computer may have been busy with other things.
const TRIED_AGAIN: Duration = Duration::from_secs(300);
/// What a picture is taken to cost before the first has been drawn.
const UNKNOWN_COST: Duration = Duration::from_millis(30);

/// A screen in [`Screens`](super::Screens).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScreenId(pub(super) u32);

/// When a screen is drawn anew.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    /// Again and again, with so much time between.
    Every(Duration),
    /// Once: the textures named `make:` and the signs.
    Once,
}

impl Refresh {
    /// As the `updatetime:` of a screen says, in milliseconds, or else the setting of the player. In the original a
    /// screen with a time of 0 or less is drawn once.
    pub fn of_interval(milliseconds: Option<i32>, usual: Duration) -> Self {
        match milliseconds {
            None => Self::Every(usual),
            Some(time) if time > 0 => Self::Every(Duration::from_millis(time.unsigned_abs().into())),
            Some(_) => Self::Once,
        }
    }
}

/// A screen to be drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenRequest {
    /// The path of the script from the folder of the game, without `.py`. The class in it is named as the file.
    pub script: String,
    /// What the script gets besides the state.
    pub parameters: Values,
    /// Who owns it, say the vehicle. A script may keep things between two pictures: all screens of one script and one
    /// owner have them in common, those of different owners don't. (In the original all screens of a script do.)
    pub owner: String,
    /// When it is drawn.
    pub refresh: Refresh,
    /// How much it matters, say the part of the view it takes. Nothing is drawn for 0 or less.
    pub priority: f32,
}

/// How a screen is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenState {
    /// There is no picture yet.
    Waiting,
    /// It has a picture.
    Live,
    /// The last attempt gave no picture, for this reason; there will be more. It keeps the picture it had.
    Failing(String),
    /// It will have no more pictures: show it switched off.
    Dark(Darkness),
}

/// What a screen wants done in the train which is driven: a command by the name the original has for it.
///
/// It comes from a script of a stranger. The one who carries it out decides which commands a screen may give.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScreenCommand {
    /// The screen.
    pub screen: ScreenId,
    /// The name, as `lightsset`.
    pub name: String,
    /// Its parameters, 0 when not given.
    pub parameters: [i32; 2],
}

impl ScreenCommand {
    /// `name;first;second`. What isn't a number counts as 0.
    fn parse(screen: ScreenId, text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, ';');
        let name = parts
            .next()
            .filter(|name| !name.is_empty() && name.len() <= 64)?
            .to_owned();
        let mut number = || {
            parts
                .next()
                .and_then(|part| part.trim().parse().ok())
                .unwrap_or(0)
        };
        Some(Self {
            screen,
            name,
            parameters: [number(), number()],
        })
    }
}

/// A line for the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogLine {
    /// The script it is about; empty for the process as a whole.
    pub script: String,
    /// Whether something is wrong.
    pub fault: bool,
    /// What there is to say, in English or in the words of the script.
    pub text: String,
}

/// How long the pictures of a screen take, as seen from the game: with what is asked for meanwhile, without the time
/// spent waiting.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timing {
    /// Pictures drawn.
    pub pictures: u64,
    /// The first, which loads the script and what it needs.
    pub first: Duration,
    /// The last one.
    pub last: Duration,
    /// All together.
    pub total: Duration,
}

impl Timing {
    /// A usual one, leaving out the first.
    pub fn mean(&self) -> Option<Duration> {
        let rest = u32::try_from(self.pictures.checked_sub(1)?)
            .ok()
            .filter(|&rest| rest > 0)?;
        Some((self.total - self.first) / rest)
    }
}

/// What a host is to draw.
#[derive(Clone, Debug)]
pub(super) struct Job {
    pub screen: ScreenId,
    pub renderer: u32,
    pub script: String,
    pub values: Values,
}

/// What came of it.
#[derive(Debug)]
pub(super) enum Outcome {
    Drawn {
        picture: Picture,
        commands: Vec<String>,
    },
    /// The script failed, at loading or at drawing.
    Failed {
        loading: bool,
        reason: String,
    },
    /// The process is gone.
    Lost(Darkness),
}

struct Waiting {
    state: Arc<Values>,
    touches: Vec<[f32; 2]>,
    since: Instant,
}

struct Screen {
    request: ScreenRequest,
    renderer: u32,
    host: usize,
    touches: Vec<[f32; 2]>,
    waiting: Option<Waiting>,
    is_drawing: bool,
    last: Option<Instant>,
    not_before: Option<Instant>,
    failures: u32,
    strikes: u32,
    last_strike: Option<Instant>,
    state: ScreenState,
    picture: Option<Picture>,
    is_fresh: bool,
    timing: Timing,
}

impl Screen {
    fn is_dark(&self) -> bool {
        matches!(self.state, ScreenState::Dark(_))
    }

    /// Whether it takes part at all.
    fn is_wanted(&self) -> bool {
        let is_done = self.request.refresh == Refresh::Once && self.picture.is_some();
        self.request.priority > 0.0 && !self.is_dark() && !is_done
    }

    fn interval(&self) -> Duration {
        match self.request.refresh {
            Refresh::Every(interval) => interval,
            Refresh::Once => Duration::ZERO,
        }
    }

    /// The part of a processor it takes.
    fn load(&self) -> f64 {
        match self.request.refresh {
            Refresh::Every(interval) if !self.is_dark() => {
                let cost = if self.timing.pictures == 0 {
                    UNKNOWN_COST
                } else {
                    self.timing.last
                };
                cost.as_secs_f64() / interval.as_secs_f64().max(0.02)
            }
            _ => 0.001,
        }
    }

    /// Who goes first: the one which matters more, though nobody waits for ever.
    fn urgency(&self, now: Instant) -> f64 {
        let Some(waiting) = &self.waiting else { return 0.0 };
        let waited = now.saturating_duration_since(waiting.since).as_secs_f64();
        f64::from(self.request.priority) * (1.0 + waited / self.interval().as_secs_f64().max(0.2))
    }
}

struct Renderer {
    number: u32,
    host: usize,
    screens: u32,
}

/// All the screens.
pub(super) struct Board {
    screens: BTreeMap<u32, Screen>,
    renderers: HashMap<(String, String), Renderer>,
    /// For each host the renderers it can let go.
    forgotten: Vec<Vec<u32>>,
    /// For each host why it draws nothing, if it does not.
    dark: Vec<Option<Darkness>>,
    most_at_once: usize,
    next: u32,
    commands: Vec<ScreenCommand>,
    lines: VecDeque<LogLine>,
}

impl Board {
    pub fn new(hosts: usize, most_at_once: usize) -> Self {
        Self {
            screens: BTreeMap::new(),
            renderers: HashMap::new(),
            forgotten: vec![Vec::new(); hosts],
            dark: vec![None; hosts],
            most_at_once,
            next: 0,
            commands: Vec::new(),
            lines: VecDeque::new(),
        }
    }

    fn number(&mut self) -> u32 {
        // four thousand million screens in one game are none too few
        self.next = self.next.wrapping_add(1);
        self.next
    }

    /// The host for a script which isn't loaded for that owner yet.
    fn host_for(&self, owner: &str) -> usize {
        // Scripts of one cab use functions of each other: `rozklad_macrosystem_pomorze` one of `newag_lusterka`. The
        // original has all the scripts in one place, so nobody has noticed.
        if !owner.is_empty()
            && let Some(neighbour) = self.screens.values().find(|screen| screen.request.owner == owner)
        {
            return neighbour.host;
        }
        let load = |host: usize| {
            self.screens
                .values()
                .filter(|screen| screen.host == host)
                .map(Screen::load)
                .sum::<f64>()
        };
        let hosts = (0..self.dark.len()).map(|host| (self.has_given_up(host), load(host), host));
        hosts
            .min_by(|one, other| one.0.cmp(&other.0).then(one.1.total_cmp(&other.1)))
            .map_or(0, |(.., host)| host)
    }

    pub fn add(&mut self, request: ScreenRequest) -> ScreenId {
        let key = (request.script.clone(), request.owner.clone());
        let number = self.number();
        if !self.renderers.contains_key(&key) {
            let host = self.host_for(&request.owner);
            self.renderers.insert(
                key.clone(),
                Renderer {
                    number,
                    host,
                    screens: 0,
                },
            );
        }
        let (renderer, host) = match self.renderers.get_mut(&key) {
            Some(renderer) => {
                renderer.screens += 1;
                (renderer.number, renderer.host)
            }
            None => (number, 0),
        };
        let screen = Screen {
            request,
            renderer,
            host,
            touches: Vec::new(),
            waiting: None,
            is_drawing: false,
            last: None,
            not_before: None,
            failures: 0,
            strikes: 0,
            last_strike: None,
            state: ScreenState::Waiting,
            picture: None,
            is_fresh: false,
            timing: Timing::default(),
        };
        self.screens.insert(number, screen);
        ScreenId(number)
    }

    pub fn remove(&mut self, id: ScreenId) {
        let Some(screen) = self.screens.remove(&id.0) else {
            return;
        };
        let key = (screen.request.script, screen.request.owner);
        if let Some(renderer) = self.renderers.get_mut(&key) {
            renderer.screens -= 1;
            if renderer.screens == 0 {
                self.forgotten[renderer.host].push(renderer.number);
                self.renderers.remove(&key);
            }
        }
    }

    /// Whether the host has any screen.
    pub fn is_used(&self, host: usize) -> bool {
        self.screens
            .values()
            .any(|screen| screen.host == host && !screen.is_dark())
    }

    pub fn set_priority(&mut self, id: ScreenId, priority: f32) {
        if let Some(screen) = self.screens.get_mut(&id.0) {
            screen.request.priority = if priority.is_finite() { priority } else { 0.0 };
        }
    }

    pub fn touch(&mut self, id: ScreenId, point: [f32; 2]) {
        if let Some(screen) = self
            .screens
            .get_mut(&id.0)
            .filter(|screen| screen.touches.len() < MOST_TOUCHES)
        {
            screen.touches.push(point);
        }
    }

    /// The screens which want values now, those which matter more first. Of those which matter less than the most
    /// which are drawn at once, none does. A screen whose last order is still being worked on isn't among them, so
    /// when there is more to do than there is time, all of them become slower and nothing piles up.
    pub fn due(&mut self, now: Instant) -> Vec<ScreenId> {
        self.try_late_ones(now);
        let mut wanted: Vec<_> = self
            .screens
            .iter()
            .filter(|(_, screen)| {
                screen.is_wanted() && self.dark.get(screen.host).is_some_and(Option::is_none)
            })
            .collect();
        wanted.sort_by(|(_, one), (_, other)| other.request.priority.total_cmp(&one.request.priority));
        wanted.truncate(self.most_at_once);
        wanted.retain(|(_, screen)| {
            let is_time = screen
                .last
                .is_none_or(|last| now.saturating_duration_since(last) >= screen.interval());
            let is_paused = screen.not_before.is_some_and(|time| now < time);
            is_time && !is_paused && screen.waiting.is_none() && !screen.is_drawing
        });
        wanted.into_iter().map(|(&number, _)| ScreenId(number)).collect()
    }

    /// Whoever took too long some time ago has another try. One more loss, and it is off again for as long.
    fn try_late_ones(&mut self, now: Instant) {
        for screen in self.screens.values_mut() {
            let is_late = matches!(&screen.state, ScreenState::Dark(why) if why.cause == Cause::Hang);
            let last = screen.last_strike;
            if is_late && last.is_none_or(|last| now.saturating_duration_since(last) > TRIED_AGAIN) {
                screen.strikes = MOST_STRIKES - 1;
                screen.state = if screen.picture.is_some() {
                    ScreenState::Live
                } else {
                    ScreenState::Waiting
                };
            }
        }
    }

    /// Takes the values for a picture. Gives the host which is to draw it.
    pub fn submit(&mut self, id: ScreenId, state: Arc<Values>, now: Instant) -> Option<usize> {
        let dark = &self.dark;
        let can_draw =
            |screen: &&mut Screen| !screen.is_dark() && dark.get(screen.host).is_some_and(Option::is_none);
        let screen = self.screens.get_mut(&id.0).filter(can_draw)?;
        screen.last = Some(now);
        // points of an order which hasn't been begun aren't lost with it
        let mut touches = screen
            .waiting
            .take()
            .map(|waiting| waiting.touches)
            .unwrap_or_default();
        touches.append(&mut screen.touches);
        touches.truncate(MOST_TOUCHES);
        screen.waiting = Some(Waiting {
            state,
            touches,
            since: now,
        });
        Some(screen.host)
    }

    /// What the host does next.
    pub fn pick(&mut self, host: usize, now: Instant) -> Option<Job> {
        let (&number, screen) = self
            .screens
            .iter_mut()
            .filter(|(_, screen)| screen.host == host && screen.waiting.is_some())
            .max_by(|(_, one), (_, other)| one.urgency(now).total_cmp(&other.urgency(now)))?;
        let waiting = screen.waiting.take()?;
        screen.is_drawing = true;
        // in the order of the original: of two values of one kind the later one counts
        let mut values = screen.request.parameters.clone();
        values.extend(Values::clone(&waiting.state));
        values.set("touches", waiting.touches);
        Some(Job {
            screen: ScreenId(number),
            renderer: screen.renderer,
            script: screen.request.script.clone(),
            values,
        })
    }

    /// The renderers the host can let go.
    pub fn take_forgotten(&mut self, host: usize) -> Vec<u32> {
        self.forgotten
            .get_mut(host)
            .map(std::mem::take)
            .unwrap_or_default()
    }

    /// Takes what came of a job.
    pub fn finish(&mut self, id: ScreenId, outcome: Outcome, took: Duration, now: Instant) {
        // it may have been removed meanwhile
        let Some(screen) = self.screens.get_mut(&id.0) else {
            return;
        };
        screen.is_drawing = false;
        if screen.is_dark() {
            // it was struck off for what this picture has cost
            return;
        }
        match outcome {
            Outcome::Drawn { picture, commands } => {
                screen.picture = Some(picture);
                screen.is_fresh = true;
                screen.state = ScreenState::Live;
                screen.failures = 0;
                screen.not_before = None;
                let timing = &mut screen.timing;
                if timing.pictures == 0 {
                    timing.first = took;
                }
                timing.pictures += 1;
                timing.last = took;
                timing.total += took;
                let room = MOST_COMMANDS.saturating_sub(self.commands.len());
                self.commands.extend(
                    commands
                        .iter()
                        .filter_map(|text| ScreenCommand::parse(id, text))
                        .take(room),
                );
            }
            Outcome::Failed { loading, reason } => {
                screen.failures += 1;
                let is_hopeless =
                    loading || screen.request.refresh == Refresh::Once && screen.failures >= PATIENCE;
                let is_news = screen.state != ScreenState::Failing(reason.clone());
                let script = screen.request.script.clone();
                if is_hopeless {
                    screen.waiting = None;
                    screen.state = ScreenState::Dark(Darkness::new(Cause::Script, &reason));
                } else {
                    if screen.failures >= PATIENCE {
                        screen.not_before = Some(now + PAUSE);
                    }
                    screen.state = ScreenState::Failing(reason.clone());
                }
                if is_news || is_hopeless {
                    self.log(LogLine {
                        script,
                        fault: true,
                        text: reason,
                    });
                }
            }
            Outcome::Lost(darkness) => self.strike(id, darkness, now),
        }
    }

    /// The process was lost through this screen. The second time soon after the first it is off.
    pub fn strike(&mut self, id: ScreenId, darkness: Darkness, now: Instant) {
        let Some(screen) = self.screens.get_mut(&id.0) else {
            return;
        };
        if screen
            .last_strike
            .is_none_or(|last| now.saturating_duration_since(last) > FORGIVEN)
        {
            screen.strikes = 0;
        }
        screen.strikes += 1;
        screen.last_strike = Some(now);
        let line = LogLine {
            script: screen.request.script.clone(),
            fault: true,
            text: darkness.detail.clone(),
        };
        if screen.strikes >= MOST_STRIKES {
            screen.waiting = None;
            screen.state = ScreenState::Dark(darkness);
        } else {
            screen.state = ScreenState::Failing(darkness.detail);
        }
        self.log(line);
    }

    /// The host draws no more, for this reason; its screens are dark.
    pub fn give_up(&mut self, host: usize, darkness: Darkness) {
        for screen in self.screens.values_mut().filter(|screen| screen.host == host) {
            screen.waiting = None;
            screen.is_drawing = false;
        }
        self.log(LogLine {
            script: String::new(),
            fault: true,
            text: darkness.detail.clone(),
        });
        if let Some(dark) = self.dark.get_mut(host) {
            *dark = Some(darkness);
        }
    }

    /// Whether the host has given up.
    pub fn has_given_up(&self, host: usize) -> bool {
        self.dark.get(host).is_some_and(Option::is_some)
    }

    /// Forgets all that went wrong.
    pub fn retry(&mut self) {
        for host in 0..self.dark.len() {
            self.revive(host);
        }
    }

    /// The same for one host, which begins anew.
    pub fn revive(&mut self, host: usize) {
        if let Some(dark) = self.dark.get_mut(host) {
            *dark = None;
        }
        for screen in self.screens.values_mut().filter(|screen| screen.host == host) {
            screen.strikes = 0;
            screen.failures = 0;
            screen.not_before = None;
            if !matches!(screen.state, ScreenState::Live) {
                screen.state = if screen.picture.is_some() {
                    ScreenState::Live
                } else {
                    ScreenState::Waiting
                };
            }
        }
    }

    pub fn state(&self, id: ScreenId) -> Option<ScreenState> {
        let screen = self.screens.get(&id.0)?;
        Some(match self.dark.get(screen.host) {
            Some(Some(darkness)) => ScreenState::Dark(darkness.clone()),
            _ => screen.state.clone(),
        })
    }

    pub fn timing(&self, id: ScreenId) -> Option<Timing> {
        self.screens.get(&id.0).map(|screen| screen.timing)
    }

    /// The last picture of a screen.
    pub fn picture(&self, id: ScreenId) -> Option<Picture> {
        self.screens.get(&id.0)?.picture.clone()
    }

    /// The pictures which have come since the last call.
    pub fn take_pictures(&mut self) -> Vec<(ScreenId, Picture)> {
        let fresh = self.screens.iter_mut().filter_map(|(&number, screen)| {
            std::mem::take(&mut screen.is_fresh).then_some(())?;
            Some((ScreenId(number), screen.picture.clone()?))
        });
        fresh.collect()
    }

    pub fn take_commands(&mut self) -> Vec<ScreenCommand> {
        std::mem::take(&mut self.commands)
    }

    pub fn log(&mut self, line: LogLine) {
        if self.lines.len() >= MOST_LINES {
            // the last lines say more about what is wrong now
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub fn take_log(&mut self) -> Vec<LogLine> {
        std::mem::take(&mut self.lines).into()
    }
}

#[cfg(test)]
#[path = "board_tests.rs"]
mod tests;
