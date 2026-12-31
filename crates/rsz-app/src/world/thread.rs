// SPDX-License-Identifier: MPL-2.0
//! The thread of the simulation. It steps the world on its own beat and never waits for the pictures; they take the scenes it left.

use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rsz_core::PHYSICS_DT;

use crate::world::blend;
use crate::world::runner::{Happened, Order, Runner};
use crate::world::{Pace, Scene};

/// A picture is drawn so far behind the simulation, seconds of the clock on the wall: a step, and a little for a thread which
/// woke up late.
const BEHIND: f64 = PHYSICS_DT + 0.004;
/// A big scenery takes longer over a step than that, and then the picture is drawn farther behind, or the trains would stand for a moment
/// in every other picture and leap in the next. So far at most.
const MOST_BEHIND: f64 = 0.06;
/// ... and a little farther than needed.
const SPARE: f64 = 0.001;
/// While that changes, what is seen goes slower by this share, or faster by a part of it.
const SLOWER: f64 = 0.02;
const FASTER: f64 = 0.002;
/// Times between two scenes which count: about two seconds of them.
const COUNTED: usize = 200;
/// The moments of the pictures go by the time each took. If they are farther from the clock than this, seconds, they begin anew.
const ASTRAY: f64 = 0.008;
/// How many scenes are kept.
const KEPT: usize = 32;
/// The thread looks for orders at least so often.
const LONGEST_SLEEP: Duration = Duration::from_millis(20);
/// At most so long is spent stepping before publishing scenes and reading new orders.
const MOST_WORK: Duration = Duration::from_millis(40);

/// What the thread leaves for the pictures.
struct Board {
    scenes: VecDeque<Arc<Scene>>,
    /// When the last scene was the present.
    at: Instant,
    lag: Lag,
    happened: Vec<Happened>,
    /// Seconds the last steps took, on average.
    cost: f64,
    failed: bool,
}

/// How far behind the simulation the pictures are drawn.
#[derive(Clone, Debug)]
struct Lag {
    /// How old the last scene had become each time another one came.
    ages: VecDeque<f64>,
    behind: f64,
}

impl Default for Lag {
    fn default() -> Self {
        Self {
            ages: VecDeque::with_capacity(COUNTED),
            behind: BEHIND,
        }
    }
}

impl Lag {
    /// Another scene came when the last one was so old, seconds.
    fn came(&mut self, age: f64) {
        if self.ages.len() == COUNTED {
            self.ages.pop_front();
        }
        self.ages.push_back(age);
        let mut sorted: Vec<f64> = self.ages.iter().copied().collect();
        sorted.sort_by(f64::total_cmp);
        // a hitch now and then is not worth it
        let most_of_them = sorted.get(sorted.len() * 19 / 20).copied().unwrap_or(BEHIND);
        let wanted = (most_of_them + SPARE).clamp(BEHIND, MOST_BEHIND);
        let passed = age.clamp(0.0, 0.1);
        self.behind += (wanted - self.behind).clamp(-FASTER * passed, SLOWER * passed);
    }
}

/// A world on a thread of its own.
pub struct WorldThread {
    /// The moment of the last picture.
    moment: Instant,
    orders: Sender<Order>,
    board: Arc<Mutex<Board>>,
    thread: Option<JoinHandle<()>>,
}

fn lock(board: &Mutex<Board>) -> MutexGuard<'_, Board> {
    // a thread which panicked leaves plain data behind
    board.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl WorldThread {
    /// Starts the thread.
    pub fn start(runner: Runner) -> std::io::Result<Self> {
        let (orders, inbox) = channel();
        let board = Arc::new(Mutex::new(Board {
            scenes: VecDeque::from([Arc::clone(runner.scene())]),
            at: Instant::now(),
            lag: Lag::default(),
            happened: Vec::new(),
            cost: 0.0,
            failed: false,
        }));
        let shared = Arc::clone(&board);
        let thread = std::thread::Builder::new()
            .name("rsz-world".into())
            .spawn(move || run(runner, &inbox, &shared))?;
        Ok(Self {
            moment: Instant::now(),
            orders,
            board,
            thread: Some(thread),
        })
    }

    /// Asks the thread for something.
    pub fn order(&self, order: Order) {
        // a thread which is gone is told of by `is_running`
        let _ = self.orders.send(order);
    }

    /// The scene to draw at a moment.
    pub fn scene(&self, now: Instant) -> Arc<Scene> {
        let (scenes, at, behind) = {
            let board = lock(&self.board);
            (board.scenes.clone(), board.at, board.lag.behind)
        };
        // the moment of a picture may be a little before that of the last scene
        let since =
            now.saturating_duration_since(at).as_secs_f64() - at.saturating_duration_since(now).as_secs_f64();
        pick(&scenes, since, behind)
    }

    /// The scene for the next picture, which comes `seconds` after the last one. A camera which flies goes by the same seconds, so what goes
    /// beside it stands still in the picture, however long the work took which was done before this is asked.
    pub fn picture(&mut self, now: Instant, seconds: f64) -> Arc<Scene> {
        let next = self.moment + Duration::from_secs_f64(seconds.clamp(0.0, 1.0));
        let off = now.saturating_duration_since(next) + next.saturating_duration_since(now);
        self.moment = if off.as_secs_f64() < ASTRAY { next } else { now };
        self.scene(self.moment)
    }

    /// What happened since this was asked last.
    pub fn take_happened(&self) -> Vec<Happened> {
        std::mem::take(&mut lock(&self.board).happened)
    }

    /// Seconds a step takes, on average.
    pub fn cost(&self) -> f64 {
        lock(&self.board).cost
    }

    /// Whether the thread still goes. A fault in the world ends it.
    pub fn is_running(&self) -> bool {
        !lock(&self.board).failed && self.thread.as_ref().is_some_and(|thread| !thread.is_finished())
    }
}

impl Drop for WorldThread {
    fn drop(&mut self) {
        let (closed, _) = channel();
        self.orders = closed;
        if let Some(thread) = self.thread.take() {
            // a panic in it was written down by the hook
            let _ = thread.join();
        }
    }
}

/// The scene for a picture taken `since` seconds after the last one was the present, drawn so far behind.
fn pick(scenes: &VecDeque<Arc<Scene>>, since: f64, behind: f64) -> Arc<Scene> {
    let Some(last) = scenes.back() else {
        return Arc::new(Scene::default());
    };
    let speed = if last.pace.paused { 0.0 } else { last.pace.speed };
    if speed == 0.0 {
        return Arc::clone(last);
    }
    let wanted = last.time + (since - behind) * speed;
    let after = scenes.iter().rposition(|scene| scene.time <= wanted);
    let (before, after) = match after {
        // the first one is newer already: the world has just begun
        None => return scenes.front().map_or_else(|| Arc::clone(last), Arc::clone),
        Some(place) => match scenes.get(place + 1) {
            None => return Arc::clone(last),
            Some(after) => (&scenes[place], after),
        },
    };
    let step = after.time - before.time;
    let share = if step > 0.0 {
        (wanted - before.time) / step
    } else {
        1.0
    };
    blend::scene(before, after, share)
}

fn run(mut runner: Runner, inbox: &Receiver<Order>, board: &Mutex<Board>) {
    struct Mourner<'b>(&'b Mutex<Board>);
    impl Drop for Mourner<'_> {
        fn drop(&mut self) {
            if std::thread::panicking() {
                lock(self.0).failed = true;
            }
        }
    }
    let _mourner = Mourner(board);
    let mut last = Instant::now();
    let mut scenes = Vec::new();
    let mut pace = runner.pace();
    loop {
        let wait = Duration::from_secs_f64(runner.next_step()).min(LONGEST_SLEEP);
        // the timer of a channel is coarse on Windows, `sleep` isn't
        if !wait.is_zero() {
            std::thread::sleep(wait);
        }
        loop {
            match inbox.try_recv() {
                Ok(order) => runner.order(order),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let now = Instant::now();
        let passed = (now - last).as_secs_f64();
        last = now;
        runner.advance_for(passed, MOST_WORK, &mut scenes);
        let happened = runner.take_happened();
        let new_pace: Pace = runner.pace();
        if scenes.is_empty() && happened.is_empty() && new_pace == pace {
            continue;
        }
        let cost = now.elapsed().as_secs_f64() / scenes.len().max(1) as f64;
        // the last scene was the present a part of a step ago
        let owed = PHYSICS_DT / new_pace.speed.max(1e-3) - runner.next_step();
        let mut board = lock(board);
        if !scenes.is_empty() {
            if new_pace != pace {
                // scenes of another pace don't fit the clock
                board.scenes.clear();
            }
            let stands = new_pace.paused || new_pace.speed == 0.0;
            if new_pace == pace && !stands {
                let age = board.at.elapsed().as_secs_f64();
                board.lag.came(age);
            }
            board.scenes.extend(scenes.drain(..));
            let excess = board
                .scenes
                .len()
                .saturating_sub(KEPT.max(new_pace.speed as usize * 4));
            board.scenes.drain(..excess);
            board.at = now
                .checked_sub(Duration::from_secs_f64(owed.clamp(0.0, 0.1)))
                .unwrap_or(now);
            board.cost += (cost - board.cost) * 0.05;
        }
        board.happened.extend(happened);
        pace = new_pace;
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
