// SPDX-License-Identifier: MPL-2.0
//! Whatever a scenery says, a driver stays alive.

use proptest::prelude::*;

use crate::testing::{Yard, signal, track};

const WORDS: [&str; 21] = [
    "CabSignal",
    "Overhead",
    "Emergency_brake",
    "Timetable:known",
    "Timetable:",
    "SetVelocity",
    "ShuntVelocity",
    "Wait_for_orders",
    "Prepare_engine",
    "Change_direction",
    "SetSignal",
    "Obey_train",
    "Bank",
    "Shunt",
    "Loose_shunt",
    "Jump_to_first_order",
    "Jump_to_order",
    "Warning_signal",
    "Radio_channel",
    "SetLights",
    "PointVelocity",
];

fn number() -> impl Strategy<Value = f64> {
    prop_oneof![any::<f64>(), -5.0..5.0, (-3i32..60).prop_map(f64::from)]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn no_command_breaks_him(
        commands in prop::collection::vec((0..WORDS.len(), "\\PC{0,12}", number(), number(), any::<bool>()), 1..24),
        person in any::<bool>(),
    ) {
        let text = track("a", 0.0, 300.0, "")
            + &track("b", 300.0, 500.0, "event1 s_read event2 s_read velocity 40")
            + &signal("s", 400.0, "SetVelocity 40 0");
        let mut yard = Yard::new(&text);
        let id = yard.train("t", "a", 100.0, 3, person);
        for (word, other, first, second, on_sign) in commands {
            let known = WORDS[word];
            if on_sign {
                // read off a sign, or taken at it
                yard.write("s", if other.len() % 2 == 0 { known } else { &other }, [first, second]);
            } else {
                yard.say(id, known, [first, second]);
                yard.say(id, &other, [first, second]);
            }
            yard.act(|around, drivers| drivers.update(around, id, 0.3));
            yard.step();
        }
        let driver = yard.driver(id);
        prop_assert!(driver.assignment.list.all().len() <= crate::orders::MOST_ORDERS);
        prop_assert!(!driver.speeds.desired.is_nan() && !driver.speeds.acceleration.is_nan());
        prop_assert!(!driver.braking.distance.is_nan());
    }
}
