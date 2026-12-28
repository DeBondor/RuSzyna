// SPDX-License-Identifier: MPL-2.0
//! What comes next on the line, in as few words as there can be: the signal with the lamp it shows, a lower limit, the vehicle on the
//! way, the next stop, each with how far it is.

use crate::ui::{glass, palette};
use crate::world::running::facts::ahead::{AheadFacts, Glass, Lamps, Step};

/// The world is asked about the line many times a second; if it doesn't answer for longer, the numbers wait for it, seconds.
const LONGEST: f64 = 1.0;
/// A limit so near to its signal is the one the signal gives, metres.
const TOGETHER: f64 = 60.0;

/// What there is to know of.
pub struct Shown<'s> {
    /// The line.
    pub facts: &'s AheadFacts,
    /// The second of the world the picture shows.
    pub moment: f64,
    /// The own speed, km/h.
    pub speed: f64,
    /// The vehicle on the way is told of.
    pub vehicle: bool,
}

/// What something ahead is.
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// The key of a word.
    Word(&'static str),
    /// A speed, km/h.
    Limit(f64),
    /// The name of a station.
    Station(String),
}

/// Something ahead.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    /// How far, metres.
    pub at: f64,
    /// The colour of its lamp, and whether it blinks.
    pub lamp: Option<(u32, bool)>,
    /// What it is.
    pub what: What,
}

/// The metres the train went since the line was looked at.
fn gone(shown: &Shown<'_>) -> f64 {
    if shown.facts.time <= 0.0 {
        // it stood then
        return 0.0;
    }
    shown.speed / 3.6 * (shown.moment - shown.facts.time).clamp(0.0, LONGEST)
}

/// The limits which are still ahead, the first of them the one which holds now.
fn from_here(limits: &[Step], gone: f64) -> Vec<Step> {
    let mut left: Vec<Step> = Vec::with_capacity(limits.len());
    for step in limits {
        let step = Step {
            at: (step.at - gone).max(0.0),
            ..*step
        };
        if step.at <= 0.0 {
            left.clear();
        }
        left.push(step);
    }
    left
}

fn lamp_of(glass: Glass) -> u32 {
    match glass {
        Glass::Red => glass::RED,
        Glass::Green => glass::GREEN,
        Glass::Orange => glass::ORANGE,
        Glass::White => glass::WHITE,
        Glass::Blue => glass::BLUE,
    }
}

/// What a signal says to who comes towards it.
fn word_of(lamps: Lamps) -> &'static str {
    match (lamps.upper, lamps.blinks) {
        (Glass::Red, _) => "ahead.stop",
        (Glass::Orange, false) => "ahead.next_stop",
        (Glass::Orange, true) => "ahead.next_slow",
        (Glass::Green, _) => "ahead.clear",
        (Glass::White, false) => "ahead.shunting",
        (Glass::White, true) => "ahead.substitute",
        (Glass::Blue, _) => "ahead.no_shunting",
    }
}

/// What comes next, the nearest first, at most `most` of it: the next signal, the next lower limit, and a vehicle on the way when it is
/// nearer than both. With room for more also the stop and the vehicle wherever they are.
pub fn coming(shown: &Shown<'_>, most: usize) -> Vec<Thing> {
    let gone = gone(shown);
    let limits = from_here(&shown.facts.limits, gone);
    let now = limits
        .first()
        .filter(|step| step.at <= 0.0)
        .and_then(|step| step.speed);
    let lower = limits
        .iter()
        .filter(|step| step.at > 0.0)
        .find_map(|step| Some((step.at, step.speed?)))
        .filter(|(_, speed)| now.is_none_or(|now| *speed < now));
    let signal = shown.facts.signals.iter().find(|signal| signal.at >= gone);
    let mut all = Vec::new();
    // where a signal stands whose limit is told with it
    let mut signal_at = None;
    if let Some(signal) = signal {
        let at = signal.at - gone;
        let gives_speed = matches!(signal.lamps.upper, Glass::Green | Glass::Orange);
        // leave to go by a white light is told as such, and its limit beside it
        signal_at = Some(at).filter(|_| signal.lamps.upper != Glass::White);
        let limit =
            lower.filter(|(place, speed)| gives_speed && (place - at).abs() < TOGETHER && *speed >= 1.0);
        all.push(Thing {
            at,
            lamp: Some((lamp_of(signal.lamps.upper), signal.lamps.blinks)),
            what: limit.map_or(What::Word(word_of(signal.lamps)), |(_, speed)| What::Limit(speed)),
        });
    }
    if let Some((at, speed)) =
        lower.filter(|(at, _)| signal_at.is_none_or(|own| (own - at).abs() >= TOGETHER))
    {
        // what lies beyond a signal at stop isn't open yet
        let is_open = signal.is_none_or(|own| own.lamps.upper != Glass::Red || at < own.at - gone);
        if speed < 1.0 {
            all.push(Thing {
                at,
                lamp: Some((palette::STOP, false)),
                what: What::Word("ahead.stop"),
            });
        } else if is_open {
            all.push(Thing {
                at,
                lamp: None,
                what: What::Limit(speed),
            });
        }
    }
    all.sort_by(|one, other| one.at.total_cmp(&other.at));
    let has_room = most > 2;
    if let Some(at) = shown.facts.vehicle.filter(|_| shown.vehicle) {
        let at = (at - gone).max(0.0);
        if has_room || all.first().is_none_or(|first| at < first.at) {
            all.insert(
                0,
                Thing {
                    at,
                    lamp: None,
                    what: What::Word("ahead.vehicle"),
                },
            );
        }
    }
    let stop = shown
        .facts
        .stations
        .iter()
        .find(|station| station.stops && station.at >= gone);
    if let Some(stop) = stop.filter(|_| has_room) {
        all.push(Thing {
            at: stop.at - gone,
            lamp: None,
            what: What::Station(stop.name.clone()),
        });
    }
    all.sort_by(|one, other| one.at.total_cmp(&other.at));
    all.truncate(most);
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::running::facts::ahead::{Signal, Station};

    fn signal(at: f64, of: [f64; 2]) -> Signal {
        Signal {
            at,
            lamps: Lamps::of("SetVelocity", of).expect("it shows something"),
        }
    }

    fn step(at: f64, speed: f64) -> Step {
        Step {
            at,
            speed: Some(speed),
        }
    }

    fn told(facts: &AheadFacts, moment: f64, most: usize) -> Vec<(f64, What)> {
        let shown = Shown {
            facts,
            moment,
            speed: 36.0,
            vehicle: true,
        };
        coming(&shown, most)
            .into_iter()
            .map(|one| (one.at, one.what))
            .collect()
    }

    #[test]
    fn the_next_signal_and_the_next_lower_limit_are_told() {
        let mut facts = AheadFacts {
            time: 10.0,
            reach: 4000.0,
            limits: vec![step(0.0, 80.0), step(1200.0, 40.0), step(2000.0, 80.0)],
            signals: vec![signal(300.0, [130.0, 130.0]), signal(1500.0, [0.0, 0.0])],
            ..AheadFacts::default()
        };
        assert_eq!(
            told(&facts, 10.0, 2),
            [(300.0, What::Word("ahead.clear")), (1200.0, What::Limit(40.0))]
        );
        // the train goes on between two looks, 10 m in a second, but not for ever
        assert_eq!(told(&facts, 10.5, 2)[0].0, 295.0);
        assert_eq!(told(&facts, 100.0, 2)[0].0, 290.0);
        // a higher limit is no news
        facts.limits = vec![step(0.0, 40.0), step(1200.0, 80.0)];
        assert_eq!(told(&facts, 10.0, 2).len(), 1);
        // the limit a signal gives is told with its lamp
        facts.limits = vec![step(0.0, 80.0), step(310.0, 40.0)];
        assert_eq!(told(&facts, 10.0, 2), [(300.0, What::Limit(40.0))]);
        // beyond a signal at stop nothing is open, and one at stop is told as such whatever the track before it allows
        facts.signals = vec![signal(300.0, [0.0, 0.0])];
        facts.limits = vec![step(0.0, 80.0), step(290.0, 40.0), step(300.0, 0.0)];
        assert_eq!(told(&facts, 10.0, 2), [(300.0, What::Word("ahead.stop"))]);
        facts.limits = vec![step(0.0, 80.0), step(900.0, 40.0)];
        assert_eq!(told(&facts, 10.0, 2), [(300.0, What::Word("ahead.stop"))]);
    }

    #[test]
    fn leave_to_go_by_a_white_light_is_told_with_its_speed() {
        let mut facts = AheadFacts {
            time: 10.0,
            reach: 4000.0,
            limits: vec![step(0.0, 80.0), step(300.0, 40.0)],
            signals: vec![Signal {
                at: 300.0,
                lamps: Lamps::SUBSTITUTE,
            }],
            ..AheadFacts::default()
        };
        let both = |word| [(300.0, What::Word(word)), (300.0, What::Limit(40.0))];
        assert_eq!(told(&facts, 10.0, 2), both("ahead.substitute"));
        facts.signals[0].lamps = Lamps::of("ShuntVelocity", [25.0, 0.0]).expect("a white light");
        assert_eq!(told(&facts, 10.0, 2), both("ahead.shunting"));
    }

    #[test]
    fn a_vehicle_is_told_of_when_it_is_the_next_and_a_stop_where_there_is_room() {
        let mut facts = AheadFacts {
            reach: 4000.0,
            limits: vec![step(0.0, 80.0)],
            signals: vec![signal(300.0, [0.0, 0.0])],
            stations: vec![Station {
                at: 800.0,
                name: "Testowo".into(),
                stops: true,
            }],
            vehicle: Some(200.0),
            ..AheadFacts::default()
        };
        assert_eq!(told(&facts, 0.0, 2)[0], (200.0, What::Word("ahead.vehicle")));
        facts.vehicle = Some(500.0);
        assert_eq!(told(&facts, 0.0, 2).len(), 1);
        let all = told(&facts, 0.0, 3);
        assert_eq!(all.len(), 3);
        assert_eq!(all[2], (800.0, What::Station("Testowo".into())));
        assert!(told(&AheadFacts::default(), 0.0, 3).is_empty());
    }
}
