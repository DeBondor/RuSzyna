// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/doorwings.h (fold_*)
//! How a folding door moves.
//!
//! Its moves take as long as at the constant speeds of the definition, but the speed changes along the way. Opening, it is
//! fastest at the closed door and slows down towards the open one, and once around the middle. Closing, it swings to the
//! middle and shuts in the rest; with `DoorFoldHold` it holds there for so many seconds, the wings rocking a little towards the
//! closed door, a bit differently each time.

use rsz_core::math;

use super::state::Fold;

/// Opening: the speed at the fully open door, as a part of the full speed.
const SLOWEST: f32 = 0.08;
/// Under 1: fast most of the way, then slowing down steeply near the open door.
const SLOWDOWN: f32 = 0.6;
/// Where the wings hold on closing and slow down on opening, as a part of the range.
const HOLD_AT: f32 = 0.5;
/// How much of the speed the slowdown on opening takes away at its middle.
const SLOWDOWN_DEPTH: f32 = 0.75;
/// The slowdown on opening, as a part of the range either way.
const SLOWDOWN_WIDTH: f32 = 0.08;
/// Closing: the speed at the start and at the end of the swing and of the shutting.
const CLOSE_SLOWEST: f32 = 0.25;
/// Closing: the part of the closing time the swing to the hold takes.
const SWING_PART: f32 = 0.8 / 1.5;
/// The longest step the motion is reckoned in \[s\].
const LONGEST_STEP: f32 = 0.002;
/// The full speed in times the average one, at which a move takes as long as at the constant speed (`fold_open_peak`): the
/// integral the original takes once at its start. A test takes it anew.
const OPEN_PEAK: f32 = 2.284_256;
/// The same for the swing and the shutting (`fold_close_peak`).
const CLOSE_PEAK: f32 = 1.587_029_9;

/// How long the moves of a folding door take \[s\] (`fold_times`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FoldTimes {
    /// Opening.
    pub open: f32,
    /// Closing, without the hold.
    pub close: f32,
    /// The hold half way on closing.
    pub hold: f32,
}

impl FoldTimes {
    /// The times over a range at the speeds of the definition. A speed of zero leaves the door where it is, as it did at the
    /// constant speed.
    pub fn of(range: f32, open_speed: f32, close_speed: f32, hold: f32) -> Self {
        let time = |speed: f32| if speed > 0.0 { range / speed } else { 0.0 };
        Self {
            open: time(open_speed),
            close: time(close_speed),
            hold: hold.max(0.0),
        }
    }
}

/// How the wings rock while they hold on closing (`fold_rocking`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rocking {
    /// Up to so many degrees towards the closed door.
    pub amplitude: f32,
    /// So many times a second.
    pub frequency: f32,
    /// Where it starts \[rad\].
    pub phase: f32,
}

fn sin(angle: f32) -> f32 {
    math::sin(f64::from(angle)) as f32
}

fn cos(angle: f32) -> f32 {
    math::cos(f64::from(angle)) as f32
}

/// Opening: the speed with the door so far open, as a part of the full one.
fn open_speed_part(open: f32) -> f32 {
    let open = open.clamp(0.0, 1.0);
    let slowdown = (open - HOLD_AT) / SLOWDOWN_WIDTH;
    let way = math::pow(f64::from(1.0 - open), f64::from(SLOWDOWN)) as f32;
    let dip = math::exp(f64::from(-slowdown * slowdown)) as f32;
    (SLOWEST + (1.0 - SLOWEST) * way) * (1.0 - SLOWDOWN_DEPTH * dip)
}

/// Closing: the speed of the swing or of the shutting so far along it, as a part of its full one.
fn close_speed_part(along: f32) -> f32 {
    CLOSE_SLOWEST + (1.0 - CLOSE_SLOWEST) * sin(std::f32::consts::PI * along.clamp(0.0, 1.0))
}

/// The speed of the door at a position, in units of the range a second (`fold_speed`).
pub fn speed(position: f32, range: f32, opening: bool, times: &FoldTimes) -> f32 {
    if opening {
        return OPEN_PEAK * range / times.open * open_speed_part(position / range);
    }
    let hold = range * HOLD_AT;
    if position > hold {
        // the swing, from fully open to the hold
        let length = range - hold;
        return CLOSE_PEAK * length / (times.close * SWING_PART)
            * close_speed_part((range - position) / length);
    }
    // the shutting, from the hold to closed
    CLOSE_PEAK * hold / (times.close * (1.0 - SWING_PART)) * close_speed_part((hold - position) / hold)
}

/// Starts a move from a position (`fold_begin`).
pub fn begin(
    fold: &mut Fold,
    position: f32,
    range: f32,
    opening: bool,
    times: &FoldTimes,
    rocking: &Rocking,
) {
    let rocking = if opening { Rocking::default() } else { *rocking };
    *fold = Fold {
        begun: true,
        opening,
        hold_done: opening || times.hold <= 0.0 || position <= range * HOLD_AT,
        hold_left: 0.0,
        rock: 0.0,
        open_time: times.open,
        close_time: times.close,
        hold_time: times.hold,
        rock_amplitude: rocking.amplitude,
        rock_frequency: rocking.frequency,
        rock_phase: rocking.phase,
    };
}

/// Moves the door towards a target for at most the time left, and takes off it what that took. Returns whether it got there.
/// In short steps, so that the result hardly depends on the length of the frame (`fold_move_towards`).
fn move_towards(
    position: &mut f32,
    target: f32,
    range: f32,
    opening: bool,
    times: &FoldTimes,
    time: &mut f32,
) -> bool {
    let direction = if opening { 1.0 } else { -1.0 };
    while *time > 0.0 {
        if (*position - target) * direction >= 0.0 {
            *position = target;
            return true;
        }
        let step = time.min(LONGEST_STEP);
        // the middle of the step, for the speed changing along it
        let middle = *position + 0.5 * step * direction * speed(*position, range, opening, times);
        let next = *position + step * direction * speed(middle, range, opening, times);
        if (next - target) * direction >= 0.0 {
            // there: only the time the rest of the way took, at the speed of this step
            *time -= step * (target - *position) / (next - *position);
            *position = target;
            return true;
        }
        *position = next;
        *time -= step;
    }
    false
}

/// The angle the wings rock by so long into their hold: towards the closed door, so never above 0, and back, swelling and
/// fading over the hold (`fold_rock`).
fn rock(fold: &Fold, held: f32) -> f32 {
    const PI: f32 = std::f32::consts::PI;
    let swell = sin(PI * (held / fold.hold_time).clamp(0.0, 1.0));
    -fold.rock_amplitude * swell * (0.5 - 0.5 * cos(2.0 * PI * fold.rock_frequency * held + fold.rock_phase))
}

/// The position after so much of the move begun by [`begin`] (`fold_advance`). Without a range or a time of the move the door
/// stays where it is.
pub fn advance(fold: &mut Fold, position: f32, range: f32, dt: f32) -> f32 {
    let times = FoldTimes {
        open: fold.open_time,
        close: fold.close_time,
        hold: fold.hold_time,
    };
    let of_move = if fold.opening { times.open } else { times.close };
    if range <= 0.0 || of_move <= 0.0 {
        return position;
    }
    let mut position = position.max(0.0).min(range);
    let mut time = dt;
    while time > 0.0 {
        if fold.hold_left > 0.0 {
            let held = time.min(fold.hold_left);
            fold.hold_left -= held;
            time -= held;
            fold.hold_done = fold.hold_left <= 0.0;
            fold.rock = if fold.hold_done {
                0.0
            } else {
                rock(fold, fold.hold_time - fold.hold_left)
            };
            continue;
        }
        let holding = !fold.hold_done;
        let end = if fold.opening { range } else { 0.0 };
        let target = if holding { range * HOLD_AT } else { end };
        let arrived = move_towards(&mut position, target, range, fold.opening, &times, &mut time);
        if !arrived || !holding {
            // the time ran out on the way, or the door is at the end
            break;
        }
        fold.hold_left = fold.hold_time;
    }
    position
}

#[cfg(test)]
mod tests {
    use super::*;

    // A folding door of 80 degrees which holds at 40. The cases are those of tests/unit/test_door_wings.cpp.
    const RANGE: f32 = 80.0;
    const HOLD: f32 = 40.0;

    /// OpenSpeed=32 CloseSpeed=53.3 DoorFoldHold=3.3 over 80 degrees.
    fn coach() -> FoldTimes {
        FoldTimes::of(RANGE, 32.0, 80.0 / 1.5, 3.3)
    }

    fn near(value: f32, wanted: f32, epsilon: f32) {
        assert!(
            (value - wanted).abs() <= epsilon * (1.0 + wanted),
            "{value} isn't {wanted}"
        );
    }

    fn move_time(position: f32, opening: bool, step: f32) -> f32 {
        let mut fold = Fold::default();
        begin(&mut fold, position, RANGE, opening, &coach(), &Rocking::default());
        let end = if opening { RANGE } else { 0.0 };
        let (mut position, mut time) = (position, 0.0);
        while (position - end).abs() > 0.0 && time < 100.0 {
            position = advance(&mut fold, position, RANGE, step);
            time += step;
        }
        time
    }

    fn speed_at(position: f32, opening: bool) -> f32 {
        speed(position, RANGE, opening, &coach())
    }

    struct Run {
        positions: Vec<f32>,
        rocks: Vec<f32>,
    }

    impl Run {
        fn new(from: f32, opening: bool, rocking: &Rocking, seconds: f32) -> Self {
            let mut fold = Fold::default();
            begin(&mut fold, from, RANGE, opening, &coach(), rocking);
            let mut position = from;
            let (positions, rocks) = (0..(seconds * 60.0) as i32)
                .map(|_| {
                    position = advance(&mut fold, position, RANGE, 1.0 / 60.0);
                    (position, fold.rock)
                })
                .unzip();
            Self { positions, rocks }
        }

        fn held(&self) -> usize {
            self.positions
                .iter()
                .filter(|at| (*at - HOLD).abs() < 1e-4)
                .count()
        }

        fn deepest_rock(&self) -> f32 {
            self.rocks.iter().copied().fold(0.0, f32::min)
        }
    }

    #[test]
    fn the_peaks_are_the_integrals_of_the_original() {
        let peak = |part: fn(f32) -> f32| {
            const STEPS: i32 = 4096;
            let sum: f64 = (0..STEPS)
                .map(|step| 1.0 / f64::from(part((step as f32 + 0.5) / STEPS as f32)))
                .sum();
            (sum / f64::from(STEPS)) as f32
        };
        assert_eq!(peak(open_speed_part), OPEN_PEAK);
        assert_eq!(peak(close_speed_part), CLOSE_PEAK);
    }

    #[test]
    fn it_opens_and_closes_in_its_time_whatever_the_step() {
        for step in [1.0 / 60.0, 1.0 / 15.0] {
            near(move_time(0.0, true, step), 2.5, 0.03);
            near(move_time(RANGE, false, step), 4.8, 0.02);
        }
        near(move_time(0.0, true, 0.5), 2.5, 0.2);
        near(move_time(RANGE, false, 0.5), 4.8, 0.1);
    }

    #[test]
    fn closing_it_holds_and_rocks_opening_it_slows_down() {
        let rocking = Rocking {
            amplitude: 2.0,
            frequency: 0.4,
            phase: 0.5,
        };
        let closing = Run::new(RANGE, false, &rocking, 7.0);
        near(closing.held() as f32, 198.0, 0.02);
        assert!(closing.rocks.iter().all(|rock| *rock <= 0.0));
        assert!((-2.0..-1.0).contains(&closing.deepest_rock()));
        assert_eq!(closing.rocks.last(), Some(&0.0));
        assert_eq!(closing.positions.last(), Some(&0.0));

        let opening = Run::new(0.0, true, &rocking, 4.0);
        assert!(opening.held() < 3);
        assert!(opening.rocks.iter().all(|rock| *rock == 0.0));
        assert_eq!(opening.positions.last(), Some(&RANGE));
        assert!(speed_at(40.0, true) < 0.4 * speed_at(28.0, true));
        assert!(speed_at(40.0, true) < 0.4 * speed_at(52.0, true));
    }

    #[test]
    fn it_holds_only_when_it_passes_the_place_of_the_hold() {
        let below = Run::new(30.0, false, &Rocking::default(), 2.0);
        assert_eq!((below.held(), below.positions.last()), (0, Some(&0.0)));
        let above = Run::new(60.0, false, &Rocking::default(), 5.0);
        assert!(above.held() > 190);
        assert_eq!(above.positions.last(), Some(&0.0));
    }

    #[test]
    fn the_speed_changes_along_the_way() {
        assert!(speed_at(1.0, true) > speed_at(20.0, true));
        assert!(speed_at(60.0, true) > speed_at(72.0, true));
        assert!(speed_at(79.0, true) < 0.2 * speed_at(1.0, true));

        assert!(speed_at(RANGE, false) > 0.2 * speed_at(60.0, false));
        assert!(speed_at(60.0, false) > speed_at(78.0, false));
        assert!(speed_at(60.0, false) > speed_at(42.0, false));
        assert!(speed_at(20.0, false) > speed_at(38.0, false));
        assert!(speed_at(20.0, false) > speed_at(2.0, false));
        // the swing is over in 0.8 s
        let closing = Run::new(RANGE, false, &Rocking::default(), 1.0);
        assert!((closing.positions[49] - HOLD).abs() < 1e-4);
        assert!(closing.positions[43] > HOLD);
    }

    #[test]
    fn it_stops_at_the_ends() {
        let mut fold = Fold::default();
        let still = Rocking::default();
        begin(&mut fold, 40.0, RANGE, true, &coach(), &still);
        assert_eq!(advance(&mut fold, 40.0, RANGE, 10.0), RANGE);
        begin(&mut fold, 20.0, RANGE, false, &coach(), &still);
        assert_eq!(advance(&mut fold, 20.0, RANGE, 10.0), 0.0);
        // without a range it stays where it is
        begin(&mut fold, 1.0, 0.0, false, &coach(), &still);
        assert_eq!(advance(&mut fold, 1.0, 0.0, 0.25), 1.0);
    }

    #[test]
    fn it_takes_the_times_of_the_definition_and_holds_only_with_a_hold() {
        near(coach().open, 2.5, 1e-5);
        near(coach().close, 1.5, 1e-5);
        near(coach().hold, 3.3, 1e-5);
        let bus = FoldTimes::of(88.0, 30.0, 38.0, 0.0);
        let mut fold = Fold::default();
        let rocking = Rocking {
            amplitude: 2.0,
            frequency: 0.4,
            phase: 0.0,
        };
        begin(&mut fold, 88.0, 88.0, false, &bus, &rocking);
        assert!(fold.hold_done);
        let (mut position, mut time) = (88.0, 0.0);
        while position > 0.0 && time < 10.0 {
            position = advance(&mut fold, position, 88.0, 1.0 / 60.0);
            assert_eq!(fold.rock, 0.0);
            time += 1.0 / 60.0;
        }
        near(time, 88.0 / 38.0, 0.02);
        // no speed in the definition: it stays
        begin(
            &mut fold,
            0.0,
            80.0,
            true,
            &FoldTimes::of(80.0, 0.0, 0.0, 0.0),
            &rocking,
        );
        assert_eq!(advance(&mut fold, 0.0, 80.0, 1.0), 0.0);
    }
}
