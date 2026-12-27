// SPDX-License-Identifier: MPL-2.0
//! How a train rolls in and out: a locomotive which brakes and pulls away, and wagons with a little slack between them, which run up to
//! each other one after another.

/// How far the train has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// It rolls in.
    Arrives,
    /// It stands.
    #[default]
    Stands,
    /// It pulls away.
    Leaves,
    /// It is under way with the view beside it: only the rail runs.
    Travels,
}

/// Seconds a train needs to roll in.
const ARRIVAL: f32 = 1.35;
/// How a train pulls away, metres for a second for each second. Not that of a real one, which would take a minute.
const PULL: f32 = 26.0;
/// How much the wagons slow down when nobody pushes them.
const DRAG: f32 = 5.0;
/// The slack of a coupling, metres. More than there is, as nobody would see it.
const SLACK: f32 = 0.22;
/// When the first wagon runs up to the locomotive, as a share of the arrival: just before it stands.
const FIRST: f32 = 0.92;
/// Seconds until the next wagon runs up to the one before it, and how long each takes for it.
const WAVE: (f32, f32) = (0.05, 0.2);
/// Behind so many wagons nobody waits for the last of them.
const WAVES: usize = 24;
/// Seconds of a step of the wagons.
const STEP: f32 = 1.0 / 240.0;
/// The speed of the rail while the game loads, metres for a second.
const CRUISE: f32 = 34.0;

/// A train on its way. All lengths are metres; its front is at 0 when it stands, and what is behind has negative places.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    /// Where the front of each vehicle is, and its speed.
    vehicles: Vec<(f32, f32)>,
    lengths: Vec<f32>,
    phase: Phase,
    /// Seconds in this phase.
    age: f32,
    /// How far away it began to roll in.
    from: f32,
    /// How far the rail has run under it, and how quickly it does.
    rail: (f32, f32),
}

impl Run {
    /// A train of vehicles of these lengths, the first at the head. It comes from `from` metres away, or stands there at once.
    pub fn new(lengths: Vec<f32>, from: Option<f32>) -> Self {
        let speed = from.map_or(0.0, |from| 2.0 * from / ARRIVAL);
        let slack = if from.is_some() { SLACK } else { 0.0 };
        let mut front = -from.unwrap_or(0.0);
        let vehicles = lengths
            .iter()
            .map(|length| {
                let at = front;
                // a train which is pulled is as long as it can be
                front -= length + slack;
                (at, speed)
            })
            .collect();
        Self {
            vehicles,
            lengths,
            phase: if from.is_some() {
                Phase::Arrives
            } else {
                Phase::Stands
            },
            age: 0.0,
            from: from.unwrap_or(0.0),
            rail: (0.0, 0.0),
        }
    }

    /// Puts more vehicles to the rear, where nobody sees them yet. They go on with those before them.
    pub fn couple(&mut self, lengths: impl IntoIterator<Item = f32>) {
        let slack = if self.phase == Phase::Arrives { SLACK } else { 0.0 };
        for length in lengths {
            let last = self.vehicles.last().zip(self.lengths.last());
            let place = last.map_or((0.0, 0.0), |((at, speed), length)| (at - length - slack, *speed));
            self.vehicles.push(place);
            self.lengths.push(length);
        }
    }

    /// What it does now.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Where the front of each vehicle is.
    pub fn places(&self) -> impl Iterator<Item = f32> + '_ {
        self.vehicles.iter().map(|(at, _)| *at)
    }

    /// How far the rail has run under the train.
    pub fn rail(&self) -> f32 {
        self.rail.0
    }

    /// Pulls away and is gone.
    pub fn leave(&mut self) {
        if self.phase != Phase::Leaves {
            self.phase = Phase::Leaves;
            self.age = 0.0;
        }
    }

    /// Goes, and the view goes beside it.
    pub fn travel(&mut self) {
        if self.phase != Phase::Travels {
            self.phase = Phase::Travels;
            self.age = 0.0;
        }
    }

    /// Stands where it is meant to at once.
    pub fn rest(&mut self) {
        let mut front = 0.0;
        for ((at, speed), length) in self.vehicles.iter_mut().zip(&self.lengths) {
            (*at, *speed) = (front, 0.0);
            front -= length;
        }
        self.phase = Phase::Stands;
        self.rail.1 = 0.0;
    }

    /// Whether the last vehicle has passed a place so far ahead of where the train stood.
    pub fn is_past(&self, place: f32) -> bool {
        let last = self.vehicles.last().zip(self.lengths.last());
        last.is_none_or(|((at, _), length)| at - length > place)
    }

    /// Goes on by some seconds. Whether something still moves.
    pub fn go_on(&mut self, seconds: f32) -> bool {
        let mut left = seconds;
        while left > 0.0 {
            let step = left.min(STEP);
            self.step(step);
            left -= step;
        }
        match self.phase {
            Phase::Leaves | Phase::Travels => true,
            Phase::Arrives => {
                let waves = self.vehicles.len().saturating_sub(2).min(WAVES) as f32;
                let still = self.age >= ARRIVAL.max(ARRIVAL * FIRST + waves * WAVE.0 + WAVE.1);
                if still {
                    self.phase = Phase::Stands;
                }
                !still
            }
            // the rail comes to a stop after a drive which was given up
            Phase::Stands => self.rail.1 > 0.01,
        }
    }

    /// The wagons behind a locomotive which brakes: each keeps its slack until the one before it has run up, and then does the same.
    fn close_up(&mut self, step: f32) {
        for place in 1..self.vehicles.len() {
            let (ahead, _) = self.vehicles[place - 1];
            let touching = ahead - self.lengths.get(place - 1).copied().unwrap_or_default();
            let begins = ARRIVAL * FIRST + (place - 1).min(WAVES) as f32 * WAVE.0;
            let open = 1.0 - ((self.age - begins) / WAVE.1).clamp(0.0, 1.0);
            if let Some((at, speed)) = self.vehicles.get_mut(place) {
                let now = (touching - SLACK * open * open).max(*at);
                (*at, *speed) = (now, (now - *at) / step.max(1e-6));
            }
        }
    }

    fn step(&mut self, step: f32) {
        self.age += step;
        let wanted = if self.phase == Phase::Travels { CRUISE } else { 0.0 };
        self.rail.1 += (wanted - self.rail.1).clamp(-PULL * step, PULL * 0.6 * step);
        self.rail.0 += self.rail.1 * step;
        let Some((front, speed)) = self.vehicles.first_mut() else {
            return;
        };
        match self.phase {
            Phase::Arrives => {
                // it brakes evenly, as a good driver does
                let part = (1.0 - self.age / ARRIVAL).max(0.0);
                (*front, *speed) = (-self.from * part * part, 2.0 * self.from * part / ARRIVAL);
                self.close_up(step);
                return;
            }
            Phase::Leaves => {
                *speed += PULL * step;
                *front += *speed * step;
            }
            Phase::Stands | Phase::Travels => {
                (*front, *speed) = (0.0, 0.0);
                return;
            }
        }
        for place in 1..self.vehicles.len() {
            let (ahead, pace) = self.vehicles[place - 1];
            let Some((at, speed)) = self.vehicles.get_mut(place) else {
                continue;
            };
            let touching = ahead - self.lengths.get(place - 1).copied().unwrap_or_default();
            *speed = (*speed - DRAG * step).max(0.0);
            *at += *speed * step;
            if *at >= touching {
                // the buffers meet
                (*at, *speed) = (touching, pace);
            } else if *at < touching - SLACK {
                // the coupling is tight
                (*at, *speed) = (touching - SLACK, speed.max(pace));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wagons_which_come_later_stand_behind_the_others() {
        let mut whole = Run::new(vec![19.0, 14.0, 14.0], Some(60.0));
        let mut coupled = Run::new(vec![19.0], Some(60.0));
        whole.go_on(0.4);
        coupled.go_on(0.4);
        coupled.couple([14.0, 14.0]);
        while whole.go_on(0.1) | coupled.go_on(0.1) {}
        let places: Vec<_> = whole.places().zip(coupled.places()).collect();
        assert_eq!(places.len(), 3);
        for (one, other) in places {
            assert!((one - other).abs() < 0.01, "{one} {other}");
        }
        let mut nothing = Run::new(Vec::new(), None);
        nothing.couple([5.0, 6.0]);
        assert_eq!(nothing.places().collect::<Vec<_>>(), [0.0, -5.0]);
    }

    fn places(run: &Run) -> Vec<f32> {
        run.places().collect()
    }

    #[test]
    fn a_train_rolls_in_and_its_wagons_close_up_one_after_another() {
        let mut run = Run::new(vec![16.0, 25.0, 25.0, 25.0], Some(100.0));
        let mut stopped = [None::<usize>; 4];
        let mut before = places(&run);
        for frame in 0..600 {
            let moves = run.go_on(1.0 / 60.0);
            let now = places(&run);
            for (place, (old, new)) in before.iter().zip(&now).enumerate() {
                assert!(new >= &(old - 1e-3), "vehicle {place} went back");
                if (new - old).abs() > 1e-3 {
                    stopped[place] = Some(frame);
                }
            }
            before = now;
            if !moves {
                break;
            }
        }
        assert_eq!(run.phase(), Phase::Stands);
        let now = places(&run);
        for (at, goal) in now.iter().zip([0.0, -16.0, -41.0, -66.0]) {
            assert!((at - goal).abs() < 1e-3, "{now:?}");
        }
        let stopped: Vec<usize> = stopped.into_iter().flatten().collect();
        assert_eq!(stopped.len(), 4);
        assert!(stopped.windows(2).all(|pair| pair[0] < pair[1]), "{stopped:?}");
    }

    #[test]
    fn the_wagons_follow_when_the_slack_is_out() {
        let mut run = Run::new(vec![16.0, 25.0, 25.0], None);
        assert_eq!(places(&run), [0.0, -16.0, -41.0]);
        assert!(!run.go_on(0.1));
        run.leave();
        run.go_on(0.05);
        let now = places(&run);
        assert!(
            now[0] > 0.0 && now[1] == -16.0,
            "the first wagon went at once: {now:?}"
        );
        run.go_on(3.0);
        let now = places(&run);
        assert!((now[0] - now[1] - 16.0 - SLACK).abs() < 1e-3, "{now:?}");
        assert!(run.is_past(30.0));
        assert!(!run.is_past(1e6));
    }

    #[test]
    fn only_the_rail_runs_beside_a_train_under_way() {
        let mut run = Run::new(vec![10.0, 10.0], None);
        run.travel();
        assert!(run.go_on(2.0));
        assert_eq!(places(&run), [0.0, -10.0]);
        assert!(run.rail() > 20.0);
        run.rest();
        assert!(!run.go_on(0.5));
        assert!(Run::new(Vec::new(), Some(5.0)).is_past(0.0));
    }
}
