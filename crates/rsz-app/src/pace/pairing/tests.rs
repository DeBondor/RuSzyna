// SPDX-License-Identifier: MPL-2.0
//! The decision, and a screen made of numbers on which the pictures are shown: when each of them appears, and how old it is then. A true
//! window is another matter, but the queue is that of `Fifo`.

use std::collections::VecDeque;

use super::*;

/// What a picture shows: the time of its world, and whether it was drawn.
#[derive(Clone, Copy, Debug)]
struct Content {
    time: f64,
    drawn: bool,
}

/// A screen which takes the next picture of a queue at its beat, if the card is done with it.
struct Screen {
    refresh: f64,
    free: usize,
    queue: VecDeque<(f64, Content)>,
    beat: u64,
    /// When each picture appeared.
    flips: Vec<(f64, Content)>,
}

impl Screen {
    fn step(&mut self) -> f64 {
        self.beat += 1;
        let now = self.beat as f64 * self.refresh;
        if self.queue.front().is_some_and(|(ready, _)| *ready <= now)
            && let Some((_, content)) = self.queue.pop_front()
        {
            // the one before it is free again
            self.free += usize::from(!self.flips.is_empty());
            self.flips.push((now, content));
        }
        now
    }

    /// When the next picture to fill is there.
    fn acquire(&mut self, mut now: f64) -> f64 {
        while (self.beat + 1) as f64 * self.refresh <= now {
            self.step();
        }
        while self.free == 0 {
            now = now.max(self.step());
        }
        self.free -= 1;
        now
    }
}

/// How the game plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Only drawn pictures, as without the setting: the window is waited for before the controls are read.
    Drawn,
    /// As the setting decides.
    Decided,
    /// The same with the wait before the controls.
    Held,
}

/// What a player sees of it.
#[derive(Clone, Copy, Debug)]
struct Seen {
    drawn_rate: f64,
    shown_rate: f64,
    /// How unevenly the world moves: the spread of the times the pictures appear at against those they show, ms.
    uneven: f64,
    /// From the controls to the drawn picture, ms.
    late: f64,
}

/// Plays for some seconds, with so many milliseconds of the processor and the card for each frame, a tenth more or less. A picture between
/// costs the card one more.
fn play(way: Way, hertz: f64, processor: f64, card: f64) -> Seen {
    let (processor, card) = (processor / 1000.0, card / 1000.0);
    let mut screen = Screen {
        refresh: 1.0 / hertz,
        // one is shown, and two may wait
        free: 3,
        queue: VecDeque::new(),
        beat: 0,
        flips: Vec::new(),
    };
    let mut pairing = Pairing::default();
    let (mut now, mut card_free, mut last, mut from) = (0.0_f64, 0.0_f64, None, 0.0);
    let (mut noise, mut waiting) = (1_u32, 2);
    for number in 0..1500 {
        let pair = way != Way::Drawn && pairing.is_on();
        let mut waited = 0.0;
        if !pair {
            now = screen.acquire(now);
        }
        let controls = now;
        if number == 500 {
            from = controls;
        }
        noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let share = 0.9 + 0.2 * f64::from(noise >> 16) / 65_536.0;
        now += processor * share;
        let work = card * share + if pair { 0.001 } else { 0.0 };
        card_free = card_free.max(now) + work;
        let mut show = |now: f64, time, drawn| {
            let there = if pair { screen.acquire(now) } else { now };
            waited = there - now;
            screen.queue.push_back((card_free, Content { time, drawn }));
            there
        };
        if let Some(last) = last.filter(|_| pair) {
            for _ in 0..pairing.times() {
                now = show(now, (last + controls) * 0.5, false);
            }
        }
        now = show(now, controls, true);
        let took = Took {
            whole: last.map_or(0.0, |last| controls - last),
            processor: processor * share,
            card: Some(work),
            least: 0.0,
            waited,
            refresh: screen.refresh,
        };
        pairing.follow(&took);
        if way != Way::Drawn && pairing.waiting() != waiting {
            // the window is made anew with so many; here they are only added
            screen.free += pairing.waiting() as usize - waiting as usize;
            waiting = pairing.waiting();
        }
        if way == Way::Held {
            now += pairing.hold(&took);
        }
        last = Some(controls);
    }
    for _ in 0..8 {
        screen.step();
    }
    let mut flips: Vec<_> = screen
        .flips
        .iter()
        .filter(|(_, content)| content.time >= from)
        .collect();
    // what is shown again is nothing new
    flips.dedup_by_key(|(_, content)| content.time);
    let mean = |of: &[f64]| of.iter().sum::<f64>() / of.len() as f64;
    let age = |flip: &&&(f64, Content)| (flip.0 - flip.1.time) * 1000.0;
    let ages: Vec<f64> = flips.iter().map(|flip| age(&flip)).collect();
    let drawn: Vec<f64> = flips
        .iter()
        .filter(|flip| flip.1.drawn)
        .map(|flip| age(&flip))
        .collect();
    let middle = mean(&ages);
    let squares: Vec<f64> = ages.iter().map(|age| (age - middle).powi(2)).collect();
    let span = flips[flips.len() - 1].0 - flips[0].0;
    Seen {
        drawn_rate: drawn.len() as f64 / span,
        shown_rate: flips.len() as f64 / span,
        uneven: mean(&squares).sqrt(),
        late: mean(&drawn),
    }
}

/// Screens and work: hertz, milliseconds of the processor and of the card. In the first ones a frame takes up to two pictures of the screen.
const WITHIN_TWO: [(f64, f64, f64); 6] = [
    (60.0, 5.0, 22.0),
    (60.0, 5.0, 28.0),
    (60.0, 25.0, 12.0),
    (144.0, 4.0, 9.0),
    (144.0, 6.0, 11.0),
    (144.0, 11.0, 6.0),
];
const BEYOND_TWO: [(f64, f64, f64); 4] = [
    (60.0, 8.0, 40.0),
    (144.0, 6.0, 20.0),
    (144.0, 20.0, 9.0),
    (144.0, 8.0, 30.0),
];

fn tell(case: (f64, f64, f64)) -> [Seen; 3] {
    let (hertz, processor, card) = case;
    [Way::Drawn, Way::Decided, Way::Held].map(|way| {
        let seen = play(way, hertz, processor, card);
        println!("{hertz} Hz, processor {processor} ms, card {card} ms, {way:?}: {seen:.1?}");
        seen
    })
}

#[test]
fn two_pictures_a_frame_come_evenly() {
    for case in WITHIN_TWO {
        let [drawn, decided, held] = tell(case);
        for seen in [decided, held] {
            assert!(
                (seen.shown_rate / case.0 - 1.0).abs() < 0.02,
                "every beat has one: {seen:?}"
            );
            assert!(seen.uneven < drawn.uneven * 0.3, "{seen:?} {drawn:?}");
        }
        assert!(decided.uneven < 0.9, "{decided:?}");
        // on a quick screen with much work there is next to nothing to wait for
        let less = if case.0 < 100.0 { 3.0 } else { 0.0 };
        assert!(held.late <= decided.late - less, "{held:?} {decided:?}");
    }
}

#[test]
fn a_slow_computer_loses_little_and_shows_twice_as_many() {
    for case in BEYOND_TWO {
        let [drawn, decided, held] = tell(case);
        for seen in [decided, held] {
            assert!(seen.drawn_rate > drawn.drawn_rate * 0.92, "{seen:?} {drawn:?}");
            assert!((seen.shown_rate / seen.drawn_rate - 2.0).abs() < 0.02, "{seen:?}");
            assert!(seen.uneven < drawn.uneven * 1.15 + 0.2, "{seen:?} {drawn:?}");
        }
    }
}

#[test]
fn a_computer_which_keeps_up_is_left_alone() {
    for case in [(60.0, 5.0, 9.0), (60.0, 9.0, 12.0), (144.0, 2.0, 5.0)] {
        let [drawn, decided, held] = tell(case);
        for seen in [decided, held] {
            assert!(
                seen.drawn_rate == drawn.drawn_rate && seen.shown_rate == drawn.shown_rate,
                "{seen:?}"
            );
            assert_eq!(seen.late, drawn.late);
        }
    }
}

/// Feeds it frames of a kind, and says after how many seconds it changed its mind.
fn until_change(pairing: &mut Pairing, took: Took) -> Option<f64> {
    let (before, mut time) = (pairing.is_on(), 0.0);
    for _ in 0..1000 {
        pairing.follow(&took);
        time += took.whole;
        if pairing.is_on() != before {
            return Some(time);
        }
    }
    None
}

#[test]
fn it_changes_its_mind_slowly_and_only_with_a_reason() {
    let at_60 = Took {
        whole: 0.022,
        processor: 0.005,
        card: Some(0.021),
        refresh: 1.0 / 60.0,
        ..Took::default()
    };
    let mut pairing = Pairing::default();
    let on = until_change(&mut pairing, at_60).expect("it helps");
    assert!((0.4..1.0).contains(&on), "{on}");
    let pair = Took {
        whole: 2.0 / 60.0,
        card: Some(0.022),
        ..at_60
    };
    assert_eq!(until_change(&mut pairing, pair), None, "no to and fro");
    // the limit of the player is why there are so few
    let easy = Took {
        card: Some(0.006),
        ..pair
    };
    let limited = Took {
        least: 1.0 / 30.0,
        ..easy
    };
    assert_eq!(until_change(&mut pairing, limited), None);
    assert_eq!(until_change(&mut pairing, Took { card: None, ..easy }), None);
    let off = until_change(&mut pairing, easy).expect("it keeps up by itself");
    assert!(off > 2.0, "{off}");
    // too few to go on from
    let slow = Took { whole: 0.15, ..at_60 };
    assert_eq!(until_change(&mut pairing, slow), None);
    assert!(until_change(&mut pairing, at_60).is_some());
    assert!(until_change(&mut pairing, slow).is_some());
    // a stutter says nothing
    until_change(&mut pairing, at_60);
    let stutter = Took { whole: 0.4, ..at_60 };
    assert_eq!(until_change(&mut pairing, stutter), None);
}
