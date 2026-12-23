// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_signalling_core.cpp, tests/unit/test_signalling_ie1.cpp
//! A part of the German signals as a second system, which shows that the core needs nothing Polish; and the choice of the
//! edition by the day.

use super::*;
use crate::signalling::{Authority, Expectation, IntentKind, Scope, Shunting, SpeedLimit};

/// Ks1 with the speed indicator Zs3, Ks1 blinking with the one of the next signal, Ks2, Hp0, Sh1 and Zs1.
struct GermanSketch;

const HAND_SIGNALS: [(&str, ShuntOrder); 5] = [
    ("Ra1", ShuntOrder::AwayFromGiver),
    ("Ra2", ShuntOrder::TowardsGiver),
    ("Ra3", ShuntOrder::PressUp),
    ("Ra4", ShuntOrder::Release),
    ("Ra5", ShuntOrder::Stop),
];

impl SignallingSystem for GermanSketch {
    fn id(&self) -> &str {
        "de.ds301.sketch"
    }
    fn valid_from(&self) -> Day {
        Day(2026, 1, 1)
    }
    fn can_show(&self, name: &str, _: &Head) -> bool {
        ["Hp0", "Ks1", "Ks1v", "Ks2", "Sh1", "Zs1"].contains(&name)
    }
    fn interpret(&self, shown: &Aspect, head: &Head) -> Indication {
        let stop = self.dark(head);
        let ahead = match &*shown.name {
            "Sh1" => {
                return Indication {
                    shunting: Shunting::Permitted,
                    ..stop
                };
            }
            "Zs1" => {
                return Indication {
                    train: Authority::OnSight,
                    speed: Some(SpeedLimit::Kmh(40)),
                    ..stop
                };
            }
            "Ks1" => Expectation::LineSpeed,
            "Ks1v" => Expectation::Speed(shown.speed_indicator_ahead.unwrap_or(0)),
            "Ks2" => Expectation::Stop,
            _ => return stop,
        };
        Indication {
            train: Authority::Proceed,
            speed: Some(shown.speed_indicator.map_or(SpeedLimit::Line, SpeedLimit::Kmh)),
            scope: match shown.speed_indicator {
                Some(_) => Scope::UntilSwitchesCleared,
                None => Scope::UntilNextSignal,
            },
            ahead,
            ..stop
        }
    }
    fn compose(&self, asked: &Intent, next: Option<&Indication>, _: &Head) -> Option<Aspect> {
        let (name, next_speed) = match (asked.kind, next.map(Expectation::of)) {
            (IntentKind::Stop, _) => ("Hp0", None),
            (IntentKind::Shunting, _) => ("Sh1", None),
            (IntentKind::Substitute, _) => ("Zs1", None),
            (IntentKind::Proceed, Some(Expectation::Stop)) => ("Ks2", None),
            (IntentKind::Proceed, Some(Expectation::Speed(speed))) => ("Ks1v", Some(speed / 10 * 10)),
            (IntentKind::Proceed, _) => ("Ks1", None),
        };
        Some(Aspect {
            speed_indicator: match (asked.kind, asked.speed) {
                (IntentKind::Proceed, SpeedLimit::Kmh(speed)) => Some(speed),
                _ => None,
            },
            speed_indicator_ahead: next_speed,
            ..Aspect::named(name)
        })
    }
    fn repeat(&self, repeated: &Indication, head: &Head) -> Aspect {
        let asked = Intent::proceed(SpeedLimit::Line);
        self.compose(&asked, Some(repeated), head).unwrap_or_default()
    }
    fn dark(&self, _: &Head) -> Indication {
        Indication {
            shunting: Shunting::Forbidden,
            ..Indication::default()
        }
    }
    fn lamps_of(&self, _: &Aspect, _: &Head) -> Lamps {
        Lamps::default()
    }
    fn hand_signal(&self, name: &str) -> Option<ShuntOrder> {
        let found = HAND_SIGNALS.iter().find(|signal| signal.0 == name);
        found.map(|signal| signal.1)
    }
    fn hand_signal_of(&self, order: ShuntOrder) -> Option<&'static str> {
        let found = HAND_SIGNALS.iter().find(|signal| signal.1 == order);
        found.map(|signal| signal.0)
    }
}

/// What the system shows for a train which is let go, and what it means.
fn proceeding(speed: SpeedLimit, next: Option<Indication>) -> (Aspect, Indication) {
    let head = Head::default();
    let asked = Intent::proceed(speed);
    let aspect = GermanSketch.compose(&asked, next.as_ref(), &head).unwrap();
    let indication = GermanSketch.interpret(&aspect, &head);
    (aspect, indication)
}

#[test]
fn the_german_signals_fit_the_indication() {
    let (seventy, told) = proceeding(SpeedLimit::Kmh(70), None);
    assert_eq!((&*seventy.name, told.speed), ("Ks1", Some(SpeedLimit::Kmh(70))));
    let next = Indication {
        train: Authority::Proceed,
        speed: Some(SpeedLimit::Kmh(80)),
        ..Indication::default()
    };
    let (announcing, told) = proceeding(SpeedLimit::Line, Some(next));
    assert_eq!((&*announcing.name, told.ahead), ("Ks1v", Expectation::Speed(80)));
    let (_, told) = proceeding(SpeedLimit::Line, Some(Indication::default()));
    assert_eq!(told.ahead, Expectation::Stop);
    // the trains stop and the shunting goes
    let told = GermanSketch.interpret(&Aspect::named("Sh1"), &Head::default());
    assert_eq!(
        (told.train, told.shunting),
        (Authority::Stop, Shunting::Permitted)
    );
    let told = GermanSketch.interpret(&Aspect::named("Zs1"), &Head::default());
    assert_eq!(told.train, Authority::OnSight);
}

#[test]
fn a_signal_reads_the_next_one_of_another_system() {
    let (_, german) = proceeding(SpeedLimit::Kmh(80), None);
    let polish = Head::new(crate::signalling::SignalKind::Main, "zpcpb");
    let aspect = PolishSignals.compose(&Intent::proceed(SpeedLimit::Line), Some(&german), &polish);
    assert_eq!(&*aspect.unwrap().name, "S4");
}

#[test]
fn the_hand_signals_of_two_systems_give_the_same_orders() {
    let (polish, german) = (PolishSignals, GermanSketch);
    assert_eq!(polish.hand_signal("Rm1"), Some(ShuntOrder::TowardsGiver));
    assert_eq!(german.hand_signal("Ra2"), Some(ShuntOrder::TowardsGiver));
    let away = polish.hand_signal("Rm2").unwrap();
    assert_eq!(german.hand_signal_of(away), Some("Ra1"));
    let release = german.hand_signal("Ra4").unwrap();
    assert_eq!(polish.hand_signal_of(release), Some("Rm5"));
    assert_eq!(polish.hand_signal_of(ShuntOrder::PressUp), Some("Rm6"));
    // the German railways have none to slow down
    assert_eq!(polish.hand_signal_of(ShuntOrder::SlowDown), Some("Rm3"));
    assert_eq!(german.hand_signal_of(ShuntOrder::SlowDown), None);
    assert_eq!(polish.hand_signal("Ra1"), None);
}

/// An edition which shows nothing.
struct Edition(Day, Option<Day>);

impl SignallingSystem for Edition {
    fn id(&self) -> &str {
        "pl.ie1"
    }
    fn valid_from(&self) -> Day {
        self.0
    }
    fn valid_to(&self) -> Option<Day> {
        self.1
    }
    fn can_show(&self, _: &str, _: &Head) -> bool {
        false
    }
    fn interpret(&self, _: &Aspect, _: &Head) -> Indication {
        Indication::default()
    }
    fn compose(&self, _: &Intent, _: Option<&Indication>, _: &Head) -> Option<Aspect> {
        None
    }
    fn repeat(&self, _: &Indication, _: &Head) -> Aspect {
        Aspect::default()
    }
    fn dark(&self, _: &Head) -> Indication {
        Indication::default()
    }
    fn lamps_of(&self, _: &Aspect, _: &Head) -> Lamps {
        Lamps::default()
    }
    fn hand_signal(&self, _: &str) -> Option<ShuntOrder> {
        None
    }
    fn hand_signal_of(&self, _: ShuntOrder) -> Option<&'static str> {
        None
    }
}

#[test]
fn the_edition_is_chosen_by_the_day() {
    let current = Day(2026, 1, 17);
    assert_eq!(system("pl.ie1").unwrap().valid_from(), current);
    assert_eq!(system("pl.ie1").unwrap().valid_to(), None);
    assert!(system("xx.none").is_none());
    // the only edition known serves every day
    assert!(system_on("pl.ie1", Day(1995, 1, 1)).is_some());

    let older = Edition(Day(2020, 1, 1), Some(Day(2026, 1, 16)));
    let for_a_while = Edition(Day(2026, 3, 1), Some(Day(2026, 3, 31)));
    let editions: [&dyn SignallingSystem; 3] = [&PolishSignals, &older, &for_a_while];
    let begins = |editions: &[&dyn SignallingSystem], day| {
        edition_on(editions, "pl.ie1", day).map(|edition| edition.valid_from())
    };
    for (day, from) in [
        (Day(2026, 1, 16), older.0),
        (current, current),
        (Day(2026, 3, 15), for_a_while.0),
        // it ended with nothing after it: the one still in force holds again
        (Day(2026, 4, 10), current),
        (Day(2040, 1, 1), current),
        // before the oldest one known
        (Day(1995, 1, 1), older.0),
    ] {
        assert_eq!(begins(&editions, day), Some(from), "{day:?}");
    }
    // all have ended
    assert_eq!(begins(&editions[1..2], Day(2030, 1, 1)), Some(older.0));
    assert!(edition_on(&editions, "xx.none", current).is_none());
}
